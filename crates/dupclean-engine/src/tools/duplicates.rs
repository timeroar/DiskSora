use serde::{Deserialize, Serialize};
use crate::hardlink::hardlink_id;
use crate::model::{DuplicateGroup, DuplicateMethod, FileItem, HashAlgorithm};
use crate::live_publish::LiveDupPublisher;
use crate::progress::ScanControl;
use crate::reclaim::finalize_group;
use crate::util::{file_modified_unix, file_size, hash_file, prehash_file};
use anyhow::Result;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DuplicateOptions {
    pub method: DuplicateMethod,
    pub hash_algo: HashAlgorithm,
    pub hide_hard_links: bool,
    pub min_size: u64,
    pub max_size: u64,
    pub recursive: bool,
    pub reference_paths: Vec<PathBuf>,
    pub excluded_paths: Vec<PathBuf>,
    pub excluded_globs: Vec<String>,
    pub case_sensitive_name: bool,
}

impl Default for DuplicateOptions {
    fn default() -> Self {
        Self {
            method: DuplicateMethod::Hash,
            hash_algo: HashAlgorithm::Blake3,
            hide_hard_links: true,
            min_size: 1,
            max_size: u64::MAX,
            recursive: true,
            reference_paths: vec![],
            excluded_paths: vec![],
            excluded_globs: vec![],
            case_sensitive_name: false,
        }
    }
}

fn is_under(path: &Path, roots: &[PathBuf]) -> bool {
    roots.iter().any(|r| path.starts_with(r))
}

fn is_excluded(path: &Path, excluded: &[PathBuf]) -> bool {
    excluded.iter().any(|e| path.starts_with(e) || path == e)
}

fn collect_files(
    roots: &[PathBuf],
    opts: &DuplicateOptions,
    control: &ScanControl,
) -> (Vec<(PathBuf, u64)>, bool) {
    let mut files = Vec::new();
    let mut incomplete = false;
    let mut all_roots = roots.to_vec();
    all_roots.extend(opts.reference_paths.clone());

    'outer: for root in &all_roots {
        for entry in crate::util::walk_entries(root, opts.recursive, control) {
            if control.is_stop_requested() {
                incomplete = true;
                break 'outer;
            }
            if !entry.file_type().is_file() {
                continue;
            }
            let path = entry.path().to_path_buf();
            if is_excluded(&path, &opts.excluded_paths) {
                continue;
            }
            // 复用目录枚举已有的大小，避免每个路径再 metadata 一次
            let size = entry.metadata.len();
            if size < opts.min_size || size > opts.max_size {
                continue;
            }
            files.push((path, size));
        }
    }
    (files, incomplete || control.is_stop_requested())
}

pub fn find_duplicates(
    roots: &[PathBuf],
    opts: &DuplicateOptions,
    control: &ScanControl,
) -> Result<(Vec<DuplicateGroup>, bool)> {
    let (files, mut incomplete) = collect_files(roots, opts, control);
    if files.is_empty() {
        return Ok((vec![], incomplete));
    }

    match opts.method {
        DuplicateMethod::Size => Ok((group_by_size(&files, opts, control, &mut incomplete)?, incomplete)),
        DuplicateMethod::Name => Ok((group_by_name(&files, opts, false, control, &mut incomplete)?, incomplete)),
        DuplicateMethod::SizeAndName => Ok((group_by_name(&files, opts, true, control, &mut incomplete)?, incomplete)),
        DuplicateMethod::Hash => Ok((group_by_hash(&files, opts, control, &mut incomplete)?, incomplete)),
    }
}

fn to_item(path: &Path, opts: &DuplicateOptions, hash: Option<String>) -> FileItem {
    FileItem {
        path: path.to_path_buf(),
        size: file_size(path),
        modified: file_modified_unix(path),
        hash,
        hardlink_id: hardlink_id(path),
        is_reference: is_under(path, &opts.reference_paths),
        suggested_keep: false,
    }
}

