//! Build the interactive index and free-space side results from the file table.

use super::parse::{
    FileNameAttr, ParsedRecord, filetime_to_unix, record_number_of, reparse_is_name_surrogate,
};
use super::volume::MftIndex;
use crate::model::{DiskNode, FlatItem};
use crate::progress::ScanControl;
use crate::tools::big_files::BigMode;
use crate::tools::free_space::ListFilters;
use crate::tools::space_tree::LiveSpace;
use std::collections::{BinaryHeap, HashMap, HashSet};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub(super) const ROOT_RECORD: u64 = 5;

/// Use the same link rules for streaming and the authoritative merged table.
pub(super) fn visible_names(rec: &ParsedRecord) -> impl Iterator<Item = &FileNameAttr> {
    let win32 = rec.names.iter().any(|n| matches!(n.namespace, 1 | 3));
    rec.names.iter().filter(move |n| {
        !(win32 && matches!(n.namespace, 0 | 2))
            && n.name != "."
            && n.name != ".."
            && record_number_of(n.parent_ref) != rec.record_number
    })
}

pub(super) fn file_sizes(rec: &ParsedRecord) -> Option<(u64, u64)> {
    (!rec.is_directory()).then_some((rec.logical_size, rec.allocated_size.max(rec.logical_size)))
}

#[derive(Debug)]
pub struct MftFreeSpaceOut {
    pub disk: DiskNode,
    pub big_files: Vec<FlatItem>,
    pub empty_files: Vec<FlatItem>,
    pub empty_folders: Vec<FlatItem>,
    pub temporary: Vec<FlatItem>,
    pub incomplete: bool,
}

#[derive(Clone, Copy, Debug)]
struct Link<'a> {
    name: &'a str,
    record: u64,
}

fn take_best(mut best: BinaryHeap<(u64, PathBuf, u64)>, mode: BigMode) -> Vec<FlatItem> {
    let mut items: Vec<_> = best
        .drain()
        .map(|(rank, path, modified)| FlatItem {
            size: match mode {
                BigMode::Biggest => u64::MAX - rank,
                BigMode::Smallest => rank,
            },
            modified,
            path,
            extra: match mode {
                BigMode::Biggest => "最大的文件".into(),
                BigMode::Smallest => "最小的文件".into(),
            },
            suggested_name: None,
            is_reference: false,
        })
        .collect();
    match mode {
        BigMode::Biggest => items.sort_by(|a, b| b.size.cmp(&a.size)),
        BigMode::Smallest => items.sort_by(|a, b| a.size.cmp(&b.size)),
    }
    items
}

fn build_child_index<'a>(
    records: &'a HashMap<u64, ParsedRecord>,
    control: &ScanControl,
    root: &Path,
) -> HashMap<u64, Vec<Link<'a>>> {
    let mut children: HashMap<u64, Vec<Link>> = HashMap::new();
    let mut last = Instant::now();
    control.set_total(records.len() as u64);
    control.report_at("mft-tree", 0, Some(root.to_owned()), "文件表建树");
    for (i, rec) in records.values().enumerate() {
        if i % 4096 == 0 {
            control.wait_if_paused();
            if control.is_stop_requested() {
                break;
            }
            if last.elapsed() >= Duration::from_millis(200) {
                control.report_at("mft-tree", i as u64, Some(root.to_owned()), "文件表建树");
                last = Instant::now();
            }
        }
        for n in visible_names(rec) {
            let parent = record_number_of(n.parent_ref);
            children.entry(parent).or_default().push(Link {
                name: &n.name,
                record: rec.record_number,
            });
        }
    }
    children
}

fn resolve_path(
    records: &HashMap<u64, ParsedRecord>,
    children: &HashMap<u64, Vec<Link>>,
    volume_root: &Path,
    target: &Path,
) -> Option<u64> {
    let rel = target.strip_prefix(volume_root).ok()?;
    let mut cur = ROOT_RECORD;
    if rel.as_os_str().is_empty() {
        return Some(cur);
    }
    for comp in rel.components() {
        let name = comp.as_os_str().to_string_lossy();
        if name.is_empty() || name == "." {
            continue;
        }
        let list = children.get(&cur)?;
        let next = list.iter().find(|l| l.name.eq_ignore_ascii_case(&name))?;
        cur = next.record;
        let _ = records.get(&cur)?;
    }
    Some(cur)
}

struct BuildCtx<'a> {
    records: &'a HashMap<u64, ParsedRecord>,
    children: &'a HashMap<u64, Vec<Link<'a>>>,
    control: &'a ScanControl,
    recursive: bool,
    excluded: &'a dyn Fn(&Path) -> bool,
    filters: ListFilters<'a>,
    limit: usize,
    big_mode: BigMode,
    space: &'a LiveSpace,
    staged: &'a [usize],
    reused: usize,
    best: BinaryHeap<(u64, PathBuf, u64)>,
    empty_files: Vec<FlatItem>,
    temporary: Vec<FlatItem>,
    empty_folders: Vec<FlatItem>,
    processed: u64,
    last_progress: Instant,
}

