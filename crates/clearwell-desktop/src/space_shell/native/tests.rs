//! Exercise the actual menu handles, COM callbacks, pixel extraction and
//! ordinal invocation without installing a shell extension on the test PC.
use super::*;
use std::cell::Cell;
use windows::Win32::Graphics::Gdi::{CreateBitmap, DeleteObject, HBITMAP, HGDIOBJ};
use windows_core::{ComObject, HRESULT, Result, implement, w};

#[implement(IContextMenu3)]
#[derive(Default)]
struct Delayed {
    child: Cell<HMENU>,
    id: Cell<u32>,
    bitmap: Cell<HBITMAP>,
    fills: Cell<u32>,
    calls: Cell<u32>,
}

impl Drop for Delayed {
    fn drop(&mut self) {
        let bitmap = self.bitmap.get();
        if !bitmap.is_invalid() {
            unsafe {
                let _ = DeleteObject(HGDIOBJ(bitmap.0));
            }
        }
    }
}

impl IContextMenu_Impl for Delayed_Impl {
    fn QueryContextMenu(&self, root: HMENU, _: u32, first: u32, _: u32, _: u32) -> HRESULT {
        // Intentionally leave a gap between the row and the command ordinal.
        self.id.set(first + 18);
        let insert = || unsafe {
            AppendMenuW(root, MF_STRING, first as usize, w!("Open"))?;
            let child = Popup(CreatePopupMenu()?);
            AppendMenuW(root, MF_POPUP, child.0.0 as usize, w!("&Delayed"))?;
            self.child.set(child.0);
            std::mem::forget(child); // the parent now owns the submenu
            AppendMenuW(
                root,
                MF_STRING | MF_GRAYED,
                (first + 2) as usize,
                w!("Unavailable"),
            )
        };
        insert().map_or_else(|e| e.code(), |_| HRESULT(19))
    }

    fn GetCommandString(&self, _: usize, _: u32, _: *const u32, _: PSTR, _: u32) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn InvokeCommand(&self, ptr: *const CMINVOKECOMMANDINFO) -> Result<()> {
        // The dispatcher supplies CMINVOKECOMMANDINFOEX synchronously.
        unsafe {
            if (*ptr).cbSize as usize != size_of::<CMINVOKECOMMANDINFOEX>() {
                return Err(E_INVALIDARG.into());
            }
            let info = &*ptr.cast::<CMINVOKECOMMANDINFOEX>();
            if info.lpVerb.0 as usize != 18
                || info.lpVerbW.0 as usize != 18
                || info.fMask & SEE_MASK_UNICODE == 0
            {
                return Err(E_INVALIDARG.into());
            }
        }
        self.calls.set(self.calls.get() + 1);
        Ok(())
    }
}

impl IContextMenu2_Impl for Delayed_Impl {
    fn HandleMenuMsg(&self, _: u32, _: WPARAM, _: LPARAM) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
}

impl IContextMenu3_Impl for Delayed_Impl {
    fn HandleMenuMsg2(&self, msg: u32, w: WPARAM, l: LPARAM, _: *mut LRESULT) -> Result<()> {
        let child = self.child.get();
        if msg != WM_INITMENUPOPUP || w.0 != child.0 as usize || l.0 != 1 {
            return Err(E_NOTIMPL.into());
        }
        self.fills.set(self.fills.get() + 1);
        unsafe {
            AppendMenuW(
                child,
                MF_STRING | MF_CHECKED,
                self.id.get() as usize,
                w!("Branch &item\tCtrl+B"),
            )?;
            let pixels = [0xff23ce77u32; 256];
            let bitmap = CreateBitmap(16, 16, 1, 32, Some(pixels.as_ptr().cast()));
            self.bitmap.set(bitmap);
            SetMenuItemInfoW(
                child,
                0,
                true,
                &MENUITEMINFOW {
                    cbSize: size_of::<MENUITEMINFOW>() as u32,
                    fMask: MIIM_BITMAP,
                    hbmpItem: bitmap,
                    ..Default::default()
                },
            )
        }
    }
}

#[test]
fn lazy_submenu_keeps_icons_ordinals_and_rechecks_enabled_state() -> Result<()> {
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            unsafe { OleUninitialize() }
        }
    }
    unsafe {
        OleInitialize(None)?;
    }
    let _apartment = Apartment;
    let file = tempfile::NamedTempFile::new().unwrap();
    let path = file.path().to_owned();
    let fixture = ComObject::new(Delayed::default());
    let context: IContextMenu = fixture.cast()?;
    let popup = Popup(unsafe { CreatePopupMenu()? });
    let item = unsafe { SHCreateItemFromParsingName(PCWSTR(wide(&path).as_ptr()), None)? };
    unsafe {
        context
            .QueryContextMenu(popup.0, 0, FIRST, LAST, CMF_NORMAL)
            .ok()?;
    }
    let mut menu = Context {
        path,
        actions: vec![],
        open_with: None,
        properties: None,
        popup,
        context,
        item,
    };
    menu.message(WM_INITMENUPOPUP, WPARAM(menu.popup.0.0 as usize), LPARAM(0));
    let rows = menu.read(menu.popup.0, true);
    assert!(!rows.iter().any(|r| r.label == "Open"));
    let branch = rows.iter().find(|r| r.label == "Delayed").unwrap();
    assert!(branch.enabled && branch.branch && branch.access == "d");
    let disabled = rows.iter().find(|r| r.label == "Unavailable").unwrap();
    assert!(!disabled.enabled);
    assert!(matches!(
        menu.dispatch(Request::Invoke(disabled.token)),
        Reply::Failed
    ));
    assert_eq!(fixture.fills.get(), 0);
    let Reply::Menu(sub) = menu.dispatch(Request::Expand(branch.token)) else {
        panic!("missing lazy branch");
    };
    assert_eq!(fixture.fills.get(), 1);
    assert_eq!(sub.len(), 1);
    let row = &sub[0];
    assert!(row.checked && row.enabled && !row.branch);
    assert_eq!(row.label, "Branch item");
    assert_eq!(row.shortcut, "Ctrl+B");
    assert_eq!(row.access, "i");
    assert_eq!(row.icon.len(), 1024);
    assert_eq!(&row.icon[..3], &[0x23, 0xce, 0x77]);
    assert!(matches!(
        menu.dispatch(Request::Invoke(row.token)),
        Reply::Done
    ));
    unsafe {
        let _ = EnableMenuItem(fixture.child.get(), 0, MF_BYPOSITION | MF_GRAYED);
    }
    assert!(matches!(
        menu.dispatch(Request::Invoke(row.token)),
        Reply::Failed
    ));
    assert_eq!(fixture.calls.get(), 1);
    Ok(())
}