fn group_by_size(
    files: &[(PathBuf, u64)],
    opts: &DuplicateOptions,
    control: &ScanControl,
    incomplete: &mut bool,
) -> Result<Vec<DuplicateGroup>> {
    let mut map: HashMap<u64, Vec<PathBuf>> = HashMap::new();
    let mut prog = StageProgress::new("comparing", files.len(), control);
    for (p, size) in files {
        control.wait_if_paused();
        if control.is_stop_requested() {
            *incomplete = true;
            break;
        }
        map.entry(*size).or_default().push(p.clone());
        prog.tick(control, p);
    }
    let mut groups = Vec::new();
    let mut live = LiveDupPublisher::new();
    for (_size, paths) in map {
        if paths.len() < 2 {
            continue;
        }
        let items: Vec<_> = paths.iter().map(|p| to_item(p, opts, None)).collect();
        let items = filter_hardlinks(items, opts.hide_hard_links);
        if items.len() < 2 {
            continue;
        }
        groups.push(finalize_group(items));
        live.note(control, &groups);
    }
    Ok(groups)
}

fn group_by_name(
    files: &[(PathBuf, u64)],
    opts: &DuplicateOptions,
    with_size: bool,
    control: &ScanControl,
    incomplete: &mut bool,
) -> Result<Vec<DuplicateGroup>> {
    let mut map: HashMap<String, Vec<PathBuf>> = HashMap::new();
    let mut prog = StageProgress::new("comparing", files.len(), control);
    for (p, size) in files {
        control.wait_if_paused();
        if control.is_stop_requested() {
            *incomplete = true;
            break;
        }
        let raw = p
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        let name = if opts.case_sensitive_name {
            raw
        } else {
            raw.to_lowercase()
        };
        let key = if with_size {
            format!("{size}:{name}")
        } else {
            name
        };
        map.entry(key).or_default().push(p.clone());
        prog.tick(control, p);
    }
    let mut groups = Vec::new();
    let mut live = LiveDupPublisher::new();
    for (_k, paths) in map {
        if paths.len() < 2 {
            continue;
        }
        let items: Vec<_> = paths.iter().map(|p| to_item(p, opts, None)).collect();
        let items = filter_hardlinks(items, opts.hide_hard_links);
        if items.len() < 2 {
            continue;
        }
        groups.push(finalize_group(items));
        live.note(control, &groups);
    }
    Ok(groups)
}

fn group_by_hash(
    files: &[(PathBuf, u64)],
    opts: &DuplicateOptions,
    control: &ScanControl,
    incomplete: &mut bool,
) -> Result<Vec<DuplicateGroup>> {
    let mut by_size: HashMap<u64, Vec<PathBuf>> = HashMap::new();
    // 遍历结束后按已记录的大小归组，并继续报告进度，避免界面停在最后一个遍历路径上像卡死
    let mut prog = StageProgress::new("grouping", files.len(), control);
    for (p, size) in files {
        control.wait_if_paused();
        if control.is_stop_requested() {
            *incomplete = true;
            return Ok(Vec::new());
        }
        by_size.entry(*size).or_default().push(p.clone());
        prog.tick(control, p);
    }

    let mut by_prehash: HashMap<(u64, String), Vec<PathBuf>> = HashMap::new();
    let total = by_size.values().filter(|v| v.len() > 1).map(Vec::len).sum();
    let mut prog = StageProgress::new("prehashing", total, control);
    for (size, paths) in by_size {
        if paths.len() < 2 {
            continue;
        }
        for p in paths {
            control.wait_if_paused();
            if control.is_stop_requested() {
                *incomplete = true;
                // 初筛仅比较了部分内容，不能作为可清理的重复项。
                return Ok(Vec::new());
            }
            prog.begin(control, &p);
            let digest = prehash_file(&p, opts.hash_algo);
            prog.tick(control, &p);
            let ph = match digest {
                Ok(h) => h,
                Err(err) => {
                    control.error_log().push_path_err(&p, &err);
                    continue;
                }
            };
            by_prehash.entry((size, ph)).or_default().push(p);
        }
    }

    let mut by_hash: HashMap<(u64, String), Vec<PathBuf>> = HashMap::new();
    let mut live = LiveDupPublisher::new();
    let total = by_prehash.values().filter(|v| v.len() > 1).map(Vec::len).sum();
    let mut prog = StageProgress::new("hashing", total, control);
    let mut last_live = std::time::Instant::now() - std::time::Duration::from_secs(1);
    for ((size, _), paths) in by_prehash {
        if paths.len() < 2 {
            continue;
        }
        for p in paths {
            control.wait_if_paused();
            if control.is_stop_requested() {
                *incomplete = true;
                return Ok(finalize_hash_groups(by_hash, opts));
            }
            prog.begin(control, &p);
            let digest = hash_file(&p, opts.hash_algo);
            prog.tick(control, &p);
            let h = match digest {
                Ok(h) => h,
                Err(err) => {
                    control.error_log().push_path_err(&p, &err);
                    continue;
                }
            };
            let key = (size, h);
            by_hash.entry(key.clone()).or_default().push(p);
            if by_hash.get(&key).map(|v| v.len()).unwrap_or(0) >= 2
                && last_live.elapsed() >= std::time::Duration::from_millis(400)
            {
                // 节流发布，避免每次命中都 clone 整张哈希表
                let groups = finalize_hash_groups(by_hash.clone(), opts);
                live.note(control, &groups);
                last_live = std::time::Instant::now();
            }
        }
    }

    Ok(finalize_hash_groups(by_hash, opts))
}

