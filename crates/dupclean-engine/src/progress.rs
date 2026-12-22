use crate::model::ToolResult;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use crossbeam_channel::Sender;
use parking_lot::Mutex;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum ScanState {
    Idle = 0,
    Running = 1,
    Paused = 2,
    Stopping = 3,
    Finished = 4,
    Cancelled = 5,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProgressEvent {
    pub tool: String,
    pub stage: String,
    pub processed: u64,
    pub total: u64,
    pub current_path: Option<PathBuf>,
    pub elapsed_ms: u64,
    pub message: String,
    /// `current_path` 是扫描位置（扫描根/包含路径），不是正在处理的文件
    pub path_is_location: bool,
    /// 字节进度（bytes_total 为 0 表示该阶段没有字节信息）
    pub bytes_done: u64,
    pub bytes_total: u64,
}

#[derive(Clone, Default)]
struct LastProgress {
    stage: String,
    processed: u64,
    total: u64,
    path: Option<PathBuf>,
    message: String,
    path_is_location: bool,
    bytes_done: u64,
    bytes_total: u64,
}

/// 扫描过程中收集的读失败/无权限等提示（不中断扫描）。
#[derive(Clone, Default)]
pub struct ScanErrorLog {
    inner: Arc<Mutex<Vec<String>>>,
}

impl ScanErrorLog {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&self, msg: impl Into<String>) {
        self.inner.lock().push(msg.into());
    }

    /// 以 `scanerr:<code>\t<path>` 记录，界面按当前语言格式化，避免夹带英文系统错误原文。
    pub fn push_path_err(&self, path: &std::path::Path, err: &std::io::Error) {
        let code = if err.kind() == std::io::ErrorKind::PermissionDenied {
            "permission"
        } else {
            "unreadable"
        };
        self.push(format!("scanerr:{code}\t{}", path.display()));
    }

    pub fn extend<I: IntoIterator<Item = String>>(&self, items: I) {
        self.inner.lock().extend(items);
    }

    /// 只取警告列表当前需要显示的条目，读完立即释放锁。
    pub fn get(&self, index: usize) -> Option<String> {
        self.inner.lock().get(index).cloned()
    }

    pub fn snapshot(&self) -> Vec<String> {
        self.inner.lock().clone()
    }

    pub fn clear(&self) {
        self.inner.lock().clear();
    }

    pub fn len(&self) -> usize {
        self.inner.lock().len()
    }

    pub fn is_empty(&self) -> bool {
        self.inner.lock().is_empty()
    }
}

/// 扫描控制：停止 + 暂停（暂停在条目边界 / core 停止检查点生效）。
#[derive(Clone)]
pub struct ScanControl {
    stop: Arc<AtomicBool>,
    pause: Arc<AtomicBool>,
    state: Arc<AtomicU8>,
    progress_tx: Arc<Mutex<Option<Sender<ProgressEvent>>>>,
    tool_name: Arc<Mutex<String>>,
    start: Arc<Mutex<Instant>>,
    /// 已累计的暂停时长（不含当前仍在进行的暂停）
    paused_total: Arc<Mutex<Duration>>,
    /// 当前暂停起点；None 表示未处于暂停计时
    pause_started: Arc<Mutex<Option<Instant>>>,
    processed: Arc<AtomicU64>,
    total: Arc<AtomicU64>,
    errors: ScanErrorLog,
    scan_location: Arc<Mutex<Option<PathBuf>>>,
    bytes: Arc<Mutex<(u64, u64)>>,
    location_flag: Arc<AtomicBool>,
    last: Arc<Mutex<Option<LastProgress>>>,
    /// 心跳世代：attach_progress 递增以结束上一轮心跳线程
    heartbeat_gen: Arc<AtomicU64>,
    /// 扫描中陆续出现的中间结果（incomplete=true）；界面定时拉取
    live_result: Arc<Mutex<Option<ToolResult>>>,
    live_gen: Arc<AtomicU64>,
}

impl Default for ScanControl {
    fn default() -> Self {
        Self::new()
    }
}

