#![cfg(unix)]
//! 独立核对 T1–T15 与共用能力：每个工具用能命中的样例调用实际 ScanRunner。
use disksora_engine::actions::*;
use disksora_engine::export::{export_csv, export_json, export_txt};
use disksora_engine::model::{CleanDestination, CleanPlan, ToolResult};
use disksora_engine::progress::ScanControl;
use disksora_engine::scan::{ScanRequest, ScanRunner, ToolKind};
use std::path::{Path, PathBuf};
use std::process::Command;

fn w(p: &Path, data: &[u8]) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, data).unwrap();
}

fn names(r: &ToolResult) -> Vec<String> {
    let mut v = Vec::new();
    match r {
        ToolResult::Duplicates { groups, .. } => {
            for g in groups {
                for f in &g.files {
                    v.push(f.path.file_name().unwrap().to_string_lossy().into_owned());
                }
            }
        }
        ToolResult::Flat { items, .. } => {
            for i in items {
                v.push(i.path.file_name().unwrap().to_string_lossy().into_owned());
            }
        }
        ToolResult::DiskUsage { .. } => {}
        ToolResult::Empty => {}
    }
    v.sort();
    v
}

fn run(kind: ToolKind, inc: &[&Path]) -> ToolResult {
    let mut req = ScanRequest::default();
    req.tool = kind;
    req.included = inc.iter().map(|p| p.to_path_buf()).collect();
    ScanRunner::run(req, ScanControl::new(), None).unwrap_or_else(|e| panic!("{kind:?}: {e}"))
}

fn ff(args: &[&str]) {
    let st = Command::new("ffmpeg").args(["-hide_banner", "-loglevel", "error", "-y"]).args(args).status().unwrap();
    assert!(st.success(), "ffmpeg failed {args:?}");
}

