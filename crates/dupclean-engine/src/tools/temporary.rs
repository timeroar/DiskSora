use crate::model::FlatItem;
use crate::live_publish::LiveFlatPublisher;
use crate::progress::ScanControl;
use crate::util::{file_modified_unix, file_size};
use anyhow::Result;
use std::path::PathBuf;

pub const DEFAULT_TEMP_SUFFIXES: &[&str] = &[
    "#", "thumbs.db", ".bak", "~", ".tmp", ".temp", ".ds_store", ".crdownload", ".part",
    ".cache", ".dmp", ".download", ".partial",
];

pub fn find_temporary(
    roots: &[PathBuf],
    suffixes: &[&str],
    recursive: bool,
    control: &ScanControl,
) -> Result<(Vec<FlatItem>, bool)> {
    let suffixes: Vec<String> = suffixes.iter().map(|s| s.to_lowercase()).collect();
    let mut items = Vec::new();
    let mut incomplete = false;
    let mut live = LiveFlatPublisher::new("临时文件");
    'outer: for root in roots {
        for entry in crate::util::walk_entries(root, recursive, control) {
            if control.is_stop_requested() {
                incomplete = true;
                break 'outer;
            }
            if !entry.file_type().is_file() {
                continue;
            }
            let path = entry.path().to_path_buf();
            let name = path
                .file_name()
                .map(|s| s.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            if suffixes.iter().any(|s| name.ends_with(s) || name == *s) {
                items.push(FlatItem {
                    size: file_size(&path),
                    modified: file_modified_unix(&path),
                    path,
                    extra: "临时文件".into(),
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
