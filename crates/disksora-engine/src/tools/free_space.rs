//! 腾出空间一组：磁盘占用 / 大文件 / 空文件 / 空文件夹 / 临时文件
//! 同一位置只遍历一次，五项结果一并产出。
//!
//! 进入每个目录时先登记全部直接子项（再深入），避免深度优先把兄弟目录挡住。
//! 中间结果按节流刷新，不对每个文件做整表 clone / 空文件夹全量重算。

use crate::live_publish::LiveFlatPublisher;
use crate::model::{DiskNode, FlatItem, ToolResult};
use crate::progress::ScanControl;
use crate::scan::{ScanRequest, ToolKind, expand_excludes};
use crate::tools::big_files::BigMode;
use crate::tools::space_tree::LiveSpace;
use crate::util::{ScanEntry, expand_extension_tokens, read_immediate_entries};
use anyhow::Result;
use parking_lot::Mutex;
use std::collections::{BinaryHeap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// 一次共用遍历产出的五项结果（可在扫描中途被 UI 读取）。
#[derive(Debug, Clone, Default)]
pub struct FreeSpaceBundle {
    pub disk: Option<DiskNode>,
    pub big_files: Vec<FlatItem>,
    pub empty_files: Vec<FlatItem>,
    pub empty_folders: Vec<FlatItem>,
    pub temporary: Vec<FlatItem>,
    pub incomplete: bool,
    /// Only intermediate flat lists may be consumed by the timer. A stopped
    /// scan also has incomplete=true, but its final results belong to distribution.
    pub live: bool,
}

impl FreeSpaceBundle {
    /// Final distribution consumes each field exactly once, including the
    /// disk root. No recursion or cloning while the slot is locked.
    pub fn take_result(&mut self, tool: ToolKind) -> Option<ToolResult> {
        let incomplete = self.incomplete;
        let items = match tool {
            ToolKind::DiskUsage => {
                return self
                    .disk
                    .take()
                    .map(|root| ToolResult::DiskUsage { root, incomplete });
            }
            ToolKind::BigFiles => &mut self.big_files,
            ToolKind::EmptyFiles => &mut self.empty_files,
            ToolKind::EmptyFolders => &mut self.empty_folders,
            ToolKind::Temporary => &mut self.temporary,
            _ => return None,
        };
        Some(ToolResult::Flat {
            items: std::mem::take(items),
            incomplete,
            tool: tool.zh_name().into(),
        })
    }

    pub fn take_live_list(&mut self, tool: ToolKind) -> Option<ToolResult> {
        if !self.live || live_items_for(tool, self).is_empty() {
            return None;
        }
        self.take_result(tool)
    }

    pub fn result_for(&self, tool: ToolKind) -> Option<ToolResult> {
        let incomplete = self.incomplete;
        match tool {
            ToolKind::DiskUsage => self.disk.as_ref().map(|root| ToolResult::DiskUsage {
                root: root.clone(),
                incomplete,
            }),
            ToolKind::BigFiles => Some(ToolResult::Flat {
                items: self.big_files.clone(),
                incomplete,
                tool: tool.zh_name().into(),
            }),
            ToolKind::EmptyFiles => Some(ToolResult::Flat {
                items: self.empty_files.clone(),
                incomplete,
                tool: tool.zh_name().into(),
            }),
            ToolKind::EmptyFolders => Some(ToolResult::Flat {
                items: self.empty_folders.clone(),
                incomplete,
                tool: tool.zh_name().into(),
            }),
            ToolKind::Temporary => Some(ToolResult::Flat {
                items: self.temporary.clone(),
                incomplete,
                tool: tool.zh_name().into(),
            }),
            _ => None,
        }
    }
}

pub fn is_free_space_tool(tool: ToolKind) -> bool {
    matches!(
        tool,
        ToolKind::DiskUsage
            | ToolKind::BigFiles
            | ToolKind::EmptyFiles
            | ToolKind::EmptyFolders
            | ToolKind::Temporary
    )
}

pub fn free_space_tools() -> &'static [ToolKind] {
    &[
        ToolKind::DiskUsage,
        ToolKind::BigFiles,
        ToolKind::EmptyFiles,
        ToolKind::EmptyFolders,
        ToolKind::Temporary,
    ]
}

