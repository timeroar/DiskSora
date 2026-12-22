//! 选择规则（组内只留最新/最旧/最大/最小/最短路径/最长路径等）
use crate::model::{DuplicateGroup, FileItem};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeepRule {
    Newest,
    Oldest,
    Biggest,
    Smallest,
    ShortestPath,
    LongestPath,
    Suggested,
}

/// 返回应勾选清理的下标（相对于 group.files）；建议保留/参考路径不勾选。
pub fn select_for_clean(group: &DuplicateGroup, rule: KeepRule) -> Vec<usize> {
    if group.files.len() < 2 {
        return vec![];
    }
    let keep = match rule {
        KeepRule::Suggested => group
            .files
            .iter()
            .position(|f| f.suggested_keep)
            .unwrap_or(0),
        KeepRule::Newest => group
            .files
            .iter()
            .enumerate()
            .max_by_key(|(_, f)| f.modified)
            .map(|(i, _)| i)
            .unwrap_or(0),
        KeepRule::Oldest => group
            .files
            .iter()
            .enumerate()
            .min_by_key(|(_, f)| f.modified)
            .map(|(i, _)| i)
            .unwrap_or(0),
        KeepRule::Biggest => group
            .files
            .iter()
            .enumerate()
            .max_by_key(|(_, f)| f.size)
            .map(|(i, _)| i)
            .unwrap_or(0),
        KeepRule::Smallest => group
            .files
            .iter()
            .enumerate()
            .min_by_key(|(_, f)| f.size)
            .map(|(i, _)| i)
            .unwrap_or(0),
        KeepRule::ShortestPath => group
            .files
            .iter()
            .enumerate()
            .min_by_key(|(_, f)| f.path.as_os_str().len())
            .map(|(i, _)| i)
            .unwrap_or(0),
        KeepRule::LongestPath => group
            .files
            .iter()
            .enumerate()
            .max_by_key(|(_, f)| f.path.as_os_str().len())
            .map(|(i, _)| i)
            .unwrap_or(0),
    };
    group
        .files
        .iter()
        .enumerate()
        .filter(|(i, f)| *i != keep && !f.is_reference)
        .map(|(i, _)| i)
        .collect()
}

pub fn invert_selection(flags: &mut [bool]) {
    for f in flags {
        *f = !*f;
    }
}

pub fn select_all_except_keep(groups: &[DuplicateGroup], flat_flags: &mut [bool], rule: KeepRule) {
    flat_flags.fill(false);
    let mut offset = 0;
    for g in groups {
        let clean = select_for_clean(g, rule);
        for i in clean {
            if let Some(f) = flat_flags.get_mut(offset + i) {
                *f = true;
            }
        }
        offset += g.files.len();
    }
}

pub fn file_indices(groups: &[DuplicateGroup]) -> Vec<&FileItem> {
    groups.iter().flat_map(|g| g.files.iter()).collect()
}


/// 自定义列条件选择（可保留组内一份）。
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CustomSelectRule {
    pub name_contains: String,
    pub path_contains: String,
    pub extension: String,
    pub min_size: Option<u64>,
    pub max_size: Option<u64>,
    #[serde(default = "default_true_bool")]
    pub keep_one_per_group: bool,
}

fn default_true_bool() -> bool { true }

impl Default for CustomSelectRule {
    fn default() -> Self {
        Self {
            name_contains: String::new(),
            path_contains: String::new(),
            extension: String::new(),
            min_size: None,
            max_size: None,
            keep_one_per_group: true,
        }
    }
}

fn ext_of(path: &std::path::Path) -> String {
    path.extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default()
}

fn matches_custom(path: &std::path::Path, size: u64, rule: &CustomSelectRule) -> bool {
    let name = path
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_default();
    let full = path.display().to_string();
    if !rule.name_contains.is_empty()
        && !name
            .to_ascii_lowercase()
            .contains(&rule.name_contains.to_ascii_lowercase())
    {
        return false;
    }
    if !rule.path_contains.is_empty()
        && !full
            .to_ascii_lowercase()
            .contains(&rule.path_contains.to_ascii_lowercase())
    {
        return false;
    }
    if !rule.extension.is_empty() {
        let want = rule.extension.trim_start_matches('.').to_ascii_lowercase();
        if ext_of(path) != want {
            return false;
        }
    }
    if let Some(min) = rule.min_size {
        if size < min {
            return false;
        }
    }
    if let Some(max) = rule.max_size {
        if size > max {
            return false;
        }
    }
    true
}

