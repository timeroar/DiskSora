use super::*;
use crate::paths;
use std::fs;
use std::io;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};
use winreg::RegKey;
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_64KEY};
fn key_exists(key: &str) -> bool {
    let Some((hive, path)) = key.split_once('\\') else {
        return false;
    };
    let root = if hive == "HKLM" {
        HKEY_LOCAL_MACHINE
    } else {
        HKEY_CURRENT_USER
    };
    RegKey::predef(root)
        .open_subkey_with_flags(path, KEY_READ | KEY_WOW64_64KEY)
        .is_ok()
}

fn value_exists(key: &str, name: &str) -> bool {
    let Some((hive, path)) = key.split_once('\\') else {
        return false;
    };
    let root = if hive == "HKLM" {
        HKEY_LOCAL_MACHINE
    } else {
        HKEY_CURRENT_USER
    };
    RegKey::predef(root)
        .open_subkey_with_flags(path, KEY_READ | KEY_WOW64_64KEY)
        .is_ok_and(|k| k.get_raw_value(name).is_ok())
}

pub fn reduce(events: &[Event]) -> Vec<Target> {
    reduce_with(
        events,
        |p| fs::symlink_metadata(p).is_ok(),
        key_exists,
        value_exists,
    )
}

fn dir() -> io::Result<PathBuf> {
    let dir = paths::secure_dir()?.join("traces");
    fs::create_dir_all(&dir)?;
    paths::real_directory(&dir)?;
    Ok(dir)
}

/// Ids contain characters that are not valid in file names; the hex form is always safe.
fn file_of(app_id: &str) -> io::Result<PathBuf> {
    let hex: String = app_id.bytes().map(|b| format!("{b:02x}")).collect();
    Ok(dir()?.join(format!("{hex}.json")))
}

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Serialise updates across GUI instances. A failed write leaves the previous record intact.
fn store(record: &Record, previous: Option<&Record>) -> io::Result<()> {
    use std::io::Write;
    let path = file_of(&record.app_id)?;
    let lock = fs::File::options()
        .create(true)
        .write(true)
        .truncate(false)
        .open(dir()?.join("write.lock"))?;
    lock.try_lock().map_err(io::Error::other)?;
    match previous {
        Some(old) if load(&record.app_id).as_ref() != Some(old) => {
            return Err(io::Error::other("trace changed, refresh before appending"));
        }
        None if path.try_exists()? => {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "trace already exists",
            ));
        }
        _ => {}
    }
    let next = dir()?.join(format!("{}.next", std::process::id()));
    let mut file = fs::File::create_new(&next)?;
    let result = (|| {
        file.write_all(&serde_json::to_vec_pretty(record)?)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&next, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(next);
    }
    result
}

pub fn save(record: &Record) -> io::Result<()> {
    store(record, None)
}

pub fn load(app_id: &str) -> Option<Record> {
    let path = file_of(app_id).ok()?;
    paths::reject_reparse(&path).ok()?;
    let record: Record = serde_json::from_slice(&fs::read(path).ok()?).ok()?;
    (record.app_id == app_id).then_some(record)
}

pub fn list() -> Vec<Record> {
    dir()
        .and_then(fs::read_dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| paths::reject_reparse(&e.path()).is_ok())
        .filter_map(|e| {
            let r: Record = serde_json::from_slice(&fs::read(e.path()).ok()?).ok()?;
            (file_of(&r.app_id).ok()? == e.path()).then_some(r)
        })
        .collect()
}

pub fn forget(app_id: &str) -> io::Result<()> {
    match fs::remove_file(file_of(app_id)?) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// Adds a later recording (first run, an update) to an existing record.
pub fn append_checked(previous: &Record, items: Vec<Target>) -> io::Result<()> {
    let mut record = previous.clone();
    record.merge(items);
    store(&record, Some(previous))
}

pub fn append(app_id: &str, items: Vec<Target>) -> io::Result<()> {
    let previous =
        load(app_id).ok_or_else(|| io::Error::other("this program has no traced data"))?;
    append_checked(&previous, items)
}
