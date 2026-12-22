//! Where Clearwell keeps its own files, and small filesystem helpers.

use std::fs;
use std::io;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;

// Quarantine data must not be redirected beside an executable by a marker file.
pub fn reject_reparse(dir: &Path) -> io::Result<()> {
    use std::os::windows::fs::MetadataExt;
    let meta = fs::symlink_metadata(dir)?;
    if meta.file_attributes() & 0x400 != 0 {
        return Err(io::Error::other("隔离区不能使用链接或重解析点"));
    }
    Ok(())
}

pub fn real_directory(dir: &Path) -> io::Result<()> {
    reject_reparse(dir)?;
    if !dir.is_dir() {
        return Err(io::Error::other("无效的隔离目录"));
    }
    Ok(())
}

/// Removes everyone but administrators and the system from the writers of `dir`.
///
/// Clearwell runs elevated and later acts on what it finds in its own folders (it restores files,
/// imports registry exports, deletes traced items). If an unprivileged process could write
/// there, it could have Clearwell do those things on its behalf.
///
/// `contents` also takes over everything already inside, for folders that hold only Clearwell's
/// own records. It must stay off for the quarantine, whose files are the user's and have to
/// come back from it with the owner and permissions they went in with.
pub fn lock_down(dir: &Path, contents: bool) -> io::Result<()> {
    real_directory(dir)?;
    let icacls =
        PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into()))
            .join("System32")
            .join("icacls.exe");
    let run = |target: &std::ffi::OsStr, args: &[&str]| -> io::Result<()> {
        let out = Command::new(&icacls)
            .arg(target)
            .args(args)
            .creation_flags(0x0800_0000)
            .output()?;
        if out.status.success() {
            return Ok(());
        }
        Err(io::Error::other(format!(
            "could not restrict access to {} (administrator rights are required): {}",
            dir.display(),
            String::from_utf8_lossy(&out.stdout).trim()
        )))
    };
    // Well-known SIDs, so this works on every display language: Administrators and SYSTEM only.
    run(dir.as_os_str(), &["/setowner", "*S-1-5-32-544", "/C", "/Q"])?;
    run(
        dir.as_os_str(),
        &[
            "/inheritance:r",
            "/grant:r",
            "*S-1-5-32-544:(OI)(CI)F",
            "*S-1-5-18:(OI)(CI)F",
            "/C",
            "/Q",
        ],
    )?;
    if contents && fs::read_dir(dir)?.next().is_some() {
        // Whatever is inside (possibly planted before Clearwell first ran) becomes administrator-owned
        // and takes its permissions from the folder alone.
        let inside = dir.join("*");
        run(
            inside.as_os_str(),
            &["/setowner", "*S-1-5-32-544", "/T", "/L", "/C", "/Q"],
        )?;
        run(inside.as_os_str(), &["/reset", "/T", "/L", "/C", "/Q"])?;
    }
    Ok(())
}

/// Where Clearwell keeps what it acts on with administrator rights: quarantine records and traced
/// installations. Writable by administrators only.
pub fn secure_dir() -> io::Result<PathBuf> {
    static DIR: OnceLock<Result<PathBuf, String>> = OnceLock::new();
    DIR.get_or_init(|| {
        let dir = PathBuf::from(std::env::var_os("ProgramData").ok_or("ProgramData is not set")?)
            .join("Clearwell Uninstall");
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        // Every start, not only on creation: the folder may have been planted before Clearwell first ran.
        lock_down(&dir, true).map_err(|e| e.to_string())?;
        Ok(dir)
    })
    .clone()
    .map_err(io::Error::other)
}

/// Total size of the files under `dir`, in KB. Junctions and symlinks are not followed,
/// so a link to another volume or back to a parent is neither counted nor looped on.
pub fn dir_size_kb(dir: &Path) -> u64 {
    fn walk(dir: &Path) -> u64 {
        if real_directory(dir).is_err() {
            return 0;
        }
        let Ok(entries) = fs::read_dir(dir) else {
            return 0;
        };
        entries
            .flatten()
            .map(|e| match e.file_type() {
                Ok(t) if t.is_symlink() => 0,
                Ok(t) if t.is_dir() => walk(&e.path()),
                Ok(_) => e.metadata().map(|m| m.len()).unwrap_or(0),
                Err(_) => 0,
            })
            .sum()
    }
    walk(dir).div_ceil(1024)
}