fn snapshot_best(best: &BinaryHeap<(u64, PathBuf, u64)>, mode: BigMode) -> Vec<FlatItem> {
    let mut items: Vec<_> = best
        .iter()
        .map(|(rank, path, modified)| FlatItem {
            size: match mode {
                BigMode::Biggest => u64::MAX - *rank,
                BigMode::Smallest => *rank,
            },
            modified: *modified,
            path: path.clone(),
            extra: match mode {
                BigMode::Biggest => "最大的文件".into(),
                BigMode::Smallest => "最小的文件".into(),
            },
            suggested_name: None,
            is_reference: false,
        })
        .collect();
    match mode {
        BigMode::Biggest => {
            items.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| a.path.cmp(&b.path)))
        }
        BigMode::Smallest => {
            items.sort_by(|a, b| a.size.cmp(&b.size).then_with(|| a.path.cmp(&b.path)))
        }
    }
    items
}

fn take_best(best: BinaryHeap<(u64, PathBuf, u64)>, mode: BigMode) -> Vec<FlatItem> {
    let mut items: Vec<FlatItem> = best
        .into_sorted_vec()
        .into_iter()
        .map(|(rank, path, modified)| FlatItem {
            path,
            size: match mode {
                BigMode::Biggest => u64::MAX - rank,
                BigMode::Smallest => rank,
            },
            modified,
            extra: match mode {
                BigMode::Biggest => "最大的文件".into(),
                BigMode::Smallest => "最小的文件".into(),
            },
            suggested_name: None,
            is_reference: false,
        })
        .collect();
    match mode {
        BigMode::Biggest => {
            items.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| a.path.cmp(&b.path)))
        }
        BigMode::Smallest => {
            items.sort_by(|a, b| a.size.cmp(&b.size).then_with(|| a.path.cmp(&b.path)))
        }
    }
    items
}

fn topmost_empty_folders(cands: &[PathBuf]) -> Vec<FlatItem> {
    let set: HashSet<_> = cands.iter().map(PathBuf::as_path).collect();
    cands
        .iter()
        .filter(|p| {
            p.parent()
                .map(|parent| !set.contains(parent))
                .unwrap_or(true)
        })
        .map(|path| FlatItem {
            modified: crate::util::file_modified_unix(path),
            path: path.clone(),
            size: 0,
            extra: "空文件夹".into(),
            suggested_name: None,
            is_reference: false,
        })
        .collect()
}

fn publish_bundle(out: &Option<Arc<Mutex<FreeSpaceBundle>>>, bundle: FreeSpaceBundle) {
    if let Some(slot) = out {
        let old = std::mem::replace(&mut *slot.lock(), bundle);
        drop(old);
    }
}

fn live_label(tool: ToolKind, mode: BigMode) -> &'static str {
    match tool {
        ToolKind::BigFiles => match mode {
            BigMode::Biggest => "最大的文件",
            BigMode::Smallest => "最小的文件",
        },
        ToolKind::EmptyFiles => "空文件",
        ToolKind::EmptyFolders => "空文件夹",
        ToolKind::Temporary => "临时文件",
        _ => "腾出空间",
    }
}

fn live_items_for<'a>(tool: ToolKind, bundle: &'a FreeSpaceBundle) -> &'a [FlatItem] {
    match tool {
        ToolKind::BigFiles => &bundle.big_files,
        ToolKind::EmptyFiles => &bundle.empty_files,
        ToolKind::EmptyFolders => &bundle.empty_folders,
        ToolKind::Temporary => &bundle.temporary,
        _ => &[],
    }
}

pub(crate) struct ListFilters<'a> {
    pub allowed: &'a [String],
    pub denied: &'a [String],
    pub suffixes: &'a [String],
    pub sizes: std::ops::RangeInclusive<u64>,
    pub empty: &'a super::empty_files::EmptyFileOptions,
}

