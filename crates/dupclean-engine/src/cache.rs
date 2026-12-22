//! 自研扫描结果/哈希缓存（与上游 Krokiet 缓存文件名隔离）
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct HashCache {
    pub version: u32,
    /// path -> (mtime_secs, size, hash)
    pub entries: HashMap<String, (u64, u64, String)>,
}

impl HashCache {
    pub const VERSION: u32 = 1;

    pub fn path_in(cache_dir: &Path) -> PathBuf {
        cache_dir.join("dupclean-hash-cache-v1.json")
    }

    pub fn load(cache_dir: &Path) -> Self {
        let p = Self::path_in(cache_dir);
        fs::read_to_string(p)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }

    pub fn save(&self, cache_dir: &Path) -> Result<()> {
        fs::create_dir_all(cache_dir)?;
        let p = Self::path_in(cache_dir);
        let tmp = p.with_extension("tmp");
        fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
        fs::rename(tmp, p)?;
        Ok(())
    }

    pub fn get(&self, path: &Path, size: u64, mtime: u64) -> Option<&str> {
        let key = path.display().to_string();
        self.entries.get(&key).and_then(|(m, s, h)| {
            if *m == mtime && *s == size {
                Some(h.as_str())
            } else {
                None
            }
        })
    }

    pub fn put(&mut self, path: &Path, size: u64, mtime: u64, hash: String) {
        self.version = Self::VERSION;
        self.entries
            .insert(path.display().to_string(), (mtime, size, hash));
    }

    pub fn clear_outdated(&mut self) -> usize {
        let before = self.entries.len();
        self.entries.retain(|k, _| Path::new(k).exists());
        before.saturating_sub(self.entries.len())
    }
}

pub fn file_mtime_secs(path: &Path) -> u64 {
    fs::metadata(path)
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// 缓存文件类别（用于设置页体积细项）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CacheCategory {
    Hash,
    SimilarImages,
    SimilarVideos,
    SameMusic,
    BrokenFiles,
    Exif,
    VideoOptimizer,
    Thumbnails,
    Other,
}

impl CacheCategory {
    pub fn i18n_key(self) -> &'static str {
        match self {
            Self::Hash => "cache.cat.hash",
            Self::SimilarImages => "cache.cat.similar_images",
            Self::SimilarVideos => "cache.cat.similar_videos",
            Self::SameMusic => "cache.cat.same_music",
            Self::BrokenFiles => "cache.cat.broken_files",
            Self::Exif => "cache.cat.exif",
            Self::VideoOptimizer => "cache.cat.video_optimizer",
            Self::Thumbnails => "cache.cat.thumbnails",
            Self::Other => "cache.cat.other",
        }
    }

    pub const ALL: &'static [CacheCategory] = &[
        Self::Hash,
        Self::SimilarImages,
        Self::SimilarVideos,
        Self::SameMusic,
        Self::BrokenFiles,
        Self::Exif,
        Self::VideoOptimizer,
        Self::Thumbnails,
        Self::Other,
    ];
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CacheCategoryStat {
    pub category: CacheCategory,
    pub files: usize,
    pub bytes: u64,
}

/// 根据相对缓存根的路径名粗分文件类别。
pub fn classify_cache_path(rel: &str) -> CacheCategory {
    let s = rel.replace('\\', "/").to_ascii_lowercase();
    let name = s.rsplit('/').next().unwrap_or(s.as_str());
    if name.contains("dupclean-hash") || name.contains("hash-cache") {
        return CacheCategory::Hash;
    }
    if s.contains("video_thumbnail") || s.contains("thumbnails") || name.contains("thumb") {
        return CacheCategory::Thumbnails;
    }
    if name.contains("similar_images") {
        return CacheCategory::SimilarImages;
    }
    if name.contains("similar_videos") {
        return CacheCategory::SimilarVideos;
    }
    if name.contains("same_music") {
        return CacheCategory::SameMusic;
    }
    if name.contains("broken") {
        return CacheCategory::BrokenFiles;
    }
    if name.contains("exif") {
        return CacheCategory::Exif;
    }
    if name.contains("video_transcode") || name.contains("video_optim") {
        return CacheCategory::VideoOptimizer;
    }
    CacheCategory::Other
}

