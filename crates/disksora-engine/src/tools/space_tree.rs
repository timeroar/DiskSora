//! Append-only for the duration of a scan. Node IDs survive reordering in the UI.
use crate::model::DiskNode;
use parking_lot::Mutex;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub type LiveSpace = Arc<Mutex<SpaceTree>>;

#[derive(Clone, Debug, Default)]
pub struct Folder {
    pub children: Vec<usize>,
    pub files: u64,
    pub folders: u64,
}

#[derive(Clone, Debug)]
pub struct SpaceNode {
    // Only scan roots store a full path. A drive may contain millions of leaves.
    pub name: Arc<OsStr>,
    pub parent: usize,
    pub size: u64,
    pub allocated: u64,
    pub modified: u64,
    pub folder: Option<Box<Folder>>,
}

#[derive(Clone, Debug)]
pub struct SpaceTree {
    /// Node zero is a virtual parent shared by all scan locations.
    // After scanning, background readers borrow the same storage without
    // holding the live mutex. Filtering keeps the unfiltered source intact.
    pub nodes: Arc<Vec<SpaceNode>>,
    original: Option<Arc<Vec<SpaceNode>>>,
    /// First node of the last scan location. The UI keeps the earlier roots visible.
    pub latest_root: usize,
    /// The directory receiving records, or being visited during the final pass.
    pub active_folder: Option<usize>,
    /// A failed table read can be replaced by a walk of the same length.
    pub reset_count: u64,
}

impl Default for SpaceTree {
    fn default() -> Self {
        Self {
            nodes: Arc::new(vec![SpaceNode {
                name: OsStr::new("").into(),
                parent: 0,
                size: 0,
                allocated: 0,
                modified: 0,
                folder: Some(Box::default()),
            }]),
            original: None,
            latest_root: 0,
            active_folder: None,
            reset_count: 0,
        }
    }
}

impl SpaceTree {
    /// Cheap handle for snapshots, exports and reports, even with a filter active.
    /// Only take a persistent handle once the append-only scan has ended.
    pub fn unfiltered(&self) -> Self {
        Self {
            nodes: self.original.as_ref().unwrap_or(&self.nodes).clone(),
            original: None,
            latest_root: self.latest_root,
            active_folder: None,
            reset_count: self.reset_count,
        }
    }

    /// DiskUsage historically reports the first location. The live view can
    /// still show all locations. Only explicit consumers need all full paths.
    pub fn first_root(&self) -> Option<usize> {
        self.nodes[0].folder.as_ref()?.children.first().copied()
    }

    pub fn disk_node(&self, id: usize, recursive: bool) -> DiskNode {
        fn build(tree: &SpaceTree, id: usize, path: PathBuf, recursive: bool) -> DiskNode {
            let n = &tree.nodes[id];
            let mut children = Vec::new();
            if recursive && let Some(folder) = &n.folder {
                children.reserve_exact(folder.children.len());
                for &child in &folder.children {
                    let child_path = if tree.nodes[child].parent == id {
                        path.join(tree.nodes[child].name.as_ref())
                    } else {
                        // A file promoted by the folder filter keeps its OS path.
                        tree.path(child)
                    };
                    children.push(build(tree, child, child_path, true));
                }
                children.sort_by_key(|c| std::cmp::Reverse(c.logical_size));
            }
            DiskNode {
                name: path
                    .file_name()
                    .unwrap_or(path.as_os_str())
                    .to_string_lossy()
                    .into_owned(),
                path,
                logical_size: n.size,
                allocated_size: n.allocated,
                is_dir: n.folder.is_some(),
                children,
            }
        }
        build(self, id, self.path(id), recursive)
    }

