//! A decoder can block inside a library call. Only the read-only broken-file
//! scan runs in a child, so stopping it never abandons work on the UI process.
use crossbeam_channel::{Sender, unbounded};
use disksora_engine::{
    ProgressEvent, ScanControl, ScanRequest, ScanRunner, ScanState, ToolKind, ToolResult,
    config::{AppConfig, Preset},
};
use serde::{Deserialize, Serialize};
use std::{
    io::{self, BufRead, BufReader, Write},
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

#[derive(Serialize, Deserialize)]
enum Message {
    Progress(ProgressEvent),
    Preview(ToolResult),
    Done(Result<ToolResult, String>, Vec<String>),
}
fn send(m: Message) -> anyhow::Result<()> {
    let mut out = io::stdout().lock();
    out.write_all(b"CW:")?;
    serde_json::to_writer(&mut out, &m)?;
    out.write_all(b"\n")?;
    out.flush()?;
    Ok(())
}

pub fn worker(mut cfg: AppConfig) -> anyhow::Result<()> {
    let mut line = String::new();
    io::stdin().read_line(&mut line)?;
    let (p, cache, hide): (Preset, bool, bool) = serde_json::from_str(&line)?;
    cfg.use_cache = cache;
    cfg.hide_hard_links = hide;
    let ctl = ScanControl::new();
    let (tx, rx) = unbounded();
    let scan = ScanRunner::prepare(
        crate::scan::request(ToolKind::BrokenFiles, &p, &cfg),
        ctl.clone(),
        Some(tx),
    );
    let input = ctl.clone();
    thread::spawn(move || {
        for line in io::stdin().lock().lines().map_while(Result::ok) {
            match line.as_str() {
                "stop" => input.request_stop(),
                "pause" => input.request_pause(),
                "resume" => input.request_resume(),
                _ => (),
            }
        }
        // Parent window was closed.
        std::process::exit(0)
    });
    let live = ctl.clone();
    let progress = thread::spawn(move || {
        let mut seen = 0;
        for e in rx {
            if send(Message::Progress(e)).is_err() {
                break;
            }
            if let Some(mut data) = live.take_live_if_newer(&mut seen) {
                if let ToolResult::Flat { items, .. } = &mut data {
                    items.truncate(64);
                }
                if send(Message::Preview(data)).is_err() {
                    break;
                }
            }
        }
    });
    let result = scan().map_err(|e| e.to_string());
    let _ = progress.join();
    send(Message::Done(result, ctl.error_log().snapshot()))
}

pub fn run(
    req: ScanRequest,
    ctl: ScanControl,
    tx: Sender<ProgressEvent>,
) -> anyhow::Result<ToolResult> {
    let mut command = Command::new(std::env::current_exe()?);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    if crate::flag("--portable") {
        command.arg("--portable");
    }
    let p = Preset {
        included: req.included,
        excluded: req.excluded,
        reference: req.reference,
        recursive: req.recursive,
        allowed_extensions: req.allowed_extensions,
        excluded_extensions: req.excluded_extensions,
        broken_files: req.broken_files,
        min_size: req.duplicate.min_size,
        max_size: req.duplicate.max_size,
        ..Default::default()
    };
    let data = serde_json::to_string(&(p, req.use_cache, req.duplicate.hide_hard_links))?;
    let mut child = command
        .arg("--broken-worker")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut input = child.stdin.take().unwrap();
    let output = child.stdout.take().unwrap();
    let monitor = ctl.clone();
    let reader = thread::spawn(move || {
        let mut preview = None;
        for line in BufReader::new(output).lines().map_while(Result::ok) {
            let Some(raw) = line.strip_prefix("CW:") else {
                continue;
            };
            match serde_json::from_str(raw) {
                Ok(Message::Progress(e)) => {
                    monitor.set_processed(e.processed);
                    let _ = tx.send(e);
                }
                Ok(Message::Preview(data)) => {
                    preview = Some(data.clone());
                    monitor.publish_live(data);
                }
                Ok(Message::Done(result, errors)) => {
                    monitor.error_log().extend(errors);
                    return Some(result);
                }
                Err(_) => (),
            }
        }
        preview.filter(|_| monitor.is_stop_requested()).map(Ok)
    });
    let mut paused = false;
    let mut stopping = None;
    if let Err(e) = writeln!(input, "{data}") {
        let _ = child.kill();
        let _ = child.wait();
        return Err(e.into());
    }
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if ctl.is_stop_requested() {
            if stopping.is_none() {
                let _ = writeln!(input, "stop");
            }
            if stopping.get_or_insert_with(Instant::now).elapsed() >= Duration::from_millis(450) {
                let _ = child.kill();
                break child.wait()?;
            }
        } else if paused != ctl.is_pause_requested() {
            paused = !paused;
            let _ = writeln!(input, "{}", if paused { "pause" } else { "resume" });
        }
        thread::sleep(Duration::from_millis(20));
    };
    let result = reader.join().ok().flatten();
    if ctl.is_stop_requested() {
        ctl.set_state(ScanState::Cancelled);
        let items = match result {
            Some(Ok(ToolResult::Flat { items, .. })) => items,
            _ => Vec::new(),
        };
        return Ok(ToolResult::Flat {
            items,
            incomplete: true,
            tool: ToolKind::BrokenFiles.zh_name().into(),
        });
    }
    ctl.set_state(ScanState::Finished);
    anyhow::ensure!(
        status.success(),
        "{} ({status})",
        crate::ui::title(ToolKind::BrokenFiles)
    );
    result
        .ok_or_else(|| anyhow::anyhow!("Broken file worker returned no result"))?
        .map_err(anyhow::Error::msg)
}
