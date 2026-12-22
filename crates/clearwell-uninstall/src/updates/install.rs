//! A package manager owns the installation. Only its console is hidden. Never terminate
//! an installer mid-write or wait indefinitely for a detached child to close an inherited pipe.
use super::{CREATE_NO_WINDOW, Update, shell, upgrade_line};
use std::{
    io::{self, Read},
    os::windows::process::CommandExt,
    process::Stdio,
    sync::{Arc, Mutex},
    thread,
    time::Duration,
};

/// `None` means the manager or a valid, targeted command is unavailable.
pub fn install_update(update: &Update, output: &dyn Fn(String)) -> io::Result<Option<i32>> {
    let Some(line) = upgrade_line(update) else {
        return Ok(None);
    };
    run_hidden(&line, output).map(Some)
}

fn run_hidden(line: &str, output: &dyn Fn(String)) -> io::Result<i32> {
    let (reader, writer) = io::pipe()?;
    let mut child = shell(line)
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(writer.try_clone()?)
        .stderr(writer)
        .spawn()?;
    // Drain both streams even while the UI is collapsed. Keep only the latest line so
    // a noisy build cannot flood the UI channel or create an unbounded transcript.
    let latest = Arc::new(Mutex::new(None));
    let sink = latest.clone();
    let drain =
        thread::spawn(move || read_output(reader, |text| *sink.lock().unwrap() = Some(text)));
    let publish = || {
        let next = latest.lock().unwrap().take();
        if let Some(text) = next {
            output(text);
        }
    };
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        publish();
        thread::sleep(Duration::from_millis(120));
    };
    for _ in 0..20 {
        if drain.is_finished() {
            break;
        }
        thread::sleep(Duration::from_millis(10));
    }
    publish();
    Ok(status.code().unwrap_or(-1))
}

fn read_output(mut reader: impl Read, mut publish: impl FnMut(String)) {
    let mut buf = [0; 4096];
    let mut line = Vec::new();
    let mut flush = |line: &mut Vec<u8>| {
        let text = String::from_utf8_lossy(line);
        let text = text.trim();
        if !text.is_empty() && !matches!(text, "-" | "/" | "\\" | "|") {
            publish(text.to_owned());
        }
        line.clear();
    };
    while let Ok(n) = reader.read(&mut buf) {
        if n == 0 {
            break;
        }
        for &b in &buf[..n] {
            if matches!(b, b'\n' | b'\r') {
                flush(&mut line);
            } else if !b.is_ascii_control() && line.len() < 1024 {
                line.push(b);
            }
        }
    }
    flush(&mut line);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn handles_progress_overwrites_and_unterminated_output() {
        let mut lines = vec![];
        read_output(&b"\r-\r10%\r20%\r\nlast"[..], |s| lines.push(s));
        assert_eq!(lines, ["10%", "20%", "last"]);
        read_output(&[b'x'; 16000][..], |s| assert_eq!(s.len(), 1024));
    }
    #[test]
    fn captures_console_text_and_exit_code_without_installing() {
        let lines = std::cell::RefCell::new(Vec::new());
        let code = run_hidden("echo test & echo warning 1>&2 & exit /b 17", &|s| {
            lines.borrow_mut().push(s)
        })
        .unwrap();
        assert_eq!(code, 17);
        assert_eq!(lines.borrow().last().unwrap(), "warning");
    }
}
