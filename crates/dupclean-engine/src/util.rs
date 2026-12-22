use crate::model::HashAlgorithm;
use crate::progress::ScanControl;
use std::fs::File;
use std::path::PathBuf;
use std::time::Instant;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

pub const PREHASH_SIZE: u64 = 4 * 1024;

pub fn file_modified_unix(path: &Path) -> u64 {
    std::fs::metadata(path)
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn file_size(path: &Path) -> u64 {
    std::fs::metadata(path).map(|m| m.len()).unwrap_or(0)
}

pub fn hash_file(path: &Path, algo: HashAlgorithm) -> std::io::Result<String> {
    crate::cloud_file::require_local(path)?;
    let mut file = File::open(path)?;
    let mut buf = vec![0u8; 1024 * 1024];
    match algo {
        HashAlgorithm::Blake3 => {
            let mut hasher = blake3::Hasher::new();
            loop {
                let n = file.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                hasher.update(&buf[..n]);
            }
            Ok(hasher.finalize().to_hex().to_string())
        }
        HashAlgorithm::Xxh3 => {
            let mut hasher = xxhash_rust::xxh3::Xxh3::new();
            loop {
                let n = file.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                hasher.update(&buf[..n]);
            }
            Ok(format!("{:016x}", hasher.digest()))
        }
        HashAlgorithm::Crc32 => {
            let mut hasher = crc32fast::Hasher::new();
            loop {
                let n = file.read(&mut buf)?;
                if n == 0 {
                    break;
                }
                hasher.update(&buf[..n]);
            }
            Ok(format!("{:08x}", hasher.finalize()))
        }
    }
}

/// 首尾各 PREHASH_SIZE 字节的预哈希（小文件则整文件）。
pub fn prehash_file(path: &Path, algo: HashAlgorithm) -> std::io::Result<String> {
    crate::cloud_file::require_local(path)?;
    let mut file = File::open(path)?;
    let len = file.metadata()?.len();
    let mut data = Vec::new();
    if len <= PREHASH_SIZE * 2 {
        file.read_to_end(&mut data)?;
    } else {
        let mut head = vec![0u8; PREHASH_SIZE as usize];
        file.read_exact(&mut head)?;
        data.extend_from_slice(&head);
        file.seek(SeekFrom::End(-(PREHASH_SIZE as i64)))?;
        let mut tail = vec![0u8; PREHASH_SIZE as usize];
        file.read_exact(&mut tail)?;
        data.extend_from_slice(&tail);
    }
    Ok(hash_bytes(&data, algo))
}

pub fn hash_bytes(data: &[u8], algo: HashAlgorithm) -> String {
    match algo {
        HashAlgorithm::Blake3 => blake3::hash(data).to_hex().to_string(),
        HashAlgorithm::Xxh3 => {
            let mut h = xxhash_rust::xxh3::Xxh3::new();
            h.update(data);
            format!("{:016x}", h.digest())
        }
        HashAlgorithm::Crc32 => format!("{:08x}", crc32fast::hash(data)),
    }
}

pub fn format_bytes(n: u64) -> String {
    humansize::format_size(n, humansize::BINARY)
}


pub fn extension_tokens(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| c.is_whitespace() || matches!(c, ';' | ',' | '；' | '，'))
        .map(|part| part.strip_prefix("*.").unwrap_or(part).trim_start_matches('.'))
        .filter(|part| !part.is_empty())
}

/// 扩展名关键字：image / video / music / text 展开为常见扩展名列表（小写、无点）。
pub fn expand_extension_tokens(tokens: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    for raw in tokens.iter().flat_map(|token| extension_tokens(token)) {
        let t = raw.to_ascii_lowercase();
        let expanded: &[&str] = match t.as_str() {
            "image" | "images" => &[
                "jpg", "jpeg", "png", "gif", "bmp", "webp", "tiff", "tif", "jxl", "heic", "heif",
                "avif", "raw", "cr2", "nef", "arw", "dng",
            ],
            "video" | "videos" => &[
                "mp4", "mkv", "avi", "mov", "wmv", "flv", "webm", "m4v", "mpg", "mpeg", "ts", "m2ts",
            ],
            "music" | "audio" => &[
                "mp3", "flac", "wav", "aac", "ogg", "m4a", "wma", "opus", "aiff", "ape",
            ],
            "text" | "docs" | "document" => &[
                "txt", "md", "rst", "csv", "tsv", "json", "xml", "html", "htm", "log", "ini", "cfg",
                "yaml", "yml", "toml",
            ],
            _ => {
                out.push(t);
                continue;
            }
        };
        for e in expanded {
            if !out.iter().any(|x| x == e) {
                out.push((*e).to_string());
            }
        }
    }
    out
}