impl<'a> ListFilters<'a> {
    pub fn new(
        req: &'a ScanRequest,
        allowed: &'a [String],
        denied: &'a [String],
        suffixes: &'a [String],
    ) -> Self {
        Self {
            allowed,
            denied,
            suffixes,
            sizes: req.duplicate.min_size..=req.duplicate.max_size,
            empty: &req.empty_files,
        }
    }

    pub fn big(&self, path: &Path, size: u64) -> bool {
        if size == 0 || !self.sizes.contains(&size) {
            return false;
        }
        if self.allowed.is_empty() && self.denied.is_empty() {
            return true;
        }
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        !self.denied.contains(&ext) && (self.allowed.is_empty() || self.allowed.contains(&ext))
    }

    pub fn temporary(&self, path: &Path) -> bool {
        let name = path
            .file_name()
            .map(|s| s.to_string_lossy().to_lowercase())
            .unwrap_or_default();
        self.suffixes.iter().any(|s| name.ends_with(s))
    }
}

struct ScanCtx<'a> {
    req: &'a ScanRequest,
    space: &'a LiveSpace,
    control: &'a ScanControl,
    filters: ListFilters<'a>,
    limit: usize,
    best: BinaryHeap<(u64, PathBuf, u64)>,
    empty_files: Vec<FlatItem>,
    temporary: Vec<FlatItem>,
    empty_dirs: Vec<PathBuf>,
    live_empty: Vec<FlatItem>,
    live: LiveFlatPublisher,
    out: &'a Option<Arc<Mutex<FreeSpaceBundle>>>,
    last_publish: Instant,
    processed: u64,
    last_progress: Instant,
    last_path: Option<PathBuf>,
}

impl<'a> ScanCtx<'a> {
    fn bump_progress(&mut self, path: &Path) {
        self.processed = self.processed.saturating_add(1);
        self.control.set_processed(self.processed);
        if self.processed == 16 || self.last_progress.elapsed().as_millis() >= 200 {
            self.last_path = Some(path.to_path_buf());
            self.last_progress = Instant::now();
            self.control
                .emit_progress("walk", Some(path.to_path_buf()), "遍历");
        }
    }

    fn emit_final_walk(&mut self) {
        self.control.set_processed(self.processed);
        self.control
            .emit_progress("walk", self.last_path.clone(), "遍历");
    }

    fn publish_live(&mut self, force: bool) {
        if self.out.is_none() && self.req.tool == ToolKind::DiskUsage {
            return;
        }
        if !force && self.last_publish.elapsed() < Duration::from_millis(250) {
            return;
        }
        self.last_publish = Instant::now();
        // Only previews are bounded. Final distribution moves the complete lists.
        // Never stat every pending directory again on the progress timer.
        let preview = |items: &[FlatItem]| items[..items.len().min(512)].to_vec();
        let bundle = FreeSpaceBundle {
            // DiskUsage is already live through SpaceTree.
            disk: None,
            big_files: snapshot_best(&self.best, self.req.big_mode),
            empty_files: preview(&self.empty_files),
            empty_folders: self.live_empty.clone(),
            temporary: preview(&self.temporary),
            incomplete: true,
            live: true,
        };
        if matches!(
            self.req.tool,
            ToolKind::EmptyFiles
                | ToolKind::Temporary
                | ToolKind::EmptyFolders
                | ToolKind::BigFiles
        ) {
            self.live
                .note(self.control, live_items_for(self.req.tool, &bundle));
        }
        publish_bundle(self.out, bundle);
    }