/// 对扁平结果勾选匹配项。
pub fn apply_custom_select_flat(
    items: &[crate::model::FlatItem],
    flags: &mut [bool],
    rule: &CustomSelectRule,
) {
    for (i, f) in items.iter().enumerate() {
        if let Some(slot) = flags.get_mut(i) {
            *slot = matches_custom(&f.path, f.size, rule) && !f.is_reference;
        }
    }
}

/// 对分组结果勾选匹配项；可选每组至少保留一份（优先建议保留 / 参考 / 首个不匹配）。
pub fn apply_custom_select_groups(
    groups: &[DuplicateGroup],
    flat_flags: &mut [bool],
    rule: &CustomSelectRule,
) {
    flat_flags.fill(false);
    let mut offset = 0;
    for g in groups {
        let mut matched: Vec<usize> = Vec::new();
        for (i, f) in g.files.iter().enumerate() {
            if matches_custom(&f.path, f.size, rule) && !f.is_reference {
                matched.push(i);
            }
        }
        if rule.keep_one_per_group && !matched.is_empty() && matched.len() == g.files.len() {
            // 全部匹配时仍留一份：优先 suggested_keep
            let keep = g
                .files
                .iter()
                .position(|f| f.suggested_keep)
                .unwrap_or(0);
            matched.retain(|&i| i != keep);
        } else if rule.keep_one_per_group && matched.len() + 1 >= g.files.len() && g.files.len() > 1 {
            // 几乎全选时确保至少留一份未勾选
            let unselected: Vec<usize> = (0..g.files.len()).filter(|i| !matched.contains(i)).collect();
            if unselected.is_empty() {
                let keep = g
                    .files
                    .iter()
                    .position(|f| f.suggested_keep)
                    .unwrap_or(0);
                matched.retain(|&i| i != keep);
            }
        }
        for i in matched {
            if let Some(slot) = flat_flags.get_mut(offset + i) {
                *slot = true;
            }
        }
        offset += g.files.len();
    }
}

pub fn next_keep_rule(cur: KeepRule) -> KeepRule {
    match cur {
        KeepRule::Newest => KeepRule::Oldest,
        KeepRule::Oldest => KeepRule::Biggest,
        KeepRule::Biggest => KeepRule::Smallest,
        KeepRule::Smallest => KeepRule::ShortestPath,
        KeepRule::ShortestPath => KeepRule::LongestPath,
        KeepRule::LongestPath => KeepRule::Suggested,
        KeepRule::Suggested => KeepRule::Newest,
    }
}

pub fn keep_rule_label_key(rule: KeepRule) -> &'static str {
    match rule {
        KeepRule::Newest => "label.keep_newest",
        KeepRule::Oldest => "label.keep_oldest",
        KeepRule::Biggest => "label.keep_biggest",
        KeepRule::Smallest => "label.keep_smallest",
        KeepRule::ShortestPath => "label.keep_shortest",
        KeepRule::LongestPath => "label.keep_longest",
        KeepRule::Suggested => "label.keep_suggested",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::FileItem;
    use std::path::PathBuf;

    fn item(path: &str, size: u64, modified: u64, keep: bool) -> FileItem {
        FileItem {
            path: PathBuf::from(path),
            size,
            modified,
            hash: None,
            hardlink_id: None,
            is_reference: false,
            suggested_keep: keep,
        }
    }

    #[test]
    fn keep_newest_selects_others() {
        let g = DuplicateGroup {
            key: "k".into(),
            size_each: 10,
            reclaimable: 10,
            files: vec![
                item("/a/old", 10, 1, false),
                item("/a/new", 10, 9, true),
            ],
        };
        let sel = select_for_clean(&g, KeepRule::Newest);
        assert_eq!(sel, vec![0]);
    }

    #[test]
    fn custom_select_keeps_one() {
        let g = DuplicateGroup {
            key: "k".into(),
            size_each: 10,
            reclaimable: 10,
            files: vec![
                item("/a/keep.tmp", 10, 1, true),
                item("/a/drop.tmp", 10, 2, false),
                item("/b/drop.tmp", 10, 3, false),
            ],
        };
        let rule = CustomSelectRule {
            name_contains: String::new(),
            path_contains: String::new(),
            extension: "tmp".into(),
            min_size: None,
            max_size: None,
            keep_one_per_group: true,
        };
        let mut flags = vec![false; 3];
        apply_custom_select_groups(&[g], &mut flags, &rule);
        assert_eq!(flags.iter().filter(|x| **x).count(), 2);
        assert!(!flags[0]); // suggested keep
    }

    #[test]
    fn next_keep_cycles() {
        assert_eq!(next_keep_rule(KeepRule::Suggested), KeepRule::Newest);
    }
}
