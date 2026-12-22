use dupclean_engine::cloud_file::recall_required;
use dupclean_engine::tools::space_tree::LiveSpace;
use dupclean_engine::{ScanControl, ScanRequest, ScanRunner, ToolKind, ToolResult};
use std::fs;

#[test]
fn recall_flags_are_independent_of_pinning_and_reparse_points() {
    for flag in [0x1000, 0x40000, 0x400000] {
        assert!(recall_required(flag));
        assert!(recall_required(flag | 0x400 | 0x80000));
    }
    assert!(!recall_required(0x400 | 0x80000));
    assert!(!recall_required(0x20));
}

#[test]
fn both_trees_publish_before_completion_and_exclude_subtrees() {
    let tmp = tempfile::tempdir().unwrap();
    // On Windows use a verbatim path so this walk test never opens the volume MFT.
    let canonical = tmp.path().canonicalize().unwrap();
    let base = canonical.as_path();
    let skip = base.join("skip");
    fs::create_dir_all(&skip).unwrap();
    fs::write(skip.join("ignored"), [1; 999]).unwrap();
    fs::create_dir_all(base.join("a/b")).unwrap();
    for i in 0..100 {
        fs::write(base.join(format!("a/b/f{i}")), [1; 10]).unwrap();
    }
    for tool in [ToolKind::DiskUsage, ToolKind::BigFiles] {
        let space = LiveSpace::default();
        let request = ScanRequest {
            tool,
            included: vec![base.to_owned()],
            excluded: vec![skip.clone()],
            big_space: Some(space.clone()),
            ..Default::default()
        };
        let control = ScanControl::new();
        // A rendezvous on progress holds the worker at a real intermediate point.
        let (tx, rx) = crossbeam_channel::bounded(0);
        let job = ScanRunner::prepare(request, control.clone(), Some(tx));
        let worker = std::thread::spawn(job);
        while rx.recv().unwrap().stage != "walk" {}
        let start = std::time::Instant::now();
        while control.processed() < 16 {
            assert!(start.elapsed().as_secs() < 5);
            std::thread::yield_now();
        }
        {
            let tree = space.lock();
            assert!((1..1000).contains(&tree.nodes[1].size));
            assert!(tree.subtree(1, &skip).is_none());
        }
        drop(rx);
        let result = worker.join().unwrap().unwrap();
        if let ToolResult::DiskUsage { root, incomplete } = result {
            assert!(!incomplete);
            assert_eq!(root.logical_size, 1000);
            assert_eq!(root.children.len(), 1);
        }
        let tree = space.lock();
        let folder = tree.nodes[1].folder.as_ref().unwrap();
        assert_eq!((folder.files, folder.folders), (100, 2));
        assert_eq!(tree.nodes[1].size, 1000);
        assert!(tree.nodes[1].modified > 0);
        assert_eq!(tree.subtree(1, &base.join("a/b")), Some(3));
    }
}