impl<'a> BuildCtx<'a> {
    fn bump(&mut self, path: &Path) {
        self.processed = self.processed.saturating_add(1);
        self.control.set_processed(self.processed);
        if self.processed == 16 || self.last_progress.elapsed().as_millis() >= 200 {
            self.last_progress = Instant::now();
            self.control
                .emit_progress("mft-tree", Some(path.to_path_buf()), "文件表建树");
        }
    }

    fn consider_file(&mut self, path: &Path, rec: &ParsedRecord) {
        let size = rec.logical_size;
        let modified = filetime_to_unix(rec.modified_filetime);
        if !rec.is_local_content() {
            return;
        }
        if self.filters.empty.matches(path, size, self.control) {
            self.empty_files.push(FlatItem {
                path: path.to_path_buf(),
                size,
                modified,
                extra: "空文件".into(),
                suggested_name: None,
                is_reference: false,
            });
        }

        if self.filters.temporary(path) {
            self.temporary.push(FlatItem {
                path: path.to_path_buf(),
                size,
                modified,
                extra: "临时文件".into(),
                suggested_name: None,
                is_reference: false,
            });
        }

        if self.filters.big(path, size) {
            let rank = match self.big_mode {
                BigMode::Biggest => u64::MAX - size,
                BigMode::Smallest => size,
            };
            if self.best.len() == self.limit {
                let worst = self.best.peek().unwrap();
                if (rank, path) < (worst.0, worst.1.as_path()) {
                    self.best.pop();
                    self.best.push((rank, path.to_path_buf(), modified));
                }
            } else {
                self.best.push((rank, path.to_path_buf(), modified));
            }
        }
    }

    /// Register siblings before descending. Only fully visited local directories
    /// containing exclusively empty directories can be offered for cleanup.
    fn build_dir(
        &mut self,
        record: u64,
        path: &Path,
        depth: usize,
        parent: usize,
        ancestors: &mut HashSet<u64>,
        local_ancestors: bool,
    ) -> bool {
        self.control.wait_if_paused();
        if self.control.is_stop_requested() || !ancestors.insert(record) {
            return false;
        }
        self.space.lock().active_folder = Some(parent);
        let rec = &self.records[&record];
        if rec.reparse_tag.is_some_and(reparse_is_name_surrogate) {
            ancestors.remove(&record);
            return false;
        }
        // Preserve sizes of cloud subtrees without proposing cleanup below them.
        // The EA bit in a raw NTFS record overlaps RECALL_ON_OPEN in
        // directory enumeration. Recheck an ambiguous volume root once,
        // without relaxing the offline, cloud or reparse-point guards.
        let ea = super::parse::FILE_ATTR_RECALL_ON_OPEN;
        let local_branch = local_ancestors
            && rec.attributes & super::parse::FILE_ATTR_REPARSE_POINT == 0
            && (rec.is_local_content()
                || (record == ROOT_RECORD
                    && rec.attributes & ea != 0
                    && rec.reparse_tag.is_none()
                    && !super::parse::recall_required_attrs(rec.attributes & !ea)
                    && crate::cloud_file::is_local(path)));
        let mut empty = local_branch;
        let first_candidate = self.empty_folders.len();
        let mut seen = HashSet::new();
        let mut subdirs = Vec::new();
        for link in self.children.get(&record).into_iter().flatten() {
            self.control.wait_if_paused();
            if self.control.is_stop_requested() {
                empty = false;
                break;
            }
            if ancestors.contains(&link.record) || !seen.insert(link.name.to_ascii_lowercase()) {
                empty = false;
                continue;
            }
            let child_path = path.join(link.name);
            if (self.excluded)(&child_path) {
                empty = false;
                continue;
            }
            self.bump(&child_path);
            let child = &self.records[&link.record];
            // A primary link already published during the read must not be
            // attached (or counted) twice. Verify it against the merged record.
            let file = file_sizes(child);
            let modified = filetime_to_unix(child.modified_filetime);
            let name = OsStr::new(link.name);
            let id = {
                let mut tree = self.space.lock();
                let existing = self.staged.get(link.record as usize).copied().unwrap_or(0);
                let node = &tree.nodes[existing];
                if existing != 0
                    && node.parent == parent
                    && &*node.name == name
                    && node.folder.is_some() == child.is_directory()
                {
                    if node.modified != modified
                        || file.is_some_and(|sizes| sizes != (node.size, node.allocated))
                    {
                        tree.reconcile_metadata(existing, file, modified);
                    }
                    self.reused += 1;
                    existing
                } else {
                    tree.push(parent, name, file, modified)
                }
            };
            if child.is_directory() {
                subdirs.push((link.record, child_path, id));
            } else {
                empty = false;
                if local_branch {
                    self.consider_file(&child_path, child);
                }
            }
        }
        drop(seen);
        for (number, child_path, id) in subdirs {
            if self.control.is_stop_requested() {
                empty = false;
                break;
            }
            if !self.recursive {
                // The direct child can itself be empty, but its files and
                // nested directories are outside this scan.
                empty = false;
                if self.children.contains_key(&number) {
                    continue;
                }
            }
            // Always visit the remaining siblings, even after finding a file.
            if !self.build_dir(number, &child_path, depth + 1, id, ancestors, local_branch) {
                empty = false;
            }
        }
        ancestors.remove(&record);
        if empty && depth > 0 && !self.control.is_stop_requested() {
            // Keep only the topmost empty directory in this branch.
            self.empty_folders.truncate(first_candidate);
            self.empty_folders.push(FlatItem {
                path: path.to_owned(),
                size: 0,
                modified: 0,
                extra: "空文件夹".into(),
                suggested_name: None,
                is_reference: false,
            });
        }
        empty
    }
}

