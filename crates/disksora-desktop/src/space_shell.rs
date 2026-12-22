//! One private, prewarmed process per live Windows context menu. No pointers,
//! command offsets, executable names or COM objects cross the process boundary.
use crossbeam_channel::{Receiver, Sender, bounded, unbounded};
use serde::{Deserialize, Serialize};
use std::io::{self, BufRead, BufReader, Write};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

#[cfg(windows)]
mod icons;
#[cfg(windows)]
mod native;
#[cfg(windows)]
pub(super) use native::{dialog, file_clipboard, run_if_host};

pub const ROOT: i32 = 0;
#[cfg(windows)]
pub const APPS: i32 = -1;
pub const INVOKED: i32 = -2;
#[cfg(windows)]
pub const PROPERTIES: i32 = -3;
const MAX_FRAME: usize = 12 * 1024 * 1024;
#[cfg(windows)]
const TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Debug, Deserialize, Serialize)]
pub enum Request {
    Query(Vec<u16>),
    // Positive numbers are opaque, session-local indices assigned by the host.
    Expand(i32),
    Invoke(i32),
}

#[derive(Debug, Default, Deserialize, Serialize)]
pub struct Item {
    pub token: i32,
    #[serde(default)]
    pub stock: String,
    pub label: String,
    pub shortcut: String,
    pub access: String,
    pub enabled: bool,
    pub branch: bool,
    pub checked: bool,
    pub divider: bool,
    pub icon: Vec<u8>, // fixed 16 x 16 straight RGBA, or empty
}

#[derive(Debug, Deserialize, Serialize)]
pub enum Reply {
    Menu(Vec<Item>),
    Done,
    Blocked,
    Failed,
    Timeout,
}

