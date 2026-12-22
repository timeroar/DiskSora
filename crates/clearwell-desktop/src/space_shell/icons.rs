//! Rasterize only resources exposed by the menu/provider. Never ask for a
//! thumbnail, icon or associations by opening the selected file.
use windows::Win32::Foundation::{HWND, LPARAM, RECT};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Controls::{DRAWITEMSTRUCT, ODA_DRAWENTIRE, ODT_MENU};
use windows::Win32::UI::Shell::ExtractIconExW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::PCWSTR;

const EDGE: i32 = 16;

fn header(w: i32, h: i32) -> BITMAPINFO {
    BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    }
}

fn rgba(mut bytes: Vec<u8>, w: i32, h: i32) -> Vec<u8> {
    if bytes.iter().all(|v| *v == 0) {
        return vec![];
    }
    let has_alpha = bytes.chunks_exact(4).any(|p| p[3] != 0);
    for p in bytes.chunks_exact_mut(4) {
        p.swap(0, 2);
        if !has_alpha {
            p[3] = 255;
        }
        let alpha = p[3] as u32;
        if alpha > 0 && alpha < 255 {
            for c in &mut p[..3] {
                *c = ((*c as u32 * 255) / alpha).min(255) as u8;
            }
        }
    }
    if w == EDGE && h == EDGE {
        return bytes;
    }
    let Some(image) = image::RgbaImage::from_raw(w as u32, h as u32, bytes) else {
        return vec![];
    };
    image::imageops::resize(
        &image,
        EDGE as u32,
        EDGE as u32,
        image::imageops::FilterType::Triangle,
    )
    .into_raw()
}

fn bitmap(handle: HBITMAP) -> Vec<u8> {
    if handle.0 as usize <= 12 || handle.0 as isize == -1 {
        return vec![];
    } // callback and stock pseudo handles
    // SAFETY: the menu owns this bitmap. GetDIBits copies to our bounded buffer.
    unsafe {
        let mut object = BITMAP::default();
        if GetObjectW(
            HGDIOBJ(handle.0),
            size_of::<BITMAP>() as i32,
            Some((&raw mut object).cast()),
        ) == 0
        {
            return vec![];
        }
        let (w, h) = (object.bmWidth, object.bmHeight);
        if !(1..=512).contains(&w) || !(1..=512).contains(&h) {
            return vec![];
        }
        let dc = GetDC(None);
        if dc.is_invalid() {
            return vec![];
        }
        let mut bytes = vec![0u8; (w * h * 4) as usize];
        let lines = GetDIBits(
            dc,
            handle,
            0,
            h as u32,
            Some(bytes.as_mut_ptr().cast()),
            &mut header(w, h),
            DIB_RGB_COLORS,
        );
        ReleaseDC(None, dc);
        if lines == h {
            rgba(bytes, w, h)
        } else {
            vec![]
        }
    }
}

fn draw(paint: impl FnOnce(HDC) -> bool) -> Vec<u8> {
    // SAFETY: the DIB remains selected only during the synchronous callback.
    // Read the pixels before releasing the surface and restoring the old DC.
    unsafe {
        let mut data = std::ptr::null_mut();
        let Ok(surface) = CreateDIBSection(
            None,
            &header(EDGE, EDGE),
            DIB_RGB_COLORS,
            &mut data,
            None,
            0,
        ) else {
            return vec![];
        };
        let dc = CreateCompatibleDC(None);
        let mut result = vec![];
        if !dc.is_invalid() && !data.is_null() {
            let obj = HGDIOBJ(surface.0);
            let prev = SelectObject(dc, obj);
            let len = (EDGE * EDGE * 4) as usize;
            data.cast::<u8>().write_bytes(0, len);
            if paint(dc) {
                let _ = GdiFlush();
                result = rgba(
                    std::slice::from_raw_parts(data.cast::<u8>(), len).to_vec(),
                    EDGE,
                    EDGE,
                );
            }
            SelectObject(dc, prev);
        }
        let _ = DeleteDC(dc);
        let _ = DeleteObject(HGDIOBJ(surface.0));
        result
    }
}

