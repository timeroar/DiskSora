//! 自包含动作测试：样本在 tempfile 中现场创建，不依赖 /tmp 残留文件。
use dupclean_engine::actions::*;
use dupclean_engine::model::{CleanDestination, CleanPlan};

fn plan(paths: Vec<std::path::PathBuf>, d: CleanDestination) -> CleanPlan {
    CleanPlan {
        paths,
        destination: d,
        estimated_reclaimable: 0,
        will_empty_groups: vec![],
        preserve_structure: false,
        structure_base: None,
    }
}

#[test]
fn review10_tmp_actions() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let dups = root.join("dups");
    let dest = root.join("move_dest");
    std::fs::create_dir_all(&dups).unwrap();
    std::fs::create_dir_all(&dest).unwrap();
    let payload = b"duplicate-payload-actions-001-xxxxxxxx";
    for n in ["one.txt", "two.txt", "three.txt"] {
        std::fs::write(dups.join(n), payload).unwrap();
    }

    let two = dups.join("two.txt");
    assert!(two.exists());
    let rep = execute_clean(&plan(vec![two.clone()], CleanDestination::RecycleBin)).unwrap();
    assert_eq!(rep.ok.len(), 1, "recycle {:?}", rep);
    assert!(!two.exists());

    let three = dups.join("three.txt");
    let rep = execute_clean(&plan(
        vec![three.clone()],
        CleanDestination::Move(dest.clone()),
    ))
    .unwrap();
    assert_eq!(rep.ok.len(), 1, "move {:?}", rep);
    assert!(!three.exists());
    assert!(dest.join("three.txt").exists());

    let keep = dups.join("one.txt");
    let h = dups.join("hard.txt");
    std::fs::write(&h, payload).unwrap();
    let rep = replace_duplicates_with_hardlinks(&keep, &[h.clone()]);
    assert_eq!(rep.ok.len(), 1, "{:?}", rep);
    std::fs::write(&h, b"linked").unwrap();
    assert_eq!(std::fs::read(&keep).unwrap(), b"linked");
    #[cfg(unix)]
    {
        let s = dups.join("sym.txt");
        std::fs::write(&s, b"linked").unwrap();
        let rep = replace_duplicates_with_symlinks(&keep, &[s.clone()]);
        assert_eq!(rep.ok.len(), 1, "{:?}", rep);
        assert!(
            std::fs::symlink_metadata(&s)
                .unwrap()
                .file_type()
                .is_symlink()
        );
    }

    let fake = root.join("fake.txt");
    std::fs::write(&fake, b"png-bytes-not-required").unwrap();
    let renamed = rename_to_suggested(&fake, "fake.png").unwrap();
    assert!(renamed.ends_with("fake.png"));
    assert!(renamed.exists());
    assert!(!fake.exists());
}

#[test]
fn review10_copy_and_preserve() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let src_root = root.join("scan");
    let nested = src_root.join("a").join("b");
    std::fs::create_dir_all(&nested).unwrap();
    let f = nested.join("keep.txt");
    std::fs::write(&f, b"payload-copy-preserve").unwrap();
    let dest = root.join("out");
    let plan = CleanPlan {
        paths: vec![f.clone()],
        destination: CleanDestination::Copy(dest.clone()),
        estimated_reclaimable: 0,
        will_empty_groups: vec![],
        preserve_structure: true,
        structure_base: Some(src_root.clone()),
    };
    let rep = execute_clean(&plan).unwrap();
    assert_eq!(rep.ok.len(), 1, "{:?}", rep);
    assert!(f.exists(), "copy keeps source");
    assert!(dest.join("a").join("b").join("keep.txt").exists());

    let f2 = nested.join("move.txt");
    std::fs::write(&f2, b"payload-move-preserve").unwrap();
    let plan = CleanPlan {
        paths: vec![f2.clone()],
        destination: CleanDestination::Move(dest.clone()),
        estimated_reclaimable: 0,
        will_empty_groups: vec![],
        preserve_structure: true,
        structure_base: Some(src_root),
    };
    let rep = execute_clean(&plan).unwrap();
    assert_eq!(rep.ok.len(), 1, "{:?}", rep);
    assert!(!f2.exists());
    assert!(dest.join("a").join("b").join("move.txt").exists());
}
