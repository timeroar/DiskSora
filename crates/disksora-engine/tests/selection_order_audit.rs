//! 原始顺序与按名称排序不一致时，按建议保留预选不得勾上建议保留；按路径对应。
use disksora_engine::model::{DuplicateGroup, FileItem};
use disksora_engine::scan::{ScanRequest, ScanRunner, ToolKind};
use disksora_engine::selection::{select_for_clean, KeepRule};
use std::collections::HashSet;
use std::path::PathBuf;

fn item(p: &str, keep: bool) -> FileItem {
    FileItem {
        path: PathBuf::from(p),
        size: 35,
        modified: 0,
        hash: None,
        is_reference: false,
        suggested_keep: keep,
        hardlink_id: None,
    }
}

#[test]
fn suggested_keep_not_checked_when_display_sorted_by_name() {
    // 目录列出顺序：three, two, one；one 为建议保留
    let g = DuplicateGroup {
        key: "k".into(),
        files: vec![
            item("/d/three.txt", false),
            item("/d/two.txt", false),
            item("/d/one.txt", true),
        ],
        size_each: 35,
        reclaimable: 70,
    };
    let clean: HashSet<PathBuf> = select_for_clean(&g, KeepRule::Suggested)
        .into_iter()
        .map(|i| g.files[i].path.clone())
        .collect();
    // 界面按名称排序后的显示顺序
    let mut display = g.files.clone();
    display.sort_by(|a, b| a.path.cmp(&b.path));
    let checked: Vec<bool> = display.iter().map(|f| clean.contains(&f.path)).collect();
    assert_eq!(
        display.iter().map(|f| f.path.to_string_lossy().to_string()).collect::<Vec<_>>(),
        vec!["/d/one.txt", "/d/three.txt", "/d/two.txt"]
    );
    assert_eq!(checked, vec![false, true, true]);
    // 旧的按下标对齐会得到 [true, true, false]，即勾上建议保留
    let by_index: Vec<bool> = (0..g.files.len())
        .map(|i| select_for_clean(&g, KeepRule::Suggested).contains(&i))
        .collect();
    assert_ne!(by_index, checked);
}

#[test]
fn demo_like_scan_suggested_keep_is_one_and_not_cleanable() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    for n in ["three.txt", "two.txt", "one.txt"] {
        std::fs::write(root.join(n), b"same-content-for-duplicates!!").unwrap();
    }
    let mut req = ScanRequest::default();
    req.tool = ToolKind::Duplicates;
    req.included = vec![root.to_path_buf()];
    let r = ScanRunner::run(req, Default::default(), None).unwrap();
    let disksora_engine::model::ToolResult::Duplicates { groups, .. } = r else {
        panic!("expected duplicates");
    };
    assert_eq!(groups.len(), 1);
    let g = &groups[0];
    let keep: Vec<_> = g.files.iter().filter(|f| f.suggested_keep).collect();
    assert_eq!(keep.len(), 1);
    let clean: HashSet<PathBuf> = select_for_clean(g, KeepRule::Suggested)
        .into_iter()
        .map(|i| g.files[i].path.clone())
        .collect();
    assert!(!clean.contains(&keep[0].path));
    assert_eq!(clean.len(), 2);
}
