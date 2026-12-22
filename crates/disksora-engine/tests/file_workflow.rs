use disksora_engine::actions::{execute_clean, rename_to_suggested};
use disksora_engine::model::{CleanDestination, CleanPlan};
use std::{fs, path::PathBuf};

fn plan(paths: Vec<PathBuf>, destination: CleanDestination) -> CleanPlan {
    CleanPlan {
        paths,
        destination,
        estimated_reclaimable: 0,
        will_empty_groups: vec![],
        preserve_structure: false,
        structure_base: None,
    }
}

#[test]
fn copy_collisions_preserve_every_payload_and_report_missing() {
    let dir = tempfile::tempdir().unwrap();
    let dest = dir.path().join("out");
    let mut inputs = Vec::new();
    for name in ["a", "b", "c"] {
        let folder = dir.path().join(name);
        fs::create_dir(&folder).unwrap();
        let file = folder.join("same.txt");
        fs::write(&file, name).unwrap();
        inputs.push(file);
    }
    inputs.push(dir.path().join("missing.txt"));
    let rep = execute_clean(&plan(inputs, CleanDestination::Copy(dest))).unwrap();
    assert_eq!(
        (rep.ok.len(), rep.failed.len(), rep.new_paths.len()),
        (3, 1, 3)
    );
    for (original, copy) in rep.new_paths {
        assert_eq!(fs::read(original).unwrap(), fs::read(copy).unwrap());
    }
}

#[test]
fn rename_move_and_delete_are_limited_to_selected_files() {
    let dir = tempfile::tempdir().unwrap();
    let other = dir.path().join("keep.txt");
    let input = dir.path().join("change.txt");
    fs::write(&other, "keep").unwrap();
    fs::write(&input, "test").unwrap();
    assert!(rename_to_suggested(&input, "keep.txt").is_err());
    let renamed = rename_to_suggested(&input, "new.txt").unwrap();
    assert!(!input.exists());
    let rep = execute_clean(&plan(
        vec![renamed.clone()],
        CleanDestination::Move(dir.path().join("dest")),
    ))
    .unwrap();
    assert!(!renamed.exists());
    let moved = &rep.new_paths[0].1;
    assert_eq!(fs::read(moved).unwrap(), b"test");
    let removed = execute_clean(&plan(
        vec![moved.clone()],
        CleanDestination::PermanentDelete,
    ))
    .unwrap();
    assert_eq!(removed.ok.len(), 1);
    assert!(!moved.exists());
    assert_eq!(fs::read(other).unwrap(), b"keep");
}
