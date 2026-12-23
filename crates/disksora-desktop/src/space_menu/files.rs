//! Operations on a single, already resolved tree entry. The cleanup selection
//! and default destination of the results list are deliberately independent.
use super::*;
use anyhow::{Context, ensure};
use disksora_engine::cloud_file;
use std::fs;
use tempfile::NamedTempFile;
use zip::write::SimpleFileOptions;

pub(super) fn check(path: &Path) -> Result<fs::Metadata> {
    cloud_file::require_local(path).context(i18n::t("space.open_blocked"))?;
    let meta = path.symlink_metadata()?;
    ensure!(
        meta.is_dir() || meta.is_file(),
        "{}",
        i18n::t("space.open_blocked")
    );
    Ok(meta)
}

pub(super) fn protected(path: &Path, refs: &[PathBuf]) -> bool {
    fn normalize(p: &Path) -> PathBuf {
        let p = std::path::absolute(p).unwrap_or_else(|_| p.to_owned());
        #[cfg(windows)]
        let p = PathBuf::from(p.to_string_lossy().to_lowercase());
        p
    }
    let p = normalize(path);
    p.parent().is_none()
        || refs.iter().any(|r| {
            let r = normalize(r);
            p.starts_with(&r) || r.starts_with(&p)
        })
}

// A single component on both platforms. Reject Windows aliases, ADS and
// trailing-dot/space normalization even when testing a portable config on Linux.
pub(super) fn valid_name(s: &str) -> bool {
    let stem = s
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    !s.is_empty()
        && !s.ends_with(['.', ' '])
        && !s
            .chars()
            .any(|c| c.is_control() || r#"<>:"/\|?*"#.contains(c))
        && !matches!(
            stem.as_str(),
            "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
        )
        && !["COM", "LPT"].iter().any(|prefix| {
            stem.strip_prefix(prefix)
                .is_some_and(|n| n.len() == 1 && n.as_bytes()[0].is_ascii_digit())
        })
}

fn rename_new(src: &Path, dst: &Path) -> Result<()> {
    #[cfg(target_os = "linux")]
    {
        use rustix::fs::{CWD, RenameFlags, renameat_with};
        renameat_with(CWD, src, CWD, dst, RenameFlags::NOREPLACE)?;
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows::{Win32::Storage::FileSystem::MoveFileW, core::PCWSTR};
        let from: Vec<u16> = src.as_os_str().encode_wide().chain([0]).collect();
        let to: Vec<u16> = dst.as_os_str().encode_wide().chain([0]).collect();
        // MoveFileW (unlike std::fs::rename) never requests replace-existing.
        unsafe {
            MoveFileW(PCWSTR(from.as_ptr()), PCWSTR(to.as_ptr()))?;
        }
    }
    #[cfg(not(any(target_os = "linux", windows)))]
    {
        ensure!(!dst.try_exists()?, "{}", i18n::t("menu.exists"));
        fs::rename(src, dst)?;
    }
    Ok(())
}

pub(super) fn relocate(path: &Path, name: &str, folder: bool) -> Result<PathBuf> {
    ensure!(valid_name(name), "{}", i18n::t("menu.invalid"));
    check(path)?;
    let dst = path.parent().context("root")?.join(name);
    ensure!(!dst.try_exists()?, "{}", i18n::t("menu.exists"));
    if !folder {
        rename_new(path, &dst)?;
        return Ok(dst);
    }
    let child = dst.join(path.file_name().context("root")?);
    fs::create_dir(&dst)?;
    if let Err(e) = rename_new(path, &child) {
        // Roll back only our empty directory. Never remove anything recursive.
        let _ = fs::remove_dir(&dst);
        return Err(e);
    }
    Ok(child)
}

pub(super) fn zip_name(path: &Path, directory: bool) -> String {
    let stem = if directory
        || path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("zip"))
    {
        path.file_name()
    } else {
        path.file_stem()
    };
    format!("{}.zip", stem.unwrap_or_default().to_string_lossy())
}