/// 扩展名过滤：allowed 非空则必须命中；excluded 命中则排除。空扩展名文件在有 allowed 时排除。
pub fn extension_allowed(path: &std::path::Path, allowed: &[String], excluded: &[String]) -> bool {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    let excluded = expand_extension_tokens(excluded);
    let allowed = expand_extension_tokens(allowed);
    if !excluded.is_empty() && excluded.iter().any(|e| e == &ext) {
        return false;
    }
    if !allowed.is_empty() {
        return allowed.iter().any(|e| e == &ext);
    }
    true
}


/// 长路径中间省略（保留首尾）。界面目录提示请优先用 end_ellipsis，末尾目录名更易辨认。
pub fn middle_ellipsis(s: &str, max_chars: usize) -> String {
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= max_chars || max_chars < 8 {
        return s.to_string();
    }
    let keep = (max_chars - 3) / 2;
    let head: String = chars.iter().take(keep).collect();
    let tail: String = chars.iter().rev().take(max_chars - 3 - keep).collect::<String>().chars().rev().collect();
    format!("{head}...{tail}")
}

/// 长路径末尾优先省略：始终能看清最后一段目录名。
pub fn end_ellipsis(s: &str, max_chars: usize) -> String {
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= max_chars || max_chars < 5 {
        return s.to_string();
    }
    let tail: String = chars[chars.len() - (max_chars - 1)..].iter().collect();
    format!("…{tail}")
}

#[cfg(test)]
mod path_ellipsis_tests {
    use super::{end_ellipsis, middle_ellipsis};
    #[test]
    fn short_unchanged() {
        assert_eq!(middle_ellipsis("abc", 20), "abc");
        assert_eq!(end_ellipsis("abc", 20), "abc");
    }
    #[test]
    fn long_omits_middle() {
        let s = "/very/long/path/to/some/deep/folder/name";
        let out = middle_ellipsis(s, 24);
        assert!(out.contains("..."), "{out}");
        assert!(out.starts_with("/very"), "{out}");
        assert!(out.ends_with("name"), "{out}");
        assert!(out.chars().count() <= 24, "{out}");
    }
    #[test]
    fn end_keeps_leaf() {
        let s = r"C:\Users\Example\AppData\Local\Temp\dupclean";
        let out = end_ellipsis(s, 28);
        assert!(out.starts_with("…"), "{out}");
        assert!(out.ends_with("dupclean"), "{out}");
        assert!(out.chars().count() <= 28, "{out}");
    }
}


/// Windows DirEntry::metadata uses the directory record without opening a file.
pub struct ScanEntry {
    pub path: PathBuf,
    pub metadata: std::fs::Metadata,
    pub depth: usize,
}

impl ScanEntry {
    pub fn path(&self) -> &Path { &self.path }
    pub fn file_type(&self) -> std::fs::FileType { self.metadata.file_type() }

    pub fn modified(&self) -> u64 {
        self.metadata.modified().ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_secs())
    }

    pub fn local(&self) -> bool {
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            !crate::cloud_file::recall_required(self.metadata.file_attributes())
        }
        #[cfg(not(windows))]
        crate::cloud_file::is_local(&self.path)
    }

    /// Whether it is safe to `read_dir` this directory using attributes we
    /// already have. Only hits `FindFirstFileW` when the entry is a reparse
    /// point (junction / symlink), so ordinary folders skip the extra syscall.
    pub fn should_descend(&self) -> bool {
        if !self.metadata.is_dir() || !self.local() {
            return false;
        }
        #[cfg(windows)]
        {
            use std::os::windows::fs::MetadataExt;
            const REPARSE_POINT: u32 = 0x400;
            if self.metadata.file_attributes() & REPARSE_POINT != 0 {
                return crate::cloud_file::is_local(&self.path);
            }
            true
        }
        #[cfg(not(windows))]
        {
            true
        }
    }
}

