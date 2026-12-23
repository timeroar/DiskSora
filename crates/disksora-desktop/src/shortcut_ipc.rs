//! Hand Explorer shortcut requests to the desktop in this Windows session.
//! Only accept a validated .lnk path, never an arbitrary command line.
use disksora_uninstall::shell::{self, Launch};
use std::{
    fs::{File, OpenOptions},
    io::{self, Read, Write},
    os::windows::{
        fs::OpenOptionsExt,
        io::{AsRawHandle, FromRawHandle},
    },
};
use windows::{
    Win32::{
        Foundation::{ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED, HANDLE},
        Storage::FileSystem::{
            FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_INBOUND, SECURITY_SQOS_PRESENT,
        },
        System::{Pipes::*, RemoteDesktop::ProcessIdToSessionId},
        UI::WindowsAndMessaging::AllowSetForegroundWindow,
    },
    core::HSTRING,
};

const LIMIT: usize = 65536;

fn server(name: &str) -> io::Result<File> {
    // SAFETY: the name is live for the call and File owns the new synchronous handle.
    unsafe {
        let handle = CreateNamedPipeW(
            &HSTRING::from(name),
            PIPE_ACCESS_INBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_TYPE_MESSAGE | PIPE_READMODE_MESSAGE | PIPE_REJECT_REMOTE_CLIENTS,
            1,
            0,
            LIMIT as u32,
            0,
            None,
        );
        if handle.is_invalid() {
            return Err(io::Error::last_os_error());
        }
        Ok(File::from_raw_handle(handle.0))
    }
}

fn send(name: &str, path: &str) -> io::Result<()> {
    let mut client = OpenOptions::new()
        .write(true)
        .security_qos_flags(SECURITY_SQOS_PRESENT.0)
        .open(name)?;
    // SAFETY: the client handle remains open. Grant foreground activation to the receiving window.
    unsafe {
        let mut pid = 0;
        if GetNamedPipeServerProcessId(HANDLE(client.as_raw_handle()), &mut pid).is_ok() {
            let _ = AllowSetForegroundWindow(pid);
        }
    }
    client.write_all(path.as_bytes())?;
    // Keep the client connected until the server has consumed this message.
    let _ = client.sync_all();
    Ok(())
}

fn receive(mut pipe: File, tx: async_channel::Sender<String>) {
    let handle = HANDLE(pipe.as_raw_handle());
    let mut buf = vec![0; LIMIT];
    loop {
        // SAFETY: the pipe stays open for the entire loop. A client may connect before this call.
        if let Err(e) = unsafe { ConnectNamedPipe(handle, None) }
            && e.code() != ERROR_PIPE_CONNECTED.to_hresult()
        {
            break;
        }
        let message = pipe
            .read(&mut buf)
            .ok()
            .and_then(|n| std::str::from_utf8(&buf[..n]).ok());
        // SAFETY: read has completed, the handle is still owned by pipe.
        let _ = unsafe { DisconnectNamedPipe(handle) };
        let path = match message {
            Some("activate") => String::new(),
            Some(raw)
                if let Some(Launch::UninstallShortcut(path)) =
                    shell::launch(&["--uninstall-shortcut".into(), raw.into()]) =>
            {
                path
            }
            _ => continue,
        };
        if tx.send_blocking(path).is_err() {
            break;
        }
    }
}

/// Err means the launcher should exit before initializing the GUI.
pub fn listen_or_forward() -> Result<Option<async_channel::Receiver<String>>, ()> {
    let mut session = 0;
    // SAFETY: the output pointer is valid for the call.
    if unsafe { ProcessIdToSessionId(std::process::id(), &mut session) }.is_err() {
        return Ok(None);
    }
    let name = format!(r"\\.\pipe\DiskSora.Shortcut.v1.{session}");
    if let Ok(pipe) = server(&name) {
        let (tx, rx) = async_channel::bounded(8);
        std::thread::spawn(move || receive(pipe, tx));
        return Ok(Some(rx));
    }
    let args: Vec<_> = std::env::args().skip(1).collect();
    let path = match shell::launch(&args) {
        Some(Launch::UninstallShortcut(path)) => path,
        None if args.is_empty() => "activate".into(),
        _ => return Ok(None),
    };
    for _ in 0..10 {
        match send(&name, &path) {
            Ok(()) => return Err(()),
            Err(e) if e.raw_os_error() == Some(ERROR_PIPE_BUSY.0 as i32) => {
                std::thread::sleep(std::time::Duration::from_millis(30))
            }
            Err(_) => return Ok(None),
        }
    }
    // An existing instance is still processing requests. Do not start another window.
    crate::operations::info("DiskSora", &disksora_software::t("shortcut.busy"));
    Err(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_shortcut_paths_reach_the_desktop() {
        let name = format!(r"\\.\pipe\DiskSora.Test.{}", std::process::id());
        let pipe = server(&name).unwrap();
        assert!(server(&name).is_err());
        let (tx, rx) = async_channel::bounded(2);
        std::thread::spawn(move || receive(pipe, tx));
        send(&name, r"C:\Other.exe").unwrap();
        let path = r"C:\Desktop\测试 雷达.lnk";
        for _ in 0..100 {
            if send(&name, path).is_ok() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        for _ in 0..100 {
            if let Ok(received) = rx.try_recv() {
                assert_eq!(received, path);
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        panic!("no shortcut was forwarded");
    }
}
