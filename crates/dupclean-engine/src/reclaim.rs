use crate::hardlink::hardlink_id;
use crate::model::{DuplicateGroup, FileItem};
use std::collections::HashSet;
use std::path::Path;

/// 一组重复文件的可释放空间：保留一份，其余按硬链接去重后合计大小。
/// 建议保留件不计入可释放；同 hardlink_id 只计一次。
pub fn reclaimable_for_group(files: &[FileItem], keep_index: Option<usize>) -> u64 {
    if files.len() < 2 {
        return 0;
    }
    let keep = keep_index.unwrap_or_else(|| suggest_keep_index(files));
    let mut seen_hl: HashSet<u128> = HashSet::new();
    // 保留件的硬链接 id 先记入，同 id 的其它路径不算可释放
    if let Some(id) = files.get(keep).and_then(|f| f.hardlink_id.or_else(|| hardlink_id(&f.path))) {
        seen_hl.insert(id);
    }
    let mut bytes = 0u64;
    for (i, f) in files.iter().enumerate() {
        if i == keep {
            continue;
        }
        if f.is_reference {
            continue;
        }
        if let Some(id) = f.hardlink_id.or_else(|| hardlink_id(&f.path)) {
            if !seen_hl.insert(id) {
                continue; // 已计过同一硬链接
            }
        }
        bytes = bytes.saturating_add(f.size);
    }
    bytes
}

/// 默认建议保留：参考路径优先，否则最新修改，再否则最短路径。
pub fn suggest_keep_index(files: &[FileItem]) -> usize {
    if files.is_empty() {
        return 0;
    }
    if let Some((i, _)) = files.iter().enumerate().find(|(_, f)| f.is_reference) {
        return i;
    }
    files
        .iter()
        .enumerate()
        .max_by(|(_, a), (_, b)| {
            a.modified
                .cmp(&b.modified)
                .then_with(|| b.path.as_os_str().len().cmp(&a.path.as_os_str().len()))
        })
        .map(|(i, _)| i)
        .unwrap_or(0)
}

pub fn mark_suggested_keep(files: &mut [FileItem]) {
    let idx = suggest_keep_index(files);
    for (i, f) in files.iter_mut().enumerate() {
        f.suggested_keep = i == idx;
    }
}

pub fn finalize_group(mut files: Vec<FileItem>) -> DuplicateGroup {
    mark_suggested_keep(&mut files);
    let size_each = files.first().map(|f| f.size).unwrap_or(0);
    let reclaimable = reclaimable_for_group(&files, None);
    let key = files
        .first()
        .and_then(|f| f.hash.clone())
        .unwrap_or_else(|| {
            files
                .first()
                .map(|f| f.path.display().to_string())
                .unwrap_or_default()
        });
    DuplicateGroup {
        key,
        size_each,
        files,
        reclaimable,
    }
}

/// 路径是否与某保留路径为同一硬链接
pub fn same_hardlink(a: &Path, b: &Path) -> bool {
    match (hardlink_id(a), hardlink_id(b)) {
        (Some(x), Some(y)) => x == y,
        _ => false,
    }
}
