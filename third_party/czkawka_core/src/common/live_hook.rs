//! Optional hook so dupclean can receive intermediate findings from czkawka tools.
//! Set from the bridge before search; cleared after. Default is no-op.

use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

pub type LiveFlatFn = Box<dyn Fn(PathBuf, u64, String) + Send + Sync>;
/// Each inner vec is one group of (path, size, modified).
pub type LiveGroupsFn = Box<dyn Fn(Vec<Vec<(PathBuf, u64, u64)>>) + Send + Sync>;

static LIVE_FLAT: OnceLock<Mutex<Option<LiveFlatFn>>> = OnceLock::new();
static LIVE_GROUPS: OnceLock<Mutex<Option<LiveGroupsFn>>> = OnceLock::new();

fn flat_slot() -> &'static Mutex<Option<LiveFlatFn>> {
    LIVE_FLAT.get_or_init(|| Mutex::new(None))
}

fn groups_slot() -> &'static Mutex<Option<LiveGroupsFn>> {
    LIVE_GROUPS.get_or_init(|| Mutex::new(None))
}

pub fn set_live_flat(f: Option<LiveFlatFn>) {
    *flat_slot().lock().unwrap_or_else(|e| e.into_inner()) = f;
}

pub fn set_live_groups(f: Option<LiveGroupsFn>) {
    *groups_slot().lock().unwrap_or_else(|e| e.into_inner()) = f;
}

pub fn clear_live_hooks() {
    set_live_flat(None);
    set_live_groups(None);
}

pub fn emit_live_flat(path: PathBuf, size: u64, extra: String) {
    if let Ok(guard) = flat_slot().lock() {
        if let Some(f) = guard.as_ref() {
            f(path, size, extra);
        }
    }
}

pub fn emit_live_path_groups(groups: Vec<Vec<(PathBuf, u64, u64)>>) {
    if groups.is_empty() {
        return;
    }
    if let Ok(guard) = groups_slot().lock() {
        if let Some(f) = guard.as_ref() {
            f(groups);
        }
    }
}