pub fn build_free_space_from_mft(
    index: &MftIndex,
    root: &Path,
    control: &ScanControl,
    recursive: bool,
    excluded: &dyn Fn(&Path) -> bool,
    allowed: &[String],
    denied: &[String],
    suffixes: &[String],
    limit: usize,
    big_mode: BigMode,
    big_space: &Option<LiveSpace>,
    root_space: usize,
) -> Option<MftFreeSpaceOut> {
    build_from_index(
        index,
        root,
        control,
        recursive,
        excluded,
        ListFilters {
            allowed,
            denied,
            suffixes,
            sizes: 1..=u64::MAX,
            empty: &Default::default(),
        },
        limit,
        big_mode,
        big_space,
        root_space,
        false,
        &[],
    )
}

pub(super) fn build_from_index(
    index: &MftIndex,
    root: &Path,
    control: &ScanControl,
    recursive: bool,
    excluded: &dyn Fn(&Path) -> bool,
    filters: ListFilters<'_>,
    limit: usize,
    big_mode: BigMode,
    big_space: &Option<LiveSpace>,
    root_space: usize,
    defer_disk_tree: bool,
    staged: &[usize],
) -> Option<MftFreeSpaceOut> {
    if let Some(space) = big_space
        && root_space != 0
    {
        space.lock().active_folder = Some(root_space);
    }
    let children = build_child_index(&index.records, control, root);
    if control.is_stop_requested() {
        return None;
    }
    let root_rec = resolve_path(&index.records, &children, &index.volume_root, root)?;

    let rec = index.records.get(&root_rec)?;
    if !rec.is_directory() {
        return None;
    }
    let space = big_space.clone().unwrap_or_default();
    let root_space = if root_space == 0 || big_space.is_none() {
        space.lock().push(
            0,
            root.as_os_str(),
            None,
            filetime_to_unix(rec.modified_filetime),
        )
    } else {
        root_space
    };
    let staged_count = if staged.is_empty() {
        0
    } else {
        space.lock().nodes.len() - root_space - 1
    };
    let mut ctx = BuildCtx {
        staged,
        reused: 0,
        records: &index.records,
        children: &children,
        control,
        recursive,
        excluded,
        filters,
        limit: limit.max(1),
        big_mode,
        space: &space,
        best: BinaryHeap::new(),
        empty_files: Vec::new(),
        temporary: Vec::new(),
        empty_folders: Vec::new(),
        processed: 0,
        last_progress: Instant::now() - Duration::from_secs(1),
    };

    control.set_total(0);
    control.set_processed(0);
    control.emit_progress("mft-tree", Some(root.to_path_buf()), "文件表建树");

    ctx.build_dir(root_rec, root, 0, root_space, &mut HashSet::new(), true);
    control.emit_progress("mft-tree", Some(root.to_owned()), "文件表建树");
    if ctx.reused != staged_count && !control.is_stop_requested() {
        // A merged attribute or duplicate name invalidated a provisional
        // entry. Let the caller replay the merged table without provisional IDs.
        return None;
    }
    let disk = space.lock().disk_node(root_space, !defer_disk_tree);

    Some(MftFreeSpaceOut {
        disk,
        big_files: take_best(ctx.best, big_mode),
        empty_files: ctx.empty_files,
        empty_folders: ctx.empty_folders,
        temporary: ctx.temporary,
        incomplete: control.is_stop_requested(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mft::parse::{FileNameAttr, ParsedRecord};
    use crate::mft::volume::{MftIndex, VolumeGeometry};
    use crate::progress::ScanControl;
    use crate::tools::big_files::BigMode;
    use std::collections::HashMap;

    fn geo() -> VolumeGeometry {
        VolumeGeometry {
            bytes_per_sector: 512,
            bytes_per_cluster: 4096,
            bytes_per_file_record: 1024,
            mft_start_lcn: 0,
            mft_valid_data_length: 0,
        }
    }

    fn name(parent: u64, n: &str, ns: u8) -> FileNameAttr {
        FileNameAttr {
            parent_ref: parent,
            allocated_size: 0,
            real_size: 0,
            flags: 0,
            namespace: ns,
            name: n.into(),
        }
    }

    fn dir_rec(num: u64, names: Vec<FileNameAttr>) -> ParsedRecord {
        ParsedRecord {
            record_number: num,
            in_use: true,
            is_dir_flag: true,
            sequence: 1,
            base_ref: 0,
            attributes: 0x10,
            logical_size: 0,
            allocated_size: 0,
            reparse_tag: None,
            modified_filetime: 0,
            names,
            data_runs: Vec::new(),
            has_unnamed_data: false,
            attr_list_raw: None,
        }
    }

    fn file_rec(num: u64, names: Vec<FileNameAttr>, size: u64) -> ParsedRecord {
        ParsedRecord {
            record_number: num,
            in_use: true,
            is_dir_flag: false,
            sequence: 1,
            base_ref: 0,
            attributes: 0x20,
            logical_size: size,
            allocated_size: size,
            reparse_tag: None,
            modified_filetime: 0,
            names,
            data_runs: Vec::new(),
            has_unnamed_data: true,
            attr_list_raw: None,
        }
    }

    /// Synthetic volume: root record 5 names itself "." with parent_ref == 5
    /// (real NTFS layout). Also has a normal child folder and file.
    fn root_self_ref_index() -> MftIndex {
        let mut records = HashMap::new();
        records.insert(5, dir_rec(5, vec![name(5, ".", 1)]));
        records.insert(6, dir_rec(6, vec![name(5, "CacheDocument", 1)]));
        records.insert(7, file_rec(7, vec![name(6, "note.txt", 1)], 100));
        // Self-parent under a non-dot name must also be dropped.
        records
            .get_mut(&5)
            .unwrap()
            .names
            .push(name(5, "SHOULD_NOT_APPEAR", 1));
        MftIndex {
            volume_root: PathBuf::from("/vol"),
            geometry: geo(),
            records,
        }
    }

    fn interactive_request(space: &LiveSpace) -> crate::scan::ScanRequest {
        crate::scan::ScanRequest {
            big_space: Some(space.clone()),
            defer_disk_tree: true,
            recursive: true,
            big_count: 50,
            ..Default::default()
        }
    }

    #[test]
    fn inconsistent_empty_volume_ranking_rolls_back_before_walk() {
        let root = tempfile::tempdir().unwrap();
        let mut table = root_self_ref_index();
        table.volume_root = root.path().to_owned();
        std::fs::write(root.path().join("visible.bin"), [7; 8]).unwrap();
        table.records.get_mut(&7).unwrap().attributes |= super::super::parse::FILE_ATTR_OFFLINE;
        let space = LiveSpace::default();
        let id = space.lock().push(0, root.path().as_os_str(), None, 0);
        let req = interactive_request(&space);
        let out = super::super::scan_table(
            &req,
            &ScanControl::new(),
            root.path(),
            root.path(),
            &|_| false,
            &[],
            &[],
            &[],
            id,
            |_| Ok(table),
        );
        assert!(out.is_none());
        assert_eq!(space.lock().nodes.len(), id + 1);
        assert_eq!(space.lock().nodes[id].size, 0);
    }

    #[test]
    fn shared_mft_respects_content_options_and_ranking_bounds() {
        let root = tempfile::tempdir().unwrap();
        let mut table = root_self_ref_index();
        table.volume_root = root.path().to_owned();
        let folder = root.path().join("CacheDocument");
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(folder.join("note.txt"), [0; 100]).unwrap();
        std::fs::write(folder.join("printable"), [65; 500]).unwrap();
        table
            .records
            .insert(8, file_rec(8, vec![name(6, "printable", 1)], 500));
        let space = LiveSpace::default();
        let id = space.lock().push(0, root.path().as_os_str(), None, 0);
        let mut req = interactive_request(&space);
        req.empty_files.all_zeros = true;
        req.duplicate.max_size = 100;
        let out = super::super::scan_table(
            &req,
            &ScanControl::new(),
            root.path(),
            root.path(),
            &|_| false,
            &[],
            &[],
            &[],
            id,
            |_| Ok(table),
        )
        .unwrap();
        assert_eq!(out.big_files.len(), 1);
        assert_eq!(out.empty_files.len(), 1);
        assert_eq!(out.empty_files[0].size, 100);
    }

    #[test]
    fn volume_root_with_extended_attributes_keeps_local_lists() {
        let mut table = root_self_ref_index();
        let root = tempfile::tempdir().unwrap();
        table.volume_root = root.path().to_owned();
        // In raw NTFS attributes 0x40000 can denote extended attributes.
        // It must not silently disqualify a verified local volume.
        table.records.get_mut(&5).unwrap().attributes |= 0x40000;
        table
            .records
            .insert(8, file_rec(8, vec![name(6, "zero.tmp", 1)], 0));
        table
            .records
            .insert(9, dir_rec(9, vec![name(5, "empty", 1)]));
        let space = LiveSpace::default();
        let id = space.lock().push(0, root.path().as_os_str(), None, 0);
        let mut req = interactive_request(&space);
        req.tool = crate::scan::ToolKind::Temporary;
        let out = super::super::scan_table(
            &req,
            &ScanControl::new(),
            root.path(),
            root.path(),
            &|_| false,
            &[],
            &[],
            &[".tmp".into()],
            id,
            |live| {
                live.unwrap()
                    .chunk(&table.records, 5..10, &ScanControl::new())
                    .unwrap();
                Ok(table)
            },
        )
        .unwrap();
        assert_eq!(out.disk.logical_size, 100);
        assert_eq!(out.big_files.len(), 1);
        assert_eq!(out.temporary.len(), 1);
        assert_eq!(out.empty_files.len(), 1);
        assert_eq!(out.empty_folders.len(), 1);
    }

    #[test]
    fn mft_chunks_are_browsable_before_the_read_returns_and_keep_node_ids() {
        let mut table = root_self_ref_index();
        let volume = table.volume_root.clone();
        // File 8 appears before its folder. A DOS alias, a second Win32 link,
        // a cloud placeholder, and a disconnected cycle must stay well-defined.
        table
            .records
            .insert(8, file_rec(8, vec![name(10, "middle", 1)], 200));
        table.records.insert(
            9,
            file_rec(
                9,
                vec![
                    name(6, "SHORT~1", 2),
                    name(6, "original", 1),
                    name(10, "link", 1),
                ],
                50,
            ),
        );
        table
            .records
            .insert(10, dir_rec(10, vec![name(5, "Document", 1)]));
        table
            .records
            .insert(11, dir_rec(11, vec![name(12, "loop1", 1)]));
        table
            .records
            .insert(12, dir_rec(12, vec![name(11, "loop2", 1)]));
        table.records.get_mut(&8).unwrap().attributes |= super::super::parse::FILE_ATTR_OFFLINE;
        let control = ScanControl::new();
        let space = LiveSpace::default();
        let root = space.lock().push(0, volume.as_os_str(), None, 0);
        let mut first_id = 0;
        let result = super::super::scan_table(
            &interactive_request(&space),
            &control,
            &volume,
            &volume,
            &|_| false,
            &[],
            &[],
            &[],
            root,
            |live| {
                let live = live.unwrap();
                control.set_total(13);
                live.chunk(&table.records, 0..8, &control)?;
                control.report_at("mft", 8, Some(live.current_path()), "reading MFT");
                assert_eq!(live.current_path(), volume.join("CacheDocument"));
                {
                    let tree = space.try_lock().unwrap();
                    first_id = tree.subtree(root, &volume.join("CacheDocument")).unwrap();
                    assert_eq!(
                        tree.nodes[root].folder.as_ref().unwrap().children,
                        [first_id]
                    );
                    assert_eq!(
                        (tree.nodes[first_id].size, tree.nodes[root].size),
                        (100, 100)
                    );
                    assert_eq!(tree.active_folder, Some(first_id));
                }
                live.chunk(&table.records, 8..10, &control)?;
                assert_eq!(space.lock().nodes[root].size, 150);
                live.chunk(&table.records, 10..13, &control)?;
                assert_eq!(space.lock().nodes[root].size, 350);
                Ok(table)
            },
        )
        .unwrap();
        assert_eq!(result.disk.logical_size, 400);
        assert!(result.disk.children.is_empty());
        assert_eq!(result.big_files.len(), 3);
        let tree = space.lock();
        assert_eq!(tree.reset_count, 0);
        assert_eq!(tree.nodes[first_id].size, 150);
        assert_eq!(tree.nodes[root].folder.as_ref().unwrap().folders, 2);
        assert_eq!(tree.nodes[root].folder.as_ref().unwrap().files, 4);
        assert_eq!(control.live_generation(), 0);
    }

    #[test]
    fn streaming_respects_selected_subtree_exclusions_and_junctions() {
        let mut table = root_self_ref_index();
        let volume = table.volume_root.clone();
        let folder = volume.join("CacheDocument");
        table
            .records
            .insert(8, dir_rec(8, vec![name(6, "skip", 1)]));
        table
            .records
            .insert(9, file_rec(9, vec![name(8, "excluded", 1)], 1024));
        table
            .records
            .insert(10, file_rec(10, vec![name(5, "outside", 1)], 2048));
        table
            .records
            .insert(11, dir_rec(11, vec![name(6, "junction", 1)]));
        table.records.get_mut(&11).unwrap().reparse_tag =
            Some(super::super::parse::IO_REPARSE_TAG_MOUNT_POINT);
        table
            .records
            .insert(12, file_rec(12, vec![name(11, "not-local", 1)], 4096));
        let space = LiveSpace::default();
        let mut req = interactive_request(&space);
        req.excluded.push(folder.join("skip"));
        let root = space.lock().push(0, folder.as_os_str(), None, 0);
        let control = ScanControl::new();
        let result = super::super::scan_table(
            &req,
            &control,
            &volume,
            &folder,
            &|p| p.ends_with("skip"),
            &[],
            &[],
            &[],
            root,
            |live| {
                live.unwrap().chunk(&table.records, 0..13, &control)?;
                let tree = space.lock();
                assert_eq!(tree.nodes.len(), 4);
                assert_eq!(tree.nodes[root].size, 100);
                assert!(tree.subtree(root, &folder.join("junction")).is_some());
                Ok(table)
            },
        )
        .unwrap();
        assert_eq!(result.disk.logical_size, 100);
        assert_eq!(space.lock().reset_count, 0);
    }

    #[test]
    fn late_read_failure_rolls_back_only_the_current_root_before_walk() {
        let table = root_self_ref_index();
        let volume = &table.volume_root;
        let space = LiveSpace::default();
        let first = space.lock().push(0, OsStr::new("/previous"), None, 0);
        space
            .lock()
            .push(first, OsStr::new("file"), Some((11, 12)), 0);
        let root = space.lock().push(0, volume.as_os_str(), None, 0);
        let control = ScanControl::new();
        let result = super::super::scan_table(
            &interactive_request(&space),
            &control,
            volume,
            volume,
            &|_| false,
            &[],
            &[],
            &[],
            root,
            |live| {
                live.unwrap().chunk(&table.records, 0..8, &control)?;
                assert_eq!(space.lock().nodes[0].size, 111);
                Err(std::io::ErrorKind::InvalidData.into())
            },
        );
        assert!(result.is_none());
        let mut tree = space.lock();
        assert_eq!(tree.nodes.len(), root + 1);
        assert_eq!(tree.nodes[root].size, 0);
        assert_eq!(tree.nodes[0].allocated, 12);
        assert_eq!(
            tree.nodes[0].folder.as_ref().unwrap().children,
            [first, root]
        );
        tree.push(root, OsStr::new("walked"), Some((42, 64)), 0);
        assert_eq!(tree.nodes[0].size, 53);
        assert_eq!(tree.nodes[0].folder.as_ref().unwrap().files, 2);
        assert_eq!(tree.nodes[0].folder.as_ref().unwrap().folders, 0);
    }

    #[test]
    fn merged_metadata_supersedes_provisional_counts() {
        let mut table = root_self_ref_index();
        let volume = table.volume_root.clone();
        let space = LiveSpace::default();
        let root = space.lock().push(0, volume.as_os_str(), None, 0);
        let control = ScanControl::new();
        let result = super::super::scan_table(
            &interactive_request(&space),
            &control,
            &volume,
            &volume,
            &|_| false,
            &[],
            &[],
            &[],
            root,
            |live| {
                let mut ext = file_rec(8, vec![], 333);
                ext.base_ref = 7;
                table.records.get_mut(&7).unwrap().has_unnamed_data = false;
                table.records.insert(8, ext);
                live.unwrap().chunk(&table.records, 0..9, &control)?;
                assert_eq!(space.lock().nodes[root].size, 100);
                table.records = super::super::parse::merge_base_records(table.records);
                Ok(table)
            },
        )
        .unwrap();
        assert_eq!(result.disk.logical_size, 333);
        assert_eq!(result.big_files.len(), 1);
        let tree = space.lock();
        assert_eq!(tree.nodes.len(), 4);
        assert_eq!(tree.reset_count, 0);
        assert!(
            tree.nodes
                .iter()
                .all(|n| (n.size, n.allocated) == (333, 333))
        );
    }

    #[test]
    fn child_index_drops_dot_and_self_parent() {
        let index = root_self_ref_index();
        let children = build_child_index(&index.records, &ScanControl::new(), &index.volume_root);
        let root_kids = children.get(&5).cloned().unwrap_or_default();
        let names: Vec<_> = root_kids.iter().map(|l| l.name).collect();
        assert!(!names.iter().any(|n| *n == "." || *n == ".."), "{names:?}");
        assert!(
            !root_kids.iter().any(|l| l.record == 5),
            "root must not list itself: {root_kids:?}"
        );
        assert!(
            !names.iter().any(|n| *n == "SHOULD_NOT_APPEAR"),
            "{names:?}"
        );
        assert!(names.contains(&"CacheDocument"), "{names:?}");
    }

    #[test]
    fn root_self_ref_tree_terminates_without_nested_root() {
        let index = root_self_ref_index();
        let control = ScanControl::new();
        let root = PathBuf::from("/vol");
        let out = build_free_space_from_mft(
            &index,
            &root,
            &control,
            true,
            &|_| false,
            &[],
            &[],
            &[],
            10,
            BigMode::Biggest,
            &None,
            0,
        )
        .expect("tree must finish");

        assert!(!out.incomplete);
        let child_names: Vec<_> = out.disk.children.iter().map(|c| c.name.as_str()).collect();
        assert!(
            !child_names
                .iter()
                .any(|n| *n == "." || *n == "/vol" || *n == "vol"),
            "root must not nest itself: {child_names:?}"
        );
        assert!(
            !out.disk.children.iter().any(|c| c.path == out.disk.path),
            "no child path equal to root"
        );
        assert!(child_names.contains(&"CacheDocument"), "{child_names:?}");

        let cache = out
            .disk
            .children
            .iter()
            .find(|c| c.name == "CacheDocument")
            .unwrap();
        assert_eq!(cache.logical_size, 100, "size must not be double-counted");
        assert_eq!(out.disk.logical_size, 100);
        assert_eq!(cache.children.len(), 1);
        assert_eq!(cache.children[0].name, "note.txt");
        assert_eq!(cache.children[0].logical_size, 100);
    }

    #[test]
    fn display_name_uses_mft_link_not_path_file_name() {
        let index = root_self_ref_index();
        let control = ScanControl::new();
        let root = PathBuf::from("/vol");
        let out = build_free_space_from_mft(
            &index,
            &root,
            &control,
            true,
            &|_| false,
            &[],
            &[],
            &[],
            10,
            BigMode::Biggest,
            &None,
            0,
        )
        .unwrap();
        let cache = out
            .disk
            .children
            .iter()
            .find(|c| c.name == "CacheDocument")
            .expect("CacheDocument");
        assert_eq!(cache.name, "CacheDocument");
        assert_eq!(cache.children[0].name, "note.txt");
    }

    #[test]
    fn live_disk_uses_only_space_index_even_with_root_and_ancestor_cycles() {
        let mut index = root_self_ref_index();
        index.volume_root = PathBuf::from(r"F:\");
        index
            .records
            .get_mut(&5)
            .unwrap()
            .names
            .push(name(6, "back", 1));
        index.records.get_mut(&7).unwrap().allocated_size = 4096;
        let control = ScanControl::new();
        let space = LiveSpace::default();
        let root = space.lock().push(0, index.volume_root.as_os_str(), None, 0);
        let out = build_from_index(
            &index,
            &index.volume_root,
            &control,
            true,
            &|_| false,
            ListFilters::new(&Default::default(), &[], &[], &[]),
            10,
            BigMode::Biggest,
            &Some(space.clone()),
            root,
            true,
            &[],
        )
        .unwrap();
        assert!(!out.incomplete);
        assert_eq!(
            control.live_generation(),
            0,
            "must not publish a throwaway disk tree"
        );
        assert!(control.take_live_if_newer(&mut 0).is_none());
        assert!(
            out.disk.children.is_empty(),
            "only a root summary belongs in the UI result"
        );
        assert_eq!(
            (out.disk.logical_size, out.disk.allocated_size),
            (100, 4096)
        );
        let tree = space.lock();
        assert_eq!(
            tree.nodes.len(),
            4,
            "virtual parent, F, CacheDocument, note.txt"
        );
        let folder = tree.nodes[root].folder.as_ref().unwrap();
        assert_eq!((folder.files, folder.folders), (1, 1));
        assert_eq!(folder.children.len(), 1);
        assert_eq!(
            &*tree.nodes[folder.children[0]].name,
            OsStr::new("CacheDocument")
        );
        let disk = tree.disk_node(root, true);
        assert_eq!(
            disk.children[0].children[0].path,
            index.volume_root.join("CacheDocument").join("note.txt")
        );
        assert_eq!(disk.logical_size, 100);
        assert_eq!(disk.children[0].children[0].allocated_size, 4096);
    }

    #[test]
    fn empty_folders_come_from_metadata_and_exclude_uncertain_branches() {
        let mut index = root_self_ref_index();
        // This path doesn't exist. read_dir cannot be used to find the empty chain.
        index.volume_root = tempfile::tempdir().unwrap().path().join("synthetic");
        for (id, parent, label) in [
            (10, 5, "empty"),
            (11, 10, "nested"),
            (12, 5, "hidden"),
            (14, 5, "junction"),
            (15, 5, "cloud"),
            (16, 5, "zero"),
            (18, 15, "cloud-child"),
        ] {
            index
                .records
                .insert(id, dir_rec(id, vec![name(parent, label, 1)]));
        }
        index
            .records
            .insert(13, file_rec(13, vec![name(12, "excluded", 1)], 1));
        index
            .records
            .insert(17, file_rec(17, vec![name(16, "empty.txt", 1)], 0));
        index
            .records
            .insert(19, file_rec(19, vec![name(15, "online.tmp", 1)], 0));
        index
            .records
            .insert(20, file_rec(20, vec![name(15, "offline.dat", 1)], 1234));
        index.records.get_mut(&14).unwrap().reparse_tag =
            Some(super::super::parse::IO_REPARSE_TAG_MOUNT_POINT);
        index.records.get_mut(&15).unwrap().attributes |= super::super::parse::FILE_ATTR_OFFLINE;
        let out = build_free_space_from_mft(
            &index,
            &index.volume_root,
            &ScanControl::new(),
            true,
            &|p| p.ends_with("excluded"),
            &[],
            &[],
            &[".tmp".into()],
            10,
            BigMode::Biggest,
            &None,
            0,
        )
        .unwrap();
        assert_eq!(out.disk.logical_size, 1334);
        assert_eq!(out.big_files.len(), 1);
        assert!(out.temporary.is_empty());
        assert_eq!(out.empty_folders.len(), 1);
        assert_eq!(out.empty_folders[0].path, index.volume_root.join("empty"));
        assert_eq!(out.empty_files.len(), 1);
        assert!(out.empty_files[0].path.ends_with("empty.txt"));
    }

    #[test]
    fn stop_during_indexing_does_not_publish_partial_empty_folders() {
        let index = root_self_ref_index();
        let control = ScanControl::new();
        control.request_stop();
        let out = build_free_space_from_mft(
            &index,
            &index.volume_root,
            &control,
            true,
            &|_| false,
            &[],
            &[],
            &[],
            10,
            BigMode::Biggest,
            &None,
            0,
        );
        assert!(out.is_none());
        assert_eq!(control.live_generation(), 0);
    }

    /// Optional large-volume regression. Synthetic records only, no volume or file I/O.
    #[test]
    #[ignore = "allocates a synthetic multi-million-record index"]
    fn large_index_keeps_only_one_live_tree() {
        const DIRS: u64 = 322_096;
        const FILES: u64 = 2_235_184;
        let mut index = MftIndex {
            volume_root: PathBuf::from(r"F:\"),
            geometry: geo(),
            records: HashMap::with_capacity((DIRS + FILES + 1) as usize),
        };
        index.records.insert(5, dir_rec(5, vec![name(5, ".", 1)]));
        for i in 0..DIRS {
            let parent = if i < 32 { 5 } else { 6 + (i / 32 - 1) };
            index.records.insert(
                6 + i,
                dir_rec(6 + i, vec![name(parent, &format!("dir-{i}"), 1)]),
            );
        }
        for i in 0..FILES {
            let id = 6 + DIRS + i;
            index.records.insert(
                id,
                file_rec(
                    id,
                    vec![name(6 + i % DIRS, &format!("file-{i}.dat"), 1)],
                    1000 + i,
                ),
            );
        }
        let space = LiveSpace::default();
        let control = ScanControl::new();
        let handle = space.clone();
        let start = Instant::now();
        let worker = std::thread::spawn(move || {
            let volume = index.volume_root.clone();
            let root = handle.lock().push(0, volume.as_os_str(), None, 0);
            let out = super::super::scan_table(
                &interactive_request(&handle),
                &control,
                &volume,
                &volume,
                &|_| false,
                &[],
                &[],
                &[],
                root,
                |live| {
                    let live = live.unwrap();
                    let end = 6 + DIRS + FILES;
                    for start in (0..end).step_by(4096) {
                        live.chunk(&index.records, start..(start + 4096).min(end), &control)?;
                        if start <= end / 2 && end / 2 < start + 4096 {
                            let tree = handle.lock();
                            assert!(tree.nodes[root].size > 0);
                            assert_eq!(
                                tree.nodes[root].folder.as_ref().unwrap().children.len(),
                                32
                            );
                        }
                    }
                    Ok(index)
                },
            )
            .unwrap();
            assert_eq!(handle.lock().reset_count, 0);
            assert!(out.disk.children.is_empty() && !out.incomplete);
            assert_eq!(control.live_generation(), 0);
            assert_eq!(out.big_files.len(), 50);
            out.disk.logical_size
        });
        let (mut samples, mut busy) = (0, 0);
        while !worker.is_finished() {
            if let Some(tree) = space.try_lock() {
                samples += 1;
                assert!(tree.nodes.len() as u64 <= FILES + DIRS + 2);
            } else {
                busy += 1;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let size = worker.join().unwrap();
        assert_eq!(size, FILES * 1000 + FILES * (FILES - 1) / 2);
        let tree = space.lock();
        let root = tree.nodes[1].folder.as_ref().unwrap();
        assert_eq!(
            (root.files, root.folders, root.children.len()),
            (FILES, DIRS, 32)
        );
        assert_eq!(tree.nodes[1].size, size);
        eprintln!(
            "synthetic stream + build + index drop {:?}, readable samples {samples}, busy {busy}",
            start.elapsed()
        );
    }
}
