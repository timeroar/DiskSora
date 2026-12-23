use super::*;
mod shortcut;
pub use shortcut::*;
use std::fs;
use std::path::{Path, PathBuf};

use winreg::RegKey;
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_WOW64_64KEY};

use crate::inventory::App;
use crate::safety::{self, Roots};
use crate::{cmdline, links, names};

/// File types people create and installers practically never ship.
const DOCUMENTS: [&str; 13] = [
    "doc", "docx", "xls", "xlsx", "ppt", "pptx", "odt", "ods", "odp", "psd", "dwg", "kdbx", "pst",
];

fn is_document(path: &Path) -> bool {
    path.extension()
        .and_then(|x| x.to_str())
        .is_some_and(|x| DOCUMENTS.contains(&x.to_ascii_lowercase().as_str()))
}

/// Bytes and document count under `dir`. Links are not followed.
fn measure(dir: &Path) -> (u64, u32) {
    if crate::paths::real_directory(dir).is_err() {
        return (0, 0);
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return (0, 0);
    };
    entries
        .flatten()
        .fold((0, 0), |(bytes, docs), e| match e.file_type() {
            Ok(t) if t.is_symlink() => (bytes, docs),
            Ok(t) if t.is_dir() => {
                let (b, d) = measure(&e.path());
                (bytes + b, docs + d)
            }
            Ok(_) => (
                bytes + e.metadata().map(|m| m.len()).unwrap_or(0),
                docs + u32::from(is_document(&e.path())),
            ),
            Err(_) => (bytes, docs),
        })
}

pub(crate) fn leftover(target: Target, evidence: Evidence, certain: bool) -> Leftover {
    let (bytes, documents) = match &target {
        Target::Dir { path } => measure(Path::new(path)),
        Target::File { path } => (
            fs::metadata(path).map(|m| m.len()).unwrap_or(0),
            u32::from(is_document(Path::new(path))),
        ),
        _ => (0, 0),
    };
    Leftover {
        target,
        evidence,
        certain: evidence.select_by_default(certain, documents),
        size_kb: bytes.div_ceil(1024),
        documents,
    }
}

fn uninstaller_dir(app: &App) -> Option<PathBuf> {
    if app.is_msi || app.source != crate::inventory::Source::Registry {
        return None; // MsiExec.exe lives in System32
    }
    Some(
        Path::new(cmdline::exe_of(&app.uninstall_string)?)
            .parent()?
            .to_path_buf(),
    )
}

/// Folders the installed programs live in, except those being removed. Nothing at or above
/// these is ever a leftover.
pub fn other_program_dirs(removing: &[&str], all: &[App], roots: &Roots) -> Vec<PathBuf> {
    all.iter()
        .filter(|o| !removing.contains(&o.id.as_str()))
        .flat_map(|o| {
            [
                (!o.install_location.is_empty()).then(|| PathBuf::from(&o.install_location)),
                uninstaller_dir(o),
            ]
        })
        .flatten()
        .filter(|p| norm(p).is_some())
        .map(|p| fs::canonicalize(&p).unwrap_or_else(|_| safety::resolve(&p)))
        // A vendor sometimes registers a drive root or Program Files itself. Such
        // shared parents already have their own guard and do not own every child.
        .filter(|p| safety::check_path(p, roots, &[]).is_ok())
        .collect()
}

/// The folder `app` is installed in, if it is one DiskSora would be allowed to remove.
pub fn program_folder(app: &App, all: &[App], roots: &Roots) -> Option<PathBuf> {
    let others = other_program_dirs(&[&app.id], all, roots);
    program_dir(app, roots, &others, &names::name_keys(&app.name)).map(|(dir, ..)| dir)
}

/// The program's own folder, with whether that is certain enough to select by default.
fn program_dir(
    app: &App,
    roots: &Roots,
    others: &[PathBuf],
    keys: &[String],
) -> Option<(PathBuf, Evidence, bool)> {
    let (dir, evidence) = if !app.install_location.is_empty() {
        (
            PathBuf::from(&app.install_location),
            Evidence::InstallLocation,
        )
    } else {
        (uninstaller_dir(app)?, Evidence::UninstallerFolder)
    };
    norm(&dir)?;
    let dir = safety::resolve(&dir);
    if crate::paths::real_directory(&dir).is_err()
        || safety::check_path(&dir, roots, others).is_err()
    {
        return None;
    }
    // A folder inferred from the uninstaller must also be named after the program.
    let named = dir
        .file_name()
        .is_some_and(|n| names::is_program(&n.to_string_lossy(), keys));
    Some((
        dir,
        evidence,
        evidence == Evidence::InstallLocation || named,
    ))
}

fn subdirs(dir: &Path) -> Vec<(String, PathBuf)> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| (e.file_name().to_string_lossy().into_owned(), e.path()))
        .collect()
}

