use anyhow::{Result, ensure};
use dupclean_engine::{
    CleanDestination, CleanPlan, ToolResult,
    selection::{KeepRule, select_for_clean},
};
use std::{collections::HashSet, path::Path, sync::Arc};

#[derive(Clone, Copy)]
pub enum Row {
    Header(usize),
    File(usize, usize),
    Flat(usize),
}

pub struct Entry<'a> {
    pub path: &'a Path,
    pub bytes: u64,
    pub modified: u64,
    pub reference: bool,
    pub detail: &'a str,
}

#[derive(Default)]
pub struct Results {
    pub data: Option<Arc<ToolResult>>,
    pub rows: Vec<Row>,
    pub checked: HashSet<usize>,
    pub bytes: u64,
    pub partial: bool,
    pub files: usize,
}

impl Results {
    pub fn new(result: ToolResult) -> Self {
        let mut out = Self::default();
        match &result {
            ToolResult::Duplicates { groups, incomplete } => {
                out.partial = *incomplete;
                for (g, group) in groups.iter().enumerate() {
                    out.rows.push(Row::Header(g));
                    out.files += group.files.len();
                    out.rows
                        .extend((0..group.files.len()).map(|i| Row::File(g, i)));
                }
            }
            ToolResult::Flat {
                items, incomplete, ..
            } => {
                out.partial = *incomplete;
                out.files = items.len();
                out.rows.extend((0..items.len()).map(Row::Flat));
            }
            ToolResult::DiskUsage { incomplete, .. } => out.partial = *incomplete,
            ToolResult::Empty => {}
        }
        out.data = Some(Arc::new(result));
        if !out.partial {
            out.suggest(KeepRule::Suggested);
        }
        out
    }

