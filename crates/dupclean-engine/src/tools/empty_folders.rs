use crate::model::FlatItem;
use crate::live_publish::LiveFlatPublisher;
use crate::progress::ScanControl;
use crate::util::file_modified_unix;
use anyhow::Result;
use std::path::{Path, PathBuf};

pub(crate) fn dir_is_empty_for_tool(path: &Path) -> bool {
    if !crate::cloud_file::is_local(path) {
        return false;
    }
    let Ok(rd) = std::fs::read_dir(path) else {
        return false;
    };
    for entry in rd.flatten() {
        let ft = entry.file_type().ok();
        if let Some(ft) = ft {
            if ft.is_symlink() {
                return false;
            }
            if ft.is_file() {
                return false;
            }
            if ft.is_dir() {
                // 含非空子目录则本目录非「顶层空」
                if !dir_is_empty_for_tool(&entry.path()) {
                    return false;
                }
            }
        }
    }
    true
}

pub fn find_empty_folders(
    roots: &[PathBuf],
    recursive: bool,
    control: &ScanControl,
) -> Result<(Vec<FlatItem>, bool)> {
    let mut candidates = Vec::new();
    let mut incomplete = false;
    let mut live = LiveFlatPublisher::new("空文件夹");
    let to_items = |cands: &[PathBuf]| -> Vec<FlatItem> {
        let set: std::collections::HashSet<_> = cands.iter().cloned().collect();
        cands
            .iter()
            .filter(|p| {
                p.parent()
                    .map(|parent| !set.contains(parent))
                    .unwrap_or(true)
            })
            .map(|path| FlatItem {
                modified: file_modified_unix(path),
                path: path.clone(),
                size: 0,
                extra: "空文件夹".into(),
                suggested_name: None,
                is_reference: false,
            })
            .collect()
    };
    'outer: for root in roots {
        for entry in crate::util::walk_entries(root, recursive, control) {
            if control.is_stop_requested() {
                incomplete = true;
                break 'outer;
            }
            if !entry.file_type().is_dir() {
                continue;
            }
            let path = entry.path().to_path_buf();
            if path == *root {
                continue;
            }
            if dir_is_empty_for_tool(&path) {
                candidates.push(path);
                let items = to_items(&candidates);
                live.note(control, &items);
            }
        }
    }
    // 只列最顶层：若父也在列表中则去掉子
    let items = to_items(&candidates);
    live.flush(control, &items);
    Ok((items, incomplete || control.is_stop_requested()))
}