#[cfg(target_os = "linux")]
#[test]
fn online_files_never_opened_even_by_media_workers() {
    use dupclean_engine::cloud_file::simulate_online;
    use dupclean_engine::tools::DiskUsageOptions;
    use dupclean_engine::tools::disk_usage::{DiskFileKind, classify_disk_path};
    use dupclean_engine::{
        HashAlgorithm,
        thumb::load_thumb,
        util::{hash_file, prehash_file},
    };
    use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
    use std::os::unix::ffi::OsStrExt;
    dupclean_engine::init_czkawka_paths();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("photo.png");
    image::RgbImage::new(64, 64).save(&path).unwrap();
    let len = path.metadata().unwrap().len();
    let algo = HashAlgorithm::Blake3;
    assert!(load_thumb(&path, 16).is_ok());
    assert_eq!(
        hash_file(&path, algo).unwrap(),
        prehash_file(&path, algo).unwrap()
    );

    // Watch the actual files (including opens by child processes). No sleeps,
    // no dependence on access times, cache state or file permissions.
    let fd = unsafe { libc::inotify_init1(libc::IN_NONBLOCK | libc::IN_CLOEXEC) };
    assert!(fd >= 0);
    let fd = unsafe { OwnedFd::from_raw_fd(fd) };
    let files = [
        "photo.png",
        "copy.png",
        "video.mp4",
        "music.mp3",
        "zero.unknown",
        "bad.jpg",
    ];
    for name in files {
        let p = dir.path().join(name);
        if name == "copy.png" {
            image::RgbImage::new(64, 64).save(&p).unwrap();
        } else if p != path {
            fs::write(&p, [0; 16384]).unwrap();
        }
        let c = std::ffi::CString::new(p.as_os_str().as_bytes()).unwrap();
        assert!(unsafe { libc::inotify_add_watch(fd.as_raw_fd(), c.as_ptr(), libc::IN_OPEN) } >= 0);
        simulate_online(&p, true);
    }
    let read_events = || {
        let mut buf = [0u8; 4096];
        unsafe { libc::read(fd.as_raw_fd(), buf.as_mut_ptr().cast(), buf.len()) }
    };
    assert!(hash_file(&path, algo).is_err());
    assert!(prehash_file(&path, algo).is_err());
    assert!(load_thumb(&path, 16).is_err());
    let opts = DiskUsageOptions {
        type_detect_mode: 2,
        ..Default::default()
    };
    assert_eq!(
        classify_disk_path(&dir.path().join("zero.unknown"), false, 16384, &opts),
        DiskFileKind::Other
    );
    for &tool in ToolKind::all() {
        if matches!(tool, ToolKind::SimilarVideos | ToolKind::VideoOptimizer)
            && !dupclean_engine::tools::czkawka_bridge::ffmpeg_available()
        {
            continue;
        }
        let space = LiveSpace::default();
        let mut request = ScanRequest {
            tool,
            included: vec![dir.path().to_owned()],
            big_space: Some(space.clone()),
            use_cache: false,
            ..Default::default()
        };
        request.empty_files.all_zeros = true;
        request.broken_files.video_ffprobe = true;
        request.broken_files.video_ffmpeg = true;
        match ScanRunner::run(request, ScanControl::new(), None).unwrap() {
            ToolResult::Flat { items, .. } => assert!(items.is_empty(), "{tool:?}"),
            ToolResult::Duplicates { groups, .. } => assert!(groups.is_empty(), "{tool:?}"),
            ToolResult::DiskUsage { root, .. } => {
                assert_eq!(root.logical_size, len * 2 + 4 * 16384)
            }
            ToolResult::Empty => {}
        }
        if matches!(tool, ToolKind::DiskUsage | ToolKind::BigFiles) {
            assert_eq!(space.lock().nodes[1].size, len * 2 + 4 * 16384);
        }
        assert_eq!(read_events(), -1, "Unexpected open during {tool:?}");
        assert_eq!(
            std::io::Error::last_os_error().kind(),
            std::io::ErrorKind::WouldBlock
        );
    }
    for name in files {
        simulate_online(&dir.path().join(name), false);
    }
    assert!(load_thumb(&path, 16).is_ok());
    assert!(read_events() > 0, "positive control must trigger IN_OPEN");
}

#[test]
fn type_filters_are_reversible_without_another_walk() {
    use dupclean_engine::tools::DiskUsageOptions;
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    fs::create_dir(root.join("nested")).unwrap();
    fs::write(root.join("nested/a.jpg"), [1; 100]).unwrap();
    fs::write(root.join("nested/b.txt"), [1; 10]).unwrap();
    let space = LiveSpace::default();
    let req = ScanRequest {
        tool: ToolKind::DiskUsage,
        big_space: Some(space.clone()),
        included: vec![root.to_owned()],
        ..Default::default()
    };
    ScanRunner::run(req, ScanControl::new(), None).unwrap();
    let mut tree = space.lock();
    let photo = tree.subtree(1, &root.join("nested/a.jpg")).unwrap();
    tree.apply_types(&DiskUsageOptions {
        type_image: false,
        type_folder: false,
        ..Default::default()
    });
    assert_eq!(tree.nodes[1].size, 10);
    let folder = tree.nodes[1].folder.as_ref().unwrap();
    assert_eq!((folder.files, folder.folders), (1, 0));
    tree.apply_types(&DiskUsageOptions::default());
    assert_eq!(tree.nodes[1].size, 110);
    assert_eq!(tree.subtree(1, &root.join("nested/a.jpg")), Some(photo));
}

#[cfg(not(windows))]
#[test]
fn placeholder_directory_is_not_enumerated_or_offered_for_removal() {
    let tmp = tempfile::tempdir().unwrap();
    let folder = tmp.path().join("online");
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join("hidden.txt"), b"unavailable").unwrap();
    dupclean_engine::cloud_file::simulate_online(&folder, true);
    for tool in [
        ToolKind::DiskUsage,
        ToolKind::BigFiles,
        ToolKind::EmptyFolders,
    ] {
        let req = ScanRequest {
            tool,
            included: vec![tmp.path().to_owned()],
            ..Default::default()
        };
        match ScanRunner::run(req, ScanControl::new(), None).unwrap() {
            ToolResult::DiskUsage { root, .. } => {
                assert_eq!(root.logical_size, 0);
                assert!(root.children[0].children.is_empty());
            }
            ToolResult::Flat { items, .. } => assert!(items.is_empty()),
            _ => panic!(),
        }
    }
    dupclean_engine::cloud_file::simulate_online(&folder, false);
}
