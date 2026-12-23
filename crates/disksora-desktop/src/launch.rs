use super::*;
use std::path::Path;
pub fn parse_paths(text: &str) -> Vec<PathBuf> {
    let mut quoted = false;
    text.split(|ch| {
        if ch == '"' {
            quoted = !quoted;
        }
        !quoted && matches!(ch, ';' | '\n' | '\r')
    })
    .map(str::trim)
    .filter(|s| !s.is_empty())
    .map(
        |s| match s.strip_prefix('"').and_then(|s| s.strip_suffix('"')) {
            Some(s) => PathBuf::from(s.replace("\"\"", "\"")),
            None => PathBuf::from(s),
        },
    )
    .filter(|p| !p.as_os_str().is_empty())
    .collect()
}

fn prepare_demo_fixtures(root: &Path) {
    let dup = root.join("dups");
    let imgs = root.join("images");
    let disk = root.join("disk");
    std::fs::create_dir_all(&dup).unwrap();
    std::fs::create_dir_all(&imgs).unwrap();
    std::fs::create_dir_all(disk.join("a")).unwrap();
    std::fs::create_dir_all(disk.join("b/sub")).unwrap();
    std::fs::write(dup.join("one.txt"), b"duplicate-payload-demo-001-xxxxxxxx").unwrap();
    std::fs::write(dup.join("two.txt"), b"duplicate-payload-demo-001-xxxxxxxx").unwrap();
    std::fs::write(
        dup.join("three.txt"),
        b"duplicate-payload-demo-001-xxxxxxxx",
    )
    .unwrap();
    std::fs::write(dup.join("other.txt"), b"different-content-xyz").unwrap();
    // Prefer large similar seed images so czkawka_core can find a real group
    let seed = PathBuf::from("/tmp/disksora-similar-seed");
    if seed.join("sea_a.png").is_file() {
        let _ = std::fs::copy(seed.join("sea_a.png"), imgs.join("sea_a.png"));
        let _ = std::fs::copy(seed.join("sea_b.png"), imgs.join("sea_b.png"));
        let _ = std::fs::copy(seed.join("sea_c.png"), imgs.join("sea_c.png"));
    } else {
        // fallback generate via image crate: large near-identical RGB
        let mut img = image::RgbImage::new(640, 480);
        for (x, y, p) in img.enumerate_pixels_mut() {
            *p = image::Rgb([
                40u8.wrapping_add((x / 3) as u8)
                    .wrapping_add((y % 40) as u8),
                (100 + (y / 4) as u8),
                (180u8).wrapping_add((x % 50) as u8),
            ]);
        }
        img.save(imgs.join("sea_a.png")).unwrap();
        for (x, y, p) in img.enumerate_pixels_mut() {
            if x > 50 && x < 80 && y > 50 && y < 80 {
                p.0[0] = p.0[0].saturating_add(3);
            }
        }
        img.save(imgs.join("sea_b.png")).unwrap();
        let img2 = image::imageops::resize(&img, 560, 420, image::imageops::FilterType::Triangle);
        img2.save(imgs.join("sea_c.png")).unwrap();
    }
    std::fs::create_dir_all(disk.join("a")).unwrap();
    std::fs::create_dir_all(disk.join("b/sub")).unwrap();
    std::fs::create_dir_all(disk.join("docs")).unwrap();
    std::fs::create_dir_all(disk.join("media")).unwrap();
    std::fs::create_dir_all(disk.join("code")).unwrap();
    if flag("--ui-tree-test") {
        std::fs::write(
            disk.join("RustRover2026.2-项目索引与缓存-WorkspaceStorage-2026-12-23.backup"),
            [1u8; 128],
        )
        .unwrap();
    }
    std::fs::write(disk.join("a/big.bin"), vec![1u8; 8192 * 40]).unwrap();
    std::fs::write(disk.join("b/sub/small.bin"), vec![2u8; 1024 * 20]).unwrap();
    std::fs::write(disk.join("b/med.bin"), vec![3u8; 4096 * 20]).unwrap();
    std::fs::write(disk.join("docs/report.pdf"), vec![4u8; 4096 * 10]).unwrap();
    std::fs::write(disk.join("media/song.mp3"), vec![5u8; 4096 * 15]).unwrap();
    std::fs::write(disk.join("code/main.rs"), b"fn main() {}\n").unwrap();
    // 1x1 PNG without extension — for content-detect demos
    let png: &[u8] = &[
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90,
        0x77, 0x53, 0xDE, 0x00, 0x00, 0x00, 0x0C, 0x49, 0x44, 0x41, 0x54, 0x08, 0xD7, 0x63, 0xF8,
        0xCF, 0xC0, 0x00, 0x00, 0x00, 0x03, 0x00, 0x01, 0x00, 0x05, 0xFE, 0xD4, 0xEF, 0x00, 0x00,
        0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ];
    std::fs::write(disk.join("media/pic.png"), png).unwrap();
    std::fs::write(disk.join("mystery"), png).unwrap();
    // —— 其它工具结果页样本（只造文件，不改扫描判定）——
    // 空文件 / 空文件夹 / 临时文件 / 大文件已有 big.bin
    std::fs::write(disk.join("empty_zero.txt"), b"").unwrap();
    std::fs::create_dir_all(disk.join("empty_dir")).unwrap();
    std::fs::write(disk.join("notes.tmp"), b"temp-demo").unwrap();
    std::fs::write(disk.join("cache.temp"), b"temp-demo-2").unwrap();
    // 错误扩展名：内容是 PNG，扩展名却是 .txt
    std::fs::write(disk.join("fake_image.txt"), png).unwrap();
    // 不良文件名
    let bad_name = if cfg!(windows) {
        "bad  name.txt"
    } else {
        "bad name?.txt"
    };
    std::fs::write(disk.join(bad_name), b"bad-name").unwrap();
    std::fs::write(disk.join("trailing_space.txt "), b"space").unwrap();
    // 损坏文件：截断 PNG
    std::fs::write(disk.join("broken.png"), &png[..40]).unwrap();
    // 无效符号链接
    #[cfg(unix)]
    let _ = std::os::unix::fs::symlink("/tmp/disksora-demo/no-such-target", disk.join("dead_link"));
    #[cfg(windows)]
    let _ = std::os::windows::fs::symlink_file(
        r"C:\disksora-demo\no-such-target",
        disk.join("dead_link"),
    );
    // 相同音乐 / 相似视频 / Exif / 视频优化：放入可被工具识别的真实样本（不改判定）
    let seed = PathBuf::from("/tmp/disksora-media-seed");
    let music = root.join("music");
    std::fs::create_dir_all(&music).unwrap();
    let vids = root.join("videos");
    std::fs::create_dir_all(&vids).unwrap();
    let exif = root.join("exif");
    std::fs::create_dir_all(&exif).unwrap();
    let copy_or = |src: &str, dst: &std::path::Path, fallback: &[u8]| {
        let s = seed.join(src);
        if s.is_file() {
            let _ = std::fs::copy(&s, dst);
        } else {
            let _ = std::fs::write(dst, fallback);
        }
    };
    copy_or(
        "track_a.mp3",
        &music.join("track_a.mp3"),
        &vec![5u8; 4096 * 8],
    );
    copy_or(
        "track_b.mp3",
        &music.join("track_b.mp3"),
        &vec![5u8; 4096 * 8],
    );
    copy_or(
        "clip_a.mp4",
        &vids.join("clip_a.mp4"),
        b"ftypisomfake-video-demo-aaaa",
    );
    copy_or(
        "clip_b.mp4",
        &vids.join("clip_b.mp4"),
        b"ftypisomfake-video-demo-bbbb",
    );
    copy_or("photo_exif.jpg", &exif.join("photo_exif.jpg"), b"");
}

