//! Runs on the host's main STA, including WM_INITMENUPOPUP and InvokeCommand.
//! The GUI only uses dialog() and file_clipboard(), neither loads a handler.
use super::*;
use disksora_engine::cloud_file;
use std::ffi::OsString;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::{E_INVALIDARG, E_NOTIMPL, LPARAM, LRESULT, POINTL, WPARAM};
use windows::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_REPARSE_POINT, GetFileAttributesW, INVALID_FILE_ATTRIBUTES,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree, IDataObject, IPersistFile,
};
use windows::Win32::System::Ole::{
    DROPEFFECT_COPY, DROPEFFECT_MOVE, OleInitialize, OleUninitialize,
};
use windows::Win32::System::Ole::{DROPEFFECT_LINK, DROPEFFECT_NONE, IDropTarget};
use windows::Win32::System::SystemServices::{MK_CONTROL, MK_LBUTTON};
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Interface, PCSTR, PCWSTR, PSTR, PWSTR};

const FLAG: &str = "--space-shell";
const FIRST: u32 = 1;
const LAST: u32 = 0x7fff;

#[cfg(test)]
mod tests;

fn wide(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain([0]).collect()
}

fn permitted(path: &Path) -> bool {
    if !path.is_absolute() || !cloud_file::is_local(path) {
        return false;
    }
    let attr = unsafe { GetFileAttributesW(PCWSTR(wide(path).as_ptr())) };
    attr != INVALID_FILE_ATTRIBUTES
        && attr & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0
        && !cloud_file::recall_required(attr)
}

