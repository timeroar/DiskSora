use disksora_engine::tools::space_tree::{Folder, SpaceNode, SpaceTree};
use std::{collections::HashMap, path::PathBuf};

const LIVE_ROWS: usize = 1024;

#[derive(Default)]
struct Live {
    revision: (usize, Option<usize>, u64),
    dirty: bool,
    chart_dirty: bool,
    nodes: HashMap<usize, SpaceNode>,
    active: Option<usize>,
    limit: usize,
    truncated: bool,
}
use std::{collections::HashSet, f32::consts::TAU};

#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub enum Order {
    #[default]
    Size,
    Name,
    Count,
    Modified,
    Folders,
}
pub enum Stats {
    Loading(std::sync::Arc<()>),
    Ready(
        Vec<disksora_engine::tools::disk_usage::LargestFile>,
        Vec<disksora_engine::tools::disk_usage::TypeSummary>,
    ),
}
#[derive(Default)]
pub struct Disk {
    pub tree: SpaceTree,
    live: Option<Live>,
    pub root: usize,
    pub focus: usize,
    pub picked: HashSet<usize>,
    pub open: HashSet<usize>,
    pub groups: std::collections::HashMap<usize, (usize, u64)>,
    pub expanded_files: HashSet<usize>,
    pub stats: Option<Stats>,
    pub rows: Vec<(usize, usize)>,
    pub parts: Vec<Part>,
    pub order: Order,
    pub reverse: bool,
    levels: usize,
    merge: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Part {
    pub id: usize,
    pub color: usize,
    pub rect: [f32; 4],
    pub start: f32,
    pub end: f32,
    pub ring: usize,
    levels: usize,
}

impl Disk {
    pub fn with_options(tree: SpaceTree, o: &disksora_engine::tools::DiskUsageOptions) -> Self {
        let root = if tree.nodes[0].folder.as_ref().unwrap().children.len() == 1 {
            tree.first_root().unwrap()
        } else {
            0
        };
        let mut disk = Self {
            tree,
            root,
            focus: root,
            levels: o.sunburst_levels.clamp(2, 8) as usize,
            merge: 10f32.powi(-i32::from(o.detail_group_exp.clamp(2, 7))),
            ..Default::default()
        };
        disk.rebuild();
        disk
    }
    pub fn live(o: &disksora_engine::tools::DiskUsageOptions) -> Self {
        let mut disk = Self::with_options(SpaceTree::default(), o);
        disk.live = Some(Live {
            limit: LIVE_ROWS,
            ..Live::default()
        });
        disk
    }
    pub fn is_live(&self) -> bool {
        self.live.is_some()
    }
    pub fn active(&self) -> Option<usize> {
        self.live.as_ref()?.active
    }
    pub fn get(&self, id: usize) -> Option<&SpaceNode> {
        if let Some(live) = &self.live {
            return live.nodes.get(&id).or_else(|| self.tree.nodes.get(id));
        }
        self.tree.nodes.get(id)
    }
    pub fn node(&self, id: usize) -> &SpaceNode {
        self.get(id).expect("visible disk node")
    }
    pub fn path(&self, mut id: usize) -> PathBuf {
        if !self.is_live() {
            return self.tree.path(id);
        }
        let mut parts = vec![];
        while id != 0 {
            let n = self.node(id);
            parts.push(n.name.as_ref());
            id = n.parent;
        }
        parts.into_iter().rev().collect()
    }
    fn retain_valid(&mut self, tree: &SpaceTree) {
        let max = if self
            .live
            .as_ref()
            .is_some_and(|v| v.revision.2 != tree.reset_count)
        {
            tree.latest_root
        } else {
            tree.nodes.len() - 1
        };
        let valid = |id: &usize| *id <= max && tree.nodes[*id].folder.is_some();
        self.open.retain(valid);
        self.expanded_files.retain(valid);
        let roots = &tree.nodes[0].folder.as_ref().unwrap().children;
        let root = if roots.len() == 1 { roots[0] } else { 0 };
        if self.focus == self.root || !valid(&self.focus) {
            self.focus = root
        }
        self.root = root;
    }
    // The guard belongs to the caller. Drop the temporary Arc before unlocking:
    // the writer appends with Arc::make_mut and must never copy a whole drive.
    pub fn refresh(&mut self, tree: &SpaceTree, selected: &mut Option<usize>) -> bool {
        let revision = (tree.nodes.len(), tree.active_folder, tree.reset_count);
        let Some(live) = self.live.as_ref() else {
            return false;
        };
        if revision.0 <= 1 || (!live.dirty && live.revision == revision) {
            return false;
        }
        if live.revision.2 != tree.reset_count {
            *selected = None;
        }
        let update_chart = live.chart_dirty || live.revision != revision;
        self.retain_valid(tree);
        self.tree = tree.clone();
        self.build_rows();
        if update_chart {
            self.build_chart();
        }
        let live = self.live.as_mut().unwrap();
        live.revision = revision;
        live.dirty = false;
        live.chart_dirty = false;
        live.nodes.clear();
        let mut active = tree.active_folder;
        while let Some(id) = active {
            if id == self.focus || self.rows.iter().any(|r| r.0 == id) {
                break;
            }
            active = (id != 0).then(|| tree.nodes[id].parent);
        }
        live.active = active;
        // Cache only visible rows, chart labels and their ancestors. Do not
        // copy the child lists of collapsed directories.
        for mut id in self
            .rows
            .iter()
            .map(|r| r.0)
            .chain(self.parts.iter().map(|p| p.id))
            .chain([self.focus, 0])
        {
            while id != usize::MAX && !live.nodes.contains_key(&id) {
                let n = &tree.nodes[id];
                live.nodes.insert(
                    id,
                    SpaceNode {
                        name: n.name.clone(),
                        parent: n.parent,
                        size: n.size,
                        allocated: n.allocated,
                        modified: n.modified,
                        folder: n.folder.as_ref().map(|f| {
                            Box::new(Folder {
                                files: f.files,
                                folders: f.folders,
                                children: f.children.first().copied().into_iter().collect(),
                            })
                        }),
                    },
                );
                id = n.parent;
            }
        }
        self.tree = SpaceTree::default();
        true
    }
    pub fn finish(&mut self, old: &mut Self, selected: &mut Option<usize>) {
        if old
            .live
            .as_ref()
            .is_none_or(|l| l.revision.2 != self.tree.reset_count)
        {
            *selected = None;
        }
        old.retain_valid(&self.tree);
        if old.focus != self.focus
            || !old.open.is_empty()
            || !old.expanded_files.is_empty()
            || old.order != self.order
            || old.reverse != self.reverse
        {
            self.focus = old.focus;
            self.open = std::mem::take(&mut old.open);
            self.expanded_files = std::mem::take(&mut old.expanded_files);
            self.order = old.order;
            self.reverse = old.reverse;
            self.rebuild();
        }
    }
    pub fn can_show_more(&self) -> bool {
        self.live.as_ref().is_some_and(|l| l.truncated)
    }
    pub fn show_more(&mut self) {
        if let Some(l) = &mut self.live {
            l.limit += LIVE_ROWS;
            l.dirty = true;
        }
    }
    fn sort_children(&self, ids: &mut Vec<usize>, limit: usize) {
        let nodes = &self.tree.nodes;
        let by_order = |&a: &usize, &b: &usize| {
            let (u, v) = (&nodes[a], &nodes[b]);
            let cmp = match self.order {
                Order::Size => v.size.cmp(&u.size),
                Order::Name => u.name.cmp(&v.name),
                Order::Count => v
                    .folder
                    .as_ref()
                    .map(|f| f.files)
                    .cmp(&u.folder.as_ref().map(|f| f.files)),
                Order::Folders => v
                    .folder
                    .as_ref()
                    .map(|f| f.folders)
                    .cmp(&u.folder.as_ref().map(|f| f.folders)),
                Order::Modified => v.modified.cmp(&u.modified),
            }
            .then_with(|| u.name.cmp(&v.name))
            .then(a.cmp(&b));
            if self.reverse { cmp.reverse() } else { cmp }
        };
        if ids.len() > limit {
            ids.select_nth_unstable_by(limit, by_order);
            ids.truncate(limit);
        }
        ids.sort_unstable_by(by_order);
    }
    pub fn sort(&mut self, order: Order) {
        self.reverse = self.order == order && !self.reverse;
        self.order = order;
        self.rows_changed();
    }
    pub fn focus(&mut self, id: usize) {
        if self.node(id).folder.is_none() {
            return;
        }
        self.stats = None;
        self.picked.clear();
        self.focus = id;
        self.rebuild();
    }
    pub fn pick(&mut self, id: usize, ctrl: bool, right: bool) -> Option<usize> {
        if right && self.picked.contains(&id) {
            return Some(id);
        }
        if !ctrl {
            self.picked.clear();
        } else if !right && self.picked.remove(&id) {
            return self.picked.iter().copied().min();
        }
        self.picked.insert(id);
        Some(id)
    }
    pub fn toggle(&mut self, id: usize) {
        if !self.open.remove(&id) {
            self.open.insert(id);
        }
        self.rows_changed();
    }
    pub fn is_group(&self, i: usize) -> bool {
        let (id, depth) = self.rows[i];
        self.groups.contains_key(&id)
            && (id == self.focus || (i > 0 && self.rows[i - 1] == (id, depth.saturating_sub(1))))
    }
    pub fn share(&self, i: usize) -> f32 {
        let id = self.rows[i].0;
        let node = self.node(id);
        let (amount, total) = if self.is_group(i) {
            (self.groups[&id].1, node.size)
        } else {
            let total = if node.folder.is_none() {
                self.groups.get(&node.parent).map(|g| g.1)
            } else {
                None
            };
            (
                node.size,
                total.unwrap_or_else(|| self.node(node.parent).size),
            )
        };
        amount as f32 / total.max(1) as f32
    }
    fn entries(&mut self, id: usize, depth: usize) -> Vec<(usize, usize)> {
        let nodes = &self.tree.nodes;
        let Some(folder) = &nodes[id].folder else {
            return vec![];
        };
        let expanded = self.expanded_files.contains(&id);
        let (mut children, mut files) = (Vec::new(), Vec::new());
        let (mut count, mut bytes) = (0, 0u64);
        // Count the whole direct-file group even if the table is limited.
        // Collapsed files do not need to be sorted or added to the row model.
        for &child in &folder.children {
            let node = &nodes[child];
            if node.folder.is_some() || node.parent != id {
                children.push(child)
            } else {
                count += 1;
                bytes = bytes.saturating_add(node.size);
                if expanded {
                    files.push(child)
                }
            }
        }
        let limit = self.live.as_mut().map_or(usize::MAX, |live| {
            let remaining = live.limit.saturating_sub(self.rows.len());
            live.truncated |= children.len() + files.len() + usize::from(count > 0) > remaining;
            remaining
        });
        let mut out = Vec::new();
        if count > 0 {
            self.groups.insert(id, (count, bytes));
            out.push((id, depth));
            self.sort_children(&mut files, limit.saturating_sub(1));
            out.extend(files.into_iter().map(|child| (child, depth + 1)));
        }
        self.sort_children(&mut children, limit.saturating_sub(out.len()));
        out.extend(children.into_iter().map(|child| (child, depth)));
        out
    }
    pub fn rebuild(&mut self) {
        if let Some(live) = &mut self.live {
            live.dirty = true;
            live.chart_dirty = true;
            return;
        }
        self.build_rows();
        self.build_chart();
    }
    pub fn rows_changed(&mut self) {
        if let Some(live) = &mut self.live {
            live.dirty = true;
            return;
        }
        self.build_rows()
    }
    fn build_rows(&mut self) {
        self.rows.clear();
        self.groups.clear();
        if let Some(l) = &mut self.live {
            l.truncated = false;
        }
        let mut stack: Vec<_> = self
            .entries(self.focus, usize::from(self.focus != 0))
            .into_iter()
            .rev()
            .collect();
        while let Some((id, depth)) = stack.pop() {
            if let Some(l) = &mut self.live
                && self.rows.len() >= l.limit
            {
                l.truncated = true;
                break;
            }
            self.rows.push((id, depth));
            if !self.is_group(self.rows.len() - 1) && self.open.contains(&id) {
                stack.extend(self.entries(id, depth + 1).into_iter().rev())
            }
        }
        if !self.picked.is_empty() {
            let mut picked = std::mem::take(&mut self.picked);
            let mut visible = HashSet::new();
            for (i, &(id, _)) in self.rows.iter().enumerate() {
                if !self.is_group(i) && picked.remove(&id) {
                    visible.insert(id);
                    if picked.is_empty() {
                        break;
                    }
                }
            }
            self.picked = visible;
        }
    }
    fn build_chart(&mut self) {
        self.parts.clear();
        self.rings(self.focus, 0, 0., TAU, None);
        let top = self.parts.partition_point(|p| p.ring == 0);
        tile(&mut self.parts[..top], [0., 0., 1., 1.]);
    }
    fn rings(&mut self, id: usize, level: usize, start: f32, end: f32, parent: Option<usize>) {
        let nodes = &self.tree.nodes;
        let Some(folder) = &nodes[id].folder else {
            return;
        };
        let total = nodes[id].size;
        if total == 0 {
            return;
        }
        let mut children = folder.children.clone();
        let by_size = |&a: &usize, &b: &usize| nodes[b].size.cmp(&nodes[a].size).then(a.cmp(&b));
        if children.len() > 64 {
            children.select_nth_unstable_by(64, by_size);
            children.truncate(64);
        }
        children.sort_unstable_by(by_size);
        let first = self.parts.len();
        let mut pos = start;
        for child in children {
            let next =
                (pos + (end - start) * (nodes[child].size as f64 / total as f64) as f32).min(end);
            if next - pos < 0.002f32.max((end - start) * self.merge) {
                break;
            }
            self.parts.push(Part {
                id: child,
                ring: level,
                levels: self.levels,
                color: parent.unwrap_or(self.parts.len() - first),
                start: pos,
                end: next,
                rect: [0.; 4],
            });
            pos = next;
        }
        // Leave the unrepresented tail unassigned, even when it includes directories.
        if end - pos > 0.002 {
            self.parts.push(Part {
                id: usize::MAX,
                ring: level,
                levels: self.levels,
                color: usize::MAX,
                start: pos,
                end,
                rect: [0.; 4],
            });
        }
        if level + 1 < self.levels {
            for i in first..self.parts.len() {
                let p = self.parts[i];
                if p.id != usize::MAX && p.end - p.start > 0.035 {
                    self.rings(p.id, level + 1, p.start, p.end, Some(p.color));
                }
            }
        }
    }
    pub fn hit(&self, x: f32, y: f32, sun: bool) -> Option<usize> {
        self.parts
            .iter()
            .find(|p| {
                if sun {
                    let r = x.hypot(y);
                    let a = x.atan2(-y).rem_euclid(TAU);
                    let (inner, outer) = p.radii();
                    r >= inner && r < outer && a >= p.start && a < p.end
                } else {
                    let [l, t, w, h] = p.rect;
                    p.ring == 0 && x >= l && x < l + w && y >= t && y < t + h
                }
            })
            .map(|p| p.id)
            .filter(|&id| id != usize::MAX)
    }
}
impl Part {
    pub fn radii(&self) -> (f32, f32) {
        let step = 0.75 / self.levels as f32;
        let inner = 0.25 + step * self.ring as f32;
        (inner, inner + step)
    }
}

fn tile(parts: &mut [Part], rect: [f32; 4]) {
    if parts.len() < 2 {
        if let Some(p) = parts.first_mut() {
            p.rect = rect;
        }
        return;
    }
    let [x, y, w, h] = rect;
    let total = parts.last().unwrap().end - parts[0].start;
    let mut cut = 1;
    while cut + 1 < parts.len() && parts[cut - 1].end - parts[0].start < total * 0.5 {
        cut += 1;
    }
    let fraction = (parts[cut - 1].end - parts[0].start) / total;
    let (a, b) = parts.split_at_mut(cut);
    if w >= h {
        tile(a, [x, y, w * fraction, h]);
        tile(b, [x + w * fraction, y, w * (1. - fraction), h])
    } else {
        tile(a, [x, y, w, h * fraction]);
        tile(b, [x, y + h * fraction, w, h * (1. - fraction)])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn live_file_summary_counts_all_files_and_restores_navigation() {
        use std::{ffi::OsStr, sync::Arc};
        let mut tree = SpaceTree::default();
        let nodes = Arc::make_mut(&mut tree.nodes);
        let mut root = nodes[0].clone();
        root.name = OsStr::new("root").into();
        nodes[0].folder.as_mut().unwrap().children.push(1);
        nodes.push(root.clone());
        root.name = OsStr::new("subdir").into();
        root.parent = 1;
        nodes.push(root);
        nodes[1].folder.as_mut().unwrap().children.push(2);
        for i in 0..LIVE_ROWS + 8 {
            let id = nodes.len();
            nodes[2].folder.as_mut().unwrap().children.push(id);
            nodes.push(SpaceNode {
                name: OsStr::new(&i.to_string()).into(),
                parent: 2,
                size: 1,
                allocated: 1,
                modified: 0,
                folder: None,
            });
        }
        tree.latest_root = 1;
        tree.active_folder = Some(2);
        let opts = Default::default();
        let mut d = Disk::live(&opts);
        let mut selected = Some(2);
        assert!(d.refresh(&tree, &mut selected));
        assert_eq!(d.active(), Some(2));
        d.focus(2);
        d.expanded_files.insert(2);
        d.refresh(&tree, &mut selected);
        assert_eq!(d.groups[&2], (LIVE_ROWS + 8, (LIVE_ROWS + 8) as u64));
        assert_eq!(d.rows.len(), LIVE_ROWS);
        assert!(d.can_show_more());
        d.show_more();
        d.refresh(&tree, &mut selected);
        assert_eq!(d.rows.len(), LIVE_ROWS + 9);
        let mut result = Disk::with_options(tree.clone(), &opts);
        result.finish(&mut d, &mut selected);
        assert_eq!(result.focus, 2);
        assert!(result.expanded_files.contains(&2));
        result.pick(3, false, false);
        result.pick(4, true, false);
        result.sort(Order::Name);
        assert_eq!(result.picked.len(), 2);
        result.expanded_files.clear();
        result.rows_changed();
        assert!(result.picked.is_empty());

        assert_eq!(selected, Some(2));
        tree.reset_count += 1;
        assert!(d.refresh(&tree, &mut selected));
        assert_eq!(d.focus, 1);
        assert_eq!(selected, None);
    }
    #[test]
    fn proportional_area() {
        let mut parts: Vec<_> = (0..5)
            .map(|i| Part {
                id: i,
                color: i,
                rect: [0.; 4],
                start: i as f32,
                end: i as f32 + 1.,
                ring: 0,
                levels: 3,
            })
            .collect();
        tile(&mut parts, [0., 0., 1., 1.]);
        for p in parts {
            assert!((p.rect[2] * p.rect[3] - 0.2).abs() < 0.0001)
        }
    }
}

#[test]
fn tree_selection_toggles_and_right_click_preserves_the_batch() {
    let mut d = Disk::default();
    assert_eq!(d.pick(1, false, false), Some(1));
    d.pick(2, true, false);
    d.pick(1, false, true);
    assert_eq!(d.picked, HashSet::from([1, 2]));
    assert_eq!(d.pick(1, true, false), Some(2));
    d.pick(3, false, true);
    assert_eq!(d.picked, HashSet::from([3]));
    assert_eq!(d.pick(3, true, false), None);
}