    /// Rank only the best files. Most leaves need neither a full path nor a
    /// sort key. Keep the same size/path tie breaker as collect_largest_files.
    pub fn file_stats(
        &self,
        id: usize,
        limit: usize,
        opts: &super::DiskUsageOptions,
    ) -> (
        Vec<super::disk_usage::LargestFile>,
        Vec<super::disk_usage::TypeSummary>,
    ) {
        use super::disk_usage::{
            DiskFileKind, LargestFile, TypeSummary, classify_disk_path, kind_allowed,
        };
        use std::collections::{BinaryHeap, HashMap};
        let mut best = BinaryHeap::<(u64, PathBuf)>::new();
        let mut counts = HashMap::<DiskFileKind, (usize, u64)>::new();
        let mut stack = vec![id];
        while let Some(id) = stack.pop() {
            let node = &self.nodes[id];
            if let Some(folder) = &node.folder {
                stack.extend(&folder.children);
                continue;
            }
            let kind = if opts.type_detect_mode == 0 {
                classify_disk_path(Path::new(&node.name), false, node.size, opts)
            } else {
                classify_disk_path(&self.path(id), false, node.size, opts)
            };
            if !kind_allowed(kind, opts) {
                continue;
            }
            let entry = counts.entry(kind).or_default();
            entry.0 += 1;
            entry.1 = entry.1.saturating_add(node.size);
            let rank = u64::MAX - node.size;
            if limit == 0 || (best.len() == limit && rank > best.peek().unwrap().0) {
                continue;
            }
            let item = (rank, self.path(id));
            if best.len() == limit {
                if &item >= best.peek().unwrap() {
                    continue;
                }
                best.pop();
            }
            best.push(item);
        }
        let files = best
            .into_sorted_vec()
            .into_iter()
            .map(|(rank, path)| LargestFile {
                name: path
                    .file_name()
                    .unwrap_or(path.as_os_str())
                    .to_string_lossy()
                    .into_owned(),
                path,
                logical_size: u64::MAX - rank,
            })
            .collect();
        let mut types: Vec<_> = DiskFileKind::file_kinds()
            .iter()
            .filter_map(|&kind| {
                let &(count, logical_size) = counts.get(&kind)?;
                Some(TypeSummary {
                    kind,
                    count,
                    logical_size,
                })
            })
            .collect();
        types.sort_by_key(|t| std::cmp::Reverse(t.logical_size));
        (files, types)
    }

    pub fn path(&self, mut id: usize) -> PathBuf {
        let mut parts = Vec::new();
        while id != 0 {
            let node = &self.nodes[id];
            parts.push(node.name.as_ref());
            id = node.parent;
        }
        parts.into_iter().rev().collect()
    }

    pub fn root_of(&self, mut id: usize) -> usize {
        while self.nodes[id].parent != 0 {
            id = self.nodes[id].parent;
        }
        id
    }

    pub fn subtree(&self, id: usize, target: &Path) -> Option<usize> {
        if self.path(id) == target {
            return Some(id);
        }
        let mut current = id;
        let mut rest = target.strip_prefix(self.path(id)).ok()?;
        while let Some(name) = rest.components().next() {
            let folder = self.nodes[current].folder.as_ref()?;
            current = folder
                .children
                .iter()
                .copied()
                .find(|&child| self.nodes[child].name.as_ref() == name.as_os_str())?;
            rest = rest.strip_prefix(name).unwrap_or(rest);
        }
        Some(current)
    }

    /// Rebuild the visible edges and totals after the user changes type
    /// filters. Parent IDs and leaf sizes stay intact so filters are reversible.
    pub fn apply_types(&mut self, opts: &super::DiskUsageOptions) {
        use super::disk_usage::{classify_disk_path, kind_allowed};
        if let Some(source) = self.original.take() {
            self.nodes = source;
        }
        if !opts.filters_types() {
            return;
        }
        self.original = Some(self.nodes.clone());
        for node in Arc::make_mut(&mut self.nodes) {
            if let Some(folder) = &mut node.folder {
                folder.children.clear();
                folder.files = 0;
                folder.folders = 0;
                node.size = 0;
                node.allocated = 0;
            }
        }
        for id in 1..self.nodes.len() {
            let node = &self.nodes[id];
            let is_dir = node.folder.is_some();
            let mut parent = node.parent;
            if parent != 0 {
                if is_dir && !opts.type_folder {
                    continue;
                }
                if !is_dir && opts.filters_types() {
                    let name = Path::new(&node.name);
                    let kind = if opts.type_detect_mode == 0 {
                        classify_disk_path(name, false, node.size, opts)
                    } else {
                        classify_disk_path(&self.path(id), false, node.size, opts)
                    };
                    if !kind_allowed(kind, opts) {
                        continue;
                    }
                }
                if !opts.type_folder {
                    parent = self.root_of(id);
                }
            }
            self.attach(id, parent);
        }
    }

