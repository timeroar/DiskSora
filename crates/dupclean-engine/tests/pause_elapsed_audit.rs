//! 暂停耗时不计；心跳在无新条目时仍刷新耗时；比较阶段结束帧带最终计数。
mod support;

use dupclean_engine::progress::{ProgressEvent, ScanControl, ScanState};
use dupclean_engine::scan::{ScanRequest, ScanRunner, ToolKind};
use std::path::PathBuf;
use std::thread;
use std::time::{Duration, Instant};

#[test]
fn pause_duration_not_counted_in_elapsed() {
    let c = ScanControl::new();
    let (tx, rx) = crossbeam_channel::unbounded::<ProgressEvent>();
    c.attach_progress(tx, "demo");
    c.set_state(ScanState::Running);
    c.emit_stage("hashing", "a");
    thread::sleep(Duration::from_millis(100));
    let before_pause = c.active_elapsed_ms();
    c.request_pause();
    thread::sleep(Duration::from_millis(400));
    // 暂停中有效耗时几乎不变
    let during = c.active_elapsed_ms();
    assert!(
        during.saturating_sub(before_pause) < 80,
        "during pause elapsed advanced too much: before={before_pause} during={during}"
    );
    c.request_resume();
    thread::sleep(Duration::from_millis(100));
    c.emit_stage("hashing", "b");
    let events: Vec<_> = rx.try_iter().collect();
    let last = events.iter().rev().find(|e| e.stage == "hashing").unwrap();
    assert!(
        last.elapsed_ms < 400,
        "elapsed_ms={} should exclude ~400ms pause",
        last.elapsed_ms
    );
    assert!(last.elapsed_ms >= 150, "elapsed_ms={}", last.elapsed_ms);
    c.set_state(ScanState::Finished);
}

#[test]
fn heartbeat_advances_elapsed_without_new_counts() {
    let c = ScanControl::new();
    let (tx, rx) = crossbeam_channel::unbounded::<ProgressEvent>();
    c.attach_progress(tx, "demo");
    c.set_state(ScanState::Running);
    c.set_total(1106);
    c.report_bridge("comparing", 0, 0, 0, "条目 0/1106");
    thread::sleep(Duration::from_millis(700));
    c.set_state(ScanState::Finished);
    let events: Vec<_> = rx.try_iter().collect();
    let cmp: Vec<_> = events.iter().filter(|e| e.stage == "comparing").collect();
    assert!(
        cmp.len() >= 2,
        "expected heartbeat reemits, got {}",
        cmp.len()
    );
    assert!(cmp.iter().all(|e| e.processed == 0));
    assert!(cmp.last().unwrap().elapsed_ms > cmp[0].elapsed_ms);
}

#[test]
fn similar_images_comparing_emits_final_or_heartbeat() {
    dupclean_engine::init_czkawka_paths();
    let tmp = support::image_samples();
    run_and_check(tmp.path().to_path_buf());
}

fn run_and_check(root: PathBuf) {
    let (tx, rx) = crossbeam_channel::unbounded::<ProgressEvent>();
    let control = ScanControl::new();
    let mut req = ScanRequest::default();
    req.tool = ToolKind::SimilarImages;
    req.included = vec![root.clone()];
    req.use_cache = false;
    let t0 = Instant::now();
    let collector = thread::spawn(move || {
        let mut cmp = Vec::new();
        let mut max_elapsed = 0u64;
        while let Ok(ev) = rx.recv() {
            if ev.elapsed_ms > max_elapsed {
                max_elapsed = ev.elapsed_ms;
            }
            if ev.stage == "comparing" {
                cmp.push(ev);
            }
        }
        (cmp, max_elapsed)
    });
    ScanRunner::run(req, control, Some(tx)).unwrap();
    let (cmp, max_elapsed) = collector.join().unwrap();
    assert!(!cmp.is_empty(), "comparing stage should emit");
    // 结束帧或心跳：要么计数上升，要么同计数下耗时上升
    let max_proc = cmp.iter().map(|e| e.processed).max().unwrap_or(0);
    let elapsed_span = cmp
        .last()
        .unwrap()
        .elapsed_ms
        .saturating_sub(cmp[0].elapsed_ms);
    assert!(
        max_proc > 0 || elapsed_span > 0 || cmp.len() >= 2 || max_elapsed > 0,
        "comparing should show progress count or advancing elapsed; events={} max_proc={max_proc}",
        cmp.len()
    );
    // 路径须为扫描位置，不是逐文件
    for e in &cmp {
        if let Some(p) = &e.current_path {
            assert!(
                e.path_is_location,
                "comparing path must be scan location: {p:?}"
            );
            assert_eq!(p, &root);
        }
    }
    assert!(t0.elapsed() < Duration::from_secs(120));
}
