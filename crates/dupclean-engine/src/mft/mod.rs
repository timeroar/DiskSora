//! NTFS $MFT reader for disk-usage / free-space shared scans.
//!
//! On Windows, prefer reading the file table for NTFS volumes; any failure
//! falls back to the existing directory walk. Parsing follows the public
//! NTFS on-disk layout (Arke was consulted for approach only; no source copied).

mod build;
mod parse;
#[cfg(any(windows, test))]
mod stream;
mod volume;

pub use build::{MftFreeSpaceOut, build_free_space_from_mft};
pub use parse::{apply_fixups, is_cloud_placeholder, parse_file_record, parse_runlist};
pub use volume::{MftIndex, load_mft_index, volume_root_of};

use crate::progress::ScanControl;
use crate::scan::ScanRequest;
use anyhow::Result;
use std::path::Path;

/// Try NTFS $MFT for one scan root. Returns `Ok(None)` to request walk fallback.
pub fn try_scan_root_via_mft(
    req: &ScanRequest,
    control: &ScanControl,
    root: &Path,
    excluded: &dyn Fn(&Path) -> bool,
    allowed: &[String],
    denied: &[String],
    suffixes: &[String],
    root_space: usize,
) -> Result<Option<MftFreeSpaceOut>> {
    let Some(vol) = volume_root_of(root) else {
        return Ok(None);
    };

    #[cfg(not(windows))]
    {
        let _ = (
            &vol, req, control, excluded, allowed, denied, suffixes, root_space,
        );
        Ok(None)
    }

    #[cfg(windows)]
    Ok(scan_table(
        req,
        control,
        &vol,
        root,
        excluded,
        allowed,
        denied,
        suffixes,
        root_space,
        |live| volume::read_mft_index(&vol, control, live),
    ))
}

#[cfg(any(windows, test))]
fn scan_table(
    req: &ScanRequest,
    control: &ScanControl,
    volume: &Path,
    root: &Path,
    excluded: &dyn Fn(&Path) -> bool,
    allowed: &[String],
    denied: &[String],
    suffixes: &[String],
    root_space: usize,
    read: impl FnOnce(Option<&mut stream::LiveRead<'_>>) -> std::io::Result<MftIndex>,
) -> Option<MftFreeSpaceOut> {
    let relative = root.strip_prefix(volume).ok()?;
    let shared = req
        .big_space
        .as_ref()
        .filter(|_| req.defer_disk_tree && root_space != 0);
    let mut live = shared.map(|space| {
        stream::LiveRead::new(
            space,
            root_space,
            relative,
            req.recursive,
            (!req.excluded.is_empty()).then_some(excluded),
        )
    });
    let index = match read(live.as_mut()) {
        Ok(idx) => idx,
        Err(err) => {
            if !control.is_stop_requested() {
                if let Some(space) = shared {
                    space.lock().discard_latest_children(root_space);
                }
                if err.kind() == std::io::ErrorKind::PermissionDenied {
                    control.emit_stage("mft-denied", "MFT access denied");
                }
                log::info!(
                    "MFT unavailable for {}: {err}; falling back to walk",
                    volume.display()
                );
            }
            return None;
        }
    };
    if control.is_stop_requested() {
        return None;
    }
    // Release pending orphan IDs and per-directory routing before building
    // the merged child index. Only the compact record -> node mapping stays.
    let staged = live.map(|s| s.ids).unwrap_or_default();
    let build = |ids: &[usize]| {
        build::build_from_index(
            &index,
            root,
            control,
            req.recursive,
            excluded,
            crate::tools::free_space::ListFilters::new(req, allowed, denied, suffixes),
            req.big_count,
            req.big_mode,
            &req.big_space,
            root_space,
            req.defer_disk_tree && req.big_space.is_some(),
            ids,
        )
    };
    let mut built = build(&staged);
    if built.is_none()
        && !staged.is_empty()
        && !control.is_stop_requested()
        && let Some(space) = shared
    {
        space.lock().discard_latest_children(root_space);
        built = build(&[]);
    }
    // A local nonempty file at the volume root must appear in an
    // unrestricted ranking (or be outranked). Verify only anomalous empty
    // batches before falling back, never enumerate a healthy volume twice.
    if relative.as_os_str().is_empty()
        && !control.is_stop_requested()
        && allowed.is_empty()
        && denied.is_empty()
        && req.excluded.is_empty()
        && req.duplicate.min_size <= 1
        && req.duplicate.max_size == u64::MAX
        && built
            .as_ref()
            .is_some_and(|b| !b.incomplete && b.big_files.is_empty())
        && std::fs::read_dir(root).is_ok_and(|entries| {
            entries.flatten().any(|entry| {
                entry.metadata().is_ok_and(|m| m.is_file() && m.len() > 0)
                    && crate::cloud_file::is_local(&entry.path())
            })
        })
    {
        if let Some(space) = &req.big_space
            && root_space != 0
        {
            space.lock().discard_latest_children(root_space);
        }
        log::warn!("Empty MFT ranking disagrees with local files, using directory walk");
        return None;
    }
    if built.is_none() && !control.is_stop_requested() {
        log::info!(
            "MFT tree build failed for {}; falling back to walk",
            root.display()
        );
    }
    built
}