#[test]
#[ignore = "requires media fixtures in /tmp, ffmpeg and Python with Pillow"]
fn audit_all_tools() {
    disksora_engine::init_czkawka_paths();
    let tmp = tempfile::tempdir().unwrap();
    let r = tmp.path();
    let mut report: Vec<String> = Vec::new();
    let mut log = |s: String| { println!("{s}"); report.push(s); };

    // T1 duplicates
    let t1 = r.join("t1");
    w(&t1.join("a/one.txt"), b"same-content-payload-0001");
    w(&t1.join("b/two.txt"), b"same-content-payload-0001");
    w(&t1.join("c/three.txt"), b"same-content-payload-0001");
    w(&t1.join("same_size_diff.txt"), b"other-content-payload-999");
    let res = run(ToolKind::Duplicates, &[&t1]);
    let groups = match &res { ToolResult::Duplicates { groups, .. } => groups.clone(), _ => panic!() };
    log(format!("T1 groups={} files={:?}", groups.len(), names(&res)));
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].files.len(), 3);

    // T2 empty folders
    let t2 = r.join("t2");
    std::fs::create_dir_all(t2.join("empty_a")).unwrap();
    std::fs::create_dir_all(t2.join("nested/inner")).unwrap();
    w(&t2.join("full/f.txt"), b"x");
    let res = run(ToolKind::EmptyFolders, &[&t2]);
    log(format!("T2 {:?}", names(&res)));

    // T3 big files
    let t3 = r.join("t3");
    w(&t3.join("small.bin"), &vec![1; 100]);
    w(&t3.join("mid.bin"), &vec![1; 5000]);
    w(&t3.join("big.bin"), &vec![1; 50000]);
    w(&t3.join("zero.bin"), b"");
    let mut req = ScanRequest::default();
    req.tool = ToolKind::BigFiles;
    req.included = vec![t3.clone()];
    req.big_count = 2;
    let res = ScanRunner::run(req, ScanControl::new(), None).unwrap();
    log(format!("T3 top2 {:?}", names(&res)));

    // T4 empty files
    let t4 = r.join("t4");
    w(&t4.join("empty.txt"), b"");
    w(&t4.join("notempty.txt"), b"abc");
    let res = run(ToolKind::EmptyFiles, &[&t4]);
    log(format!("T4 {:?}", names(&res)));

    // T5 temporary
    let t5 = r.join("t5");
    for n in ["a.tmp", "b.bak", "Thumbs.db", "c.part", "keep.txt"] {
        w(&t5.join(n), b"data");
    }
    let res = run(ToolKind::Temporary, &[&t5]);
    log(format!("T5 {:?}", names(&res)));

    // T6 similar images
    let t6 = r.join("t6");
    std::fs::create_dir_all(&t6).unwrap();
    let seed = PathBuf::from("/tmp/disksora-similar-seed");
    if seed.join("sea_a.png").exists() {
        for n in ["sea_a.png", "sea_b.png", "sea_c.png"] {
            std::fs::copy(seed.join(n), t6.join(n)).unwrap();
        }
    }
    // a clearly different image
    let mut other = image::RgbImage::new(640, 480);
    for (x, y, p) in other.enumerate_pixels_mut() {
        *p = image::Rgb([((x / 40) % 2 * 255) as u8, ((y / 40) % 2 * 255) as u8, 0]);
    }
    other.save(t6.join("checker.png")).unwrap();
    let res = run(ToolKind::SimilarImages, &[&t6]);
    log(format!("T6 {:?}", names(&res)));

    // T7 similar videos
    let t7 = r.join("t7");
    std::fs::create_dir_all(&t7).unwrap();
    ff(&["-f", "lavfi", "-i", "testsrc=size=320x240:rate=25:duration=6", "-c:v", "libx264", "-pix_fmt", "yuv420p", t7.join("v1.mp4").to_str().unwrap()]);
    std::fs::copy(t7.join("v1.mp4"), t7.join("v2_copy.mp4")).unwrap();
    ff(&["-i", t7.join("v1.mp4").to_str().unwrap(), "-vf", "scale=240:180", "-c:v", "libx264", "-pix_fmt", "yuv420p", t7.join("v3_small.mp4").to_str().unwrap()]);
    ff(&["-f", "lavfi", "-i", "smptebars=size=320x240:rate=25:duration=6", "-c:v", "libx264", "-pix_fmt", "yuv420p", t7.join("other.mp4").to_str().unwrap()]);
    let res = run(ToolKind::SimilarVideos, &[&t7]);
    log(format!("T7 {:?}", names(&res)));

    // T8 same music
    let t8 = r.join("t8");
    std::fs::create_dir_all(&t8).unwrap();
    for (n, title, artist) in [("m1.mp3", "Song A", "Artist X"), ("m2.mp3", "Song A", "Artist X"), ("m3.mp3", "Other", "Someone")] {
        ff(&["-f", "lavfi", "-i", "sine=frequency=440:duration=4", "-metadata", &format!("title={title}"), "-metadata", &format!("artist={artist}"), t8.join(n).to_str().unwrap()]);
    }
    let res = run(ToolKind::SameMusic, &[&t8]);
    log(format!("T8 {:?}", names(&res)));

    // T9 invalid symlinks
    let t9 = r.join("t9");
    w(&t9.join("real.txt"), b"ok");
    std::os::unix::fs::symlink(t9.join("missing.txt"), t9.join("dangling")).unwrap();
    std::os::unix::fs::symlink(t9.join("real.txt"), t9.join("valid")).unwrap();
    let res = run(ToolKind::InvalidSymlinks, &[&t9]);
    log(format!("T9 {:?}", names(&res)));

    // T10 broken files
    let t10 = r.join("t10");
    w(&t10.join("broken.png"), b"\x89PNG\r\n\x1a\nGARBAGEGARBAGE");
    w(&t10.join("broken.pdf"), b"%PDF-1.4\nnot really a pdf");
    image::RgbImage::from_pixel(32, 32, image::Rgb([1, 2, 3])).save(t10.join("good.png")).unwrap();
    let res = run(ToolKind::BrokenFiles, &[&t10]);
    log(format!("T10 {:?}", names(&res)));

    // T11 bad extensions
    let t11 = r.join("t11");
    std::fs::create_dir_all(&t11).unwrap();
    image::RgbImage::from_pixel(32, 32, image::Rgb([200, 2, 3])).save(t11.join("real.png")).unwrap();
    std::fs::copy(t11.join("real.png"), t11.join("png_named.jpg")).unwrap();
    w(&t11.join("text.txt"), b"hello world");
    let res = run(ToolKind::BadExtensions, &[&t11]);
    if let ToolResult::Flat { items, .. } = &res {
        for i in items { log(format!("T11 item {} -> {:?} ({})", i.path.file_name().unwrap().to_string_lossy(), i.suggested_name, i.extra)); }
    }
    log(format!("T11 {:?}", names(&res)));

    // T12 bad names
    let t12 = r.join("t12");
    w(&t12.join("Photo.JPG"), b"x");
    w(&t12.join(" lead.txt"), b"x");
    w(&t12.join("a??b.txt"), b"x");
    w(&t12.join("fine.txt"), b"x");
    let res = run(ToolKind::BadNames, &[&t12]);
    if let ToolResult::Flat { items, .. } = &res {
        for i in items { log(format!("T12 item {:?} -> {:?} ({})", i.path.file_name().unwrap(), i.suggested_name, i.extra)); }
    }
    log(format!("T12 {:?}", names(&res)));

    // T13 exif
    let t13 = r.join("t13");
    std::fs::create_dir_all(&t13).unwrap();
    // build JPEG with EXIF via Pillow
    let st = Command::new("python3").arg("-c").arg(format!(r#"
from PIL import Image
im = Image.new('RGB', (64, 48), (10, 120, 200))
ex = Image.Exif(); ex[0x010F] = 'AuditCam'; ex[0x0110] = 'ModelY'; ex[0x0131] = 'AuditSoft'
im.save(r'{}', exif=ex.tobytes())
Image.new('RGB', (64, 48), (10, 120, 200)).save(r'{}')
"#, t13.join("with_exif.jpg").display(), t13.join("no_exif.jpg").display())).status().unwrap();
    assert!(st.success());
    let res = run(ToolKind::ExifRemover, &[&t13]);
    log(format!("T13 {:?}", names(&res)));

    // T14 video optimizer (h264 is not in the efficient list)
    let t14 = r.join("t14");
    std::fs::create_dir_all(&t14).unwrap();
    ff(&["-f", "lavfi", "-i", "testsrc=size=320x240:rate=25:duration=3", "-c:v", "libx264", "-pix_fmt", "yuv420p", t14.join("h264.mp4").to_str().unwrap()]);
    let res = run(ToolKind::VideoOptimizer, &[&t14]);
    log(format!("T14 {:?}", names(&res)));

    // T15 disk usage
    let t15 = r.join("t15");
    w(&t15.join("a/big.bin"), &vec![1; 8192]);
    w(&t15.join("b/sub/small.bin"), &vec![2; 1024]);
    w(&t15.join("b/med.bin"), &vec![3; 4096]);
    let res = run(ToolKind::DiskUsage, &[&t15]);
    if let ToolResult::DiskUsage { root, .. } = &res {
        let sum = disksora_engine::tools::disk_usage::sum_logical(root);
        log(format!("T15 logical={} children={} sum_children={}", root.logical_size, root.children.len(), sum));
    }

    std::fs::write("/tmp/disksora-audit-report.txt", report.join("\n")).unwrap();
}