pub(super) fn menu_icon(
    menu: HMENU,
    mi: &MENUITEMINFOW,
    checked: bool,
    callback: impl FnOnce(LPARAM) -> bool,
) -> Vec<u8> {
    let mut icon = bitmap(mi.hbmpItem);
    if icon.is_empty() {
        icon = bitmap(if checked {
            mi.hbmpChecked
        } else {
            mi.hbmpUnchecked
        });
    }
    if icon.is_empty() && (mi.hbmpItem == HBMMENU_CALLBACK || mi.fType.0 & MFT_OWNERDRAW.0 != 0) {
        icon = draw(|dc| {
            let mut args = DRAWITEMSTRUCT {
                CtlType: ODT_MENU,
                hwndItem: HWND(menu.0),
                itemID: mi.wID,
                itemAction: ODA_DRAWENTIRE,
                hDC: dc,
                itemData: mi.dwItemData,
                rcItem: RECT {
                    left: 0,
                    top: 0,
                    right: EDGE,
                    bottom: EDGE,
                },
                ..Default::default()
            };
            callback(LPARAM((&raw mut args) as isize))
        });
    }
    icon
}

pub(super) fn application(path: &[u16], index: i32) -> Vec<u8> {
    unsafe {
        let mut icon = HICON::default();
        if ExtractIconExW(PCWSTR(path.as_ptr()), index, None, Some(&mut icon), 1) != 1
            || icon.is_invalid()
        {
            return vec![];
        }
        let bytes = draw(|dc| DrawIconEx(dc, 0, 0, icon, EDGE, EDGE, 0, None, DI_NORMAL).is_ok());
        let _ = DestroyIcon(icon);
        bytes
    }
}

pub(super) fn destination(path: &[u16]) -> Vec<u8> {
    use windows::Win32::UI::Shell::{SHFILEINFOW, SHGFI_ICON, SHGFI_SMALLICON, SHGetFileInfoW};
    let mut info = SHFILEINFOW::default();
    unsafe {
        if SHGetFileInfoW(
            PCWSTR(path.as_ptr()),
            Default::default(),
            Some(&mut info),
            size_of::<SHFILEINFOW>() as u32,
            SHGFI_ICON | SHGFI_SMALLICON,
        ) == 0
            || info.hIcon.is_invalid()
        {
            return vec![];
        }
        let icon = info.hIcon;
        let bytes = draw(|dc| DrawIconEx(dc, 0, 0, icon, EDGE, EDGE, 0, None, DI_NORMAL).is_ok());
        let _ = DestroyIcon(icon);
        bytes
    }
}

/// 系统图标资源（DLL 内的图标序号），只读资源，不接触所选文件。
pub(super) fn resource(module: &str, index: i32) -> Vec<u8> {
    let mut path: Vec<u16> = module.encode_utf16().collect();
    path.push(0);
    unsafe {
        let mut small = HICON::default();
        let mut large = HICON::default();
        let n = ExtractIconExW(PCWSTR(path.as_ptr()), index, Some(&mut large), None, 1);
        let _ = &mut small;
        if n == 0 || n == u32::MAX {
            return vec![];
        }
        let pick = large;
        let bytes = if pick.is_invalid() {
            vec![]
        } else {
            draw(|dc| DrawIconEx(dc, 0, 0, pick, EDGE, EDGE, 0, None, DI_NORMAL).is_ok())
        };
        if !small.is_invalid() {
            let _ = DestroyIcon(small);
        }
        if !large.is_invalid() {
            let _ = DestroyIcon(large);
        }
        bytes
    }
}

pub(super) fn stock_icon(id: windows::Win32::UI::Shell::SHSTOCKICONID) -> Vec<u8> {
    use windows::Win32::UI::Shell::{
        SHGSI_ICON, SHGSI_SMALLICON, SHGetStockIconInfo, SHSTOCKICONINFO,
    };
    unsafe {
        let mut info = SHSTOCKICONINFO {
            cbSize: size_of::<SHSTOCKICONINFO>() as u32,
            ..Default::default()
        };
        if SHGetStockIconInfo(id, SHGSI_ICON | SHGSI_SMALLICON, &mut info).is_err()
            || info.hIcon.is_invalid()
        {
            return vec![];
        }
        let bytes =
            draw(|dc| DrawIconEx(dc, 0, 0, info.hIcon, EDGE, EDGE, 0, None, DI_NORMAL).is_ok());
        let _ = DestroyIcon(info.hIcon);
        bytes
    }
}