impl ScanControl {
    pub fn new() -> Self {
        Self {
            stop: Arc::new(AtomicBool::new(false)),
            pause: Arc::new(AtomicBool::new(false)),
            state: Arc::new(AtomicU8::new(ScanState::Idle as u8)),
            progress_tx: Arc::new(Mutex::new(None)),
            tool_name: Arc::new(Mutex::new(String::new())),
            start: Arc::new(Mutex::new(Instant::now())),
            paused_total: Arc::new(Mutex::new(Duration::ZERO)),
            pause_started: Arc::new(Mutex::new(None)),
            processed: Arc::new(AtomicU64::new(0)),
            total: Arc::new(AtomicU64::new(0)),
            errors: ScanErrorLog::new(),
            scan_location: Arc::new(Mutex::new(None)),
            bytes: Arc::new(Mutex::new((0, 0))),
            location_flag: Arc::new(AtomicBool::new(false)),
            last: Arc::new(Mutex::new(None)),
            heartbeat_gen: Arc::new(AtomicU64::new(0)),
            live_result: Arc::new(Mutex::new(None)),
            live_gen: Arc::new(AtomicU64::new(0)),
        }
    }

    /// 设置本次扫描位置（桥接工具进度用它代替未知的当前文件）。
    pub fn set_scan_location(&self, loc: Option<PathBuf>) {
        *self.scan_location.lock() = loc;
    }

    /// 桥接进度：阶段 + 条目 + 字节；路径显示为扫描位置。
    pub fn report_bridge(&self, stage: &str, processed: u64, bytes_done: u64, bytes_total: u64, message: &str) {
        self.processed.store(processed, Ordering::SeqCst);
        *self.bytes.lock() = (bytes_done, bytes_total);
        let loc = self.scan_location.lock().clone();
        self.location_flag.store(loc.is_some(), Ordering::SeqCst);
        self.emit(stage, processed, loc, message);
        self.location_flag.store(false, Ordering::SeqCst);
        *self.bytes.lock() = (0, 0);
    }

    pub fn attach_progress(&self, tx: Sender<ProgressEvent>, tool: &str) {
        *self.progress_tx.lock() = Some(tx);
        *self.tool_name.lock() = tool.to_string();
        *self.start.lock() = Instant::now();
        *self.paused_total.lock() = Duration::ZERO;
        *self.pause_started.lock() = None;
        *self.last.lock() = None;
        self.processed.store(0, Ordering::SeqCst);
        self.total.store(0, Ordering::SeqCst);
        self.errors.clear();
        self.clear_live_result();
        self.start_heartbeat();
    }

    pub(crate) fn detach_progress(&self) {
        self.heartbeat_gen.fetch_add(1, Ordering::SeqCst);
        self.progress_tx.lock().take();
    }

    fn start_heartbeat(&self) {
        let hb_gen = self.heartbeat_gen.fetch_add(1, Ordering::SeqCst) + 1;
        let ctrl = self.clone();
        std::thread::spawn(move || {
            loop {
                std::thread::sleep(Duration::from_millis(250));
                if ctrl.heartbeat_gen.load(Ordering::SeqCst) != hb_gen {
                    break;
                }
                match ctrl.state() {
                    ScanState::Running => ctrl.reemit_last(),
                    ScanState::Paused | ScanState::Stopping => {}
                    ScanState::Finished | ScanState::Cancelled | ScanState::Idle => break,
                }
            }
        });
    }

    /// 用上一次真实进度再发一帧，只刷新耗时（供心跳；阶段间隙也能走动）。
    fn reemit_last(&self) {
        let Some(last) = self.last.lock().clone() else {
            return;
        };
        let Some(tx) = self.progress_tx.lock().clone() else {
            return;
        };
        let tool = self.tool_name.lock().clone();
        let _ = tx.send(ProgressEvent {
            tool,
            stage: last.stage,
            processed: last.processed,
            total: last.total,
            current_path: last.path,
            elapsed_ms: self.active_elapsed_ms(),
            message: last.message,
            path_is_location: last.path_is_location,
            bytes_done: last.bytes_done,
            bytes_total: last.bytes_total,
        });
    }

    /// 有效扫描耗时：墙钟减去累计暂停（含当前未结束的暂停）。
    pub fn active_elapsed_ms(&self) -> u64 {
        let wall = self.start.lock().elapsed();
        let mut paused = *self.paused_total.lock();
        if let Some(ps) = *self.pause_started.lock() {
            paused = paused.saturating_add(ps.elapsed());
        }
        wall.saturating_sub(paused).as_millis() as u64
    }

    pub fn error_log(&self) -> &ScanErrorLog {
        &self.errors
    }