/// Shortcuts into `program` (a folder in `norm` form) or belonging to the Windows Installer
/// `product`, found under `dir`. Returns whether everything in `dir` was one.
fn shortcuts(
    dir: &Path,
    program: Option<&str>,
    product: Option<&str>,
    exact: bool,
    depth: u32,
    found: &mut Vec<PathBuf>,
) -> bool {
    let ours = |lnk: &Path| {
        program.is_some_and(|p| {
            links::target(lnk)
                .and_then(|t| norm(&t))
                .is_some_and(|t| if exact { t == p } else { within(&t, p) })
        }) || product.is_some_and(|code| {
            links::msi_product(lnk).is_some_and(|c| c.eq_ignore_ascii_case(code))
        })
    };
    if crate::paths::real_directory(dir).is_err() {
        return false;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return false;
    };
    let mut all_ours = true;
    let mut any = false;
    for e in entries.flatten() {
        let path = e.path();
        let is_dir = e.file_type().is_ok_and(|t| t.is_dir());
        if is_dir && depth > 0 {
            let mut inner = Vec::new();
            if shortcuts(&path, program, product, exact, depth - 1, &mut inner) && !exact {
                found.push(path); // the whole folder stands for its shortcuts
                any = true;
            } else {
                found.append(&mut inner);
                all_ours = false;
            }
        } else if path
            .extension()
            .is_some_and(|x| x.eq_ignore_ascii_case("lnk"))
            && ours(&path)
        {
            found.push(path);
            any = true;
        } else if !e.file_name().eq_ignore_ascii_case("desktop.ini") {
            all_ours = false;
        }
    }
    any && all_ours
}

/// What an install recording says the program created, limited to what is still there and
/// what the safety rules allow to be removed.
pub fn traced(items: &[Target], roots: &Roots, others: &[PathBuf]) -> Vec<Leftover> {
    items
        .iter()
        .filter(|item| match item {
            Target::Dir { path } | Target::File { path } => {
                let path = safety::resolve(Path::new(path));
                fs::symlink_metadata(&path).is_ok()
                    && safety::check_path(&path, roots, others).is_ok()
            }
            Target::RegKey { key } => {
                safety::check_key_traced(key).is_ok()
                    && key
                        .split_once('\\')
                        .is_some_and(|(hive, path)| open(hive, path).is_some())
            }
            Target::RegValue { key, name } => {
                safety::check_value(key).is_ok()
                    && key
                        .split_once('\\')
                        .and_then(|(hive, path)| open(hive, path))
                        .is_some_and(|k| k.get_raw_value(name).is_ok())
            }
            Target::Service { .. } | Target::Task { .. } => false,
        })
        .map(|item| leftover(item.clone(), Evidence::Traced, true))
        .collect()
}

/// The installed program a shortcut belongs to: the one whose folder holds the shortcut's
/// target, or, for a Windows Installer shortcut, the product it advertises.
pub fn owner_of_shortcut<'a>(lnk: &Path, all: &'a [App], roots: &Roots) -> Option<&'a App> {
    let _com = links::Com::init();
    let code = links::msi_product(lnk);
    let target = if code.is_none() {
        Some(norm(&links::target(lnk)?)?)
    } else {
        None
    };
    let mut owners = all.iter().filter(|app| {
        if let Some(code) = &code {
            return app.is_msi
                && app
                    .id
                    .rsplit(':')
                    .next()
                    .is_some_and(|k| k.eq_ignore_ascii_case(code));
        }
        // Only build the full exclusion list for a folder that actually contains the EXE.
        program_dir(app, roots, &[], &[])
            .and_then(|(dir, ..)| norm(&dir))
            .is_some_and(|dir| target.as_ref().is_some_and(|file| within(file, &dir)))
            && program_folder(app, all, roots).is_some()
    });
    let first = owners.next()?;
    owners.next().is_none().then_some(first)
}