// Line framing permits inspection without deserialising native data. Refuse
// unbounded output, partial frames, and unrelated extension console output.
fn receive<T: serde::de::DeserializeOwned>(input: &mut impl BufRead) -> io::Result<T> {
    use std::io::Read;
    let mut bytes = Vec::new();
    input.take(MAX_FRAME as u64).read_until(b'\n', &mut bytes)?;
    if bytes.last() != Some(&b'\n') {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(serde_json::from_slice(&bytes)?)
}

fn send(output: &mut impl Write, value: &impl Serialize) -> io::Result<()> {
    let mut bytes = serde_json::to_vec(value)?;
    if bytes.len() >= MAX_FRAME {
        return Err(io::ErrorKind::InvalidData.into());
    }
    bytes.push(b'\n');
    output.write_all(&bytes)?;
    output.flush()
}

fn caption(raw: &str) -> (String, String, String) {
    let (label, shortcut) = raw.split_once('\t').unwrap_or((raw, ""));
    let mut chars = label.chars();
    let mut mnemonic = String::new();
    let mut display = String::new();
    while let Some(ch) = chars.next() {
        if ch == '&' {
            if let Some(next) = chars.next() {
                if next != '&' {
                    mnemonic = next.to_lowercase().collect();
                }
                display.push(next);
            }
        } else {
            display.push(ch);
        }
    }
    (display.trim().into(), shortcut.trim().into(), mnemonic)
}

// Some extensions omit GCS_VERBW. Match whole names only, never "Open with
// Code", "Copy to..." etc. Never collapse a submenu into its parent.
fn duplicate(verb: &str, label: &str) -> bool {
    if matches!(
        verb.to_ascii_lowercase().as_str(),
        "open"
            | "openas"
            | "openwith"
            | "cut"
            | "copy"
            | "rename"
            | "delete"
            | "properties"
            | "copyaspath"
            | "copypath"
            | "explore"
    ) {
        return true;
    }
    let text = label.trim_end_matches(['.', '…', ' ']);
    let text = match text.rsplit_once('(') {
        Some((s, key)) if key.len() == 2 && key.ends_with(')') => s.trim_end(),
        _ => text,
    };
    matches!(
        text.to_ascii_lowercase().as_str(),
        "open"
            | "open with"
            | "cut"
            | "copy"
            | "rename"
            | "delete"
            | "properties"
            | "copy as path"
            | "copy path"
            | "打开"
            | "開啟"
            | "打开方式"
            | "開啟方式"
            | "剪切"
            | "剪下"
            | "复制"
            | "複製"
            | "重命名"
            | "重新命名"
            | "删除"
            | "刪除"
            | "属性"
            | "內容"
            | "屬性"
            | "复制路径"
            | "复制为路径"
            | "複製為路徑"
    )
}

// A dedicated I/O thread means the deadline also covers blocked writes.
// Only the supervisor owns Child, and it never kills a process by name.
struct Host {
    process: Child,
    requests: Sender<Request>,
    replies: Receiver<Reply>,
}

impl Drop for Host {
    fn drop(&mut self) {
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}

impl Host {
    fn start(mut cmd: Command) -> io::Result<Self> {
        let mut process = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let mut input = process.stdin.take().unwrap();
        let mut output = BufReader::new(process.stdout.take().unwrap());
        let (tx, requests) = bounded(1);
        let (replies, rx) = bounded(1);
        std::thread::spawn(move || {
            for request in requests {
                if send(&mut input, &request).is_err() {
                    break;
                }
                let Ok(reply) = receive(&mut output) else {
                    break;
                };
                if replies.send(reply).is_err() {
                    break;
                }
            }
        });
        Ok(Self {
            process,
            requests: tx,
            replies: rx,
        })
    }

    fn wait(&mut self, deadline: Instant) -> Option<Reply> {
        // A launched application may inherit a pipe. Check the host as well.
        loop {
            match self.replies.recv_timeout(Duration::from_millis(25)) {
                Ok(reply) => {
                    // Give the host a chance to release the menu, COM objects
                    // and apartment normally after the final response.
                    let grace = Instant::now() + Duration::from_secs(1);
                    while Instant::now() < grace && matches!(self.process.try_wait(), Ok(None)) {
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    return Some(reply);
                }
                Err(crossbeam_channel::RecvTimeoutError::Disconnected) => return None,
                _ => {}
            }
            if self.process.try_wait().ok()?.is_some() {
                return self.replies.recv_timeout(Duration::from_millis(100)).ok();
            }
            if Instant::now() >= deadline {
                return None;
            }
        }
    }
}

pub enum Job {
    Request(i32, Request),
    Close(i32),
}

#[cfg(windows)]
pub fn prewarm(notify: impl Fn(i32, i32, Reply) + Send + Sync + 'static) -> Sender<Job> {
    supervise(
        || {
            let mut cmd = Command::new(std::env::current_exe()?);
            cmd.arg("--space-shell");
            Host::start(cmd)
        },
        TIMEOUT,
        notify,
    )
}

fn supervise(
    start: impl Fn() -> io::Result<Host> + Send + 'static,
    timeout: Duration,
    notify: impl Fn(i32, i32, Reply) + Send + Sync + 'static,
) -> Sender<Job> {
    let (tx, jobs) = unbounded();
    std::thread::spawn(move || {
        let notify = std::sync::Arc::new(notify);
        let mut host = start().ok();
        let mut session = None;
        let mut pending = None;
        while let Ok(job) = pending.take().map(Ok).unwrap_or_else(|| jobs.recv()) {
            let Job::Request(id, request) = job else {
                if let Job::Close(id) = job
                    && session == Some(id)
                {
                    drop(host.take());
                    session = None;
                    host = start().ok();
                }
                continue;
            };
            let parent = match request {
                Request::Query(_) => {
                    if session.is_some()
                        || host
                            .as_mut()
                            .is_some_and(|h| !matches!(h.process.try_wait(), Ok(None)))
                    {
                        drop(host.take());
                    }
                    if host.is_none() {
                        host = start().ok();
                    }
                    session = Some(id);
                    ROOT
                }
                _ if session != Some(id) => {
                    notify(
                        id,
                        if matches!(request, Request::Invoke(_)) {
                            INVOKED
                        } else {
                            ROOT
                        },
                        Reply::Failed,
                    );
                    continue;
                }
                Request::Expand(parent) => parent,
                Request::Invoke(_) => {
                    // Detach only an explicit invocation. Closing the flyout must
                    // never terminate a dialog the user has just opened.
                    if let Some(mut executing) = host.take() {
                        let done = notify.clone();
                        std::thread::spawn(move || {
                            let _ = executing.requests.send(request);
                            let reply = executing
                                .wait(Instant::now() + Duration::from_secs(600))
                                .unwrap_or(Reply::Failed);
                            done(id, INVOKED, reply);
                        });
                    } else {
                        notify(id, INVOKED, Reply::Failed);
                    }
                    session = None;
                    host = start().ok();
                    continue;
                }
            };
            let Some(live) = host.as_mut() else {
                notify(id, parent, Reply::Failed);
                session = None;
                continue;
            };
            let deadline = Instant::now() + timeout;
            let reply = if live.requests.send(request).is_err() {
                Reply::Failed
            } else {
                loop {
                    match live.replies.recv_timeout(Duration::from_millis(20)) {
                        Ok(reply) => break reply,
                        Err(crossbeam_channel::RecvTimeoutError::Disconnected) => {
                            break Reply::Failed;
                        }
                        _ => {}
                    }
                    if !matches!(live.process.try_wait(), Ok(None)) {
                        break Reply::Failed;
                    }
                    if Instant::now() >= deadline {
                        break Reply::Timeout;
                    }
                    if pending.is_none() {
                        match jobs.try_recv() {
                            Ok(next) => pending = Some(next),
                            Err(crossbeam_channel::TryRecvError::Disconnected) => return,
                            _ => {}
                        }
                    }
                    if matches!(&pending, Some(Job::Close(s)) if *s == id)
                        || matches!(pending, Some(Job::Request(_, Request::Query(_))))
                    {
                        break Reply::Failed;
                    }
                }
            };
            if !matches!(reply, Reply::Menu(_)) {
                drop(host.take());
                session = None;
                host = start().ok();
            }
            notify(id, parent, reply);
        }
    });
    tx
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn separates_accelerators_without_hiding_extension_commands() {
        let (name, shortcut, key) = caption("移到 && 保存(&M)\tCtrl+M");
        assert_eq!(
            (name.as_str(), shortcut.as_str(), key.as_str()),
            ("移到 & 保存(M)", "Ctrl+M", "m")
        );
        for verb in [
            "properties",
            "open",
            "CuT",
            "Delete",
            "rename",
            "copyaspath",
            "openas",
        ] {
            assert!(duplicate(verb, "localized title"));
        }
        for name in ["打开(&O)", "&Copy\tCtrl+C", "內容(&R)", "打开方式(&H)…"] {
            assert!(duplicate("", &caption(name).0));
        }
        for title in [
            "Open with Code",
            "复制到…",
            "Send to",
            "打开文件位置",
            "Create Link",
        ] {
            assert!(!duplicate("", title));
        }
    }

    #[test]
    fn framing_preserves_icons_disabled_items_and_non_unicode_paths() {
        let mut pipe = Vec::new();
        send(
            &mut pipe,
            &Reply::Menu(vec![Item {
                token: 13,
                label: "应用".into(),
                checked: true,
                icon: vec![123; 1024],
                branch: true,
                ..Item::default()
            }]),
        )
        .unwrap();
        let Reply::Menu(rows) = receive(&mut &pipe[..]).unwrap() else {
            panic!()
        };
        assert!(rows[0].checked && rows[0].branch && !rows[0].enabled);
        assert_eq!(rows[0].icon.len(), 1024);
        pipe.pop();
        assert!(receive::<Reply>(&mut &pipe[..]).is_err());
        pipe.clear();
        send(&mut pipe, &Request::Query(vec![0xd800, 97])).unwrap();
        assert!(
            matches!(receive::<Request>(&mut &pipe[..]),Ok(Request::Query(v)) if v == [0xd800,97])
        );
    }

    #[cfg(unix)]
    #[test]
    fn supervisor_replaces_stalls_and_crashes_but_never_replays_a_command() {
        // Real child processes and pipes, no dependency on a desktop session.
        // The child accepts Invoke only after its own Query and Expand.
        let start = || {
            let mut cmd = Command::new("python3");
            cmd.args([
                "-u",
                "-c",
                r#"
import sys,json,time
opened=False
expanded=False
for line in sys.stdin:
    message = json.loads(line)
    if message == {'Query':[1]}: time.sleep(5)
    if message == {'Query':[2]}: sys.exit(1)
    if 'Query' in message:
        opened=True
    if message == {'Expand':7} and opened:
        expanded=True
    if 'Invoke' in message:
        print(json.dumps('Done' if expanded and message['Invoke']==8 else 'Failed'))
        break
    print('{"Menu":[]}')
"#,
            ]);
            Host::start(cmd)
        };
        let (tx, rx) = unbounded();
        let client = supervise(start, Duration::from_millis(500), move |id, key, r| {
            let _ = tx.send((id, key, r));
        });
        let ask = |id, req| {
            client.send(Job::Request(id, req)).unwrap();
            rx.recv_timeout(Duration::from_secs(3)).unwrap()
        };
        assert!(matches!(
            ask(1, Request::Query(vec![1])),
            (1, ROOT, Reply::Timeout)
        ));
        assert!(matches!(
            ask(2, Request::Query(vec![2])),
            (2, ROOT, Reply::Failed)
        ));
        assert!(matches!(
            ask(3, Request::Query(vec![3])),
            (3, ROOT, Reply::Menu(_))
        ));
        assert!(matches!(
            ask(2, Request::Invoke(8)),
            (2, INVOKED, Reply::Failed)
        ));
        assert!(matches!(ask(3, Request::Expand(7)), (3, 7, Reply::Menu(_))));
        assert!(matches!(
            ask(3, Request::Invoke(8)),
            (3, INVOKED, Reply::Done)
        ));
        client.send(Job::Close(3)).unwrap();
        assert!(matches!(
            ask(3, Request::Invoke(8)),
            (3, INVOKED, Reply::Failed)
        ));
        assert!(matches!(
            ask(4, Request::Query(vec![4])),
            (4, ROOT, Reply::Menu(_))
        ));
        client.send(Job::Close(4)).unwrap();
    }
}
