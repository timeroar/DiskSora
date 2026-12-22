//! 已处理计数：节流只限制刷新，计数须为真实已处理数；结束事件计数正确。
use disksora_engine::progress::{ProgressEvent, ScanControl};
use disksora_engine::scan::{ScanRequest, ScanRunner, ToolKind};

#[test]
fn processed_count_matches_real_entries_after_fast_scan() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    for i in 0..3000 {
        std::fs::write(root.join(format!("f{i}.txt")), b"x").unwrap();
    }
    let (tx, rx) = crossbeam_channel::unbounded::<ProgressEvent>();
    let control = ScanControl::new();
    let mut req = ScanRequest::default();
    req.tool = ToolKind::EmptyFiles;
    req.included = vec![root.to_path_buf()];
    ScanRunner::run(req, control.clone(), Some(tx)).unwrap();
    let events: Vec<ProgressEvent> = rx.try_iter().collect();
    assert!(matches!(rx.try_recv(), Err(crossbeam_channel::TryRecvError::Disconnected)));
    let done = events.iter().find(|e| e.stage == "done").expect("done event");
    // 目录本身 + 3000 个文件
    assert!(done.processed >= 3000, "done processed={} events={}", done.processed, events.len());
    assert!(control.processed() >= 3000);
    let max_walk = events
        .iter()
        .filter(|e| e.stage == "walk")
        .map(|e| e.processed)
        .max()
        .unwrap_or(0);
    assert!(max_walk >= 3000, "final walk progress should carry real count, got {max_walk}");
}

#[cfg(unix)]
#[test]
fn permission_error_has_no_english_system_text() {
    use std::os::unix::fs::PermissionsExt;
    let tmp = tempfile::tempdir().unwrap();
    let denied = tmp.path().join("secret");
    std::fs::create_dir_all(&denied).unwrap();
    std::fs::set_permissions(&denied, std::fs::Permissions::from_mode(0o000)).unwrap();
    let control = ScanControl::new();
    let mut req = ScanRequest::default();
    req.tool = ToolKind::Duplicates;
    req.included = vec![tmp.path().to_path_buf()];
    let r = ScanRunner::run(req, control.clone(), None);
    std::fs::set_permissions(&denied, std::fs::Permissions::from_mode(0o755)).unwrap();
    assert!(r.is_ok());
    let errs = control.error_log().snapshot();
    assert!(errs.iter().any(|e| e.starts_with("scanerr:permission\t") && e.contains("secret")), "{errs:?}");
    assert!(errs.iter().all(|e| !e.contains("Permission denied") && !e.contains("os error")), "{errs:?}");
}

#[test]
fn walk_final_event_keeps_path_and_hash_stages_report() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    for i in 0..50 {
        std::fs::write(root.join(format!("f{i}.txt")), format!("content-{}", i % 10)).unwrap();
    }
    let (tx, rx) = crossbeam_channel::unbounded::<ProgressEvent>();
    let control = ScanControl::new();
    let mut req = ScanRequest::default();
    req.tool = ToolKind::Duplicates;
    req.included = vec![root.to_path_buf()];
    ScanRunner::run(req, control.clone(), Some(tx)).unwrap();
    let events: Vec<ProgressEvent> = rx.try_iter().collect();
    let walk: Vec<_> = events.iter().filter(|e| e.stage == "walk").collect();
    assert!(!walk.is_empty());
    assert!(walk.iter().all(|e| e.current_path.is_some()), "walk events must carry a path");
    assert!(events.iter().any(|e| e.stage == "prehashing" && e.current_path.is_some()), "prehash stage missing");
    for stage in ["prehashing", "hashing"] {
        let last = events.iter().rev().find(|event| event.stage == stage).unwrap();
        assert_eq!((last.processed, last.total), (50, 50));
    }
    // 进行中的事件（非 done）都应带路径
    assert!(events.iter().filter(|e| e.stage != "done" && e.stage != "start").all(|e| e.current_path.is_some()));
}

#[test]
fn stop_during_preparation_survives_worker_start() {
    let (tx, rx) = crossbeam_channel::unbounded();
    let control = ScanControl::new();
    let run = ScanRunner::prepare(ScanRequest::default(), control.clone(), Some(tx));
    control.request_pause();
    control.request_stop();
    assert!(run().is_err());
    assert_eq!(control.state(), disksora_engine::progress::ScanState::Cancelled);
    assert!(matches!(rx.try_recv(), Err(crossbeam_channel::TryRecvError::Disconnected)));
}
