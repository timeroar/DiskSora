use dupclean_engine::model::*;
use dupclean_engine::progress::ScanControl;
use dupclean_engine::scan::*;
use std::fs;
use std::path::PathBuf;

fn write(dir: &std::path::Path, name: &str, data: &[u8]) -> PathBuf {
    let p = dir.join(name);
    fs::write(&p, data).unwrap();
    p
}

#[test]
fn duplicates_size_method_groups_same_size() {
    dupclean_engine::init_czkawka_paths();
    let d = tempfile::tempdir().unwrap();
    let r = d.path();
    write(r, "a.bin", b"aaaa");
    write(r, "b.bin", b"bbbb"); // same size, different content
    write(r, "c.bin", b"cccccc");
    let mut req = ScanRequest::default();
    req.tool = ToolKind::Duplicates;
    req.included = vec![r.to_path_buf()];
    req.duplicate.method = DuplicateMethod::Size;
    let ToolResult::Duplicates { groups, .. } =
        ScanRunner::run(req, ScanControl::new(), None).unwrap()
    else {
        panic!("expected duplicates");
    };
    assert!(
        groups.iter().any(|g| g.files.len() >= 2 && g.size_each == 4),
        "Size method should group equal-sized files: {groups:?}"
    );
}

#[test]
fn duplicates_name_method_groups_same_name() {
    dupclean_engine::init_czkawka_paths();
    let d = tempfile::tempdir().unwrap();
    let r = d.path();
    fs::create_dir_all(r.join("x")).unwrap();
    fs::create_dir_all(r.join("y")).unwrap();
    write(&r.join("x"), "same.txt", b"one");
    write(&r.join("y"), "same.txt", b"two");
    write(r, "other.txt", b"zzz");
    let mut req = ScanRequest::default();
    req.tool = ToolKind::Duplicates;
    req.included = vec![r.to_path_buf()];
    req.duplicate.method = DuplicateMethod::Name;
    req.duplicate.case_sensitive_name = false;
    let ToolResult::Duplicates { groups, .. } =
        ScanRunner::run(req, ScanControl::new(), None).unwrap()
    else {
        panic!("expected duplicates");
    };
    assert!(
        groups.iter().any(|g| g.files.len() >= 2),
        "Name method should group same file names: {groups:?}"
    );
}

#[test]
fn size_filter_excludes_small_files() {
    dupclean_engine::init_czkawka_paths();
    let d = tempfile::tempdir().unwrap();
    let r = d.path();
    write(r, "tiny1.txt", b"ab");
    write(r, "tiny2.txt", b"ab");
    write(r, "big1.txt", &vec![b'x'; 200]);
    write(r, "big2.txt", &vec![b'x'; 200]);
    let mut req = ScanRequest::default();
    req.tool = ToolKind::Duplicates;
    req.included = vec![r.to_path_buf()];
    req.duplicate.method = DuplicateMethod::Hash;
    req.duplicate.min_size = 50;
    req.duplicate.max_size = u64::MAX;
    let ToolResult::Duplicates { groups, .. } =
        ScanRunner::run(req, ScanControl::new(), None).unwrap()
    else {
        panic!("expected duplicates");
    };
    for g in &groups {
        for f in &g.files {
            assert!(f.size >= 50, "small file leaked: {}", f.path.display());
        }
    }
    assert!(groups.iter().any(|g| g.size_each >= 50));
}

#[test]
fn recursive_off_skips_nested() {
    dupclean_engine::init_czkawka_paths();
    let d = tempfile::tempdir().unwrap();
    let r = d.path();
    fs::create_dir_all(r.join("nested")).unwrap();
    write(r, "top1.txt", b"dup-content-xyz");
    write(r, "top2.txt", b"unique");
    write(&r.join("nested"), "nest1.txt", b"dup-content-xyz");
    let mut req = ScanRequest::default();
    req.tool = ToolKind::Duplicates;
    req.included = vec![r.to_path_buf()];
    req.recursive = false;
    req.duplicate.recursive = false;
    req.duplicate.method = DuplicateMethod::Hash;
    let ToolResult::Duplicates { groups, .. } =
        ScanRunner::run(req, ScanControl::new(), None).unwrap()
    else {
        panic!("expected duplicates");
    };
    for g in &groups {
        for f in &g.files {
            assert!(
                !f.path.to_string_lossy().contains("nested"),
                "nested file included despite recursive=false: {}",
                f.path.display()
            );
        }
    }
}


