use super::*;
use crate::{paths, startup};
use std::io;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShortcutStage {
    Resolve,
    Inventory,
    Components,
    Match,
    Uninstaller,
    Files,
    Links,
    Data,
    Registry,
}

pub fn shortcut_target(link: &Path) -> Option<PathBuf> {
    let _com = links::Com::init();
    if links::msi_product(link).is_some() {
        return None;
    }
    let path = links::target(link)?;
    norm(&path)?;
    let ext = path.extension()?;
    if !path.is_absolute()
        || !["exe", "bat", "cmd"]
            .iter()
            .any(|e| ext.eq_ignore_ascii_case(e))
    {
        return None;
    }
    Some(safety::resolve(&path))
}

fn uninstaller_name(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
        return false;
    };
    let lower = name.to_ascii_lowercase();
    matches!(lower.as_str(), "uninstall.exe" | "uninst.exe" | "unins.exe")
        || lower
            .strip_prefix("unins")
            .and_then(|s| s.strip_suffix(".exe"))
            .is_some_and(|n| n.len() == 3 && n.bytes().all(|c| c.is_ascii_digit()))
}

/// Local filenames are discovery hints only. Never synthesize a registered
/// uninstall command from an executable sitting next to a shortcut target.
pub fn local_uninstallers(
    dir: &Path,
    roots: &Roots,
    other: &[PathBuf],
) -> io::Result<Vec<PathBuf>> {
    if !dir.is_absolute()
        || !dir.exists()
        || paths::reject_reparse(dir).is_err()
        || safety::check_path(dir, roots, other).is_err()
    {
        return Ok(vec![]);
    }
    let mut files = vec![];
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if uninstaller_name(&path)
            && entry.file_type()?.is_file()
            && paths::reject_reparse(&path).is_ok()
            && safety::check_path(&path, roots, other).is_ok()
        {
            files.push(path);
        }
    }
    files.sort();
    Ok(files)
}

/// An unregistered target does not establish ownership of its parent directory.
/// Only show individually evidenced candidates, never select them automatically.
pub fn shortcut_items(
    link: &Path,
    exe: &Path,
    installed: &[App],
    roots: &Roots,
    progress: &dyn Fn(ShortcutStage) -> io::Result<()>,
) -> io::Result<Vec<Leftover>> {
    let _com = links::Com::init();
    progress(ShortcutStage::Files)?;
    let changed = || io::Error::other("快捷方式目标已变化，请重新分析");
    if shortcut_target(link).as_deref() != Some(exe) {
        return Err(changed());
    }
    let other = other_program_dirs(&[], installed, roots);
    let allowed =
        |p: &Path| paths::reject_reparse(p).is_ok() && safety::check_path(p, roots, &other).is_ok();
    let mut out = Vec::new();
    let mut file = |path: &Path, evidence| {
        let path = safety::resolve(path);
        if allowed(&path) && path.is_file() {
            out.push(leftover(
                Target::File {
                    path: path.display().to_string(),
                },
                evidence,
                false,
            ));
        }
    };
    file(link, Evidence::Shortcut);
    if !exe.exists() {
        return Ok(out);
    }
    safety::check_path(exe, roots, &other).map_err(io::Error::other)?;
    paths::reject_reparse(exe)?;
    if !exe.is_file() {
        return Err(changed());
    }
    file(exe, Evidence::ShortcutTarget);
    // Never execute or parse a script. A sibling program needs independent
    // evidence from the shortcut name, script prefix and directory name.
    let executable = exe
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("exe"));
    let mut matched_script = false;
    if !executable
        && let Some(name) = link.file_stem().and_then(|s| s.to_str())
        && !names::name_keys(name).is_empty()
        && exe
            .parent()
            .and_then(Path::file_name)
            .is_some_and(|dir| dir.eq_ignore_ascii_case(name))
        && exe
            .file_stem()
            .and_then(|s| s.to_str())
            .is_some_and(|stem| stem.to_lowercase().starts_with(&name.to_lowercase()))
    {
        let path = exe.with_file_name(format!("{name}.exe"));
        if allowed(&path) && path.is_file() {
            file(&path, Evidence::ScriptProgram);
            matched_script = true;
        }
    }
    let product = if executable {
        startup::version_string(&exe.to_string_lossy(), "ProductName")
    } else {
        String::new()
    };
    let mut keys = names::name_keys(&product);
    // An unregistered uninstaller is only a review item with corroborating
    // evidence. Never offer other executables in a shared folder by name alone.
    for path in local_uninstallers(exe.parent().ok_or_else(changed)?, roots, &other)? {
        if norm(&path) == norm(exe) {
            continue;
        }
        if !keys.is_empty()
            && startup::version_string(&path.to_string_lossy(), "ProductName") == product
        {
            file(&path, Evidence::MatchingUninstaller);
        } else if matched_script
            && matches!(
                crate::installer::Installer::detect(&path, false),
                crate::installer::Installer::Nsis | crate::installer::Installer::Inno
            )
        {
            file(&path, Evidence::LocalUninstaller);
        }
    }
    progress(ShortcutStage::Links)?;
    let target = norm(exe).ok_or_else(changed)?;
    for (dirs, depth) in [(&roots.desktops, 0), (&roots.start_menus, 3)] {
        for dir in dirs {
            let mut found = Vec::new();
            shortcuts(dir, Some(&target), None, true, depth, &mut found);
            for path in found {
                if path != link {
                    file(&path, Evidence::Shortcut);
                }
            }
        }
    }
    progress(ShortcutStage::Data)?;
    if executable {
        keys.extend(names::name_keys(
            &exe.file_stem().unwrap_or_default().to_string_lossy(),
        ));
    }
    keys.retain(|key| {
        !installed
            .iter()
            .any(|a| names::name_keys(&a.name).contains(key))
    });
    for root in [
        &roots.roaming,
        &roots.local,
        &roots.local_low,
        &roots.program_data,
    ] {
        for (name, path) in subdirs(root) {
            if !names::is_program(&name, &keys) {
                continue;
            }
            let path = safety::resolve(&path);
            if allowed(&path) && !norm(&path).is_some_and(|p| within(&target, &p)) {
                out.push(leftover(
                    Target::Dir {
                        path: path.display().to_string(),
                    },
                    Evidence::NameMatch,
                    false,
                ));
            }
        }
    }
    progress(ShortcutStage::Registry)?;
    let references = command_references(|cmd| {
        cmdline::exe_of(cmd)
            .and_then(|p| norm(Path::new(p)))
            .as_ref()
            == Some(&target)
    });
    for mut row in references {
        row.evidence = Evidence::ExactCommand;
        row.certain = false;
        out.push(row);
    }
    Ok(out)
}
