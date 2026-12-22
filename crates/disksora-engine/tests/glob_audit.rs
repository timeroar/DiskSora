use disksora_engine::model::*;
use disksora_engine::scan::*;
use disksora_engine::progress::ScanControl;
use std::fs;
#[test]
fn excluded_glob() {
    disksora_engine::init_czkawka_paths();
    let d = tempfile::tempdir().unwrap();
    let r = d.path();
    fs::create_dir_all(r.join("node_modules")).unwrap();
    fs::write(r.join("a.txt"), b"dup-glob-content").unwrap();
    fs::write(r.join("b.txt"), b"dup-glob-content").unwrap();
    fs::write(r.join("node_modules/c.txt"), b"dup-glob-content").unwrap();
    let mut req = ScanRequest::default();
    req.tool = ToolKind::Duplicates;
    req.included = vec![r.to_path_buf()];
    req.excluded = vec![r.join("*/node_modules/*")];
    if let ToolResult::Duplicates { groups, .. } = ScanRunner::run(req, ScanControl::new(), None).unwrap() {
        for g in &groups { for f in &g.files { println!("GLOB dup {}", f.path.strip_prefix(r).unwrap().display()); } }
    }
}

#[test]
fn excluded_glob_default() {
    disksora_engine::init_czkawka_paths();
    let d = tempfile::tempdir().unwrap();
    let r = d.path();
    std::fs::create_dir_all(r.join(".git")).unwrap();
    std::fs::write(r.join("e1.tmp"), b"").unwrap();
    std::fs::write(r.join(".git/e2.tmp"), b"").unwrap();
    std::fs::write(r.join("keep.log"), b"x").unwrap();
    std::fs::write(r.join("drop.tmp"), b"y").unwrap();
    let mut req = ScanRequest::default();
    req.tool = ToolKind::EmptyFiles;
    req.included = vec![r.to_path_buf()];
    req.excluded = vec![PathBuf::from("DEFAULT")];
    if let ToolResult::Flat { items, .. } = ScanRunner::run(req, ScanControl::new(), None).unwrap() {
        println!("GLOB DEFAULT empty {:?}", items.iter().map(|i| i.path.strip_prefix(r).unwrap().display().to_string()).collect::<Vec<_>>());
    }
    let mut req = ScanRequest::default();
    req.tool = ToolKind::BigFiles;
    req.included = vec![r.to_path_buf()];
    req.excluded = vec![r.join("*.log")];
    if let ToolResult::Flat { items, .. } = ScanRunner::run(req, ScanControl::new(), None).unwrap() {
        println!("GLOB *.log big {:?}", items.iter().map(|i| i.path.strip_prefix(r).unwrap().display().to_string()).collect::<Vec<_>>());
    }
}
use std::path::PathBuf;