pub fn scan(app: &App, all: &[App], roots: &Roots) -> Vec<Leftover> {
    // Chocolatey removes its own package folder; what a package installed shows up in the
    // list as a program of its own and is cleaned up there.
    if app.id.starts_with("CHOCO:") {
        return Vec::new();
    }
    // Scoop keeps everything of an app in two folders: the app itself and its persisted data.
    if let Some(name) = app.id.strip_prefix("SCOOP:") {
        let name = name.strip_prefix("global:").unwrap_or(name);
        let others = other_program_dirs(&[&app.id], all, roots);
        let app_dir = PathBuf::from(&app.install_location);
        let persist = app_dir
            .parent()
            .and_then(Path::parent)
            .map(|root| root.join("persist").join(name));
        return [
            (Some(app_dir), Evidence::InstallLocation),
            (persist, Evidence::NameMatch),
        ]
        .into_iter()
        .filter_map(|(dir, evidence)| Some((safety::resolve(&dir?), evidence)))
        .filter(|(dir, _)| dir.is_dir() && safety::check_path(dir, roots, &others).is_ok())
        .map(|(dir, evidence)| {
            leftover(
                Target::Dir {
                    path: dir.to_string_lossy().into_owned(),
                },
                evidence,
                true,
            )
        })
        .collect();
    }
    let keys = names::name_keys(&app.name);
    let publisher = names::publisher_key(&app.publisher);
    let others = other_program_dirs(&[&app.id], all, roots);
    // A name shared with another installed program proves nothing about whose data it is.
    let unique = !all
        .iter()
        .any(|o| o.id != app.id && names::name_keys(&o.name).iter().any(|k| keys.contains(k)));
    let mut out = Vec::new();

    let program = program_dir(app, roots, &others, &keys);
    // A successful uninstaller may already have removed the registered folder.
    // Keep using its verified former location for shortcuts and command references.
    let program_norm = program
        .as_ref()
        .and_then(|(dir, ..)| norm(dir))
        .or_else(|| {
            let dir = Path::new(&app.install_location);
            norm(dir)?;
            let resolved = safety::resolve(dir);
            safety::check_path(&resolved, roots, &others).ok()?;
            norm(&resolved)
        });
    if let Some((dir, evidence, certain)) = &program {
        out.push(leftover(
            Target::Dir {
                path: dir.to_string_lossy().into_owned(),
            },
            *evidence,
            *certain,
        ));
    }

    let product = app
        .is_msi
        .then(|| app.id.rsplit(':').next().unwrap_or_default());
    if program_norm.is_some() || product.is_some() {
        let _com = links::Com::init();
        let mut found = Vec::new();
        for menu in &roots.start_menus {
            shortcuts(menu, program_norm.as_deref(), product, false, 3, &mut found);
        }
        for desktop in &roots.desktops {
            shortcuts(
                desktop,
                program_norm.as_deref(),
                product,
                false,
                0,
                &mut found,
            );
        }
        for path in found {
            let path = safety::resolve(&path);
            if safety::check_path(&path, roots, &others).is_ok() {
                let p = path.to_string_lossy().into_owned();
                let target = if path.is_dir() {
                    Target::Dir { path: p }
                } else {
                    Target::File { path: p }
                };
                out.push(leftover(target, Evidence::Shortcut, true));
            }
        }
    }

    let mut data_dir = |path: PathBuf, evidence: Evidence| {
        let path = safety::resolve(&path);
        let already = norm(&path)
            .zip(program_norm.as_ref())
            .is_some_and(|(p, prog)| within(&p, prog));
        if !already && safety::check_path(&path, roots, &others).is_ok() {
            out.push(leftover(
                Target::Dir {
                    path: path.to_string_lossy().into_owned(),
                },
                evidence,
                unique,
            ));
        }
    };
    for root in [
        &roots.roaming,
        &roots.local,
        &roots.local_low,
        &roots.program_data,
        &roots.local.join("Programs"),
    ] {
        for (name, path) in subdirs(root) {
            if names::is_program(&name, &keys) {
                data_dir(path, Evidence::NameMatch);
            } else if publisher.as_deref().is_some_and(|p| names::key(&name) == p) {
                for (child, child_path) in subdirs(&path) {
                    if names::is_program_under_publisher(
                        &child,
                        &keys,
                        publisher.as_deref().unwrap_or_default(),
                    ) {
                        data_dir(child_path, Evidence::PublisherAndName);
                    }
                }
            }
        }
    }

    out.extend(scan_registry(
        app,
        &keys,
        publisher.as_deref(),
        unique,
        program_norm.as_deref(),
    ));
    out
}

