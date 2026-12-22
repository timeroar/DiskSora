use crate::model::FlatItem;
use crate::live_publish::LiveFlatPublisher;
use crate::progress::ScanControl;
use crate::scan::{ScanRequest, expand_excludes};
use crate::util::{expand_extension_tokens, walk_filtered};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::collections::BinaryHeap;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub enum BigMode {
    Biggest,
    Smallest,
}

pub fn find_big_files(
    roots: &[PathBuf],
    mode: BigMode,
    count: usize,
    recursive: bool,
    control: &ScanControl,
) -> Result<(Vec<FlatItem>, bool)> {
    scan_big_files(
        &ScanRequest {
            included: roots.to_vec(),
            big_mode: mode,
            big_count: count,
            recursive,
            ..Default::default()
        },
        control,
    )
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
        BigMode::Biggest => items.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| a.path.cmp(&b.path))),
        BigMode::Smallest => items.sort_by(|a, b| a.size.cmp(&b.size).then_with(|| a.path.cmp(&b.path))),
    }
    items
}

pub(crate) fn scan_big_files(
    req: &ScanRequest,
    control: &ScanControl,
) -> Result<(Vec<FlatItem>, bool)> {
    let spec = expand_excludes(&req.excluded);
    let allowed = expand_extension_tokens(&req.allowed_extensions);
    let denied = expand_extension_tokens(&req.excluded_extensions);
    let limit = req.big_count.max(1);
    // Smaller keys are better. Keep only N full paths, with the worst at the top.
    let mut best: BinaryHeap<(u64, PathBuf, u64)> = BinaryHeap::new();
    let mut live = LiveFlatPublisher::new(match req.big_mode {
        BigMode::Biggest => "最大的文件",
        BigMode::Smallest => "最小的文件",
    });
    if let Some(space) = &req.big_space {
        *space.lock() = Default::default();
    }
    let mut roots = Vec::new();
    for root in &req.included {
        if !crate::cloud_file::is_local(root) { continue; }
        let key = root.canonicalize().unwrap_or_else(|_| root.clone());
        if !roots.iter().any(|(_, other)| &key == other) {
            roots.push((root, key));
        }
    }
    'outer: for (root, key) in &roots {
        if req.recursive && roots.iter().any(|(_, p)| key != p && key.starts_with(p)) {
            continue;
        }
        let excluded = spec.for_walk(root);
        let mut parents = vec![0];
        let entries = walk_filtered(root, req.recursive, control, control.processed(), |e| {
            control.wait_if_paused();
            control.is_stop_requested() || !excluded(e.path())
        });
        for entry in entries {
            if control.is_stop_requested() {
                break 'outer;
            }
            let path = entry.path();
            if entry.file_type().is_dir() {
                if let Some(space) = &req.big_space {
                    parents.truncate(entry.depth + 1);
                    let id = space.lock().push_entry(parents[entry.depth], &entry);
                    parents.push(id);
                }
                continue;
            }
            if !entry.file_type().is_file() {
                continue;
            }
            if !allowed.is_empty() || !denied.is_empty() {
                let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("").to_ascii_lowercase();
                if denied.contains(&ext) || (!allowed.is_empty() && !allowed.contains(&ext)) {
                    continue;
                }
            }
            let size = entry.metadata.len();
            let modified = entry.modified();
            if let Some(space) = &req.big_space {
                space.lock().push_entry(parents[entry.depth], &entry);
            }
            if size == 0 || !entry.local() {
                continue; // Keep empty and online-only files out of cleanup.
            }
            let rank = match req.big_mode {
                BigMode::Biggest => u64::MAX - size,
                BigMode::Smallest => size,
            };
            if best.len() == limit {
                let worst = best.peek().unwrap();
                if (rank, path) >= (worst.0, worst.1.as_path()) {
                    continue;
                }
                best.pop();
            }
            best.push((rank, entry.path, modified));
            let snap = snapshot_best(&best, req.big_mode);
            live.note(control, &snap);
        }
    }
    let snap = snapshot_best(&best, req.big_mode);
    live.flush(control, &snap);
    let items = best
        .into_sorted_vec()
        .into_iter()
        .map(|(rank, path, modified)| FlatItem {
            path,
            size: match req.big_mode {
                BigMode::Biggest => u64::MAX - rank,
                BigMode::Smallest => rank,
            },
            modified,
            extra: match req.big_mode {
                BigMode::Biggest => "最大的文件".into(),
                BigMode::Smallest => "最小的文件".into(),
            },
            suggested_name: None,
            is_reference: false,
        })
        .collect();
    Ok((items, control.is_stop_requested()))
}
