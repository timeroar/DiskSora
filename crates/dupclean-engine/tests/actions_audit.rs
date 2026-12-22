//! 动作核对：回收站、Exif 副本、视频优化不覆盖、重命名、硬链接/符号链接。
use dupclean_engine::actions::*;
#[cfg(target_os = "linux")]
use dupclean_engine::model::{CleanDestination, CleanPlan};
#[cfg(target_os = "linux")]
use std::path::PathBuf;
use std::process::Command;

#[cfg(target_os = "linux")]
fn plan(paths: Vec<PathBuf>, d: CleanDestination) -> CleanPlan {
    CleanPlan {
        paths,
        destination: d,
        estimated_reclaimable: 0,
        will_empty_groups: vec![],
        preserve_structure: false,
        structure_base: None,
    }
}

#[cfg(target_os = "linux")]
fn in_trash(name: &str) -> bool {
    // freedesktop trash: $XDG_DATA_HOME/Trash/files
    let base = std::env::var("XDG_DATA_HOME").map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from(std::env::var("HOME").unwrap()).join(".local/share"));
    let files = base.join("Trash/files");
    std::fs::read_dir(files).map(|rd| rd.flatten().any(|e| e.file_name().to_string_lossy().starts_with(name))).unwrap_or(false)
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "uses the real freedesktop trash"]
fn recycle_bin_default() {
    let tmp = tempfile::tempdir().unwrap();
    let f = tmp.path().join("audit_trash_me_2ac1.txt");
    std::fs::write(&f, b"trash").unwrap();
    let rep = execute_clean(&plan(vec![f.clone()], CleanDestination::RecycleBin)).unwrap();
    println!("TRASH ok={:?} failed={:?} exists_after={} in_trash={}", rep.ok.len(), rep.failed, f.exists(), in_trash("audit_trash_me_2ac1"));
}

#[test]
#[ignore = "requires Python with Pillow"]
fn exif_copy() {
    let tmp = tempfile::tempdir().unwrap();
    let f = tmp.path().join("photo.jpg");
    let st = Command::new("python3").arg("-c").arg(format!(r#"
from PIL import Image
ex = Image.Exif(); ex[0x010F] = 'AuditCam'; ex[0x0110] = 'ModelY'
Image.new('RGB', (64, 48), (10, 120, 200)).save(r'{}', exif=ex.tobytes())
"#, f.display())).status().unwrap();
    assert!(st.success());
    let before = std::fs::read(&f).unwrap();
    let has_before = before.windows(8).any(|w| w == b"AuditCam");
    let out = strip_exif_to_copy(&f).unwrap();
    let after = std::fs::read(&f).unwrap();
    let copy = std::fs::read(&out).unwrap();
    let has_copy = copy.windows(8).any(|w| w == b"AuditCam");
    println!("EXIF out={} orig_has_exif={} orig_unchanged={} copy_has_exif={}", out.display(), has_before, before == after, has_copy);
}

#[test]
#[ignore = "requires ffmpeg"]
fn video_optimize_no_overwrite() {
    dupclean_engine::init_czkawka_paths();
    let tmp = tempfile::tempdir().unwrap();
    let f = tmp.path().join("h264.mp4");
    let st = Command::new("ffmpeg").args(["-hide_banner","-loglevel","error","-y","-f","lavfi","-i","testsrc=size=640x480:rate=25:duration=4","-c:v","libx264","-b:v","4000k","-pix_fmt","yuv420p", f.to_str().unwrap()]).status().unwrap();
    assert!(st.success());
    let before = std::fs::read(&f).unwrap();
    let res = dupclean_engine::tools::czkawka_bridge::fix_video_optimize(&[tmp.path().to_path_buf()], &Default::default());
    let files: Vec<String> = std::fs::read_dir(tmp.path()).unwrap().flatten().map(|e| format!("{} ({} B)", e.file_name().to_string_lossy(), e.metadata().unwrap().len())).collect();
    println!("VIDEO res={:?} orig_unchanged={} files={:?}", res, std::fs::read(&f).unwrap() == before, files);
}

#[test]
#[cfg(unix)]
fn rename_and_links() {
    let tmp = tempfile::tempdir().unwrap();
    let a = tmp.path().join("Photo.JPG");
    std::fs::write(&a, b"x").unwrap();
    let renamed = rename_to_suggested(&a, "Photo.jpg").unwrap();
    println!("RENAME -> {} exists={}", renamed.display(), renamed.exists());

    let keep = tmp.path().join("keep.bin");
    let o1 = tmp.path().join("dup1.bin");
    let o2 = tmp.path().join("dup2.bin");
    for p in [&keep, &o1, &o2] { std::fs::write(p, b"identical-data").unwrap(); }
    let rep = replace_duplicates_with_hardlinks(&keep, &[o1.clone()]);
    use std::os::unix::fs::MetadataExt;
    let same_inode = std::fs::metadata(&keep).unwrap().ino() == std::fs::metadata(&o1).map(|m| m.ino()).unwrap_or(0);
    println!("HARDLINK ok={} failed={:?} same_inode={}", rep.ok.len(), rep.failed, same_inode);
    let rep = replace_duplicates_with_symlinks(&keep, &[o2.clone()]);
    let is_link = std::fs::symlink_metadata(&o2).map(|m| m.file_type().is_symlink()).unwrap_or(false);
    let target_ok = std::fs::read(&o2).map(|d| d == b"identical-data").unwrap_or(false);
    println!("SYMLINK ok={} failed={:?} is_symlink={} resolves_same={}", rep.ok.len(), rep.failed, is_link, target_ok);
}