/// 通过 Shell 项取图标。SIIGBF_ICONONLY 只用图标处理器，不调用缩略图提供程序，不读取文件内容。
pub(super) fn shell_item(path: &[u16]) -> Vec<u8> {
    use windows::Win32::Foundation::SIZE;
    use windows::Win32::UI::Shell::{
        IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_ICONONLY, SIIGBF_RESIZETOFIT,
    };
    unsafe {
        let Ok(factory) = SHCreateItemFromParsingName::<_, _, IShellItemImageFactory>(
            PCWSTR(path.as_ptr()),
            None,
        ) else {
            return vec![];
        };
        let Ok(handle) = factory.GetImage(
            SIZE { cx: EDGE, cy: EDGE },
            SIIGBF_ICONONLY | SIIGBF_RESIZETOFIT,
        ) else {
            return vec![];
        };
        // GetImage 返回预乘 BGRA；转回直通 RGBA 以便界面直接显示。
        let mut bytes = bitmap_raw(handle);
        let _ = DeleteObject(HGDIOBJ(handle.0));
        for p in bytes.chunks_exact_mut(4) {
            let a = p[3] as u32;
            if a > 0 && a < 255 {
                for c in &mut p[..3] {
                    *c = ((*c as u32 * 255) / a).min(255) as u8;
                }
            }
        }
        bytes
    }
}

fn bitmap_raw(handle: HBITMAP) -> Vec<u8> {
    unsafe {
        let mut object = BITMAP::default();
        if GetObjectW(
            HGDIOBJ(handle.0),
            size_of::<BITMAP>() as i32,
            Some((&raw mut object).cast()),
        ) == 0
        {
            return vec![];
        }
        let (w, h) = (object.bmWidth, object.bmHeight);
        if !(1..=512).contains(&w) || !(1..=512).contains(&h) {
            return vec![];
        }
        let dc = GetDC(None);
        if dc.is_invalid() {
            return vec![];
        }
        let mut bytes = vec![0u8; (w * h * 4) as usize];
        let lines = GetDIBits(
            dc,
            handle,
            0,
            h as u32,
            Some(bytes.as_mut_ptr().cast()),
            &mut header(w, h),
            DIB_RGB_COLORS,
        );
        ReleaseDC(None, dc);
        if lines != h || bytes.iter().all(|v| *v == 0) {
            return vec![];
        }
        for p in bytes.chunks_exact_mut(4) {
            p.swap(0, 2);
        }
        if w == EDGE && h == EDGE {
            return bytes;
        }
        image::RgbaImage::from_raw(w as u32, h as u32, bytes)
            .map(|image| {
                image::imageops::resize(
                    &image,
                    EDGE as u32,
                    EDGE as u32,
                    image::imageops::FilterType::Triangle,
                )
                .into_raw()
            })
            .unwrap_or_default()
    }
}

fn plain(label: &str) -> String {
    let lower = label.to_lowercase().replace('&', "");
    let trimmed = lower.trim();
    // 去掉末尾的访问键 "(x)"
    if let Some(open) = trimmed.rfind('(')
        && trimmed.ends_with(')')
        && trimmed[open + 1..trimmed.len() - 1].chars().count() == 1
    {
        return trimmed[..open].trim().to_owned();
    }
    trimmed.to_owned()
}

fn any(text: &str, words: &[&str]) -> bool {
    words.iter().any(|w| text == *w || text.starts_with(w))
}

