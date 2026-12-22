use crate::live_publish::LiveFlatPublisher;
use crate::model::FlatItem;
use crate::progress::ScanControl;
use crate::util::file_modified_unix;
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct EmptyFileOptions {
    pub all_zeros: bool,
    pub only_nonprintable: bool,
    pub recursive: bool,
}

impl EmptyFileOptions {
    pub(crate) fn matches(&self, path: &std::path::Path, size: u64, control: &ScanControl) -> bool {
        use std::io::Read;
        if size == 0 {
            return true;
        }
        if !(self.all_zeros || self.only_nonprintable) || !crate::cloud_file::is_local(path) {
            return false;
        }
        let Ok(mut file) = std::fs::File::open(path) else {
            return false;
        };
        let mut buffer = [0u8; 16384];
        let mut scanned = 0u64;
        loop {
            control.wait_if_paused();
            if control.is_stop_requested() {
                return false;
            }
            match file.read(&mut buffer) {
                Ok(0) => return scanned == size,
                Ok(n) => {
                    scanned += n as u64;
                    if scanned > size
                        || buffer[..n].iter().any(|&byte| {
                            if self.only_nonprintable {
                                (33..=127).contains(&byte)
                            } else {
                                byte != 0
                            }
                        })
                    {
                        return false;
                    }
                }
                Err(_) => return false,
            }
        }
    }
}

pub fn find_empty_files(
    roots: &[PathBuf],
    opts: &EmptyFileOptions,
    control: &ScanControl,
) -> Result<(Vec<FlatItem>, bool)> {
    let mut items = Vec::new();
    let mut incomplete = false;
    let mut live = LiveFlatPublisher::new("空文件");
    'outer: for root in roots {
        for entry in crate::util::walk_entries(root, opts.recursive, control) {
            if control.is_stop_requested() {
                incomplete = true;
                break 'outer;
            }
            if !entry.file_type().is_file() {
                continue;
            }
            let path = entry.path().to_path_buf();
            let meta = match std::fs::metadata(&path) {
                Ok(m) => m,
                Err(_) => continue,
            };
            if opts.matches(&path, meta.len(), control) {
                items.push(FlatItem {
                    path: path.clone(),
                    size: meta.len(),
                    modified: file_modified_unix(&path),
                    extra: "空文件".into(),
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
