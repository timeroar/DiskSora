#![cfg(unix)]
//! 无权限路径应记入错误列表且扫描不崩溃。
use disksora_engine::progress::ScanControl;
use disksora_engine::scan::{ScanRequest, ScanRunner, ToolKind};
use std::os::unix::fs::PermissionsExt;

#[test]
fn denied_dir_recorded_and_scan_continues() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let ok = root.join("ok");
    let denied = root.join("denied");
    std::fs::create_dir_all(&ok).unwrap();
    std::fs::create_dir_all(&denied).unwrap();
    std::fs::write(ok.join("a.txt"), b"hello").unwrap();
    std::fs::write(denied.join("secret.txt"), b"nope").unwrap();
    // remove all permissions on denied
    let mut perms = std::fs::metadata(&denied).unwrap().permissions();
    perms.set_mode(0o000);
    std::fs::set_permissions(&denied, perms).unwrap();

    let control = ScanControl::new();
    let mut req = ScanRequest::default();
    req.tool = ToolKind::EmptyFiles;
    req.included = vec![root.to_path_buf()];
    let result = ScanRunner::run(req, control.clone(), None);
    // restore perms for cleanup
    let mut perms = std::fs::metadata(&denied).unwrap().permissions();
    perms.set_mode(0o755);
    std::fs::set_permissions(&denied, perms).unwrap();

    assert!(result.is_ok(), "scan must not crash: {result:?}");
    let errs = control.error_log().snapshot();
    assert!(
        !errs.is_empty(),
        "expected permission errors recorded, got none"
    );
    assert!(
        errs.iter().any(|e| e.contains("denied") || e.contains("无权限") || e.contains("无法读取")),
        "errs={errs:?}"
    );
}