fn finalize_hash_groups(
    map: HashMap<(u64, String), Vec<PathBuf>>,
    opts: &DuplicateOptions,
) -> Vec<DuplicateGroup> {
    let mut groups = Vec::new();
    for ((_size, hash), paths) in map {
        if paths.len() < 2 {
            continue;
        }
        let items: Vec<_> = paths
            .iter()
            .map(|p| to_item(p, opts, Some(hash.clone())))
            .collect();
        let items = filter_hardlinks(items, opts.hide_hard_links);
        if items.len() < 2 {
            continue;
        }
        groups.push(finalize_group(items));
    }
    groups
}

fn filter_hardlinks(items: Vec<FileItem>, hide: bool) -> Vec<FileItem> {
    if !hide {
        return items;
    }
    use std::collections::HashSet;
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for it in items {
        if let Some(id) = it.hardlink_id {
            if !seen.insert(id) {
                continue;
            }
        }
        out.push(it);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::disk_usage::{scan_disk_usage, sum_logical};
    use crate::tools::empty_files::{find_empty_files, EmptyFileOptions};
    use std::fs;
    use std::io::Write;

    fn write_file(dir: &Path, name: &str, data: &[u8]) -> PathBuf {
        let p = dir.join(name);
        let mut f = fs::File::create(&p).unwrap();
        f.write_all(data).unwrap();
        p
    }

    #[test]
    fn same_content_is_duplicate() {
        let dir = tempfile::tempdir().unwrap();
        write_file(dir.path(), "a.txt", b"hello-dup-content");
        write_file(dir.path(), "b.txt", b"hello-dup-content");
        let control = ScanControl::new();
        let (groups, incomplete) =
            find_duplicates(&[dir.path().to_path_buf()], &DuplicateOptions::default(), &control)
                .unwrap();
        assert!(!incomplete);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].files.len(), 2);
        assert!(groups[0].reclaimable > 0);
        let keep_count = groups[0].files.iter().filter(|f| f.suggested_keep).count();
        assert_eq!(keep_count, 1);
    }

    #[test]
    fn same_size_different_content_not_duplicate() {
        let dir = tempfile::tempdir().unwrap();
        write_file(dir.path(), "a.txt", b"AAAAAAAA");
        write_file(dir.path(), "b.txt", b"BBBBBBBB");
        let control = ScanControl::new();
        let (groups, _) =
            find_duplicates(&[dir.path().to_path_buf()], &DuplicateOptions::default(), &control)
                .unwrap();
        assert!(groups.is_empty());
    }

    #[test]
    fn hardlink_not_counted_in_reclaimable() {
        let dir = tempfile::tempdir().unwrap();
        let a = write_file(dir.path(), "orig.bin", b"hardlink-payload-data");
        let b = dir.path().join("link.bin");
        fs::hard_link(&a, &b).expect("hardlink");
        // 再放一份真正副本，形成「可清理」组：orig/link 同 inode + copy 不同
        write_file(dir.path(), "copy.bin", b"hardlink-payload-data");

        let control = ScanControl::new();
        let mut opts = DuplicateOptions::default();
        opts.hide_hard_links = true; // 组内只留一个硬链接路径
        let (groups, _) =
            find_duplicates(&[dir.path().to_path_buf()], &opts, &control).unwrap();
        assert_eq!(groups.len(), 1);
        // hide 后应剩 2 条（一个硬链接代表 + copy），可释放 = 一份大小
        assert_eq!(groups[0].files.len(), 2);
        assert_eq!(groups[0].reclaimable, groups[0].size_each);

        // 不隐藏硬链接时：3 条路径，但可释放仍只算一份（同 hardlink_id 去重）
        opts.hide_hard_links = false;
        let (groups2, _) =
            find_duplicates(&[dir.path().to_path_buf()], &opts, &control).unwrap();
        assert_eq!(groups2.len(), 1);
        assert_eq!(groups2[0].files.len(), 3);
        assert_eq!(
            groups2[0].reclaimable, groups2[0].size_each,
            "硬链接多路径不得重复计入可释放空间"
        );
    }

    #[test]
    fn disk_usage_sums_children() {
        let dir = tempfile::tempdir().unwrap();
        let sub = dir.path().join("sub");
        fs::create_dir(&sub).unwrap();
        write_file(dir.path(), "root.txt", b"12345");
        write_file(&sub, "child.txt", b"abcdef");
        let control = ScanControl::new();
        let (node, incomplete) = scan_disk_usage(dir.path(), &control).unwrap();
        assert!(!incomplete);
        assert_eq!(sum_logical(&node), 5 + 6);
        assert_eq!(node.logical_size, 5 + 6);
    }

    #[test]
    fn empty_files_default_zero_bytes_only() {
        let dir = tempfile::tempdir().unwrap();
        write_file(dir.path(), "empty.txt", b"");
        write_file(dir.path(), "zeros.txt", &vec![0u8; 8]);
        write_file(dir.path(), "text.txt", b"hi");
        let control = ScanControl::new();
        let opts = EmptyFileOptions::default(); // all_zeros / nonprintable 默认关
        let (items, _) = find_empty_files(&[dir.path().to_path_buf()], &opts, &control).unwrap();
        assert_eq!(items.len(), 1);
        assert!(items[0].path.ends_with("empty.txt"));
    }

    #[test]
    fn cancel_marks_incomplete() {
        let dir = tempfile::tempdir().unwrap();
        for i in 0..50 {
            write_file(dir.path(), &format!("f{i}.txt"), format!("content-{i}-pad").as_bytes());
        }
        // 复制一批相同内容制造重复工作量
        for i in 0..50 {
            write_file(
                dir.path(),
                &format!("c{i}.txt"),
                format!("content-{i}-pad").as_bytes(),
            );
        }
        let control = ScanControl::new();
        control.request_stop();
        let (groups, incomplete) =
            find_duplicates(&[dir.path().to_path_buf()], &DuplicateOptions::default(), &control)
                .unwrap();
        assert!(incomplete, "停止后结果应标记不完整");
        let _ = groups;
    }
}

/// 后续阶段进度：计数始终累加，界面刷新按 200ms 节流，并带当前路径。
struct StageProgress {
    stage: &'static str,
    n: u64,
    total: u64,
    last: std::time::Instant,
}

impl StageProgress {
    fn new(stage: &'static str, total: usize, control: &ScanControl) -> Self {
        control.set_total(total as u64);
        control.set_processed(0);
        Self {
            total: total as u64,
            stage,
            n: 0,
            last: std::time::Instant::now() - std::time::Duration::from_secs(1),
        }
    }
    fn begin(&mut self, control: &ScanControl, path: &Path) {
        if self.last.elapsed().as_millis() >= 200 || self.n == 0 {
            self.last = std::time::Instant::now();
            control.emit_progress(self.stage, Some(path.to_path_buf()), "");
        }
    }
    fn tick(&mut self, control: &ScanControl, path: &Path) {
        self.n += 1;
        control.set_processed(self.n);
        if self.last.elapsed().as_millis() >= 200 || self.n == self.total {
            self.last = std::time::Instant::now();
            control.emit_progress(self.stage, Some(path.to_path_buf()), "");
        }
    }
}