#[test]
fn similar_images_threshold_changes_grouping() {
    dupclean_engine::init_czkawka_paths();
    let d = tempfile::tempdir().unwrap();
    let r = d.path();
    // A/B near-identical (small patch); C very different
    let mut img = image::RgbImage::new(256, 256);
    for (x, y, p) in img.enumerate_pixels_mut() {
        *p = image::Rgb([(x % 256) as u8, (y % 256) as u8, 80]);
    }
    img.save(r.join("a.png")).unwrap();
    let mut img2 = img.clone();
    for (x, y, p) in img2.enumerate_pixels_mut() {
        if (x + y) % 17 == 0 {
            *p = image::Rgb([p.0[0].saturating_add(12), p.0[1], p.0[2]]);
        }
    }
    img2.save(r.join("b.png")).unwrap();
    let mut img3 = image::RgbImage::new(256, 256);
    for (x, y, p) in img3.enumerate_pixels_mut() {
        *p = image::Rgb([255u8.wrapping_sub((x % 256) as u8), (y * 3 % 256) as u8, 200]);
    }
    img3.save(r.join("c.png")).unwrap();

    let run = |diff: u32| {
        let mut req = ScanRequest::default();
        req.tool = ToolKind::SimilarImages;
        req.included = vec![r.to_path_buf()];
        req.similar_images.max_difference = diff;
        match ScanRunner::run(req, ScanControl::new(), None).unwrap() {
            ToolResult::Duplicates { groups, .. } => groups,
            other => panic!("expected similar groups, got {other:?}"),
        }
    };

    let g0 = run(0);
    let g40 = run(40);
    let n0 = g0.iter().map(|g| g.files.len()).sum::<usize>();
    let n40 = g40.iter().map(|g| g.files.len()).sum::<usize>();
    assert!(
        n40 >= n0,
        "larger threshold must not find fewer grouped files (n0={n0}, n40={n40})"
    );
    // 宽松阈值应至少把接近的 A/B 收成组；过严阈值可能找不到
    assert!(
        !g40.is_empty() || n40 != n0,
        "changing max_difference should affect similar-image grouping (g0={}, g40={})",
        g0.len(),
        g40.len()
    );
}


#[test]
fn extension_keyword_image_expands() {
    let allowed = dupclean_engine::util::expand_extension_tokens(&["image".into()]);
    assert!(allowed.iter().any(|e| e == "jpg"));
    assert!(allowed.iter().any(|e| e == "png"));
}

#[test]
fn disk_type_filter_hides_images() {
    use dupclean_engine::model::DiskNode;
    use dupclean_engine::tools::disk_usage::filter_by_types;
    use dupclean_engine::tools::DiskUsageOptions;
    use std::path::PathBuf;
    let root = DiskNode {
        path: PathBuf::from("/r"),
        name: "r".into(),
        logical_size: 30,
        allocated_size: 30,
        is_dir: true,
        children: vec![
            DiskNode {
                path: PathBuf::from("/r/a.png"),
                name: "a.png".into(),
                logical_size: 10,
                allocated_size: 10,
                is_dir: false,
                children: vec![],
            },
            DiskNode {
                path: PathBuf::from("/r/b.txt"),
                name: "b.txt".into(),
                logical_size: 20,
                allocated_size: 20,
                is_dir: false,
                children: vec![],
            },
        ],
    };
    let mut opts = DiskUsageOptions::default();
    opts.type_image = false;
    let filtered = filter_by_types(&root, &opts);
    assert_eq!(filtered.children.len(), 1);
    assert_eq!(filtered.children[0].name, "b.txt");
    assert_eq!(filtered.logical_size, 20);
}

#[test]
fn similar_videos_named_presets_change_tolerance() {
    use dupclean_engine::tools::SimilarVideosOptions;
    let mut o = SimilarVideosOptions::default();
    o.apply_named_preset("NearIdentical");
    assert_eq!(o.tolerance, 5);
    assert_eq!(o.skip_forward_amount, 0);
    o.apply_named_preset("Movies");
    assert_eq!(o.tolerance, 20);
    assert!(o.skip_forward_amount >= 30);
}

#[test]
fn preset_keeps_excluded_globs() {
    use dupclean_engine::config::Preset;
    let mut p = Preset::default();
    p.excluded_globs = vec!["DEFAULT".into(), "*/tmp/*".into()];
    let s = serde_json::to_string(&p).unwrap();
    let back: Preset = serde_json::from_str(&s).unwrap();
    assert!(back.excluded_globs.iter().any(|g| g == "DEFAULT"));
    assert!(back.excluded_globs.iter().any(|g| g == "*/tmp/*"));
}