    fn process_file(&mut self, entry: &ScanEntry) {
        let path = &entry.path;
        let size = entry.metadata.len();
        let modified = entry.modified();

        if !entry.local() {
            return;
        }
        if self.filters.empty.matches(path, size, self.control) {
            self.empty_files.push(FlatItem {
                path: path.clone(),
                size,
                modified,
                extra: "空文件".into(),
                suggested_name: None,
                is_reference: false,
            });
        }

        if self.filters.temporary(path) {
            self.temporary.push(FlatItem {
                path: path.clone(),
                size,
                modified,
                extra: "临时文件".into(),
                suggested_name: None,
                is_reference: false,
            });
        }

        if self.filters.big(path, size) {
            let rank = match self.req.big_mode {
                BigMode::Biggest => u64::MAX - size,
                BigMode::Smallest => size,
            };
            if self.best.len() == self.limit {
                let worst = self.best.peek().unwrap();
                if (rank, path.as_path()) < (worst.0, worst.1.as_path()) {
                    self.best.pop();
                    self.best.push((rank, path.clone(), modified));
                }
            } else {
                self.best.push((rank, path.clone(), modified));
            }
        }
    }

    /// 进入目录：先把全部直接子项挂到 LiveSpace，再递归子目录。
    fn walk_dir(
        &mut self,
        dir: &Path,
        depth: usize,
        space_parent: usize,
        recursive: bool,
        excluded: &dyn Fn(&Path) -> bool,
    ) -> bool {
        if self.control.is_stop_requested() {
            return false;
        }

        let live_start = self.live_empty.len();
        self.space.lock().active_folder = Some(space_parent);
        let children = read_immediate_entries(dir, depth + 1, self.control, |e| {
            (e.metadata.is_dir() || e.metadata.is_file()) && !excluded(&e.path)
        });

        let mut subdirs = Vec::new();
        for child in children {
            self.control.wait_if_paused();
            if self.control.is_stop_requested() {
                return false;
            }
            self.bump_progress(&child.path);
            let space_id = self.space.lock().push_entry(space_parent, &child);
            if child.metadata.is_dir() {
                subdirs.push((child, space_id));
            } else if child.file_type().is_file() {
                self.process_file(&child);
            }
        }

        self.publish_live(depth == 0);
        for (child, child_space) in subdirs {
            if self.control.is_stop_requested() {
                return false;
            }
            if !child.should_descend() {
                continue;
            }
            if !recursive {
                if std::fs::read_dir(&child.path).is_ok_and(|mut entries| entries.next().is_none())
                {
                    self.empty_dirs.push(child.path);
                }
                continue;
            }
            let ok = self.walk_dir(&child.path, depth + 1, child_space, recursive, excluded);
            self.publish_live(false);
            if !ok {
                return false;
            }
        }
        // The shared tree already counts all descendant files. Only finished
        // branches can be candidates. Recheck on disk before final distribution
        // in case an excluded or unreadable child was not present in the tree.
        if depth > 0 {
            let empty = {
                let tree = self.space.lock();
                let node = &tree.nodes[space_parent];
                node.folder
                    .as_ref()
                    .filter(|f| f.files == 0)
                    .map(|_| node.modified)
            };
            if let Some(modified) = empty {
                self.empty_dirs.push(dir.to_owned());
                self.live_empty.truncate(live_start);
                if self.live_empty.len() < 512 {
                    self.live_empty.push(FlatItem {
                        path: dir.to_owned(),
                        modified,
                        size: 0,
                        extra: "空文件夹".into(),
                        suggested_name: None,
                        is_reference: false,
                    });
                }
            }
        }
        true
    }
}

