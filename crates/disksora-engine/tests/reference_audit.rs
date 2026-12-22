use disksora_engine::model::*;
use disksora_engine::scan::*;
use disksora_engine::progress::ScanControl;
use std::fs;
use std::sync::Once;
static INIT: Once = Once::new();
fn init() { INIT.call_once(|| { disksora_engine::init_czkawka_paths(); }); }
#[test]
fn reference_paths() {
    let d = tempfile::tempdir().unwrap();
    let r = d.path();
    fs::create_dir_all(r.join("inc")).unwrap();
    fs::create_dir_all(r.join("ref")).unwrap();
    fs::write(r.join("inc/a.txt"), b"same-content-123").unwrap();
    fs::write(r.join("ref/b.txt"), b"same-content-123").unwrap();
    fs::write(r.join("ref/b2.txt"), b"same-content-123").unwrap();
    let mut req = ScanRequest::default();
    req.tool = ToolKind::Duplicates;
    req.included = vec![r.join("inc")];
    req.reference = vec![r.join("ref")];
    req.duplicate.reference_paths = req.reference.clone();
    let res = ScanRunner::run(req.clone(), ScanControl::new(), None).unwrap();
    if let ToolResult::Duplicates { groups, .. } = res {
        for g in &groups { for f in &g.files { println!("REF dup {} ref={} keep={}", f.path.display(), f.is_reference, f.suggested_keep); } }
        println!("REF dup groups={}", groups.len());
    }
}

#[test]
fn reference_similar_images() {
    init();
    let d = tempfile::tempdir().unwrap();
    let r = d.path();
    fs::create_dir_all(r.join("inc")).unwrap();
    fs::create_dir_all(r.join("ref")).unwrap();
    let img = image::RgbImage::from_fn(128, 128, |x,y| image::Rgb([x as u8, y as u8, (x*y) as u8]));
    for path in ["inc/sea_a.png", "inc/sea_b.png", "ref/sea_c.png"] {
        img.save(r.join(path)).unwrap();
    }
    let mut req = ScanRequest::default();
    req.tool = ToolKind::SimilarImages;
    req.included = vec![r.to_path_buf()];
    let res = ScanRunner::run(req.clone(), ScanControl::new(), None).unwrap();
    if let ToolResult::Duplicates { groups, .. } = res {
        println!("REF sim baseline groups={}", groups.len());
        for g in &groups { for f in &g.files { println!("REF simbase {}", f.path.strip_prefix(r).unwrap_or(&f.path).display()); } }
    }
    req.included = vec![r.join("inc")];
    req.reference = vec![r.join("ref")];
    let res = ScanRunner::run(req, ScanControl::new(), None).unwrap();
    if let ToolResult::Duplicates { groups, .. } = res {
        for g in &groups { for f in &g.files { println!("REF sim {} ref={} keep={}", f.path.strip_prefix(r).unwrap_or(&f.path).display(), f.is_reference, f.suggested_keep); } }
        println!("REF sim groups={}", groups.len());
    }
}

fn ff(args: &[&str]) {
    let st = std::process::Command::new("ffmpeg").args(["-hide_banner", "-loglevel", "error", "-y"]).args(args).status().unwrap();
    assert!(st.success());
}

#[test]
#[ignore = "requires ffmpeg and ffprobe"]
fn reference_similar_videos_and_music() {
    init();
    let d = tempfile::tempdir().unwrap();
    let r = d.path();
    fs::create_dir_all(r.join("v/inc")).unwrap();
    fs::create_dir_all(r.join("v/ref")).unwrap();
    ff(&["-f", "lavfi", "-i", "testsrc=size=320x240:rate=25:duration=6", "-c:v", "libx264", "-pix_fmt", "yuv420p", r.join("v/inc/v1.mp4").to_str().unwrap()]);
    fs::copy(r.join("v/inc/v1.mp4"), r.join("v/ref/v2.mp4")).unwrap();
    let mut req = ScanRequest::default();
    req.tool = ToolKind::SimilarVideos;
    req.included = vec![r.join("v")];
    if let ToolResult::Flat { items, .. } = ScanRunner::run(req.clone(), ScanControl::new(), None).unwrap() {
        println!("REF vid baseline items={}", items.len());
    }
    req.included = vec![r.join("v/inc")];
    req.reference = vec![r.join("v/ref")];
    if let ToolResult::Flat { items, .. } = ScanRunner::run(req, ScanControl::new(), None).unwrap() {
        for i in &items { println!("REF vid {} ref={}", i.path.strip_prefix(r).unwrap().display(), i.is_reference); }
        println!("REF vid items={}", items.len());
    }

    fs::create_dir_all(r.join("m/inc")).unwrap();
    fs::create_dir_all(r.join("m/ref")).unwrap();
    ff(&["-f", "lavfi", "-i", "sine=frequency=440:duration=4", "-metadata", "title=Song A", "-metadata", "artist=Artist X", r.join("m/inc/m1.mp3").to_str().unwrap()]);
    fs::copy(r.join("m/inc/m1.mp3"), r.join("m/ref/m2.mp3")).unwrap();
    let mut req = ScanRequest::default();
    req.tool = ToolKind::SameMusic;
    req.included = vec![r.join("m")];
    if let ToolResult::Flat { items, .. } = ScanRunner::run(req.clone(), ScanControl::new(), None).unwrap() {
        println!("REF mus baseline items={}", items.len());
    }
    req.included = vec![r.join("m/inc")];
    req.reference = vec![r.join("m/ref")];
    if let ToolResult::Flat { items, .. } = ScanRunner::run(req, ScanControl::new(), None).unwrap() {
        for i in &items { println!("REF mus {} ref={}", i.path.strip_prefix(r).unwrap().display(), i.is_reference); }
        println!("REF mus items={}", items.len());
    }
}
