//! 桥接工具进度：路径为扫描位置（带标记），有字节信息时带字节进度。
mod support;

use dupclean_engine::progress::{ProgressEvent, ScanControl};
use dupclean_engine::scan::{ScanRequest, ScanRunner, ToolKind};

#[test]
fn bridge_progress_marks_scan_location() {
    dupclean_engine::init_czkawka_paths();
    let tmp = support::image_samples();
    let (tx, rx) = crossbeam_channel::unbounded::<ProgressEvent>();
    let control = ScanControl::new();
    let mut req = ScanRequest::default();
    req.tool = ToolKind::SimilarImages;
    req.included = vec![tmp.path().to_path_buf()];
    ScanRunner::run(req, control, Some(tx)).unwrap();
    let events: Vec<ProgressEvent> = rx.try_iter().collect();
    let bridge: Vec<_> = events
        .iter()
        .filter(|e| e.stage != "start" && e.stage != "done")
        .collect();
    assert!(!bridge.is_empty());
    for e in &bridge {
        eprintln!(
            "EV stage={} {}/{} bytes={}/{} loc={} path={:?}",
            e.stage,
            e.processed,
            e.total,
            e.bytes_done,
            e.bytes_total,
            e.path_is_location,
            e.current_path
        );
    }
    for e in &bridge {
        assert!(
            e.path_is_location,
            "bridge event should mark location: {e:?}"
        );
        assert_eq!(e.current_path.as_deref(), Some(tmp.path()));
    }
    if bridge.iter().any(|e| e.stage == "hashing") {
        assert!(
            bridge.iter().any(|e| e.bytes_total > 0),
            "hash stage should carry bytes"
        );
    }
}