pub(super) fn archive(path: &Path) -> Result<PathBuf> {
    let parent = path.parent().context("root")?;
    let name = zip_name(path, check(path)?.is_dir());
    let dst = parent.join(name);
    ensure!(!dst.try_exists()?, "{}", i18n::t("menu.exists"));
    let mut tmp = NamedTempFile::new_in(parent)?;
    let mut writer = zip::ZipWriter::new(tmp.as_file_mut());
    // Inspect directory attributes *before* enumerating them. WalkDir can
    // already have entered a cloud directory by the time it yields the entry.
    let mut todo = vec![path.to_owned()];
    while let Some(entry) = todo.pop() {
        let meta = check(&entry)?;
        let rel = entry.strip_prefix(parent)?;
        let name = rel.to_str().context(i18n::t("menu.invalid"))?;
        #[cfg(unix)]
        ensure!(!name.contains('\\'), "{}", i18n::t("menu.invalid"));
        let name = name.replace('\\', "/");
        let options = SimpleFileOptions::default();
        if meta.is_dir() {
            writer.add_directory(name, options)?;
            for child in fs::read_dir(&entry)? {
                todo.push(child?.path());
            }
        } else {
            writer.start_file(
                name,
                options
                    .compression_method(zip::CompressionMethod::Deflated)
                    .large_file(meta.len() >= u32::MAX as u64),
            )?;
            cloud_file::require_local(&entry)?;
            io::copy(&mut fs::File::open(&entry)?, &mut writer)?;
        }
    }
    writer.finish()?.sync_all()?;
    tmp.persist_noclobber(&dst)?;
    Ok(dst)
}

pub(super) fn delete(
    items: &[(PathBuf, Target)],
    permanent: bool,
) -> Result<disksora_engine::actions::ActionReport> {
    let mut paths: Vec<PathBuf> = Vec::new();
    for (path, target) in items {
        let meta = check(path)?;
        ensure!(
            matches!(target, Target::Directory | Target::File)
                && meta.is_dir() == (*target == Target::Directory),
            "{}",
            t("menu.changed")
        );
        paths.push(path.clone());
    }
    paths.sort();
    let mut roots: Vec<PathBuf> = Vec::new();
    for path in paths {
        if !roots.last().is_some_and(|parent| path.starts_with(parent)) {
            roots.push(path);
        }
    }
    let plan = CleanPlan {
        paths: roots,
        destination: if permanent {
            CleanDestination::PermanentDelete
        } else {
            CleanDestination::RecycleBin
        },
        estimated_reclaimable: 0,
        will_empty_groups: vec![],
        preserve_structure: false,
        structure_base: None,
    };
    execute_clean(&plan)
}

#[derive(Default, Debug, serde::Deserialize, serde::Serialize)]
#[serde(default)]
pub(super) struct Saved {
    pub favorites: Vec<PathBuf>,
    pub shelf: Vec<PathBuf>,
}

impl Saved {
    pub fn read(dir: &Path) -> Result<Self> {
        match fs::read(dir.join("space-locations.json")) {
            Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e.into()),
        }
    }

    pub fn write(&self, dir: &Path) -> Result<()> {
        fs::create_dir_all(dir)?;
        let mut tmp = NamedTempFile::new_in(dir)?;
        serde_json::to_writer_pretty(&mut tmp, self)?;
        tmp.as_file().sync_all()?;
        tmp.persist(dir.join("space-locations.json"))?;
        Ok(())
    }

    pub fn list(&mut self, shelf: bool) -> &mut Vec<PathBuf> {
        if shelf {
            &mut self.shelf
        } else {
            &mut self.favorites
        }
    }

    pub fn add(&mut self, path: PathBuf, shelf: bool) {
        let list = self.list(shelf);
        list.retain(|p| *p != path);
        list.insert(0, path);
    }

    pub fn update(&mut self, src: &Path, dst: Option<&Path>) -> bool {
        let mut changed = false;
        for list in [&mut self.shelf, &mut self.favorites] {
            list.retain_mut(|p| {
                let Ok(rest) = p.strip_prefix(src) else {
                    return true;
                };
                changed = true;
                if let Some(base) = dst {
                    *p = if rest.as_os_str().is_empty() {
                        base.to_owned()
                    } else {
                        base.join(rest)
                    };
                    true
                } else {
                    false
                }
            });
        }
        changed
    }
}

