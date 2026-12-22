use std::path::Path;

/// 获取硬链接标识。同一物理文件多路径应返回相同 id。
#[cfg(unix)]
pub fn hardlink_id(path: &Path) -> Option<u128> {
    use std::os::unix::fs::MetadataExt;
    let meta = std::fs::metadata(path).ok()?;
    let id = ((meta.dev() as u128) << 64) | (meta.ino() as u128);
    Some(id)
}

#[cfg(windows)]
pub fn hardlink_id(path: &Path) -> Option<u128> {
    crate::cloud_file::require_local(path).ok()?;
    match file_id::get_high_res_file_id(path) {
        Ok(file_id::FileId::HighRes { file_id, .. }) => Some(file_id),
        Ok(file_id::FileId::LowRes { volume_serial_number, file_index }) => {
            Some(((volume_serial_number as u128) << 64) | (file_index as u128))
        }
        Ok(file_id::FileId::Inode { device_id, inode_number, .. }) => {
            Some(((device_id as u128) << 64) | (inode_number as u128))
        }
        Err(_) => None,
    }
}

#[cfg(not(any(unix, windows)))]
pub fn hardlink_id(_path: &Path) -> Option<u128> {
    None
}

/// 同硬链接多路径只保留一条用于「可释放」计数时的去重。
pub fn unique_by_hardlink<'a, T, F>(items: &'a [T], path_of: F) -> Vec<&'a T>
where
    F: Fn(&T) -> &Path,
{
    use std::collections::HashSet;
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for item in items {
        let path = path_of(item);
        if let Some(id) = hardlink_id(path) {
            if !seen.insert(id) {
                continue;
            }
        }
        out.push(item);
    }
    out
}
