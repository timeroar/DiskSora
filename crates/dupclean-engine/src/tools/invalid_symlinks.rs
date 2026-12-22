use crate::model::FlatItem;
use crate::live_publish::LiveFlatPublisher;
use crate::progress::ScanControl;
use crate::util::file_modified_unix;
use anyhow::Result;
use std::path::{Path, PathBuf};

fn symlink_issue(path: &Path) -> Option<String> {
    let mut current = path.to_path_buf();
    for hop in 0..21 {
        let meta = match std::fs::symlink_metadata(&current) {
            Ok(m) => m,
            Err(_) => return Some("无法读取".into()),
        };
        if !meta.file_type().is_symlink() {
            return if hop == 0 { None } else { None };
        }
        if hop >= 20 {
            return Some("链接环或过深".into());
        }
        let target = match std::fs::read_link(&current) {
            Ok(t) => t,
            Err(_) => return Some("无法读取链接".into()),
        };
        let next = if target.is_absolute() {
            target
        } else {
            current.parent().unwrap_or(Path::new(".")).join(target)
        };
        if !next.exists() {
            return Some(format!("目标不存在: {}", next.display()));
        }
        current = next;
    }
    Some("链接环或过深".into())
}

pub fn find_invalid_symlinks(
    roots: &[PathBuf],
    recursive: bool,
    control: &ScanControl,
) -> Result<(Vec<FlatItem>, bool)> {
    let mut items = Vec::new();
    let mut incomplete = false;
    let mut live = LiveFlatPublisher::new("无效符号链接");
    'outer: for root in roots {
        for entry in crate::util::walk_entries(root, recursive, control) {
            if control.is_stop_requested() {
                incomplete = true;
                break 'outer;
            }
            let ft = entry.file_type();
            if !ft.is_symlink() {
                continue;
            }
            let path = entry.path().to_path_buf();
            if let Some(reason) = symlink_issue(&path) {
                items.push(FlatItem {
                    path: path.clone(),
                    size: 0,
                    modified: file_modified_unix(&path),
                    extra: reason,
                    suggested_name: None,
                    is_reference: false,
                });
                live.note(control, &items);
            }
        }
    }
    live.flush(control, &items);
    Ok((items, incomplete || control.is_stop_requested()))
}
