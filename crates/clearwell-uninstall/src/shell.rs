//! Explorer launches the GUI. No shell extension and no writes during startup.
use std::path::Path;

#[derive(Debug, PartialEq, Eq)]
pub enum Launch {
    Trace(String),
    UninstallShortcut(String),
}

pub fn launch(args: &[String]) -> Option<Launch> {
    let [option, path] = args else { return None };
    let file = Path::new(path);
    if crate::safety::norm(file).is_none()
        || path.contains('"')
        || path.chars().any(char::is_control)
    {
        return None;
    }
    let ext = file.extension()?.to_str()?.to_ascii_lowercase();
    match (option.as_str(), ext.as_str()) {
        ("--trace", "exe" | "msi") => Some(Launch::Trace(path.clone())),
        ("--uninstall-shortcut", "lnk") => Some(Launch::UninstallShortcut(path.clone())),
        _ => None,
    }
}

#[cfg(any(windows, test))]
const VERBS: [(&str, &str, &str); 3] = [
    ("exefile", "ClearwellTrace", "--trace"),
    ("Msi.Package", "ClearwellTrace", "--trace"),
    ("lnkfile", "ClearwellUninstall", "--uninstall-shortcut"),
];

#[cfg(any(windows, test))]
fn verbs(app: &Path) -> impl Iterator<Item = (String, String, bool)> + '_ {
    VERBS.into_iter().map(move |(class, verb, arg)| {
        (
            format!(r"SOFTWARE\Classes\{class}\shell\{verb}"),
            format!("\"{}\" {arg} \"%1\"", app.display()),
            arg == "--trace",
        )
    })
}

#[cfg(windows)]
pub fn context_menu_enabled() -> bool {
    use winreg::{RegKey, enums::HKEY_LOCAL_MACHINE};
    let classes = RegKey::predef(HKEY_LOCAL_MACHINE);
    VERBS.iter().all(|(class, verb, _)| {
        classes
            .open_subkey(format!(r"SOFTWARE\Classes\{class}\shell\{verb}\command"))
            .is_ok()
    })
}

/// Partial registrations must also be removable from Settings after a failed write.
#[cfg(windows)]
pub fn has_menu_entries() -> bool {
    use winreg::{RegKey, enums::HKEY_LOCAL_MACHINE};
    let classes = RegKey::predef(HKEY_LOCAL_MACHINE);
    VERBS.iter().any(|(class, verb, _)| {
        classes
            .open_subkey(format!(r"SOFTWARE\Classes\{class}\shell\{verb}"))
            .is_ok()
    })
}

/// Sole registry writer. Call only after an explicit user action.
#[cfg(windows)]
pub fn set_context_menu(
    enabled: bool,
    app: &Path,
    trace_label: &str,
    uninstall_label: &str,
) -> std::io::Result<()> {
    use std::io;
    use winreg::{RegKey, enums::HKEY_LOCAL_MACHINE};
    if enabled && (!app.is_file() || crate::safety::norm(app).is_none() || app.to_str().is_none()) {
        return Err(io::Error::other(format!(
            "Clearwell GUI not found: {}",
            app.display()
        )));
    }
    let classes = RegKey::predef(HKEY_LOCAL_MACHINE);
    for (path, cmd, trace) in verbs(app) {
        if !enabled {
            match classes.delete_subkey_all(path) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
                _ => continue,
            }
        }
        let (key, _) = classes.create_subkey(path)?;
        key.set_value("", &if trace { trace_label } else { uninstall_label })?;
        key.set_value("Icon", &format!("\"{}\"", app.display()))?;
        let (command, _) = key.create_subkey("command")?;
        command.set_value("", &cmd)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn three_fixed_clearwell_keys_and_quoted_path_arguments() {
        let plan: Vec<_> = verbs(Path::new(r"C:\With space\gui.exe")).collect();
        assert_eq!(plan.len(), 3);
        for (i, class) in ["exefile", "Msi.Package", "lnkfile"].iter().enumerate() {
            let (key, cmd, trace) = &plan[i];
            assert!(key.starts_with(&format!(r"SOFTWARE\Classes\{class}\shell\Clearwell")));
            assert_eq!(*trace, i < 2);
            let flag = if *trace {
                "--trace"
            } else {
                "--uninstall-shortcut"
            };
            assert_eq!(cmd, &format!(r#""C:\With space\gui.exe" {flag} "%1""#));
        }
    }
    #[test]
    fn explorer_requests_are_exact_and_local() {
        let parse = |opt: &str, p: &str| launch(&[opt.into(), p.into()]);
        for file in [r"C:\A & B\App.EXE", r"C:\new.Msi"] {
            assert_eq!(parse("--trace", file), Some(Launch::Trace(file.into())));
        }
        let lnk = r"D:\desktop\test.LNK";
        assert_eq!(
            parse("--uninstall-shortcut", lnk),
            Some(Launch::UninstallShortcut(lnk.into()))
        );
        for file in [
            lnk,
            "file.exe",
            r"\\host\x.exe",
            r"C:\..\x.exe",
            r#"C:\a" -q.exe"#,
        ] {
            assert_eq!(parse("--trace", file), None);
        }
        assert!(launch(&["--trace".into(), r"C:\x.exe".into(), "--yes".into()]).is_none());
    }
}