pub(crate) fn file_clipboard(paths: &[std::path::PathBuf], cut: bool) -> io::Result<()> {
    use clipboard_win::{Clipboard, raw};
    if paths.is_empty() || !paths.iter().all(|path| permitted(path)) {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    let effect =
        raw::register_format("Preferred DropEffect").ok_or_else(io::Error::last_os_error)?;
    let effect_value = if cut {
        DROPEFFECT_MOVE
    } else {
        DROPEFFECT_COPY
    };
    // DROPFILES has five 32-bit fields. The path list is double-NUL terminated.
    let mut data = Vec::new();
    for field in [20u32, 0, 0, 0, 1] {
        data.extend(field.to_le_bytes());
    }
    for unit in paths.iter().flat_map(|p| wide(p)).chain([0]) {
        data.extend(unit.to_le_bytes());
    }
    let _clip = Clipboard::new_attempts(10).map_err(|_| io::Error::last_os_error())?;
    raw::empty()
        .and_then(|_| raw::set_without_clear(clipboard_win::formats::CF_HDROP, &data))
        .and_then(|_| raw::set_without_clear(effect.get(), &effect_value.0.to_le_bytes()))
        .map_err(|_| io::Error::last_os_error())
}

pub(crate) fn dialog(op: &str, path: &Path) -> io::Result<()> {
    if Command::new(std::env::current_exe()?)
        .arg(FLAG)
        .arg(op)
        .arg(path)
        .status()?
        .success()
    {
        Ok(())
    } else {
        Err(io::Error::other("Shell action failed"))
    }
}

pub(crate) fn run_if_host() {
    let mut args = std::env::args_os().skip(1);
    if args.next().as_deref() != Some(FLAG.as_ref()) {
        return;
    }
    // OleInitialize supplies the apartment and OLE services for e.g. Send To.
    if unsafe { OleInitialize(None) }.is_err() {
        std::process::exit(1);
    }
    let result = match (args.next(), args.next(), args.next()) {
        (None, None, None) => serve(),
        (Some(op), Some(path), None) => builtin(op.to_str().unwrap_or(""), Path::new(&path)),
        _ => false,
    };
    unsafe { OleUninitialize() };
    std::process::exit(if result { 0 } else { 1 });
}

fn builtin(op: &str, path: &Path) -> bool {
    if !permitted(path) {
        return false;
    }
    let buf = wide(path);
    let name = PCWSTR(buf.as_ptr());
    // SAFETY: the UTF-16 buffer and any returned PIDL live for the whole call.
    unsafe {
        match op {
            "properties" => SHObjectProperties(None, SHOP_FILEPATH, name, PCWSTR::null()).as_bool(),
            "open-with" => {
                let info = OPENASINFO {
                    pcszFile: name,
                    oaifInFlags: OAIF_EXEC,
                    ..Default::default()
                };
                match SHOpenWithDialog(None, &info) {
                    Ok(()) => true,
                    Err(err) if err.code() == E_NOTIMPL => {
                        let Some(app) = rfd::FileDialog::new()
                            .add_filter("Application", &["exe"])
                            .pick_file()
                        else {
                            return true;
                        };
                        permitted(path)
                            && permitted(&app)
                            && Command::new(app).arg(path).spawn().is_ok()
                    }
                    Err(_) => false,
                }
            }
            "reveal" => {
                let mut pidl = std::ptr::null_mut();
                if SHParseDisplayName(name, None, &mut pidl, 0, None).is_err() {
                    return false;
                }
                let result = SHOpenFolderAndSelectItems(pidl, None, 0);
                CoTaskMemFree(Some(pidl.cast()));
                result.is_ok()
            }
            "open" => open::that(path).is_ok(),
            _ => false,
        }
    }
}

fn serve() -> bool {
    let (tx, rx) = bounded(1);
    std::thread::spawn(move || {
        let mut pipe = io::stdin().lock();
        while let Ok(r) = receive::<Request>(&mut pipe) {
            if tx.send(r).is_err() {
                break;
            }
        }
    });
    let mut context = None;
    let mut output = io::stdout().lock();
    loop {
        // Do not block the STA in ReadFile between submenu requests.
        unsafe {
            let mut msg = MSG::default();
            while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        let request = match rx.recv_timeout(Duration::from_millis(20)) {
            Ok(r) => r,
            Err(crossbeam_channel::RecvTimeoutError::Timeout) => continue,
            Err(_) => return true,
        };
        let terminal = matches!(request, Request::Invoke(_));
        let reply = match request {
            Request::Query(units) if context.is_none() && !units.contains(&0) => {
                let path = PathBuf::from(OsString::from_wide(&units));
                if !permitted(&path) {
                    Reply::Blocked
                } else {
                    match Context::new(path) {
                        Ok(mut menu) => {
                            let items = menu.read(menu.popup.0, true);
                            context = Some(menu);
                            Reply::Menu(items)
                        }
                        Err(_) => Reply::Failed,
                    }
                }
            }
            request => match context.as_mut() {
                Some(c) if !permitted(&c.path) => Reply::Blocked,
                Some(c) => c.dispatch(request),
                None => Reply::Failed,
            },
        };
        if send(&mut output, &reply).is_err() {
            return false;
        }
        if terminal {
            return true;
        }
    }
}

struct Popup(HMENU);
impl Drop for Popup {
    fn drop(&mut self) {
        unsafe {
            let _ = DestroyMenu(self.0);
        }
    }
}

enum Action {
    Command {
        menu: HMENU,
        pos: u32,
        id: u32,
    },
    Submenu {
        menu: HMENU,
        pos: u32,
        child: HMENU,
        send: bool,
    },
    Application(IAssocHandler),
    DefaultApplication(PathBuf),
    SendFolder(PathBuf),
    SendTarget(PathBuf, IDropTarget),
    Disabled,
}

struct Context {
    path: PathBuf,
    actions: Vec<Action>,
    open_with: Option<(HMENU, u32)>,
    properties: Option<i32>,
    popup: Popup,
    context: IContextMenu,
    item: IShellItem,
}

fn info(menu: HMENU, pos: u32, text: &mut [u16]) -> Option<MENUITEMINFOW> {
    let mut mi = MENUITEMINFOW {
        cbSize: size_of::<MENUITEMINFOW>() as u32,
        fMask: MIIM_FTYPE
            | MIIM_ID
            | MIIM_STRING
            | MIIM_SUBMENU
            | MIIM_STATE
            | MIIM_BITMAP
            | MIIM_DATA
            | MIIM_CHECKMARKS,
        dwTypeData: PWSTR(text.as_mut_ptr()),
        cch: text.len() as u32,
        ..Default::default()
    };
    unsafe {
        GetMenuItemInfoW(menu, pos, true, &mut mi).ok()?;
    }
    mi.dwTypeData = PWSTR::null();
    Some(mi)
}

fn enabled(mi: &MENUITEMINFOW) -> bool {
    mi.fState.0 & MFS_DISABLED.0 == 0 && mi.fType.0 & MFT_SEPARATOR.0 == 0
}

fn take_text(ptr: PWSTR) -> String {
    if ptr.is_null() {
        return String::new();
    }
    // IAssocHandler returns CoTaskMemAlloc strings.
    unsafe {
        let s = ptr.to_string().unwrap_or_default();
        CoTaskMemFree(Some(ptr.0.cast()));
        s
    }
}

impl Context {
    fn new(path: PathBuf) -> windows::core::Result<Self> {
        // SAFETY: the item and its handler remain in this STA and outlive the popup.
        unsafe {
            let item: IShellItem = SHCreateItemFromParsingName(PCWSTR(wide(&path).as_ptr()), None)?;
            let context: IContextMenu = item.BindToHandler(None, &BHID_SFUIObject)?;
            let popup = Popup(CreatePopupMenu()?);
            context
                .QueryContextMenu(
                    popup.0,
                    0,
                    FIRST,
                    LAST,
                    CMF_NORMAL | CMF_EXPLORE | CMF_CANRENAME | CMF_SYNCCASCADEMENU,
                )
                .ok()?;
            let menu = Self {
                path,
                actions: vec![],
                open_with: None,
                properties: None,
                popup,
                context,
                item,
            };
            menu.message(WM_INITMENUPOPUP, WPARAM(menu.popup.0.0 as usize), LPARAM(0));
            Ok(menu)
        }
    }

    fn message(&self, msg: u32, w: WPARAM, l: LPARAM) -> bool {
        unsafe {
            let mut result = LRESULT::default();
            if let Ok(c) = self.context.cast::<IContextMenu3>()
                && c.HandleMenuMsg2(msg, w, l, Some(&mut result)).is_ok()
            {
                return true;
            }
            self.context
                .cast::<IContextMenu2>()
                .is_ok_and(|c| c.HandleMenuMsg(msg, w, l).is_ok())
        }
    }

    fn verb(&self, id: u32) -> String {
        if !(FIRST..=LAST).contains(&id) {
            return String::new();
        }
        let mut buf = [0u16; 256];
        let ok = unsafe {
            self.context.GetCommandString(
                (id - FIRST) as usize,
                GCS_VERBW,
                None,
                PSTR(buf.as_mut_ptr().cast()),
                buf.len() as u32,
            )
        };
        if ok.is_err() {
            return String::new();
        }
        String::from_utf16_lossy(&buf[..buf.iter().position(|n| *n == 0).unwrap_or(buf.len())])
    }

    fn read(&mut self, menu: HMENU, root: bool) -> Vec<Item> {
        let mut found_send = false;
        let mut rows = Vec::new();
        let mut divider = false;
        let count = unsafe { GetMenuItemCount(Some(menu)) };
        for pos in 0..count.clamp(0, 2048) as u32 {
            let mut buf = [0u16; 2048];
            let Some(mi) = info(menu, pos, &mut buf) else {
                continue;
            };
            if mi.fType.0 & MFT_SEPARATOR.0 != 0 {
                divider = !rows.is_empty();
                continue;
            }
            let raw = String::from_utf16_lossy(&buf[..(mi.cch as usize).min(buf.len())]);
            let (mut label, shortcut, access) = caption(&raw);
            let branch = !mi.hSubMenu.is_invalid();
            // 子菜单项也读取规范 verb，用于给没有位图的标准项匹配系统图标。
            let verb = if branch && !root {
                String::new()
            } else {
                self.verb(mi.wID)
            };
            if label.is_empty() {
                label = verb.clone();
            }
            if root
                && branch
                && (verb.eq_ignore_ascii_case("openas")
                    || verb.eq_ignore_ascii_case("openwith")
                    || ["open with", "打开方式", "開啟方式"]
                        .iter()
                        .any(|s| label.to_lowercase().split('(').next().unwrap_or("").trim() == *s))
            {
                if enabled(&mi) {
                    self.open_with = Some((mi.hSubMenu, pos));
                }
                continue;
            }
            // Keep the actual properties ordinal in this apartment, even
            // though the GUI places it in its own top-level menu.
            if root && !branch && verb.eq_ignore_ascii_case("properties") {
                if enabled(&mi) && (FIRST..=LAST).contains(&mi.wID) {
                    self.actions.push(Action::Command {
                        menu,
                        pos,
                        id: mi.wID,
                    });
                    self.properties = Some(self.actions.len() as i32);
                }
                continue;
            }
            if label.is_empty() || (root && duplicate(&verb, &label)) {
                continue;
            }
            let send = branch
                && (verb.eq_ignore_ascii_case("sendto")
                    || ["send to", "发送到", "傳送到"]
                        .iter()
                        .any(|s| label.to_lowercase().starts_with(s)));
            found_send |= send;
            let stock = match verb.to_lowercase().as_str() {
                "runas" => "shield",
                "link" => "link",
                "print" => "print",
                _ if send => "send",
                _ if label.eq_ignore_ascii_case("Create Link") => "link",
                _ if label.eq_ignore_ascii_case("Run as Administrator") => "shield",
                _ if label.eq_ignore_ascii_case("Print") => "print",
                _ => "",
            }
            .to_owned();
            let checked = mi.fState.0 & MFS_CHECKED.0 != 0;
            let enabled = enabled(&mi) && (branch || (FIRST..=LAST).contains(&mi.wID));
            let mut icon = icons::menu_icon(menu, &mi, checked, |l| {
                self.message(WM_DRAWITEM, WPARAM(0), l)
            });
            let mut stock = stock;
            if icon.is_empty() {
                // 系统标准项和部分扩展不提供位图；改用该命令对应的系统图标。
                let (kind, fallback) = icons::fallback(&verb, &label, send);
                icon = fallback;
                if stock.is_empty() {
                    stock = kind;
                }
            }
            self.actions.push(if !enabled {
                Action::Disabled
            } else if branch {
                // Even an empty HMENU is meaningful. Initialise only on demand.
                Action::Submenu {
                    menu,
                    pos,
                    child: mi.hSubMenu,
                    send,
                }
            } else {
                Action::Command {
                    menu,
                    pos,
                    id: mi.wID,
                }
            });
            rows.push(Item {
                token: self.actions.len() as i32,
                label,
                shortcut,
                access,
                enabled,
                branch,
                checked,
                divider,
                icon,
                stock,
            });
            divider = false;
        }
        // Some providers (including Wine) omit the entire cascade. Use
        // real per-user SendTo targets, never a list of assumed applications.
        if root
            && !found_send
            && let Some(folder) = send_folder()
        {
            self.actions.push(Action::SendFolder(folder));
            rows.push(Item {
                token: self.actions.len() as i32,
                branch: true,
                enabled: true,
                stock: "send".into(),
                icon: icons::fallback("sendto", "", true).1,
                divider: !rows.is_empty(),
                ..Item::default()
            });
        }
        rows
    }

    fn send_targets(&mut self, dir: &Path) -> Vec<Item> {
        use std::os::windows::fs::MetadataExt;
        let mut targets = Vec::new();
        if !permitted(dir) {
            return targets;
        }
        let Ok(entries) = std::fs::read_dir(dir) else {
            return targets;
        };
        for entry in entries.flatten().take(512) {
            let path = entry.path();
            if !permitted(&path)
                || !entry.metadata().is_ok_and(|m| m.file_attributes() & 6 == 0)
                || entry.file_name().eq_ignore_ascii_case("desktop.ini")
            {
                continue;
            }
            let buf = wide(&path);
            unsafe {
                let Ok(item) =
                    SHCreateItemFromParsingName::<_, _, IShellItem>(PCWSTR(buf.as_ptr()), None)
                else {
                    continue;
                };
                let Ok(drop) = item.BindToHandler::<_, IDropTarget>(None, &BHID_SFUIObject) else {
                    continue;
                };
                let label = item
                    .GetDisplayName(SIGDN_NORMALDISPLAY)
                    .map(take_text)
                    .unwrap_or_else(|_| entry.file_name().to_string_lossy().into_owned());
                self.actions.push(Action::SendTarget(path, drop));
                targets.push(Item {
                    token: self.actions.len() as i32,
                    label,
                    enabled: true,
                    icon: {
                        let icon = icons::destination(&buf);
                        if icon.is_empty() {
                            icons::shell_item(&buf)
                        } else {
                            icon
                        }
                    },
                    ..Item::default()
                });
            }
        }
        targets
    }

    fn applications(&mut self) -> Vec<Item> {
        if let Some((menu, pos)) = self.open_with {
            self.message(
                WM_INITMENUPOPUP,
                WPARAM(menu.0 as usize),
                LPARAM(pos as isize),
            );
            let native = self.read(menu, false);
            if native.iter().any(|item| item.enabled) {
                return native;
            }
        }
        let mut rows = Vec::new();
        let Some(ext) = self.path.extension() else {
            return rows;
        };
        let suffix = wide(Path::new(&format!(".{}", ext.to_string_lossy())));
        // SAFETY: enumeration and subsequent Invoke share the original apartment.
        if let Ok(all) =
            unsafe { SHAssocEnumHandlers(PCWSTR(suffix.as_ptr()), ASSOC_FILTER_RECOMMENDED) }
        {
            unsafe {
                for _ in 0..128 {
                    let mut next = [None];
                    if all.Next(&mut next, None).is_err() {
                        break;
                    }
                    let Some(handler) = next[0].take() else { break };
                    let label = handler.GetUIName().map(take_text).unwrap_or_default();
                    if label.is_empty() || rows.iter().any(|row: &Item| row.label == label) {
                        continue;
                    }
                    let mut location = PWSTR::null();
                    let mut index = 0;
                    let _ = handler.GetIconLocation(&mut location, &mut index);
                    let path = PathBuf::from(take_text(location));
                    let icon = if permitted(&path) {
                        icons::application(&wide(&path), index)
                    } else {
                        Vec::new()
                    };
                    self.actions.push(Action::Application(handler));
                    rows.push(Item {
                        token: self.actions.len() as i32,
                        label,
                        enabled: true,
                        icon,
                        ..Item::default()
                    });
                }
            }
        }
        // Older providers may expose only a default association. Ask using
        // just the extension. Never construct a command line from registry text.
        if rows.is_empty()
            && let Some((app, item)) = default_handler(&suffix)
        {
            self.actions.push(Action::DefaultApplication(app));
            rows.push(Item {
                token: self.actions.len() as i32,
                ..item
            });
        }
        rows
    }

    fn dispatch(&mut self, r: Request) -> Reply {
        let (key, invoke) = match r {
            Request::Expand(APPS) => return Reply::Menu(self.applications()),
            Request::Expand(k) => (k, false),
            Request::Invoke(PROPERTIES) => {
                if let Some(k) = self.properties {
                    (k, true)
                } else {
                    return if builtin("properties", &self.path) {
                        Reply::Done
                    } else {
                        Reply::Failed
                    };
                }
            }
            Request::Invoke(k) => (k, true),
            _ => return Reply::Failed,
        };
        if key <= 0 {
            return Reply::Failed;
        }
        let Some(action) = self.actions.get(key as usize - 1) else {
            return Reply::Failed;
        };
        match *action {
            Action::Submenu {
                menu,
                pos,
                child,
                send,
            } if !invoke => {
                if !info(menu, pos, &mut [0; 2]).is_some_and(|m| enabled(&m) && m.hSubMenu == child)
                {
                    return Reply::Failed;
                }
                self.message(
                    WM_INITMENUPOPUP,
                    WPARAM(child.0 as usize),
                    LPARAM(pos as isize),
                );
                let items = self.read(child, false);
                if send
                    && items.is_empty()
                    && let Some(folder) = send_folder()
                {
                    return Reply::Menu(self.send_targets(&folder));
                }
                Reply::Menu(items)
            }
            Action::Command { menu, pos, id } if invoke => {
                if !info(menu, pos, &mut [0; 2])
                    .is_some_and(|m| enabled(&m) && m.wID == id && m.hSubMenu.is_invalid())
                {
                    return Reply::Failed;
                }
                // The ordinal is relative to idCmdFirst, not a UI index or a
                // guessed canonical verb. Both fields use MAKEINTRESOURCE.
                let offset = (id - FIRST) as usize;
                let dir = wide(self.path.parent().unwrap_or(&self.path));
                let ci = CMINVOKECOMMANDINFOEX {
                    cbSize: size_of::<CMINVOKECOMMANDINFOEX>() as u32,
                    fMask: SEE_MASK_UNICODE | SEE_MASK_NOASYNC,
                    lpVerb: PCSTR(offset as *const u8),
                    lpVerbW: PCWSTR(offset as *const u16),
                    lpDirectoryW: PCWSTR(dir.as_ptr()),
                    nShow: SW_SHOWNORMAL.0,
                    ..Default::default()
                };
                let result = unsafe { self.context.InvokeCommand((&raw const ci).cast()) };
                match result {
                    Ok(()) => Reply::Done,
                    // Wine lists the canonical link command but rejects its
                    // ordinal. Do not retry arbitrary verbs or cancelled UI.
                    Err(err)
                        if matches!(err.code(), E_INVALIDARG | E_NOTIMPL)
                            && self.verb(id).eq_ignore_ascii_case("link")
                            && create_shortcut(&self.path).is_ok() =>
                    {
                        Reply::Done
                    }
                    _ => Reply::Failed,
                }
            }
            Action::DefaultApplication(ref app) if invoke && permitted(app) => {
                // Keep the executable shown by this submenu. Resolving "open"
                // again can route the file to a different default application.
                if permitted(&self.path)
                    && Command::new(app)
                        .arg(&self.path)
                        .stdin(Stdio::null())
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .spawn()
                        .is_ok()
                {
                    Reply::Done
                } else {
                    Reply::Failed
                }
            }
            Action::SendFolder(ref dir) if !invoke => {
                let folder = dir.clone();
                Reply::Menu(self.send_targets(&folder))
            }
            Action::SendTarget(ref path, ref drop) if invoke && permitted(path) => unsafe {
                // A literal folder in SendTo has well-defined copy semantics.
                // Publish a complete file without clobbering an existing name.
                if path.is_dir() && self.path.is_file() {
                    return if crate::space_menu::send_copy(&self.path, path).is_ok() {
                        Reply::Done
                    } else {
                        Reply::Failed
                    };
                }
                let Ok(data) = self
                    .item
                    .BindToHandler::<_, IDataObject>(None, &BHID_DataObject)
                else {
                    return Reply::Failed;
                };
                // Never offer MOVE to the SendTo destination.
                let allowed = DROPEFFECT_COPY | DROPEFFECT_LINK;
                let mut effect = allowed;
                let point = POINTL::default();
                if drop
                    .DragEnter(&data, MK_LBUTTON | MK_CONTROL, point, &mut effect)
                    .is_err()
                {
                    return Reply::Failed;
                }
                if effect == DROPEFFECT_NONE {
                    let _ = drop.DragLeave();
                    return Reply::Failed;
                }
                effect = allowed;
                if drop.Drop(&data, MK_CONTROL, point, &mut effect).is_ok()
                    && effect != DROPEFFECT_NONE
                {
                    Reply::Done
                } else {
                    Reply::Failed
                }
            },
            Action::Application(ref app) if invoke => unsafe {
                let data: windows::core::Result<IDataObject> =
                    self.item.BindToHandler(None, &BHID_DataObject);
                if data.and_then(|d| app.Invoke(&d)).is_ok() {
                    Reply::Done
                } else {
                    Reply::Failed
                }
            },
            _ => Reply::Failed,
        }
    }
}

fn send_folder() -> Option<PathBuf> {
    let folder = unsafe { SHGetKnownFolderPath(&FOLDERID_SendTo, KF_FLAG_DEFAULT, None).ok()? };
    let path = PathBuf::from(take_text(folder));
    permitted(&path).then_some(path)
}

fn default_handler(ext: &[u16]) -> Option<(PathBuf, Item)> {
    fn query(ext: &[u16], field: ASSOCSTR) -> Option<String> {
        let mut buf = [0u16; 4096];
        let mut n = buf.len() as u32;
        let hr = unsafe {
            AssocQueryStringW(
                ASSOCF_NONE,
                field,
                PCWSTR(ext.as_ptr()),
                PCWSTR::null(),
                Some(PWSTR(buf.as_mut_ptr())),
                &mut n,
            )
        };
        if hr.is_err() || n <= 1 || n as usize > buf.len() {
            return None;
        }
        // Some compatibility implementations leave the input capacity
        // unchanged. Always stop at the first terminator.
        let end = buf.iter().position(|unit| *unit == 0)?;
        (end > 0).then(|| String::from_utf16_lossy(&buf[..end]))
    }
    let path = PathBuf::from(query(ext, ASSOCSTR_EXECUTABLE)?);
    if !path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
        || !permitted(&path)
        || !path.is_file()
    {
        return None;
    }
    let label = query(ext, ASSOCSTR_FRIENDLYAPPNAME).unwrap_or_else(|| {
        path.file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    });
    let item = Item {
        label,
        enabled: true,
        icon: icons::application(&wide(&path), 0),
        ..Item::default()
    };
    Some((path, item))
}

fn create_shortcut(path: &Path) -> anyhow::Result<()> {
    use windows::Win32::Storage::FileSystem::MoveFileW;
    anyhow::ensure!(permitted(path), "item unavailable");
    let mut dest = path.as_os_str().to_owned();
    dest.push(".lnk");
    let dir = tempfile::tempdir_in(
        path.parent()
            .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?,
    )?;
    let temp = wide(&dir.path().join("shortcut.lnk"));
    // The shell persists into a private directory. Publish without replacing
    // a pre-existing link, even if the destination was just created elsewhere.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(PCWSTR(wide(path).as_ptr()))?;
        let file: IPersistFile = link.cast()?;
        file.Save(PCWSTR(temp.as_ptr()), true)?;
        drop(file);
        drop(link);
        MoveFileW(
            PCWSTR(temp.as_ptr()),
            PCWSTR(wide(Path::new(&dest)).as_ptr()),
        )?;
    }
    Ok(())
}
