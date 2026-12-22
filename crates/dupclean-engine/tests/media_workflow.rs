//! Media integration checks. Run with FFmpeg and FFprobe on PATH.
use dupclean_engine::model::ToolResult;
use dupclean_engine::progress::ScanControl;
use dupclean_engine::scan::{ScanRequest, ScanRunner, ToolKind};
use dupclean_engine::tools::czkawka_bridge::{fix_exif_selected, optimize_video_file};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

fn scan(tool: ToolKind, dir: &Path) -> Vec<PathBuf> {
    dupclean_engine::init_czkawka_paths();
    let req = ScanRequest {
        tool,
        included: vec![dir.to_owned()],
        ..Default::default()
    };
    let paths: Vec<PathBuf> = match ScanRunner::run(req, ScanControl::new(), None).unwrap() {
        ToolResult::Duplicates { groups, .. } => groups
            .into_iter()
            .flat_map(|g| g.files)
            .map(|f| f.path)
            .collect(),
        ToolResult::Flat { items, .. } => items.into_iter().map(|f| f.path).collect(),
        _ => panic!("unexpected {tool:?} result"),
    };
    paths
        .into_iter()
        .map(|p| p.canonicalize().unwrap())
        .collect()
}

fn generate(args: &[&str], output: &Path) {
    assert!(Command::new("ffmpeg")
        .args(["-v", "error", "-nostdin", "-f", "lavfi", "-i"])
        .args(args)
        .arg(output)
        .status()
        .unwrap()
        .success());
}

#[test]
#[ignore = "requires ffmpeg and ffprobe"]
fn video_selection_and_conflicts() {
    let d = tempfile::tempdir().unwrap();
    let a = d.path().join("clip one.mp4");
    let b = d.path().join("clip two.mp4");
    generate(
        &[
            "testsrc2=size=320x240:rate=25:duration=8",
            "-c:v",
            "libx264",
            "-crf",
            "15",
        ],
        &a,
    );
    fs::copy(&a, &b).unwrap();
    let similar = scan(ToolKind::SimilarVideos, d.path());
    assert!(
        similar.contains(&a.canonicalize().unwrap())
            && similar.contains(&b.canonicalize().unwrap()),
        "{similar:?}"
    );
    assert!(scan(ToolKind::VideoOptimizer, d.path()).contains(&a.canonicalize().unwrap()));
    let original = fs::read(&a).unwrap();
    let opts = dupclean_engine::tools::options::VideoOptimizerOptions {
        codec: "h264".into(),
        overwrite: false,
        fail_if_not_smaller: false,
        ..Default::default()
    };
    let output = optimize_video_file(&a, &opts).unwrap();
    assert!(output.metadata().unwrap().len() > 0);
    assert!(!b.with_extension("czkawka_optimized.mp4").exists());
    assert_eq!(fs::read(&a).unwrap(), original);
    assert_eq!(fs::read(&b).unwrap(), original);
    assert!(optimize_video_file(&a, &opts).is_err());
}

#[test]
#[ignore = "requires ffmpeg"]
fn music_matches_tags() {
    let d = tempfile::tempdir().unwrap();
    for (name, title) in [
        ("a.mp3", "title=Test"),
        ("b.mp3", "title=Test"),
        ("c.mp3", "title=Different"),
    ] {
        generate(
            &[
                "sine=frequency=440:duration=6",
                "-metadata",
                title,
                "-metadata",
                "artist=Band",
            ],
            &d.path().join(name),
        );
    }
    let hits = scan(ToolKind::SameMusic, d.path());
    assert_eq!(hits.len(), 2, "{hits:?}");
    assert!(!hits.iter().any(|p| p.ends_with("c.mp3")));
}

#[test]
fn image_and_exif_copy() {
    use image::{codecs::jpeg::JpegEncoder, ImageEncoder};
    let d = tempfile::tempdir().unwrap();
    let a = d.path().join("a.jpg");
    let b = d.path().join("b.jpg");
    let image = image::RgbImage::from_fn(640, 480, |x, y| {
        image::Rgb([(x * y) as u8, (x + y) as u8, (x / 8) as u8])
    });
    let mut encoder = JpegEncoder::new(fs::File::create(&a).unwrap());
    encoder
        .set_exif_metadata(b"II*\0\x08\0\0\0\x01\0\x0f\x01\x02\0\x04\0\0\0ABC\0\0\0\0\0".to_vec())
        .unwrap();
    encoder.encode_image(&image).unwrap();
    drop(encoder);
    fs::copy(&a, &b).unwrap();
    assert_eq!(scan(ToolKind::SimilarImages, d.path()).len(), 2);
    assert!(scan(ToolKind::ExifRemover, d.path()).contains(&a.canonicalize().unwrap()));
    let original = fs::read(&a).unwrap();
    let old = d.path().join("a.cleaned_exif.jpg");
    fs::write(&old, b"keep").unwrap();
    let rep = fix_exif_selected(&[a.clone(), d.path().join("missing.jpg")], false);
    assert_eq!((rep.ok.len(), rep.failed.len()), (1, 1));
    assert_eq!(fs::read(old).unwrap(), b"keep");
    assert_eq!(fs::read(a).unwrap(), original);
    assert!(!fs::read(&rep.new_paths[0].1)
        .unwrap()
        .windows(6)
        .any(|w| w == b"Exif\0\0"));
}

#[test]
#[ignore = "requires ffmpeg and ffprobe"]
fn crop_black_bars_creates_a_separate_video() {
    dupclean_engine::init_czkawka_paths();
    let dir = tempfile::tempdir().unwrap();
    let video = dir.path().join("padded.mp4");
    generate(
        &[
            "testsrc2=size=320x180:rate=25:duration=8",
            "-vf",
            "pad=320:300:0:60:black",
            "-c:v",
            "libx264",
        ],
        &video,
    );
    let original = fs::read(&video).unwrap();
    let mut req = ScanRequest {
        tool: ToolKind::VideoOptimizer,
        included: vec![dir.path().to_owned()],
        ..Default::default()
    };
    req.video_optimizer.crop_mode = true;
    let opts = req.video_optimizer.clone();
    let ToolResult::Flat { items, .. } = ScanRunner::run(req, ScanControl::new(), None).unwrap()
    else {
        panic!()
    };
    assert_eq!(items.len(), 1);
    let out = optimize_video_file(&video, &opts).unwrap();
    assert_eq!(fs::read(&video).unwrap(), original);
    let probe = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=height",
            "-of",
            "csv=p=0",
        ])
        .arg(out)
        .output()
        .unwrap();
    let height = String::from_utf8(probe.stdout)
        .unwrap()
        .trim()
        .parse::<u32>()
        .unwrap();
    assert!((170..200).contains(&height), "height {height}");
}
