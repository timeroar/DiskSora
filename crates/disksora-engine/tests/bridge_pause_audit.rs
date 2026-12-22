//! 桥接工具暂停证明：补丁等待可被 stop 打断；暂停后继续能完成；暂停中停止得 incomplete。
use disksora_engine::progress::ScanControl;
use disksora_engine::scan::{ScanRequest, ScanRunner, ToolKind};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

// The upstream pause switch is shared by all scans in this process.
static PAUSE: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn seed_bad_ext_tree(root: &std::path::Path, n: usize) {
    std::fs::create_dir_all(root).unwrap();
    for i in 0..n {
        let sub = root.join(format!("d{}", i % 20));
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(sub.join(format!("f{i}.bin")), vec![(i % 255) as u8; 128]).unwrap();
        if i % 3 == 0 {
            let png: &[u8] = &[
                0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48,
                0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00,
                0x00, 0x90, 0x77, 0x53, 0xDE, 0x00, 0x00, 0x00, 0x0C, 0x49, 0x44, 0x41, 0x54, 0x08,
                0xD7, 0x63, 0xF8, 0xCF, 0xC0, 0x00, 0x00, 0x00, 0x03, 0x00, 0x01, 0x00, 0x05, 0xFE,
                0xD4, 0xEF, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
            ];
            std::fs::write(sub.join(format!("bad{i}.jpg")), png).unwrap();
        }
    }
}

#[test]
fn patched_pause_wait_blocks_until_stop() {
    let _guard = PAUSE.lock().unwrap_or_else(|e| e.into_inner());
    let stop = Arc::new(AtomicBool::new(false));
    disksora_engine::set_external_pause(true);
    assert!(disksora_engine::external_pause());
    let stop2 = Arc::clone(&stop);
    thread::spawn(move || {
        thread::sleep(Duration::from_millis(150));
        stop2.store(true, Ordering::SeqCst);
    });
    let t0 = Instant::now();
    let stopped = disksora_engine::check_stop_with_pause(&stop);
    let elapsed = t0.elapsed();
    disksora_engine::set_external_pause(false);
    assert!(stopped, "should report stop");
    assert!(
        elapsed >= Duration::from_millis(100),
        "should have blocked while paused: {elapsed:?}"
    );
    assert!(
        elapsed < Duration::from_secs(2),
        "stop should interrupt pause promptly: {elapsed:?}"
    );
}

#[test]
fn patched_pause_wait_blocks_until_resume() {
    let _guard = PAUSE.lock().unwrap_or_else(|e| e.into_inner());
    let stop = Arc::new(AtomicBool::new(false));
    disksora_engine::set_external_pause(true);
    thread::spawn(|| {
        thread::sleep(Duration::from_millis(150));
        disksora_engine::set_external_pause(false);
    });
    let t0 = Instant::now();
    let stopped = disksora_engine::check_stop_with_pause(&stop);
    let elapsed = t0.elapsed();
    assert!(!stopped, "resume path should not be stop");
    assert!(elapsed >= Duration::from_millis(100));
    assert!(elapsed < Duration::from_secs(2));
}

#[test]
fn bridge_pause_then_resume_completes() {
    let _guard = PAUSE.lock().unwrap_or_else(|e| e.into_inner());
    disksora_engine::init_czkawka_paths();
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("mix2");
    seed_bad_ext_tree(&root, 300);

    let control = ScanControl::new();
    let ctrl = control.clone();
    let h = thread::spawn(move || {
        thread::sleep(Duration::from_millis(60));
        ctrl.request_pause();
        thread::sleep(Duration::from_millis(250));
        ctrl.request_resume();
    });

    let mut req = ScanRequest::default();
    req.tool = ToolKind::BadExtensions;
    req.included = vec![root];
    req.use_cache = false;
    let r = ScanRunner::run(req, control, None).unwrap();
    h.join().unwrap();
    match r {
        disksora_engine::ToolResult::Flat { incomplete, .. } => {
            assert!(!incomplete, "resume should allow completion");
        }
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn bridge_stop_while_paused_marks_incomplete() {
    let _guard = PAUSE.lock().unwrap_or_else(|e| e.into_inner());
    disksora_engine::init_czkawka_paths();
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("mix3");
    seed_bad_ext_tree(&root, 800);

    let control = ScanControl::new();
    let req = ScanRequest {
        tool: ToolKind::BadExtensions,
        included: vec![root],
        use_cache: false,
        ..Default::default()
    };
    // Wait for prepare() to reset the controls, then pause at the start event.
    let (tx, rx) = crossbeam_channel::bounded(0);
    let job = ScanRunner::prepare(req, control.clone(), Some(tx));
    let scan = thread::spawn(job);
    let mut ready = crossbeam_channel::Select::new();
    ready.recv(&rx);
    ready.ready_timeout(Duration::from_secs(5)).unwrap();
    control.request_pause();
    assert_eq!(rx.recv().unwrap().stage, "start");
    drop(rx);
    thread::sleep(Duration::from_millis(150));
    assert!(
        !scan.is_finished(),
        "expected scan to still be running under pause"
    );
    control.request_stop();
    let r = scan.join().unwrap().unwrap();
    match r {
        disksora_engine::ToolResult::Flat { incomplete, .. } => {
            assert!(incomplete, "stop while paused should mark incomplete");
        }
        other => panic!("unexpected {other:?}"),
    }
}
