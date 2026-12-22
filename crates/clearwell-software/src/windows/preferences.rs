//! Windows DPAPI protects the whole profile, binding the key to the user's chosen endpoint.
//! Never copy an existing credential back into an editable field, a log or an error.
use super::*;
use ::windows::Win32::{
    Foundation::{HLOCAL, LocalFree},
    Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
    },
};
use clearwell_uninstall::{
    online::{Provider, Settings, endpoint},
    shell,
};
use std::{fs, io::Write, path::PathBuf};

fn path() -> io::Result<PathBuf> {
    let dirs = directories::BaseDirs::new().ok_or_else(|| io::Error::other(t("ai.storage")))?;
    Ok(dirs
        .config_local_dir()
        .join("Clearwell")
        .join("Uninstall")
        .join("ai.dat"))
}

fn crypt(bytes: &mut [u8], encrypt: bool) -> io::Result<Vec<u8>> {
    let input = CRYPT_INTEGER_BLOB {
        cbData: u32::try_from(bytes.len()).map_err(|_| io::Error::other(t("ai.storage")))?,
        pbData: bytes.as_mut_ptr(),
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    // SAFETY: DPAPI borrows input for the duration of the call. The output belongs
    // to the caller and is copied before releasing it with LocalFree.
    unsafe {
        if encrypt {
            CryptProtectData(
                &input,
                None,
                None,
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptUnprotectData(
                &input,
                None,
                None,
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        }
        .map_err(|_| io::Error::other(t("ai.storage")))?;
        if output.pbData.is_null() {
            return Err(io::Error::other(t("ai.storage")));
        }
        let data = std::slice::from_raw_parts_mut(output.pbData, output.cbData as usize);
        let copy = data.to_vec();
        data.fill(0);
        let _ = LocalFree(Some(HLOCAL(output.pbData.cast())));
        Ok(copy)
    }
}

fn read() -> io::Result<Option<Settings>> {
    let mut bytes = match fs::read(path()?) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(io::Error::other(t("ai.storage"))),
    };
    let mut decoded = crypt(&mut bytes, false)?;
    let result = serde_json::from_slice(&decoded).map_err(|_| io::Error::other(t("ai.storage")));
    decoded.fill(0);
    result.map(Some)
}

pub(super) fn provider() -> io::Result<Provider> {
    match read()? {
        Some(settings) => settings.provider(),
        None => Provider::configured(),
    }
    .ok_or_else(|| io::Error::other(t("ai.missing")))
}

pub fn save(mut settings: Settings, clear_key: bool) -> io::Result<()> {
    if settings.api_key.is_empty()
        && !clear_key
        && let Some(previous) = read()?
        && endpoint(&previous.base_url).is_some()
        && endpoint(&previous.base_url) == endpoint(&settings.base_url)
    {
        settings.api_key = previous.api_key;
    }
    if settings.enabled && !settings.valid() {
        return Err(io::Error::other(t("ai.missing")));
    }
    let path = path()?;
    let dir = path.parent().unwrap();
    fs::create_dir_all(dir)?;
    clearwell_uninstall::paths::real_directory(dir)?;
    let mut data = serde_json::to_vec(&settings).map_err(|_| io::Error::other(t("ai.storage")))?;
    let sealed = crypt(&mut data, true);
    data.fill(0);
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    file.write_all(&sealed?)?;
    file.as_file().sync_all()?;
    file.persist(path).map_err(|e| e.error)?;
    Ok(())
}

pub struct Profile {
    pub menu: bool,
    pub env: bool,
    pub enabled: bool,
    pub base_url: String,
    pub model: String,
    pub has_key: bool,
}
pub fn profile() -> io::Result<Profile> {
    let saved = read()?;
    let env = saved.is_none() && Provider::configured().is_some();
    let settings = saved.unwrap_or_default();
    Ok(Profile {
        menu: shell::has_menu_entries(),
        env,
        enabled: settings.enabled,
        base_url: settings.base_url,
        model: settings.model,
        has_key: !settings.api_key.is_empty(),
    })
}
pub fn toggle_menu() -> io::Result<()> {
    let enable = !shell::has_menu_entries();
    let prompt = if enable {
        "menu.confirm_on"
    } else {
        "menu.confirm_off"
    };
    if actions::confirm(&t("menu"), &t(prompt)) {
        let result = shell::set_context_menu(
            enable,
            &std::env::current_exe()?,
            &t("menu.trace"),
            &t("menu.uninstall"),
        );
        result?;
    }
    Ok(())
}