/// Read one directory's immediate children (files and dirs) without descending.
/// Uses DirEntry metadata; skips online-only placeholders via `ScanEntry::local`.
pub(crate) fn read_immediate_entries(
    dir: &Path,
    depth: usize,
    control: &ScanControl,
    mut include: impl FnMut(&ScanEntry) -> bool,
) -> Vec<ScanEntry> {
    let mut out = Vec::new();
    let rd = match std::fs::read_dir(dir) {
        Ok(rd) => rd,
        Err(err) => {
            control.error_log().push_path_err(dir, &err);
            return out;
        }
    };
    for next in rd {
        control.wait_if_paused();
        if control.is_stop_requested() {
            break;
        }
        let entry = match next {
            Ok(e) => e,
            Err(err) => {
                control.error_log().push_path_err(dir, &err);
                continue;
            }
        };
        let metadata = match entry.metadata() {
            Ok(m) => m,
            Err(err) => {
                control.error_log().push_path_err(&entry.path(), &err);
                continue;
            }
        };
        let scan = ScanEntry {
            path: entry.path(),
            metadata,
            depth,
        };
        if !include(&scan) {
            continue;
        }
        out.push(scan);
    }
    out
}

/// Exclude placeholders before grouping or looking up IDs.
pub fn walk_entries<'a>(
    root: &'a Path,
    recursive: bool,
    control: &'a ScanControl,
) -> impl Iterator<Item = ScanEntry> + 'a {
    walk_filtered(root, recursive, control, 0, ScanEntry::local)
}

/// Check directories before read_dir (WalkDir's filter_entry runs after opening them).
/// Yield in preorder, including the root, for incremental space indexing.
pub(crate) fn walk_filtered<'a>(
    root: &'a Path,
    recursive: bool,
    control: &'a ScanControl,
    mut processed: u64,
    mut include: impl FnMut(&ScanEntry) -> bool + 'a,
) -> impl Iterator<Item = ScanEntry> + 'a {
    let mut first = true;
    let mut stack = Vec::<(PathBuf, std::fs::ReadDir)>::new();
    let mut last_report = Instant::now() - std::time::Duration::from_secs(1);
    let mut last = None;
    std::iter::from_fn(move || loop {
        control.wait_if_paused();
        if control.is_stop_requested() {
            return None;
        }
        let (path, metadata) = if first {
            first = false;
            if !crate::cloud_file::is_local(root) {
                return None;
            }
            (root.to_owned(), root.symlink_metadata())
        } else if let Some((parent, entries)) = stack.last_mut() {
            match entries.next() {
                Some(Ok(entry)) => (entry.path(), entry.metadata()),
                Some(Err(err)) => {
                    control.error_log().push_path_err(parent, &err);
                    continue;
                }
                None => {
                    stack.pop();
                    continue;
                }
            }
        } else {
            if last.is_some() {
                control.emit_progress("walk", last.take(), "遍历");
            }
            return None;
        };
        let metadata = match metadata {
            Ok(meta) => meta,
            Err(err) => {
                control.error_log().push_path_err(&path, &err);
                continue;
            }
        };
        let entry = ScanEntry { path, metadata, depth: stack.len() };
        if !include(&entry) {
            continue;
        }
        if (recursive || entry.depth == 0) && entry.should_descend() {
            match std::fs::read_dir(&entry.path) {
                Ok(entries) => stack.push((entry.path.clone(), entries)),
                Err(err) => control.error_log().push_path_err(&entry.path, &err),
            }
        }
        processed += 1;
        control.set_processed(processed);
        last = Some(entry.path.clone());
        if processed == 16 || last_report.elapsed().as_millis() >= 200 {
            last_report = Instant::now();
            control.emit_progress("walk", last.take(), "遍历");
        }
        return Some(entry);
    })
}
