//! Removal with undo. Nothing is destroyed here: files are moved into a quarantine folder on
//! their own volume, registry data is exported first, and `restore` puts a batch back.

use std::fs;
use std::io;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use windows::Win32::Storage::FileSystem::{MOVEFILE_DELAY_UNTIL_REBOOT, MoveFileExW};
use windows::core::{HSTRING, PCWSTR};
use winreg::enums::{
    HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_ALL_ACCESS, KEY_READ, KEY_WOW64_64KEY,
};
use winreg::{RegKey, RegValue};

use crate::quarantine::valid_id;
use crate::safety::{self, Roots, norm};
use crate::scan::Target;
use crate::{paths, tasks};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const QUARANTINE: &str = "ClearwellQuarantine";

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Stored {
    Path {
        original: String,
        stored: String,
    },
    /// `file` is a `reg export` of the key, kept next to the manifest.
    RegKey {
        key: String,
        file: String,
    },
    RegValue {
        key: String,
        name: String,
        vtype: u32,
        data: Vec<u8>,
    },
    Service {
        name: String,
        file: String,
    },
    /// `file` is the task's XML export, kept next to the manifest.
    Task {
        path: String,
        file: String,
    },
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
struct Manifest {
    label: String,
    created: u64,
    items: Vec<Stored>,
}

#[derive(Serialize, Clone, Debug)]
pub struct LogEntry {
    pub target: Target,
    pub ok: bool,
    pub message: String,
}

#[derive(Serialize, Debug)]
pub struct Report {
    /// `None` when nothing was removed, so there is nothing to undo.
    pub batch: Option<String>,
    pub log: Vec<LogEntry>,
}

#[derive(Serialize, Debug)]
pub struct BatchInfo {
    pub id: String,
    pub label: String,
    pub created: u64,
    pub items: usize,
    pub size_kb: u64,
}

pub(crate) fn system32(exe: &str) -> PathBuf {
    PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into()))
        .join("System32")
        .join(exe)
}

fn run(exe: &str, args: &[&str]) -> io::Result<()> {
    let out = Command::new(system32(exe))
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()?;
    if out.status.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "{exe} failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        )))
    }
}