/// 按类别统计缓存目录内文件数与字节数（只计普通文件）。
pub fn cache_category_stats(cache_dir: &Path) -> Vec<CacheCategoryStat> {
    let mut map: HashMap<CacheCategory, (usize, u64)> = HashMap::new();
    if !cache_dir.exists() {
        return Vec::new();
    }
    for e in walkdir::WalkDir::new(cache_dir)
        .follow_links(false)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        if !e.file_type().is_file() {
            continue;
        }
        let rel = e
            .path()
            .strip_prefix(cache_dir)
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_else(|_| e.file_name().to_string_lossy().to_string());
        let cat = classify_cache_path(&rel);
        let len = e.metadata().map(|m| m.len()).unwrap_or(0);
        let slot = map.entry(cat).or_insert((0, 0));
        slot.0 += 1;
        slot.1 += len;
    }
    let mut out: Vec<CacheCategoryStat> = CacheCategory::ALL
        .iter()
        .filter_map(|c| {
            map.get(c).map(|(n, b)| CacheCategoryStat {
                category: *c,
                files: *n,
                bytes: *b,
            })
        })
        .filter(|s| s.files > 0 || s.bytes > 0)
        .collect();
    // 稳定顺序按 ALL
    out.sort_by_key(|s| {
        CacheCategory::ALL
            .iter()
            .position(|c| *c == s.category)
            .unwrap_or(999)
    });
    out
}

pub fn cache_dir_totals(cache_dir: &Path) -> (usize, u64) {
    let stats = cache_category_stats(cache_dir);
    let files = stats.iter().map(|s| s.files).sum();
    let bytes = stats.iter().map(|s| s.bytes).sum();
    (files, bytes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn classify_and_stats_by_category() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        fs::write(root.join("dupclean-hash-cache-v1.json"), b"{}").unwrap();
        fs::write(root.join("cache_similar_images_16.bin"), vec![1u8; 10]).unwrap();
        fs::write(root.join("cache_similar_videos_120.bin"), vec![1u8; 20]).unwrap();
        fs::write(root.join("cache_same_music_tags_100.bin"), vec![1u8; 5]).unwrap();
        fs::write(root.join("cache_broken_files_120.bin"), vec![1u8; 7]).unwrap();
        fs::write(root.join("cache_exif_remover_100.bin"), vec![1u8; 3]).unwrap();
        fs::write(root.join("cache_video_transcode_110.bin"), vec![1u8; 9]).unwrap();
        fs::create_dir_all(root.join("video_thumbnails")).unwrap();
        fs::write(root.join("video_thumbnails/a.jpg"), vec![1u8; 4]).unwrap();
        fs::write(root.join("cleaning_timestamps.json"), b"[]").unwrap();

        assert_eq!(
            classify_cache_path("dupclean-hash-cache-v1.json"),
            CacheCategory::Hash
        );
        assert_eq!(
            classify_cache_path("cache_similar_images_16.bin"),
            CacheCategory::SimilarImages
        );
        assert_eq!(
            classify_cache_path("video_thumbnails/a.jpg"),
            CacheCategory::Thumbnails
        );

        let stats = cache_category_stats(root);
        let get = |c: CacheCategory| {
            stats
                .iter()
                .find(|s| s.category == c)
                .cloned()
                .unwrap_or(CacheCategoryStat {
                    category: c,
                    files: 0,
                    bytes: 0,
                })
        };
        assert_eq!(get(CacheCategory::Hash).files, 1);
        assert_eq!(get(CacheCategory::SimilarImages).bytes, 10);
        assert_eq!(get(CacheCategory::SimilarVideos).bytes, 20);
        assert_eq!(get(CacheCategory::Thumbnails).files, 1);
        assert_eq!(get(CacheCategory::Other).files, 1);
        let (n, b) = cache_dir_totals(root);
        assert_eq!(n, 9);
        assert_eq!(b, 2 + 10 + 20 + 5 + 7 + 3 + 9 + 4 + 2);
    }
}
