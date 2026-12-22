//! 自包含扫描测试：在 tempfile 里准备样本，不依赖 /tmp 残留。
use dupclean_engine::model::ToolResult;
use dupclean_engine::progress::ScanControl;
use dupclean_engine::scan::{ScanRequest, ScanRunner, ToolKind};
use std::path::Path;

fn scan(tool: ToolKind, path: &Path) -> ToolResult {
    dupclean_engine::init_czkawka_paths();
    let mut req = ScanRequest::default();
    req.tool = tool;
    req.included = vec![path.to_path_buf()];
    req.big_count = 10;
    ScanRunner::run(req, ScanControl::new(), None).expect("scan")
}

fn flat_names(res: &ToolResult) -> Vec<String> {
    match res {
        ToolResult::Flat { items, .. } => items
            .iter()
            .filter_map(|i| i.path.file_name().map(|n| n.to_string_lossy().into_owned()))
            .collect(),
        ToolResult::Duplicates { groups, .. } => groups
            .iter()
            .flat_map(|g| g.files.iter())
            .filter_map(|f| f.path.file_name().map(|n| n.to_string_lossy().into_owned()))
            .collect(),
        _ => vec![],
    }
}

#[test]
fn review10_rule_tools_find_prepared_samples() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();

    let empty_dirs = root.join("empty_dirs");
    std::fs::create_dir_all(empty_dirs.join("also_empty")).unwrap();
    std::fs::create_dir_all(empty_dirs.join("with_file")).unwrap();
    std::fs::write(empty_dirs.join("with_file/a.txt"), b"x").unwrap();
    let names = flat_names(&scan(ToolKind::EmptyFolders, &empty_dirs));
    assert!(names.iter().any(|n| n == "also_empty"), "{names:?}");

    let empty_files = root.join("empty_files");
    std::fs::create_dir_all(&empty_files).unwrap();
    std::fs::write(empty_files.join("zero.txt"), b"").unwrap();
    std::fs::write(empty_files.join("has.txt"), b"x").unwrap();
    let names = flat_names(&scan(ToolKind::EmptyFiles, &empty_files));
    assert!(names.iter().any(|n| n == "zero.txt"), "{names:?}");
    assert!(!names.iter().any(|n| n == "has.txt"), "{names:?}");

    let temp = root.join("temp");
    std::fs::create_dir_all(&temp).unwrap();
    std::fs::write(temp.join("foo.tmp"), b"t").unwrap();
    std::fs::write(temp.join("keep.txt"), b"k").unwrap();
    let names = flat_names(&scan(ToolKind::Temporary, &temp));
    assert!(names.iter().any(|n| n == "foo.tmp"), "{names:?}");
}

#[cfg(unix)]
#[test]
fn broken_links_and_windows_invalid_names() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let links = root.join("links");
    std::fs::create_dir_all(&links).unwrap();
    std::fs::write(links.join("real.txt"), b"ok").unwrap();
    std::os::unix::fs::symlink(links.join("missing"), links.join("broken_link")).unwrap();
    let names = flat_names(&scan(ToolKind::InvalidSymlinks, &links));
    assert!(names.iter().any(|n| n == "broken_link"), "{names:?}");

    let bad = root.join("badnames");
    std::fs::create_dir_all(&bad).unwrap();
    std::fs::write(bad.join("bad<>name.txt"), b"x").unwrap();
    std::fs::write(bad.join("ok.txt"), b"x").unwrap();
    let names = flat_names(&scan(ToolKind::BadNames, &bad));
    assert!(names.iter().any(|n| n == "bad<>name.txt"), "{names:?}");
}