impl Desktop {
    pub fn demo(&mut self, name: &str, cx: &mut Context<Self>) {
        let Ok(tmp) = tempfile::tempdir() else { return };
        prepare_demo_fixtures(tmp.path());
        let (tool, folder) = match name {
            "overview" | "duplicates" | "confirm" => (ToolKind::Duplicates, "dups"),
            "similar" => (ToolKind::SimilarImages, "images"),
            "disk" => (ToolKind::DiskUsage, "disk"),
            #[cfg(debug_assertions)]
            "temporary" => (ToolKind::Temporary, "disk"),
            _ => return,
        };
        if tool == ToolKind::SimilarImages {
            self.preset.similar_images.max_difference = 20
        }
        self.page = Page::Scan(tool);
        self.preset.included = vec![tmp.path().join(folder)];
        self.demo_dir = Some(tmp);
        if name == "overview" {
            self.page = Page::Overview;
            self.last_tool = tool;
            self.config.recent_paths = ["dups", "images", "disk"]
                .map(|name| self.preset.included[0].with_file_name(name))
                .into();
            self.config.recent_scan_times = vec![];
        } else {
            self.start(cx)
        }
    }
    pub fn after_scan(&mut self, cx: &mut Context<Self>) {
        if !self.cli_pending {
            return;
        }
        self.cli_pending = false;
        if let Some(path) = arg("--ui-zoom=")
            && let Some(d) = &mut self.disk
            && let Some(id) = d.tree.subtree(d.root, &d.tree.path(d.root).join(path))
        {
            d.focus(id);
        }
        if flag("--ui-export") {
            self.export_to(Some(self.config.config_dir().join("exports")), cx)
        }
        if arg("--demo=").as_deref() == Some("confirm") {
            self.clean(disksora_engine::CleanDestination::RecycleBin, cx)
        }
        self.pending_context = flag("--ui-ctx");
    }
}