fn run_output(exe: &str, args: &[&str]) -> io::Result<Vec<u8>> {
    let out = Command::new(system32(exe))
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()?;
    if out.status.success() {
        Ok(out.stdout)
    } else {
        Err(io::Error::other(format!(
            "{exe} failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        )))
    }
}

fn batches_dir() -> io::Result<PathBuf> {
    #[cfg(test)]
    if let Some(base) = tests::BASE.with(|b| b.borrow().clone()) {
        return Ok(base.join("manifests"));
    }
    Ok(paths::secure_dir()?.join("quarantine"))
}

/// Where removed files of the volume `drive` (`C:`) wait. On the same volume as the
/// originals, so quarantining is a rename: instant, and no second copy on disk.
fn payload_base(drive: &str) -> io::Result<PathBuf> {
    #[cfg(test)]
    if let Some(base) = tests::BASE.with(|b| b.borrow().clone()) {
        fs::create_dir_all(base.join("payload"))?;
        return Ok(base.join("payload"));
    }
    let base = PathBuf::from(format!(r"{drive}\{QUARANTINE}"));
    fs::create_dir_all(&base)?;
    // Drive roots let ordinary users write. Only the folder itself is locked: the files that
    // wait inside are the user's and keep their own owner and permissions for the way back.
    paths::lock_down(&base, false)?;
    Ok(base)
}

fn reg_type(id: u32) -> winreg::enums::RegType {
    use winreg::enums::RegType::*;
    match id {
        2 => REG_EXPAND_SZ,
        3 => REG_BINARY,
        4 => REG_DWORD,
        7 => REG_MULTI_SZ,
        11 => REG_QWORD,
        _ => REG_SZ,
    }
}

fn split_key(key: &str) -> io::Result<(RegKey, &str)> {
    let (hive, path) = key
        .split_once('\\')
        .ok_or_else(|| io::Error::other("not a registry key"))?;
    let root = match hive.to_ascii_uppercase().as_str() {
        "HKLM" | "HKEY_LOCAL_MACHINE" => HKEY_LOCAL_MACHINE,
        "HKCU" | "HKEY_CURRENT_USER" => HKEY_CURRENT_USER,
        _ => return Err(io::Error::other("not a registry key under HKLM or HKCU")),
    };
    Ok((RegKey::predef(root), path))
}

/// `reg.exe` wants the long hive name spelled the way it prints it.
fn reg_exe_name(key: &str) -> String {
    match key.split_once('\\') {
        Some((h, rest)) if h.eq_ignore_ascii_case("HKEY_LOCAL_MACHINE") => format!("HKLM\\{rest}"),
        Some((h, rest)) if h.eq_ignore_ascii_case("HKEY_CURRENT_USER") => format!("HKCU\\{rest}"),
        _ => key.to_string(),
    }
}

fn delete_on_reboot(path: &Path) -> bool {
    // SAFETY: the HSTRING is a valid NUL-terminated string for the duration of the call.
    unsafe {
        MoveFileExW(
            &HSTRING::from(path.as_os_str()),
            PCWSTR::null(),
            MOVEFILE_DELAY_UNTIL_REBOOT,
        )
    }
    .is_ok()
}

struct Removal<'a> {
    id: String,
    dir: PathBuf,
    roots: &'a Roots,
    others: &'a [PathBuf],
    /// Keys an install recording proved the program created; checked with the wider traced rules.
    traced_keys: &'a [String],
    items: Vec<Stored>,
    label: String,
    created: u64,
    /// Per-volume quarantine folders this removal created.
    batch_dirs: Vec<PathBuf>,
}

impl Removal<'_> {
    // Publish the recovery record before the corresponding mutation. A failed write
    // must never strand a moved file or discard an earlier successful backup.
    fn stage(&mut self, item: Stored) -> io::Result<()> {
        self.items.push(item);
        let result = write_manifest(
            &self.dir,
            &Manifest {
                created: self.created,
                label: self.label.clone(),
                items: self.items.clone(),
            },
        );
        if result.is_err() {
            self.items.pop();
        }
        result
    }

    fn path(&mut self, raw: &str) -> io::Result<String> {
        // Checked before resolving: resolving would quietly complete a relative path from the current folder.
        norm(Path::new(raw)).ok_or_else(|| io::Error::other(safety::Denied::Malformed))?;
        let path = safety::resolve(Path::new(raw));
        safety::check_path(&path, self.roots, self.others).map_err(io::Error::other)?;
        if !path.try_exists()? {
            return Err(io::Error::other("路径不存在，请刷新"));
        }
        // Verify the final component too, including an 8.3 alias for a protected root.
        let canonical = fs::canonicalize(&path)?;
        safety::check_path(&canonical, self.roots, self.others).map_err(io::Error::other)?;
        paths::reject_reparse(&path)?;
        let text = path.to_string_lossy().into_owned();
        // Same volume as the original, so the move is a rename and needs no extra space.
        let drive = norm(&path).ok_or_else(|| io::Error::other(safety::Denied::Malformed))?;
        let batch = payload_base(&drive[..2].to_uppercase())?.join(&self.id);
        if !self.batch_dirs.contains(&batch) {
            // Must be new: a folder someone else put there first could be theirs to write to.
            fs::create_dir(&batch)?;
            self.batch_dirs.push(batch.clone());
        }
        let stored = batch
            .join(self.items.len().to_string())
            .join(path.file_name().unwrap_or_default());
        fs::create_dir_all(stored.parent().unwrap_or(Path::new("")))?;
        self.stage(Stored::Path {
            original: text,
            stored: stored.to_string_lossy().into_owned(),
        })?;
        // Atomic same-volume moves only. Never split a locked tree or schedule damage
        // at next boot after the user has already restored or purged this batch.
        if let Err(e) = fs::rename(&path, &stored) {
            self.items.pop();
            return Err(e);
        }
        Ok("moved to quarantine".into())
    }

    fn export(&self, key: &str) -> io::Result<String> {
        let file = format!("{}.reg", self.items.len());
        let dest = self.dir.join(&file);
        run(
            "reg.exe",
            &[
                "export",
                &reg_exe_name(key),
                &dest.to_string_lossy(),
                "/y",
                "/reg:64",
            ],
        )?;
        Ok(file)
    }

    fn reg_key(&mut self, key: &str) -> io::Result<String> {
        if self.traced_keys.iter().any(|t| t.eq_ignore_ascii_case(key)) {
            safety::check_key_traced(key).map_err(io::Error::other)?;
        } else {
            safety::check_key(key).map_err(io::Error::other)?;
        }
        let (root, path) = split_key(key)?;
        if root
            .open_subkey_with_flags(path, KEY_READ | KEY_WOW64_64KEY)
            .is_err()
        {
            return Ok("already gone".into());
        }
        let file = self.export(key)?;
        let (parent, name) = path
            .rsplit_once('\\')
            .ok_or_else(|| io::Error::other("key has no parent"))?;
        self.stage(Stored::RegKey {
            key: key.into(),
            file,
        })?;
        root.open_subkey_with_flags(parent, KEY_ALL_ACCESS | KEY_WOW64_64KEY)?
            .delete_subkey_all(name)?;
        Ok("exported and deleted".into())
    }

    fn reg_value(&mut self, key: &str, name: &str) -> io::Result<String> {
        safety::check_value(key).map_err(io::Error::other)?;
        let (root, path) = split_key(key)?;
        let k = root.open_subkey_with_flags(path, KEY_ALL_ACCESS | KEY_WOW64_64KEY)?;
        let Ok(value) = k.get_raw_value(name) else {
            return Ok("already gone".into());
        };
        self.stage(Stored::RegValue {
            key: key.into(),
            name: name.into(),
            vtype: value.vtype.clone() as u32,
            data: value.bytes.to_vec(),
        })?;
        k.delete_value(name)?;
        Ok("saved and deleted".into())
    }

    fn service(&mut self, name: &str) -> io::Result<String> {
        if name.is_empty()
            || !name
                .chars()
                .all(|c| c.is_alphanumeric() || " ._-".contains(c))
        {
            return Err(io::Error::other("not a service name"));
        }
        let key = format!(r"HKLM\SYSTEM\CurrentControlSet\Services\{name}");
        let (root, path) = split_key(&key)?;
        let Ok(k) = root.open_subkey_with_flags(path, KEY_READ | KEY_WOW64_64KEY) else {
            return Ok("already gone".into());
        };
        // Services hosted by Windows itself (svchost, drivers in System32) are never a program's leftovers.
        let image: String = k.get_value("ImagePath").unwrap_or_default();
        let binary = crate::cmdline::exe_of(&image)
            .ok_or_else(|| io::Error::other(safety::Denied::Protected))?;
        let path = Path::new(binary.trim_start_matches(r"\??\"));
        safety::check_path(path, self.roots, self.others).map_err(io::Error::other)?;
        let resolved = fs::canonicalize(path).unwrap_or_else(|_| safety::resolve(path));
        safety::check_path(&resolved, self.roots, self.others).map_err(io::Error::other)?;
        let file = self.export(&key)?;
        self.stage(Stored::Service {
            name: name.into(),
            file,
        })?;
        // Never forcibly stop a running process. SCM defers removal while in use.
        run("sc.exe", &["delete", name])?;
        Ok("exported and removal requested".into())
    }

    /// Backs up the task's XML and unregisters it. The XML lives under the Windows Tasks folder,
    /// which only an elevated process can read; `schtasks` is the fallback.
    fn task(&mut self, path: &str) -> io::Result<String> {
        safety::check_task(path).map_err(io::Error::other)?;
        let relative = path.trim_start_matches('\\');
        let xml = self
            .roots
            .windows
            .join("System32")
            .join("Tasks")
            .join(relative);
        let file = format!("{}.xml", self.items.len());
        let dest = self.dir.join(&file);
        let bytes = fs::read(&xml)
            .or_else(|_| run_output("schtasks.exe", &["/Query", "/TN", relative, "/XML"]))?;
        fs::write(&dest, bytes)?;
        self.stage(Stored::Task {
            path: path.into(),
            file,
        })?;
        tasks::delete(path)?;
        Ok("exported and deleted".into())
    }
}

/// Removes `targets`, each re-checked against the safety rules. `other_programs` are the
/// folders of every installed program that is not being removed. `traced_keys` are registry
/// keys that an install recording of the program being removed shows it created.
pub fn remove(
    label: &str,
    targets: &[Target],
    roots: &Roots,
    other_programs: &[PathBuf],
    traced_keys: &[String],
) -> io::Result<Report> {
    let created = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let id = format!("{stamp}-{}", std::process::id());
    let parent = batches_dir()?;
    fs::create_dir_all(&parent)?;
    paths::real_directory(&parent)?;
    let dir = parent.join(&id);
    fs::create_dir(&dir)?;
    let mut removal = Removal {
        id: id.clone(),
        dir: dir.clone(),
        roots,
        others: other_programs,
        traced_keys,
        items: Vec::new(),
        created,
        label: label.into(),
        batch_dirs: Vec::new(),
    };

    let mut log = Vec::new();
    for target in targets {
        let result = match target {
            Target::Dir { path } | Target::File { path } => removal.path(path),
            Target::RegKey { key } => removal.reg_key(key),
            Target::RegValue { key, name } => removal.reg_value(key, name),
            Target::Service { name } => removal.service(name),
            Target::Task { path } => removal.task(path),
        };
        let (ok, message) = match result {
            Ok(m) => (true, m),
            Err(e) => (false, e.to_string()),
        };
        log.push(LogEntry {
            target: target.clone(),
            ok,
            message,
        });
        if !ok && !removal.items.is_empty() {
            write_manifest(
                &dir,
                &Manifest {
                    label: label.into(),
                    created,
                    items: removal.items.clone(),
                },
            )?;
        }
    }

    for dir in &removal.batch_dirs {
        if let Ok(entries) = fs::read_dir(dir) {
            for slot in entries.flatten() {
                let _ = fs::remove_dir(slot.path());
            }
        }
        let _ = fs::remove_dir(dir);
    }
    let batch = if removal.items.is_empty() {
        let _ = fs::remove_dir_all(&dir);
        None
    } else {
        Some(id)
    };
    Ok(Report { batch, log })
}

fn write_manifest(dir: &Path, manifest: &Manifest) -> io::Result<()> {
    let next = dir.join("manifest.next");
    let mut file = fs::File::create(&next)?;
    serde_json::to_writer(&mut file, manifest)?;
    file.sync_all()?;
    drop(file);
    fs::rename(next, dir.join("manifest.json"))
}

fn read_manifest(id: &str) -> io::Result<Manifest> {
    if !valid_id(id) {
        return Err(io::Error::other("invalid batch id"));
    }
    let parent = batches_dir()?;
    paths::real_directory(&parent)?;
    let dir = parent.join(id);
    paths::real_directory(&dir)?;
    paths::reject_reparse(&dir.join("manifest.json"))?;
    let manifest: Manifest = serde_json::from_slice(&fs::read(dir.join("manifest.json"))?)?;
    for item in &manifest.items {
        let valid = match item {
            Stored::Path { original, stored } => {
                let path = Path::new(stored);
                let Some(slot) = path.parent() else {
                    return Err(io::Error::other("无效隔离记录"));
                };
                let drive =
                    norm(Path::new(original)).ok_or_else(|| io::Error::other("无效原路径"))?;
                #[cfg(not(test))]
                let base = PathBuf::from(format!(r"{}\{QUARANTINE}", drive[..2].to_uppercase()));
                #[cfg(test)]
                let base = payload_base(&drive[..2])?;
                let batch = base.join(id);
                paths::real_directory(&base)?;
                paths::real_directory(&batch)?;
                slot.parent() == Some(&batch)
                    && path.file_name() == Path::new(original).file_name()
                    && slot
                        .file_name()
                        .and_then(|s| s.to_str())
                        .is_some_and(|s| s.parse::<usize>().is_ok())
                    && paths::real_directory(slot).is_ok()
            }
            Stored::Task { path, file } => {
                safety::check_task(path).is_ok() && export_name(file, ".xml")
            }
            Stored::RegKey { key, file } => {
                safety::check_key_traced(key).is_ok() && export_name(file, ".reg")
            }
            Stored::Service { name, file } => {
                !name.contains(['\\', '/']) && export_name(file, ".reg")
            }
            Stored::RegValue { key, .. } => safety::check_value(key).is_ok(),
        };
        if !valid {
            return Err(io::Error::other("无效隔离记录，已停止操作"));
        }
        if let Stored::Task { file, .. }
        | Stored::RegKey { file, .. }
        | Stored::Service { file, .. } = item
        {
            paths::reject_reparse(&dir.join(file))?;
        }
    }
    Ok(manifest)
}

fn export_name(file: &str, extension: &str) -> bool {
    file.strip_suffix(extension)
        .is_some_and(|n| n.parse::<usize>().is_ok())
}

/// Quarantine folders (one per volume) that hold this batch's files.
fn payload_dirs(manifest: &Manifest) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = manifest
        .items
        .iter()
        .filter_map(|i| match i {
            // stored = <base>\<batch id>\<item number>\<name>
            Stored::Path { stored, .. } => {
                Some(Path::new(stored).parent()?.parent()?.to_path_buf())
            }
            _ => None,
        })
        .collect();
    dirs.sort();
    dirs.dedup();
    dirs
}

/// Keep readable batches available even if another volume is offline or a
/// manifest was damaged. Never confuse an unreadable history with an empty one.
pub fn list() -> io::Result<(Vec<BatchInfo>, Vec<String>)> {
    let parent = batches_dir()?;
    if !parent.try_exists()? {
        return Ok((Vec::new(), Vec::new()));
    }
    paths::real_directory(&parent)?;
    let mut out = Vec::new();
    let mut warnings = Vec::new();
    for entry in fs::read_dir(parent)? {
        let id = entry?.file_name().to_string_lossy().into_owned();
        match read_manifest(&id) {
            Ok(m) => {
                let size_kb = payload_dirs(&m).iter().map(|d| paths::dir_size_kb(d)).sum();
                out.push(BatchInfo {
                    id,
                    label: m.label,
                    created: m.created,
                    items: m.items.len(),
                    size_kb,
                });
            }
            Err(error) => warnings.push(format!("{id} · {error}")),
        }
    }
    out.sort_by_key(|b| std::cmp::Reverse(b.created));
    Ok((out, warnings))
}

fn restore_path(stored: &str, original: &str) -> io::Result<()> {
    use windows::Win32::Storage::FileSystem::MoveFileW;
    paths::reject_reparse(Path::new(stored))?;
    let dest = Path::new(original);
    let parent = dest
        .parent()
        .ok_or_else(|| io::Error::other("无效原路径"))?;
    fs::create_dir_all(parent)?;
    if norm(&fs::canonicalize(parent)?) != norm(parent) {
        return Err(io::Error::other("原目录已被重定向"));
    }
    // MoveFileW never replaces the destination, including a newly created file.
    unsafe { MoveFileW(&HSTRING::from(stored), &HSTRING::from(original)) }.map_err(io::Error::other)
}

fn key_exists(key: &str) -> bool {
    split_key(key).is_ok_and(|(hive, path)| {
        hive.open_subkey_with_flags(path, KEY_READ | KEY_WOW64_64KEY)
            .is_ok()
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ItemKind {
    Path,
    RegistryKey,
    RegistryValue,
    Service,
    Task,
}

impl Stored {
    fn export(&self) -> Option<&str> {
        match self {
            Self::RegKey { file, .. } | Self::Service { file, .. } | Self::Task { file, .. } => {
                Some(file)
            }
            _ => None,
        }
    }

    fn display(&self) -> (ItemKind, String) {
        match self {
            Self::Path { original, .. } => (ItemKind::Path, original.clone()),
            Self::RegKey { key, .. } => (ItemKind::RegistryKey, key.clone()),
            Self::RegValue { key, name, .. } => {
                (ItemKind::RegistryValue, format!("{key} → {name}"))
            }
            Self::Service { name, .. } => (ItemKind::Service, name.clone()),
            Self::Task { path, .. } => (ItemKind::Task, path.clone()),
        }
    }
}

/// The UI only receives display locations. Keep the exact manifest on the worker
/// so a different batch revision can never reinterpret the selected row numbers.
pub struct BatchSnapshot {
    id: String,
    manifest: Manifest,
}

pub fn inspect_batch(id: &str) -> io::Result<BatchSnapshot> {
    Ok(BatchSnapshot {
        id: id.into(),
        manifest: read_manifest(id)?,
    })
}

impl BatchSnapshot {
    pub fn locations(&self) -> Vec<(ItemKind, String)> {
        self.manifest.items.iter().map(Stored::display).collect()
    }

    pub fn restore(&self, indices: &[usize]) -> io::Result<Vec<String>> {
        let selected: std::collections::HashSet<_> = indices.iter().copied().collect();
        if selected.is_empty()
            || selected.len() != indices.len()
            || indices.iter().any(|&i| i >= self.manifest.items.len())
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Invalid quarantine selection",
            ));
        }
        let current = read_manifest(&self.id)?;
        if current != self.manifest {
            return Err(io::Error::other(
                "Quarantine contents changed. Refresh and select again.",
            ));
        }
        restore_items(&self.id, current, |i| selected.contains(&i))
    }
}

/// Puts a batch back. Existing files and folders are never overwritten; items that could
/// not be restored stay in quarantine and are named in the returned messages.
pub fn restore(id: &str) -> io::Result<Vec<String>> {
    restore_items(id, read_manifest(id)?, |_| true)
}

fn restore_items(
    id: &str,
    manifest: Manifest,
    selected: impl Fn(usize) -> bool,
) -> io::Result<Vec<String>> {
    let dir = batches_dir()?.join(id);
    let roots = Roots::from_system();
    let mut problems = Vec::new();
    let mut remaining = Vec::new();
    let mut restored_slots = Vec::new();
    for (index, item) in manifest.items.iter().enumerate() {
        if !selected(index) {
            remaining.push(item.clone());
            continue;
        }
        let result = match item {
            Stored::Path { original, stored } => {
                if norm(&safety::resolve(Path::new(original))) != norm(Path::new(original))
                    || safety::check_path(Path::new(original), &roots, &[]).is_err()
                {
                    Err(io::Error::other("原路径已变化或受保护"))
                } else if fs::symlink_metadata(original).is_ok() {
                    Err(io::Error::other(
                        "something already exists at the original location",
                    ))
                } else {
                    restore_path(stored, original)
                }
            }
            Stored::RegKey { key, .. } if key_exists(key) => {
                Err(io::Error::other("注册表项已存在"))
            }
            Stored::Service { name, .. }
                if key_exists(&format!(r"HKLM\SYSTEM\CurrentControlSet\Services\{name}")) =>
            {
                Err(io::Error::other("服务已存在"))
            }
            Stored::RegKey { file, .. } | Stored::Service { file, .. } => run(
                "reg.exe",
                &["import", &dir.join(file).to_string_lossy(), "/reg:64"],
            ),
            Stored::Task { path, file } => run(
                "schtasks.exe",
                &[
                    "/Create",
                    "/TN",
                    path.trim_start_matches('\\'),
                    "/XML",
                    &dir.join(file).to_string_lossy(),
                ],
            ),
            Stored::RegValue {
                key,
                name,
                vtype,
                data,
            } => split_key(key).and_then(|(root, path)| {
                let (k, _) =
                    root.create_subkey_with_flags(path, KEY_ALL_ACCESS | KEY_WOW64_64KEY)?;
                if k.get_raw_value(name).is_ok() {
                    return Err(io::Error::other("注册表值已存在"));
                }
                k.set_raw_value(
                    name,
                    &RegValue {
                        vtype: reg_type(*vtype),
                        bytes: data.as_slice().into(),
                    },
                )
            }),
        };
        if let Err(e) = result {
            let (_, what) = item.display();
            problems.push(format!("{what}: {e}"));
            remaining.push(item.clone());
        } else if let Stored::Path { stored, .. } = item
            && let Some(slot) = Path::new(stored).parent()
        {
            restored_slots.push(slot);
        }
    }
    if remaining.is_empty() {
        purge(id)?;
    } else if remaining.len() != manifest.items.len() {
        let left = Manifest {
            items: remaining,
            label: manifest.label.clone(),
            created: manifest.created,
        };
        write_manifest(&dir, &left)?;
        // Only discard unreferenced exports after committing the remaining items.
        let keep: std::collections::HashSet<_> =
            left.items.iter().filter_map(Stored::export).collect();
        for file in manifest.items.iter().filter_map(Stored::export) {
            if !keep.contains(file) {
                let _ = fs::remove_file(dir.join(file));
            }
        }
        // A failed path can itself be missing. Keep its empty slot so the
        // remaining manifest can still be validated on the next read.
        for slot in restored_slots {
            let _ = fs::remove_dir(slot);
        }
        for folder in payload_dirs(&manifest) {
            let _ = fs::remove_dir(folder);
        }
    }
    Ok(problems)
}

/// Deletes everything under `path` that lets itself be deleted and returns what is left,
/// children before the folders that hold them. A file some program has loaded is the usual reason.
fn delete_what_can_go(path: &Path, left: &mut Vec<PathBuf>) {
    use std::os::windows::fs::MetadataExt;
    let is_dir =
        fs::symlink_metadata(path).is_ok_and(|m| m.is_dir() && m.file_attributes() & 0x400 == 0);
    if is_dir {
        for entry in fs::read_dir(path).into_iter().flatten().flatten() {
            delete_what_can_go(&entry.path(), left);
        }
    }
    let gone = if is_dir {
        fs::remove_dir(path)
    } else {
        fs::remove_file(path).or_else(|_| fs::remove_dir(path))
    };
    if gone.is_err_and(|e| e.kind() != io::ErrorKind::NotFound) {
        left.push(path.to_path_buf());
    }
}

/// Deletes a batch for good. Files a running program still has loaded cannot be deleted now;
/// Windows deletes those at the next restart, and they are returned.
pub fn purge(id: &str) -> io::Result<Vec<String>> {
    purge_with(id, delete_on_reboot)
}

fn purge_with(id: &str, mut schedule: impl FnMut(&Path) -> bool) -> io::Result<Vec<String>> {
    let manifest = read_manifest(id)?;
    let mut left = Vec::new();
    for payload in payload_dirs(&manifest) {
        delete_what_can_go(&payload, &mut left);
        // The per-volume quarantine folder itself goes once its last batch is gone.
        let _ = payload.parent().map(fs::remove_dir);
    }
    // The batch's record is only dropped once everything is gone or will be: otherwise
    // nothing would remember the files that stayed.
    if let Some(stuck) = left.iter().find(|path| !schedule(path)) {
        return Err(io::Error::other(format!(
            "in use and could not be scheduled for deletion: {}",
            stuck.display()
        )));
    }
    // Asked for after the batch folders, so the per-volume folder goes too if this was its last
    // batch; Windows leaves a folder that is not empty by then.
    for quarantine in left.iter().filter_map(|p| {
        payload_dirs(&manifest)
            .into_iter()
            .find(|d| d == p)?
            .parent()
            .map(Path::to_path_buf)
    }) {
        schedule(&quarantine);
    }
    fs::remove_dir_all(batches_dir()?.join(id))?;
    Ok(left
        .iter()
        .filter(|p| !p.is_dir())
        .map(|p| p.to_string_lossy().into_owned())
        .collect())
}

/// Only display names and locations. Registry value contents never enter the UI.
pub fn contents(id: &str) -> io::Result<Vec<String>> {
    Ok(read_manifest(id)?
        .items
        .into_iter()
        .map(|item| match item {
            Stored::Path { original, .. } => original,
            Stored::RegKey { key, .. } => key,
            Stored::RegValue { key, name, .. } => format!("{key} → {name}"),
            Stored::Service { name, .. } => format!("服务 · {name}"),
            Stored::Task { path, .. } => format!("计划任务 · {path}"),
        })
        .collect())
}

#[cfg(test)]
mod tests;