/// 一次遍历填充腾出空间五项；返回当前 `req.tool` 对应的 ToolResult。
pub(crate) fn scan_free_space_group(
    req: &ScanRequest,
    control: &ScanControl,
) -> Result<ToolResult> {
    let out = &req.free_space_out;
    let space = req.big_space.clone().unwrap_or_default();
    *space.lock() = Default::default();
    let defer_disk = req.defer_disk_tree && req.big_space.is_some();

    let spec = expand_excludes(&req.excluded);
    let allowed = expand_extension_tokens(&req.allowed_extensions);
    let denied = expand_extension_tokens(&req.excluded_extensions);
    let limit = req.big_count.max(1);
    let suffixes: Vec<String> = req.temp_suffixes.iter().map(|s| s.to_lowercase()).collect();

    let mut roots = Vec::new();
    for root in &req.included {
        if !crate::cloud_file::is_local(root) {
            continue;
        }
        let key = root.canonicalize().unwrap_or_else(|_| root.clone());
        if !roots.iter().any(|(_, other)| &key == other) {
            roots.push((root.clone(), key));
        }
    }

    let mut ctx = ScanCtx {
        req,
        space: &space,
        control,
        filters: ListFilters::new(req, &allowed, &denied, &suffixes),
        limit,
        best: BinaryHeap::new(),
        empty_files: Vec::new(),
        temporary: Vec::new(),
        empty_dirs: Vec::new(),
        live_empty: Vec::new(),
        live: LiveFlatPublisher::new(live_label(req.tool, req.big_mode)),
        out,
        last_publish: Instant::now() - Duration::from_secs(1),
        processed: 0,
        last_progress: Instant::now() - Duration::from_secs(1),
        last_path: None,
    };

    let mut disk_root: Option<DiskNode> = None;
    let mut walked = false;
    let mut mft_empty_folders: Vec<FlatItem> = Vec::new();

    'outer: for (root, key) in &roots {
        if req.recursive && roots.iter().any(|(_, p)| key != p && key.starts_with(p)) {
            continue;
        }
        crate::cloud_file::require_local(root)?;
        let meta = root.symlink_metadata()?;
        let excluded = spec.for_walk(root);

        let root_entry = ScanEntry {
            path: root.clone(),
            metadata: meta.clone(),
            depth: 0,
        };
        let root_space = space.lock().push_entry(0, &root_entry);
        space.lock().active_folder = meta.is_dir().then_some(root_space);
        ctx.bump_progress(root);

        // NTFS: prefer $MFT; any failure falls back to directory walk.
        if req.prefer_mft && meta.is_dir() {
            match crate::mft::try_scan_root_via_mft(
                req, control, root, &excluded, &allowed, &denied, &suffixes, root_space,
            ) {
                Ok(Some(mft_out)) => {
                    ctx.empty_files.extend(mft_out.empty_files);
                    ctx.temporary.extend(mft_out.temporary);
                    // Merge big-files heap via snapshot list
                    for item in mft_out.big_files {
                        let rank = match req.big_mode {
                            BigMode::Biggest => u64::MAX - item.size,
                            BigMode::Smallest => item.size,
                        };
                        if ctx.best.len() == ctx.limit {
                            if let Some(worst) = ctx.best.peek() {
                                if (rank, item.path.as_path()) < (worst.0, worst.1.as_path()) {
                                    ctx.best.pop();
                                    ctx.best.push((rank, item.path, item.modified));
                                }
                            }
                        } else {
                            ctx.best.push((rank, item.path, item.modified));
                        }
                    }
                    mft_empty_folders.extend(mft_out.empty_folders);
                    disk_root.get_or_insert(mft_out.disk);
                    if mft_out.incomplete {
                        break 'outer;
                    }
                    continue;
                }
                Ok(None) => {}
                Err(err) => {
                    log::warn!(
                        "MFT scan error for {}: {err}; falling back to walk",
                        root.display()
                    );
                }
            }
        }

        walked = true;
        control.set_total(0);
        let ok = !meta.is_dir() || ctx.walk_dir(root, 0, root_space, req.recursive, &excluded);
        if disk_root.is_none() && (out.is_some() || req.tool == ToolKind::DiskUsage) {
            disk_root = Some(space.lock().disk_node(root_space, !defer_disk));
        }
        if !ok {
            break;
        }
    }

    space.lock().active_folder = None;
    let empty_folder_cands: Vec<PathBuf> = std::mem::take(&mut ctx.empty_dirs)
        .into_iter()
        .take_while(|_| !control.is_stop_requested())
        .filter(|d| crate::tools::empty_folders::dir_is_empty_for_tool(d))
        .collect();

    if walked {
        ctx.emit_final_walk();
    }
    let incomplete = control.is_stop_requested();
    let mut live = ctx.live;
    let mut bundle = FreeSpaceBundle {
        disk: disk_root,
        big_files: take_best(ctx.best, req.big_mode),
        empty_files: ctx.empty_files,
        empty_folders: {
            let mut folders = topmost_empty_folders(&empty_folder_cands);
            folders.extend(mft_empty_folders);
            folders
        },
        temporary: ctx.temporary,
        incomplete,
        live: false,
    };
    if req.tool != ToolKind::DiskUsage {
        live.flush(control, live_items_for(req.tool, &bundle));
    }
    // The UI already gets its primary result from ScanRunner. Keep the legacy
    // complete output slot for callers that explicitly request both copies.
    let primary = if defer_disk || out.is_none() {
        bundle.take_result(req.tool)
    } else {
        bundle.result_for(req.tool)
    };
    publish_bundle(out, bundle);
    primary.ok_or_else(|| anyhow::anyhow!("free space tool mismatch"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::progress::ScanControl;
    use crate::tools::space_tree::{LiveSpace, SpaceTree};
    use std::fs;
    use std::io::Write;
    use std::time::Duration;

    #[test]
    fn one_walk_fills_all_five() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::create_dir(root.join("empty_dir")).unwrap();
        fs::write(root.join("zero.dat"), b"").unwrap();
        fs::write(root.join("big.bin"), vec![7u8; 4096]).unwrap();
        fs::write(root.join("note.tmp"), b"tmp").unwrap();
        fs::write(root.join("keep.txt"), b"keep").unwrap();

        let control = ScanControl::new();
        let out = Arc::new(Mutex::new(FreeSpaceBundle::default()));
        let space = Arc::new(Mutex::new(SpaceTree::default()));
        let req = ScanRequest {
            prefer_mft: false,
            tool: ToolKind::DiskUsage,
            included: vec![root.to_path_buf()],
            recursive: true,
            big_count: 10,
            big_mode: BigMode::Biggest,
            big_space: Some(space.clone()),
            free_space_out: Some(out.clone()),
            temp_suffixes: vec![".tmp".into()],
            ..Default::default()
        };
        let primary = scan_free_space_group(&req, &control).unwrap();
        match primary {
            ToolResult::DiskUsage { root: disk, .. } => {
                let names: Vec<_> = disk.children.iter().map(|c| c.name.as_str()).collect();
                assert!(names.contains(&"empty_dir"), "{names:?}");
                assert!(names.iter().any(|n| *n == "big.bin"), "{names:?}");
            }
            other => panic!("{other:?}"),
        }
        let bundle = out.lock().clone();
        assert!(bundle.big_files.iter().any(|i| i.path.ends_with("big.bin")));
        assert!(
            bundle
                .empty_files
                .iter()
                .any(|i| i.path.ends_with("zero.dat"))
        );
        assert!(
            bundle
                .empty_folders
                .iter()
                .any(|i| i.path.ends_with("empty_dir"))
        );
        assert!(
            bundle
                .temporary
                .iter()
                .any(|i| i.path.ends_with("note.tmp"))
        );
        assert!(bundle.big_files.iter().all(|i| i.extra == "最大的文件"));
    }

    #[test]
    fn final_walk_keeps_all_hits_and_rechecks_excluded_children() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let hidden = root.join("protected").join("skip");
        fs::create_dir_all(&hidden).unwrap();
        fs::write(hidden.join("data"), b"keep").unwrap();
        fs::create_dir_all(root.join("empty").join("inside")).unwrap();
        fs::create_dir(root.join("zero")).unwrap();
        for i in 0..520 {
            fs::write(root.join("zero").join(format!("{i}.tmp")), []).unwrap();
        }
        let out = Arc::new(Mutex::new(FreeSpaceBundle::default()));
        let req = ScanRequest {
            prefer_mft: false,
            tool: ToolKind::DiskUsage,
            included: vec![root.to_path_buf()],
            excluded: vec![hidden],
            recursive: true,
            big_space: Some(LiveSpace::default()),
            defer_disk_tree: true,
            free_space_out: Some(out.clone()),
            temp_suffixes: vec![".tmp".into()],
            ..Default::default()
        };
        scan_free_space_group(&req, &ScanControl::new()).unwrap();
        let batch = out.lock();
        assert_eq!(batch.empty_files.len(), 520);
        assert_eq!(batch.temporary.len(), 520);
        assert_eq!(batch.empty_folders.len(), 1);
        assert_eq!(batch.empty_folders[0].path, root.join("empty"));
    }
    #[test]
    fn each_tool_result_keeps_own_labels() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::write(root.join("zero.dat"), b"").unwrap();
        std::fs::write(root.join("big.bin"), vec![1u8; 2048]).unwrap();
        std::fs::write(root.join("x.tmp"), b"t").unwrap();
        std::fs::create_dir(root.join("empty_dir")).unwrap();

        let control = ScanControl::new();
        let out = Arc::new(Mutex::new(FreeSpaceBundle::default()));
        let req = ScanRequest {
            prefer_mft: false,
            tool: ToolKind::BigFiles,
            included: vec![root.to_path_buf()],
            recursive: true,
            big_count: 5,
            big_mode: BigMode::Biggest,
            big_space: Some(Arc::new(Mutex::new(Default::default()))),
            free_space_out: Some(out.clone()),
            temp_suffixes: vec![".tmp".into()],
            ..Default::default()
        };
        let primary = scan_free_space_group(&req, &control).unwrap();
        match primary {
            ToolResult::Flat { items, tool, .. } => {
                assert_eq!(tool, "大文件");
                assert!(items.iter().all(|i| i.extra == "最大的文件"));
                assert!(items.iter().any(|i| i.path.ends_with("big.bin")));
                assert!(!items.iter().any(|i| i.path.ends_with("zero.dat")));
            }
            other => panic!("{other:?}"),
        }
        let bundle = out.lock().clone();
        let empty = bundle.result_for(ToolKind::EmptyFiles).unwrap();
        match empty {
            ToolResult::Flat { items, .. } => {
                assert!(items.iter().all(|i| i.extra == "空文件"));
                assert!(items.iter().any(|i| i.path.ends_with("zero.dat")));
                assert!(!items.iter().any(|i| i.extra == "最大的文件"));
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn siblings_visible_before_heavy_branch_finishes() {
        // This tests per-file walk events. Elevated NTFS runners can otherwise
        // use the volume index, which does not emit those events.
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let heavy = root.join("heavy");
        let sibling = root.join("sibling");
        fs::create_dir(&heavy).unwrap();
        fs::create_dir(&sibling).unwrap();
        fs::write(sibling.join("mark.txt"), b"x").unwrap();
        for i in 0..400 {
            let mut f = fs::File::create(heavy.join(format!("f{i:04}.bin"))).unwrap();
            f.write_all(&[1u8; 32]).unwrap();
        }

        let control = ScanControl::new();
        let (tx, rx) = crossbeam_channel::bounded(0);
        control.attach_progress(tx, "t");
        let space: LiveSpace = Arc::new(Mutex::new(SpaceTree::default()));
        let out = Arc::new(Mutex::new(FreeSpaceBundle::default()));
        let space_bg = space.clone();
        let control_bg = control.clone();
        let root_bg = root.to_path_buf();
        let join = std::thread::spawn(move || {
            let req = ScanRequest {
                prefer_mft: false,
                tool: ToolKind::DiskUsage,
                included: vec![root_bg],
                recursive: true,
                big_space: Some(space_bg),
                free_space_out: Some(out),
                big_count: 20,
                ..Default::default()
            };
            scan_free_space_group(&req, &control_bg)
        });

        let deadline = Instant::now() + Duration::from_secs(8);
        let mut saw = false;
        while Instant::now() < deadline {
            let ev = match rx.recv_timeout(Duration::from_millis(50)) {
                Ok(e) => e,
                Err(_) => continue,
            };
            let Some(path) = ev.current_path else {
                continue;
            };
            if ev.stage != "walk" || path.parent() != Some(heavy.as_path()) {
                continue;
            }
            let tree = space.lock();
            let root_id = tree.latest_root;
            assert_ne!(root_id, 0, "root should be pushed");
            let folder = tree.nodes[root_id].folder.as_ref().expect("root folder");
            let names: Vec<String> = folder
                .children
                .iter()
                .map(|&id| tree.nodes[id].name.to_string_lossy().into_owned())
                .collect();
            assert!(
                names.iter().any(|n| n == "sibling"),
                "heavy 仍在扫描时根下应已有 sibling，实际 {names:?}"
            );
            assert!(
                names.iter().any(|n| n == "heavy"),
                "根下应有 heavy，实际 {names:?}"
            );
            saw = true;
            control.request_stop();
            break;
        }
        // Release any pending progress send before joining the worker.
        drop(rx);
        join.join().unwrap().unwrap();
        assert!(saw, "应在 heavy 分支扫描过程中观察到 sibling");
    }
    #[test]
    fn compact_scan_moves_all_five_results_and_never_publishes_a_disk_copy() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        fs::create_dir(root.join("empty")).unwrap();
        fs::write(root.join("zero.txt"), []).unwrap();
        fs::write(root.join("big.tmp"), [1u8; 123]).unwrap();
        for &tool in free_space_tools() {
            let out = Arc::new(Mutex::new(FreeSpaceBundle::default()));
            let space = LiveSpace::default();
            let control = ScanControl::new();
            let req = ScanRequest {
                prefer_mft: false,
                tool,
                included: vec![root.to_owned()],
                big_space: Some(space.clone()),
                free_space_out: Some(out.clone()),
                defer_disk_tree: true,
                ..Default::default()
            };
            let mut primary = Some(scan_free_space_group(&req, &control).unwrap());
            let mut bundle = std::mem::take(&mut *out.lock());
            assert!(!bundle.live);
            if tool == ToolKind::DiskUsage {
                assert!(bundle.disk.is_none());
                assert_eq!(control.live_generation(), 0);
            }
            for &page in free_space_tools() {
                assert!(
                    bundle.take_live_list(page).is_none(),
                    "timer stole a final list"
                );
                let result = if page == tool {
                    primary.take().unwrap()
                } else {
                    bundle.take_result(page).unwrap()
                };
                match result {
                    ToolResult::DiskUsage { root, incomplete } => {
                        assert!(!incomplete);
                        assert_eq!(root.logical_size, 123);
                        assert!(root.children.is_empty());
                        let tree = space.lock();
                        assert_eq!(tree.nodes.len(), 5);
                        assert_eq!(
                            tree.disk_node(tree.first_root().unwrap(), true)
                                .children
                                .len(),
                            3
                        );
                    }
                    ToolResult::Flat { items, tool, .. } => {
                        assert_eq!(tool, page.zh_name());
                        assert_eq!(items.len(), 1);
                    }
                    _ => panic!("missing result for {page:?}"),
                }
            }
            assert!(bundle.disk.is_none());
            assert!(bundle.big_files.is_empty() && bundle.empty_files.is_empty());
            assert!(bundle.temporary.is_empty() && bundle.empty_folders.is_empty());
        }
    }

    #[test]
    fn taking_final_disk_keeps_its_original_children_allocation() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(tmp.path().join("data"), [1u8; 8]).unwrap();
        let (disk, _) =
            crate::tools::disk_usage::scan_disk_usage(tmp.path(), &ScanControl::new()).unwrap();
        assert_eq!(disk.children.len(), 1);
        let storage = disk.children.as_ptr();
        let mut bundle = FreeSpaceBundle {
            disk: Some(disk),
            incomplete: true,
            ..Default::default()
        };
        let Some(ToolResult::DiskUsage { root, incomplete }) =
            bundle.take_result(ToolKind::DiskUsage)
        else {
            panic!("missing disk");
        };
        assert!(incomplete);
        assert_eq!(root.children.as_ptr(), storage);
        assert!(bundle.disk.is_none());
    }
}