/// 没有位图的系统标准项：按规范 verb，其次按常见中英文标签，给出对应的系统图标。
/// 返回的 stock 名同时供界面在取不到系统图标时画几何备用图。
pub(super) fn fallback(verb: &str, label: &str, send: bool) -> (String, Vec<u8>) {
    use windows::Win32::UI::Shell::{SIID_LINK, SIID_SHIELD};
    let v = verb.to_lowercase();
    let t = plain(label);
    let kind = if send || v == "sendto" || any(&t, &["send to", "发送到", "傳送到", "传送到"])
    {
        "send"
    } else if v == "link"
        || any(
            &t,
            &[
                "create shortcut",
                "创建快捷方式",
                "建立快捷方式",
                "建立捷徑",
            ],
        )
    {
        "link"
    } else if v == "runas"
        || t.contains("administrator")
        || t.contains("管理员")
        || t.contains("系統管理員")
    {
        "shield"
    } else if v == "previousversions"
        || any(
            &t,
            &[
                "restore previous versions",
                "还原以前的版本",
                "還原先前的版本",
            ],
        )
    {
        "history"
    } else if v.contains("library")
        || any(&t, &["include in library", "包含到库中", "包含在程式庫中"])
    {
        "library"
    } else if v.starts_with("pintostart")
        || any(
            &t,
            &[
                "pin to start",
                "pin to \"start\"",
                "固定到\"开始\"",
                "固定到“开始”",
                "固定到「開始」",
                "釘選到「開始」",
            ],
        )
    {
        "pin"
    } else if v == "print" || t == "print" || t == "打印" || t == "列印" {
        "print"
    } else if v == "open" || t == "open" || t == "打开" || t == "開啟" {
        "open"
    } else if v == "edit" || t == "edit" || t == "编辑" || t == "編輯" {
        "edit"
    } else if v.contains("share")
        || t == "共享"
        || t == "分享"
        || t.starts_with("share")
        || t.starts_with("give access")
        || t.starts_with("授予访问权限")
    {
        "share"
    } else if t.contains("备份") || t.contains("備份") || t.contains("backup") {
        "backup"
    } else if t.contains("同步") || t.contains("sync") {
        "sync"
    } else if t.contains("扫描") || t.contains("掃描") || t.contains("scan") {
        "scan"
    } else {
        ""
    };
    let icon = match kind {
        "send" => {
            let i = resource("imageres.dll", 176);
            if i.is_empty() {
                resource("shell32.dll", 259)
            } else {
                i
            }
        }
        "link" => {
            let i = stock_icon(SIID_LINK);
            if i.is_empty() {
                resource("shell32.dll", -30)
            } else {
                i
            }
        }
        "shield" => {
            let i = stock_icon(SIID_SHIELD);
            if i.is_empty() {
                resource("imageres.dll", 73)
            } else {
                i
            }
        }
        "history" => {
            let i = resource("imageres.dll", 112);
            if i.is_empty() {
                resource("shell32.dll", 238)
            } else {
                i
            }
        }
        "library" => {
            let i = resource("imageres.dll", 100);
            if i.is_empty() {
                resource("shell32.dll", 3)
            } else {
                i
            }
        }
        "pin" => resource("imageres.dll", 510),
        "print" => resource("shell32.dll", 16),
        "open" => resource("shell32.dll", 3),
        "edit" => resource("shell32.dll", 269),
        "share" => resource("imageres.dll", 164),
        "backup" => resource("imageres.dll", 104),
        "sync" => resource("shell32.dll", 238),
        "scan" => resource("shell32.dll", 22),
        _ => vec![],
    };
    let icon = if icon.is_empty() && !kind.is_empty() {
        drawn(kind)
    } else {
        icon
    };
    (kind.to_owned(), icon)
}

/// 取不到系统图标资源时（例如 Wine 没有 imageres.dll、不支持 stock icon），
/// 自己绘制同义的小图标，避免菜单项前留空白。
fn drawn(kind: &str) -> Vec<u8> {
    // 预先画好的 32x32 PNG，编译期嵌入，运行时缩到 16x16。
    let png: &[u8] = match kind {
        "send" => include_bytes!("../../winres/menu/send.png"),
        "link" => include_bytes!("../../winres/menu/link.png"),
        "shield" => include_bytes!("../../winres/menu/shield.png"),
        "history" => include_bytes!("../../winres/menu/history.png"),
        "library" => include_bytes!("../../winres/menu/library.png"),
        "pin" => include_bytes!("../../winres/menu/pin.png"),
        "print" => include_bytes!("../../winres/menu/print.png"),
        "open" => include_bytes!("../../winres/menu/open.png"),
        "edit" => include_bytes!("../../winres/menu/edit.png"),
        "share" => include_bytes!("../../winres/menu/share.png"),
        "backup" => include_bytes!("../../winres/menu/backup.png"),
        "sync" => include_bytes!("../../winres/menu/sync.png"),
        "scan" => include_bytes!("../../winres/menu/scan.png"),
        _ => return vec![],
    };
    let Ok(image) = image::load_from_memory(png) else {
        return vec![];
    };
    image
        .resize_exact(
            EDGE as u32,
            EDGE as u32,
            image::imageops::FilterType::Lanczos3,
        )
        .into_rgba8()
        .into_raw()
}