    pub(crate) fn push_entry(&mut self, parent: usize, entry: &crate::util::ScanEntry) -> usize {
        let name = if entry.depth == 0 {
            entry.path.as_os_str()
        } else {
            entry.path.file_name().unwrap_or(entry.path.as_os_str())
        };
        let file = entry.metadata.is_file().then(|| {
            let size = entry.metadata.len();
            #[cfg(unix)]
            let allocated = {
                use std::os::unix::fs::MetadataExt;
                entry.metadata.blocks().saturating_mul(512)
            };
            #[cfg(not(unix))]
            let allocated = size;
            (size, allocated)
        });
        self.push(parent, name, file, entry.modified())
    }

    pub(crate) fn push(
        &mut self,
        parent: usize,
        name: &OsStr,
        file: Option<(u64, u64)>,
        modified: u64,
    ) -> usize {
        let id = self.nodes.len();
        if parent == 0 {
            self.latest_root = id;
        }
        let (size, allocated) = file.unwrap_or_default();
        Arc::make_mut(&mut self.nodes).push(SpaceNode {
            name: name.into(),
            parent,
            size,
            allocated,
            modified,
            folder: file.is_none().then(Box::default),
        });
        self.attach(id, parent);
        id
    }

    /// An extension record can supply a missing size or timestamp after the
    /// primary link was displayed. Adjust the existing entry and ancestors
    /// without inserting a second edge or resetting the user's open branches.
    pub(crate) fn reconcile_metadata(
        &mut self,
        id: usize,
        file: Option<(u64, u64)>,
        modified: u64,
    ) {
        let nodes = Arc::make_mut(&mut self.nodes);
        nodes[id].modified = modified;
        let Some((size, allocated)) = file else {
            return;
        };
        let (old_size, old_allocated) = (nodes[id].size, nodes[id].allocated);
        if (size, allocated) == (old_size, old_allocated) {
            return;
        }
        let mut current = id;
        loop {
            let node = &mut nodes[current];
            node.size = node.size.saturating_sub(old_size).saturating_add(size);
            node.allocated = node
                .allocated
                .saturating_sub(old_allocated)
                .saturating_add(allocated);
            if current == 0 {
                break;
            }
            current = node.parent;
        }
    }

    /// Only the current root can have provisional entries. Earlier locations
    /// and the root ID itself survive a failed MFT read (including a late error).
    #[cfg(any(windows, test))]
    pub(crate) fn discard_latest_children(&mut self, root: usize) {
        debug_assert_eq!(root, self.latest_root);
        if self.nodes.len() == root + 1 {
            return;
        }
        let nodes = Arc::make_mut(&mut self.nodes);
        nodes.truncate(root + 1);
        nodes[root].size = 0;
        nodes[root].allocated = 0;
        nodes[root].folder = Some(Box::default());
        // Recompute from roots only so saturated counters also recover.
        let (all, roots) = nodes.split_first_mut().unwrap();
        let totals = all.folder.as_mut().unwrap();
        all.size = 0;
        all.allocated = 0;
        totals.files = 0;
        totals.folders = 0;
        for &id in &totals.children {
            let node = &roots[id - 1];
            all.size = all.size.saturating_add(node.size);
            all.allocated = all.allocated.saturating_add(node.allocated);
            totals.files += node.folder.as_ref().map_or(1, |f| f.files);
            totals.folders += node.folder.as_ref().map_or(0, |f| f.folders);
        }
        self.active_folder = Some(root);
        self.reset_count += 1;
    }

    fn attach(&mut self, id: usize, parent: usize) {
        let nodes = Arc::make_mut(&mut self.nodes);
        let size = nodes[id].size;
        let allocated = nodes[id].allocated;
        let is_dir = nodes[id].folder.is_some();
        let mut ancestor = parent;
        loop {
            let node = &mut nodes[ancestor];
            let folder = node.folder.as_mut().expect("parent is a directory");
            if ancestor == parent {
                folder.children.push(id);
            }
            folder.files += u64::from(!is_dir);
            folder.folders += u64::from(is_dir && parent != 0);
            node.size = node.size.saturating_add(size);
            node.allocated = node.allocated.saturating_add(allocated);
            if ancestor == 0 {
                break;
            }
            ancestor = node.parent;
        }
    }
}