pub(crate) fn send_copy(path: &Path, dir: &Path) -> Result<PathBuf> {
    ensure!(
        check(path)?.is_file() && check(dir)?.is_dir(),
        "{}",
        i18n::t("menu.failed")
    );
    let dst = dir.join(path.file_name().context("root")?);
    let mut tmp = NamedTempFile::new_in(dir)?;
    cloud_file::require_local(path)?;
    io::copy(&mut fs::File::open(path)?, &mut tmp)?;
    tmp.persist_noclobber(&dst)?;
    Ok(dst)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Read;

    #[test]
    fn move_and_rename_cannot_escape_or_overwrite() {
        let temp = tempfile::tempdir().unwrap();
        let src = temp.path().join("a");
        let dst = temp.path().join("b");
        fs::write(&src, b"source").unwrap();
        fs::write(&dst, b"other").unwrap();
        for invalid in [
            "", ".", "..", "../c", "a/b", "a\\b", "C:x", "nul.txt", "COM1", "test.", "x ", "test?",
            "a\0b",
        ] {
            assert!(!valid_name(invalid), "{invalid:?}");
        }
        assert!(relocate(&src, "b", false).is_err());
        assert!(relocate(&src, "b", true).is_err());
        assert!(rename_new(&src, &dst).is_err());
        let renamed = relocate(&src, "资料.md", false).unwrap();
        let moved = relocate(&renamed, "归档", true).unwrap();
        assert_eq!(moved, temp.path().join("归档/资料.md"));
        assert_eq!(fs::read(&moved).unwrap(), b"source");
        assert_eq!(fs::read(dst).unwrap(), b"other");
        assert!(!src.exists() && !renamed.exists());
    }

    #[test]
    fn archive_roundtrip_with_empty_directories_and_collision() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("v1.2");
        fs::create_dir_all(dir.join("子目录/空")).unwrap();
        fs::write(dir.join("子目录/原件.txt"), "12345").unwrap();
        let output = archive(&dir).unwrap();
        assert_eq!(output, temp.path().join("v1.2.zip"));
        assert!(archive(&dir).is_err());
        let mut archive = zip::ZipArchive::new(fs::File::open(output).unwrap()).unwrap();
        assert!(archive.by_name("v1.2/子目录/空/").unwrap().is_dir());
        let mut value = String::new();
        archive
            .by_name("v1.2/子目录/原件.txt")
            .unwrap()
            .read_to_string(&mut value)
            .unwrap();
        assert_eq!(value, "12345");
    }

    #[cfg(not(windows))]
    #[test]
    fn cloud_blocks_recursive_zip_send_move_and_deletion() {
        use disksora_engine::cloud_file::simulate_online;
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("dir");
        fs::create_dir(&dir).unwrap();
        let child = dir.join("cloud.txt");
        fs::write(&child, "stub").unwrap();
        for blocked in [&child, &dir] {
            simulate_online(blocked, true);
            assert!(archive(&dir).is_err());
            assert_eq!(fs::read_dir(temp.path()).unwrap().count(), 1);
            assert!(relocate(blocked, "new", false).is_err());
            assert!(delete(&[(blocked.to_path_buf(), Target::File)], true).is_err());
            assert!(send_copy(blocked, temp.path()).is_err());
            simulate_online(blocked, false);
        }
        assert_eq!(fs::read(&child).unwrap(), b"stub");
        let dst = send_copy(&child, temp.path()).unwrap();
        assert!(send_copy(&child, temp.path()).is_err());
        assert_eq!(fs::read(dst).unwrap(), b"stub");
    }

    #[test]
    fn permanent_batch_checks_types_before_deleting_and_skips_nested_paths() {
        let tmp = tempfile::tempdir().unwrap();
        let folder = tmp.path().join("folder");
        fs::create_dir(&folder).unwrap();
        let file = folder.join("file");
        let other = tmp.path().join("other");
        for path in [&file, &other] {
            fs::write(path, b"test").unwrap();
        }
        assert!(
            delete(
                &[
                    (file.clone(), Target::File),
                    (other.clone(), Target::Directory)
                ],
                true
            )
            .is_err()
        );
        assert!(file.exists() && other.exists());
        let report = delete(
            &[
                (file.clone(), Target::File),
                (other.clone(), Target::File),
                (folder.clone(), Target::Directory),
            ],
            true,
        )
        .unwrap();
        assert_eq!(report.ok.len(), 2);
        assert!(report.failed.is_empty() && !folder.exists() && !other.exists());
    }
    #[test]
    fn persistent_lists_are_independent_and_follow_parent_moves() {
        let dir = tempfile::tempdir().unwrap();
        let mut list = Saved::default();
        let a = dir.path().join("folder");
        let b = dir.path().join("other");
        list.add(a.join("child"), true);
        list.add(a.join("child"), true);
        list.add(a.clone(), false);
        list.write(dir.path()).unwrap();
        let mut saved = Saved::read(dir.path()).unwrap();
        assert_eq!(saved.favorites, [a.clone()]);
        assert_eq!(saved.shelf, [a.join("child")]);
        assert!(saved.update(&a, Some(&b)));
        assert_eq!(saved.favorites, [b.clone()]);
        assert_eq!(saved.shelf, [b.join("child")]);
        saved.update(&b, None);
        assert!(saved.favorites.is_empty() && saved.shelf.is_empty());
        assert!(protected(&a.join("x"), std::slice::from_ref(&a)));
        assert!(protected(&a, &[a.join("x")]));
        assert!(!protected(&a, std::slice::from_ref(&b)));
    }
}