    pub fn stop_flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.stop)
    }

    pub fn pause_flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.pause)
    }

    pub fn request_stop(&self) {
        self.stop.store(true, Ordering::SeqCst);
        self.state.store(ScanState::Stopping as u8, Ordering::SeqCst);
        // 停止优先：清外部暂停，避免仅检查 pause、忽略 stop 的路径卡死
        self.pause.store(false, Ordering::SeqCst);
        czkawka_core::set_external_pause(false);
        self.finish_pause_clock();
    }

    pub fn request_pause(&self) {
        self.pause.store(true, Ordering::SeqCst);
        self.state.store(ScanState::Paused as u8, Ordering::SeqCst);
        czkawka_core::set_external_pause(true);
        let mut ps = self.pause_started.lock();
        if ps.is_none() {
            *ps = Some(Instant::now());
        }
    }

    pub fn request_resume(&self) {
        self.pause.store(false, Ordering::SeqCst);
        czkawka_core::set_external_pause(false);
        self.finish_pause_clock();
        if !self.stop.load(Ordering::SeqCst) {
            self.state.store(ScanState::Running as u8, Ordering::SeqCst);
        }
    }

    fn finish_pause_clock(&self) {
        if let Some(ps) = self.pause_started.lock().take() {
            let mut total = self.paused_total.lock();
            *total = total.saturating_add(ps.elapsed());
        }
    }

    pub fn reset(&self) {
        self.stop.store(false, Ordering::SeqCst);
        self.pause.store(false, Ordering::SeqCst);
        czkawka_core::set_external_pause(false);
        self.state.store(ScanState::Running as u8, Ordering::SeqCst);
        self.processed.store(0, Ordering::SeqCst);
        self.total.store(0, Ordering::SeqCst);
        self.errors.clear();
        *self.start.lock() = Instant::now();
        *self.paused_total.lock() = Duration::ZERO;
        *self.pause_started.lock() = None;
        *self.last.lock() = None;
        self.clear_live_result();
    }

    pub fn is_stop_requested(&self) -> bool {
        self.stop.load(Ordering::SeqCst)
    }

    pub fn is_pause_requested(&self) -> bool {
        self.pause.load(Ordering::SeqCst)
    }

    /// 在条目边界调用：若暂停则阻塞直到继续或停止。
    pub fn wait_if_paused(&self) {
        while self.pause.load(Ordering::SeqCst) && !self.stop.load(Ordering::SeqCst) {
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
    }

    pub fn set_total(&self, total: u64) {
        self.total.store(total, Ordering::SeqCst);
    }

    pub fn report(&self, stage: &str, path: Option<PathBuf>, message: &str) {
        let processed = self.processed.fetch_add(1, Ordering::SeqCst) + 1;
        self.emit(stage, processed, path, message);
    }

    /// 只更新已处理计数，不刷新界面（供节流路径使用）。
    pub fn set_processed(&self, processed: u64) {
        self.processed.store(processed, Ordering::SeqCst);
    }

    pub fn processed(&self) -> u64 {
        self.processed.load(Ordering::SeqCst)
    }

    /// 用当前已处理计数上报一次进度。
    pub fn emit_progress(&self, stage: &str, path: Option<PathBuf>, message: &str) {
        let processed = self.processed.load(Ordering::SeqCst);
        self.emit(stage, processed, path, message);
    }

    pub fn report_at(&self, stage: &str, processed: u64, path: Option<PathBuf>, message: &str) {
        self.processed.store(processed, Ordering::SeqCst);
        self.emit(stage, processed, path, message);
    }

    pub fn emit_stage(&self, stage: &str, message: &str) {
        let processed = self.processed.load(Ordering::SeqCst);
        self.emit(stage, processed, None, message);
    }

    fn emit(&self, stage: &str, processed: u64, path: Option<PathBuf>, message: &str) {
        let Some(tx) = self.progress_tx.lock().clone() else {
            return;
        };
        let elapsed_ms = self.active_elapsed_ms();
        let tool = self.tool_name.lock().clone();
        let bytes = *self.bytes.lock();
        let path_is_location = self.location_flag.load(Ordering::SeqCst);
        // done/start 不作为心跳快照（避免结束后还刷「结束」帧）
        if stage != "done" && stage != "start" {
            *self.last.lock() = Some(LastProgress {
                stage: stage.to_string(),
                processed,
                total: self.total.load(Ordering::SeqCst),
                path: path.clone(),
                message: message.to_string(),
                path_is_location,
                bytes_done: bytes.0,
                bytes_total: bytes.1,
            });
        }
        let _ = tx.send(ProgressEvent {
            tool,
            stage: stage.into(),
            processed,
            total: self.total.load(Ordering::SeqCst),
            current_path: path,
            elapsed_ms,
            message: message.into(),
            path_is_location,
            bytes_done: bytes.0,
            bytes_total: bytes.1,
        });
    }

    pub fn set_state(&self, s: ScanState) {
        self.state.store(s as u8, Ordering::SeqCst);
    }

    /// 发布扫描中的中间结果；世代号递增，供界面去重刷新。
    pub fn publish_live(&self, result: ToolResult) {
        let mut slot = self.live_result.lock();
        let old = slot.replace(result);
        self.live_gen.fetch_add(1, Ordering::SeqCst);
        drop(slot);
        drop(old);
    }

    pub fn clear_live_result(&self) {
        *self.live_result.lock() = None;
        // 不重置 gen，避免界面把清空当成「新结果」误刷
    }

    pub fn live_generation(&self) -> u64 {
        self.live_gen.load(Ordering::SeqCst)
    }

    /// 单消费者取走最新结果。发布线程持锁时留到下一帧，避免在界面线程等待或克隆。
    pub fn take_live_if_newer(&self, seen: &mut u64) -> Option<ToolResult> {
        let generation = self.live_gen.load(Ordering::SeqCst);
        if generation == 0 || generation == *seen {
            return None;
        }
        let mut slot = self.live_result.try_lock()?;
        *seen = self.live_generation();
        slot.take()
    }

    pub fn state(&self) -> ScanState {
        match self.state.load(Ordering::SeqCst) {
            1 => ScanState::Running,
            2 => ScanState::Paused,
            3 => ScanState::Stopping,
            4 => ScanState::Finished,
            5 => ScanState::Cancelled,
            _ => ScanState::Idle,
        }
    }
}