/// Does a command line or image path start with a file inside `dir` (in `norm` form)?
pub(super) fn runs_from(command: &str, dir: &str) -> bool {
    let c = command
        .trim()
        .trim_start_matches('"')
        .trim_start_matches(r"\??\")
        .replace('/', "\\")
        .to_lowercase();
    c.strip_prefix(dir)
        .is_some_and(|rest| rest.starts_with('\\'))
}

use crate::msi::packed_product_code;

pub(crate) fn open(hive: &str, path: &str) -> Option<RegKey> {
    let root = if hive == "HKLM" {
        HKEY_LOCAL_MACHINE
    } else {
        HKEY_CURRENT_USER
    };
    RegKey::predef(root)
        .open_subkey_with_flags(path, KEY_READ | KEY_WOW64_64KEY)
        .ok()
}

fn scan_registry(
    app: &App,
    keys: &[String],
    publisher: Option<&str>,
    unique: bool,
    program: Option<&str>,
) -> Vec<Leftover> {
    let mut out = Vec::new();
    let mut key = |key: String, evidence: Evidence, certain: bool| {
        // The uninstaller may already have removed it; only what is still there is a leftover.
        let exists = key
            .split_once('\\')
            .is_some_and(|(hive, path)| open(hive, path).is_some());
        if exists && safety::check_key(&key).is_ok() {
            out.push(leftover(Target::RegKey { key }, evidence, certain));
        }
    };

    if let Some(path) = app.reg_path.strip_prefix("HKEY_LOCAL_MACHINE") {
        key(format!("HKLM{path}"), Evidence::UninstallEntry, true);
    } else if let Some(path) = app.reg_path.strip_prefix("HKEY_CURRENT_USER") {
        key(format!("HKCU{path}"), Evidence::UninstallEntry, true);
    }

    for hive in ["HKCU", "HKLM"] {
        for software in ["SOFTWARE", r"SOFTWARE\WOW6432Node"] {
            let Some(root) = open(hive, software) else {
                continue;
            };
            for name in root.enum_keys().flatten() {
                if names::is_program(&name, keys) {
                    key(
                        format!(r"{hive}\{software}\{name}"),
                        Evidence::NameMatch,
                        unique,
                    );
                } else if publisher.is_some_and(|p| names::key(&name) == p) {
                    let Some(vendor) = open(hive, &format!(r"{software}\{name}")) else {
                        continue;
                    };
                    for child in vendor.enum_keys().flatten() {
                        if names::is_program_under_publisher(
                            &child,
                            keys,
                            publisher.unwrap_or_default(),
                        ) {
                            key(
                                format!(r"{hive}\{software}\{name}\{child}"),
                                Evidence::PublisherAndName,
                                unique,
                            );
                        }
                    }
                }
            }
        }
    }

    if app.is_msi
        && let Some(code) = app.id.rsplit(':').next().and_then(packed_product_code)
    {
        let mut records = vec![
            format!(r"HKLM\SOFTWARE\Classes\Installer\Products\{code}"),
            format!(r"HKLM\SOFTWARE\Classes\Installer\Features\{code}"),
            format!(r"HKCU\Software\Microsoft\Installer\Products\{code}"),
            format!(r"HKCU\Software\Microsoft\Installer\Features\{code}"),
        ];
        let user_data = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Installer\UserData";
        for sid in open("HKLM", user_data)
            .iter()
            .flat_map(|k| k.enum_keys().flatten())
        {
            records.push(format!(r"HKLM\{user_data}\{sid}\Products\{code}"));
        }
        for record in records {
            key(record, Evidence::InstallerRecord, true);
        }
    }

    if let Some(program) = program {
        out.extend(command_references(|cmd| runs_from(cmd, program)));
    }
    out
}

fn command_references(matches: impl Fn(&str) -> bool) -> Vec<Leftover> {
    let mut out = Vec::new();
    let current_version = r"Microsoft\Windows\CurrentVersion";
    for hive in ["HKCU", "HKLM"] {
        for software in ["SOFTWARE", r"SOFTWARE\WOW6432Node"] {
            let app_paths = format!(r"{software}\{current_version}\App Paths");
            for (name, entry) in open(hive, &app_paths)
                .iter()
                .flat_map(|k| {
                    k.enum_keys()
                        .flatten()
                        .filter_map(|n| Some((n.clone(), k.open_subkey(&n).ok()?)))
                })
                .collect::<Vec<_>>()
            {
                if entry
                    .get_value::<String, _>("")
                    .is_ok_and(|exe| matches(&exe))
                {
                    let k = format!(r"{hive}\{app_paths}\{name}");
                    if safety::check_key(&k).is_ok() {
                        out.push(leftover(
                            Target::RegKey { key: k },
                            Evidence::RunsFromFolder,
                            true,
                        ));
                    }
                }
            }
            for run in ["Run", "RunOnce"] {
                let run_key = format!(r"{software}\{current_version}\{run}");
                let Some(k) = open(hive, &run_key) else {
                    continue;
                };
                for (name, value) in k.enum_values().flatten() {
                    let full = format!(r"{hive}\{run_key}");
                    if matches(&value.to_string()) && safety::check_value(&full).is_ok() {
                        out.push(leftover(
                            Target::RegValue { key: full, name },
                            Evidence::RunsFromFolder,
                            true,
                        ));
                    }
                }
            }
        }
    }
    let services = r"SYSTEM\CurrentControlSet\Services";
    for name in open("HKLM", services)
        .iter()
        .flat_map(|k| k.enum_keys().flatten())
    {
        let image: Option<String> = open("HKLM", &format!(r"{services}\{name}"))
            .and_then(|k| k.get_value("ImagePath").ok());
        if image.is_some_and(|i| matches(&i)) {
            out.push(leftover(
                Target::Service { name },
                Evidence::RunsFromFolder,
                true,
            ));
        }
    }
    out
}