    pub fn entry(&self, i: usize) -> Option<Entry<'_>> {
        match (self.rows.get(i)?, self.data.as_deref()?) {
            (Row::File(g, f), ToolResult::Duplicates { groups, .. }) => {
                let item = &groups[*g].files[*f];
                Some(Entry {
                    path: &item.path,
                    bytes: item.size,
                    modified: item.modified,
                    reference: item.is_reference,
                    detail: if item.suggested_keep { "★" } else { "" },
                })
            }
            (Row::Flat(n), ToolResult::Flat { items, .. }) => {
                let item = &items[*n];
                Some(Entry {
                    path: &item.path,
                    bytes: item.size,
                    modified: item.modified,
                    reference: item.is_reference,
                    detail: &item.extra,
                })
            }
            _ => None,
        }
    }

    pub fn sort_indices(&self, visible: &mut [usize], order: crate::disk::Order) {
        let mut start = 0;
        for i in 0..=visible.len() {
            if i == visible.len() || matches!(self.rows[visible[i]], Row::Header(_)) {
                visible[start..i].sort_unstable_by(|&a, &b| {
                    let x = self.entry(a).unwrap();
                    let y = self.entry(b).unwrap();
                    match order {
                        crate::disk::Order::Name => x.path.file_name().cmp(&y.path.file_name()),
                        crate::disk::Order::Modified => y.modified.cmp(&x.modified),
                        _ => y.bytes.cmp(&x.bytes),
                    }
                    .then_with(|| x.path.cmp(y.path))
                });
                start = i + 1;
            }
        }
    }
    pub fn toggle(&mut self, i: usize) {
        let Some(entry) = self.entry(i) else { return };
        if entry.reference {
            return;
        }
        let size = entry.bytes;
        if self.checked.remove(&i) {
            self.bytes -= size
        } else {
            self.checked.insert(i);
            self.bytes += size
        }
    }

    pub fn clear(&mut self) {
        self.checked.clear();
        self.bytes = 0;
    }

    pub fn suggest(&mut self, rule: KeepRule) {
        self.clear();
        if let Some(ToolResult::Duplicates { groups, .. }) = self.data.as_deref() {
            let mut start = 1;
            for group in groups {
                for i in select_for_clean(group, rule) {
                    if !group.files[i].is_reference {
                        self.checked.insert(start + i);
                        self.bytes += group.files[i].size;
                    }
                }
                start += group.files.len() + 1;
            }
        }
    }

    pub fn remove(&mut self, removed: &HashSet<std::path::PathBuf>) {
        let remaining: HashSet<_> = self
            .checked
            .iter()
            .filter_map(|&i| self.entry(i).map(|e| e.path.to_owned()))
            .collect();
        let Some(data) = self.data.take() else { return };
        let mut data = Arc::unwrap_or_clone(data);
        match &mut data {
            ToolResult::Flat { items, .. } => items.retain(|e| !removed.contains(&e.path)),
            ToolResult::Duplicates { groups, .. } => groups.retain_mut(|group| {
                group.files.retain(|e| !removed.contains(&e.path));
                if group.files.len() < 2 {
                    return false;
                }
                dupclean_engine::reclaim::mark_suggested_keep(&mut group.files);
                group.reclaimable =
                    dupclean_engine::reclaim::reclaimable_for_group(&group.files, None);
                true
            }),
            _ => {}
        }
        *self = Self::new(data);
        self.clear();
        for i in 0..self.rows.len() {
            if self.entry(i).is_some_and(|e| remaining.contains(e.path)) {
                self.toggle(i)
            }
        }
    }
    pub fn plan(
        &self,
        destination: CleanDestination,
        scope: &dupclean_engine::config::Preset,
    ) -> Result<CleanPlan> {
        ensure!(!self.checked.is_empty(), "请先勾选文件");
        ensure!(!self.partial, "扫描不完整，请重新扫描后操作");
        let mut selected = Vec::new();
        let mut seen = HashSet::new();
        let mut counts = std::collections::HashMap::<usize, usize>::new();
        for &index in &self.checked {
            let item = self
                .entry(index)
                .ok_or_else(|| anyhow::anyhow!("无效选择"))?;
            ensure!(
                !item.reference
                    && scope
                        .included
                        .iter()
                        .any(|root| item.path.starts_with(root))
                    && !scope.included.iter().any(|p| p.starts_with(item.path))
                    && !crate::space_menu::protected(item.path, &scope.reference),
                "请检查路径或参考目录"
            );
            if let Row::File(g, _) = self.rows[index] {
                *counts.entry(g).or_default() += 1;
            }
            ensure!(seen.insert(item.path), "存在重复路径");
            selected.push(item.path.to_owned());
        }
        if let Some(ToolResult::Duplicates { groups, .. }) = self.data.as_deref() {
            for (g, n) in counts {
                ensure!(
                    n < groups[g].files.len() || matches!(destination, CleanDestination::Copy(_)),
                    "每组至少保留一个文件"
                );
            }
        }
        selected.sort();
        Ok(CleanPlan {
            paths: selected,
            destination,
            estimated_reclaimable: self.bytes,
            will_empty_groups: vec![],
            preserve_structure: true,
            structure_base: scope.included.first().cloned(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dupclean_engine::{FileItem, reclaim::finalize_group};
    #[test]
    fn ordering_does_not_retarget_checked_files() {
        let mut scope = dupclean_engine::config::Preset::default();
        scope.included = vec!["one".into(), "two".into()];
        let items = ["one/a", "two/b", "two/c"]
            .into_iter()
            .enumerate()
            .map(|(i, p)| dupclean_engine::FlatItem {
                path: p.into(),
                size: i as u64,
                modified: 0,
                is_reference: false,
                extra: String::new(),
                suggested_name: None,
            })
            .collect();
        let mut result = Results::new(ToolResult::Flat {
            items,
            incomplete: false,
            tool: String::new(),
        });
        result.toggle(2);
        let mut indices = vec![0, 1, 2];
        result.sort_indices(&mut indices, crate::disk::Order::Size);
        assert_eq!(indices, [2, 1, 0]);
        let plan = result.plan(CleanDestination::RecycleBin, &scope).unwrap();
        assert_eq!(plan.paths[0], Path::new("two/c"));
        scope.reference.push("two".into());
        assert!(result.plan(CleanDestination::RecycleBin, &scope).is_err());
        scope.reference.clear();
        scope.included.push("two/c".into());
        assert!(
            result
                .plan(CleanDestination::PermanentDelete, &scope)
                .is_err()
        );
    }
    #[test]
    fn retain_one_even_after_manual_toggle() {
        let root = Path::new("test");
        let group = finalize_group(
            (0..3)
                .map(|i| FileItem {
                    path: root.join(i.to_string()),
                    size: 10,
                    modified: i,
                    hash: None,
                    hardlink_id: None,
                    is_reference: false,
                    suggested_keep: false,
                })
                .collect(),
        );
        let mut r = Results::new(ToolResult::Duplicates {
            groups: vec![group],
            incomplete: false,
        });
        assert_eq!((r.checked.len(), r.bytes), (2, 20));
        let scope = dupclean_engine::config::Preset {
            included: vec![root.to_owned()],
            ..Default::default()
        };
        let last = (1..4).find(|i| !r.checked.contains(i)).unwrap();
        r.toggle(last);
        assert!(r.plan(CleanDestination::RecycleBin, &scope).is_err());
        r.toggle(last);
        assert_eq!(
            r.plan(CleanDestination::RecycleBin, &scope)
                .unwrap()
                .paths
                .len(),
            2
        );
        r.partial = true;
        assert!(r.plan(CleanDestination::PermanentDelete, &scope).is_err());
    }
}