#[cfg(test)]
mod elapsed_tests {
    use super::*;
    use std::thread;
    use std::time::Duration;

    #[test]
    fn live_result_moves_without_cloning_and_busy_slot_retries() {
        let control = ScanControl::new();
        let path = PathBuf::from("tree");
        let storage = path.as_os_str().as_encoded_bytes().as_ptr();
        control.publish_live(ToolResult::DiskUsage {
            root: crate::model::DiskNode {
                path, name: "tree".into(), logical_size: 0, allocated_size: 0,
                is_dir: true, children: Vec::new(),
            },
            incomplete: true,
        });
        let mut seen = 0;
        let held = control.live_result.lock();
        assert!(control.take_live_if_newer(&mut seen).is_none());
        assert_eq!(seen, 0);
        drop(held);
        let Some(ToolResult::DiskUsage { root, .. }) = control.take_live_if_newer(&mut seen) else {
            panic!("live result lost");
        };
        assert_eq!(root.path.as_os_str().as_encoded_bytes().as_ptr(), storage);
        assert_eq!(seen, control.live_generation());
        assert!(control.live_result.lock().is_none());
        assert!(control.take_live_if_newer(&mut seen).is_none());
    }

    #[test]
    fn active_elapsed_excludes_pause() {
        let c = ScanControl::new();
        let (tx, rx) = crossbeam_channel::unbounded();
        c.attach_progress(tx, "t");
        c.set_state(ScanState::Running);
        c.emit_stage("hashing", "x");
        thread::sleep(Duration::from_millis(120));
        c.request_pause();
        thread::sleep(Duration::from_millis(300));
        c.request_resume();
        thread::sleep(Duration::from_millis(80));
        c.emit_stage("hashing", "y");
        let events: Vec<_> = rx.try_iter().collect();
        let last = events.last().expect("event");
        // 暂停约 300ms 不应计入；总有效耗时应明显小于墙钟
        assert!(
            last.elapsed_ms < 350,
            "elapsed_ms={} should exclude ~300ms pause",
            last.elapsed_ms
        );
        assert!(
            last.elapsed_ms >= 150,
            "elapsed_ms={} should still count active time",
            last.elapsed_ms
        );
    }

    #[test]
    fn heartbeat_refreshes_elapsed_while_running() {
        let c = ScanControl::new();
        let (tx, rx) = crossbeam_channel::unbounded();
        c.attach_progress(tx, "t");
        c.set_state(ScanState::Running);
        c.set_total(10);
        c.report_at("comparing", 0, Some(PathBuf::from("/tmp/x")), "cmp");
        thread::sleep(Duration::from_millis(600));
        c.set_state(ScanState::Finished);
        let events: Vec<_> = rx.try_iter().collect();
        let cmp: Vec<_> = events.iter().filter(|e| e.stage == "comparing").collect();
        assert!(cmp.len() >= 2, "heartbeat should reemit, got {}", cmp.len());
        let first = cmp[0].elapsed_ms;
        let last = cmp.last().unwrap().elapsed_ms;
        assert!(last > first, "elapsed should advance via heartbeat: {first} -> {last}");
        assert_eq!(cmp.last().unwrap().processed, 0);
        assert_eq!(cmp.last().unwrap().current_path.as_deref(), Some(std::path::Path::new("/tmp/x")));
    }
}
