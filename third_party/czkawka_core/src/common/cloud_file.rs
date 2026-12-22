//! Shared by traversal, media workers and the GUI. Never open the target to
//! decide whether it is safe to open. A hydrated cloud reparse point is local.
use std::io;
use std::path::Path;

pub fn recall_required(attributes: u32) -> bool {
    const OFFLINE: u32 = 0x1000;
    const RECALL_ON_OPEN: u32 = 0x0004_0000;
    const RECALL_ON_DATA_ACCESS: u32 = 0x0040_0000;
    attributes & (OFFLINE | RECALL_ON_OPEN | RECALL_ON_DATA_ACCESS) != 0
}

#[cfg(windows)]
fn check(path: &Path) -> io::Result<bool> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_ATTRIBUTE_REPARSE_POINT, FindClose, FindFirstFileW, GetFileAttributesW,
        INVALID_FILE_ATTRIBUTES, WIN32_FIND_DATAW,
    };

    // RECALL_ON_OPEN is reported on directory enumeration. FindFirstFileW
    // also gives us the reparse tag without following links or junctions.
    let path = std::path::absolute(path)?;
    let mut wide: Vec<u16> = path.as_os_str().encode_wide().collect();
    if wide.contains(&0) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let root = path.parent().is_none();
    if !root {
        while matches!(wide.last(), Some(92 | 47)) {
            wide.pop();
        }
    }
    wide.push(0);
    // SAFETY: wide is terminated, data is writable and each valid find
    // handle is closed here. Drive roots do not have a parent to enumerate.
    unsafe {
        if root {
            let attr = GetFileAttributesW(wide.as_ptr());
            if attr == INVALID_FILE_ATTRIBUTES {
                return Err(io::Error::last_os_error());
            }
            return Ok(!recall_required(attr));
        }
        let mut data = WIN32_FIND_DATAW::default();
        let handle = FindFirstFileW(wide.as_ptr(), &mut data);
        if handle == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error());
        }
        FindClose(handle);
        let redirects = data.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0
            && data.dwReserved0 & 0x2000_0000 != 0; // IsReparseTagNameSurrogate
        Ok(!redirects && !recall_required(data.dwFileAttributes))
    }
}

#[cfg(all(not(windows), feature = "cloud-test"))]
static TEST_PATHS: std::sync::RwLock<Vec<std::path::PathBuf>> = std::sync::RwLock::new(Vec::new());

/// Inject exact test paths, including for Rayon workers. No hook in production.
#[cfg(all(not(windows), feature = "cloud-test"))]
pub fn simulate_online(path: &Path, online: bool) {
    let mut paths = TEST_PATHS.write().unwrap();
    paths.retain(|p| p != path);
    if online {
        paths.push(path.to_owned());
    }
}

#[cfg(not(windows))]
fn check(_path: &Path) -> io::Result<bool> {
    #[cfg(feature = "cloud-test")]
    if TEST_PATHS.read().unwrap().iter().any(|p| p == _path) {
        return Ok(false);
    }
    Ok(true)
}

/// Fail closed on attribute errors. Check again at the point of use because
/// files can be evicted while the scan is queued or paused.
pub fn is_local(path: &Path) -> bool {
    check(path).unwrap_or(false)
}

pub fn require_local(path: &Path) -> io::Result<()> {
    if check(path)? {
        Ok(())
    } else {
        Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "online-only or redirected file",
        ))
    }
}
