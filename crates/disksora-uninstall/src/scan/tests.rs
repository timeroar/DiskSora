use std::path::{Path, PathBuf};

use super::platform::runs_from;
use super::*;
use crate::testutil::Sandbox;

fn app(id: &str, name: &str) -> App {
    App {
        id: id.into(),
        name: name.into(),
        ..App::default()
    }
}

/// Folder findings only: registry findings depend on what this machine has installed.
fn dirs(found: &[Leftover]) -> Vec<(PathBuf, bool)> {
    found
        .iter()
        .filter_map(|l| match &l.target {
            Target::Dir { path } => Some((PathBuf::from(path), l.certain)),
            _ => None,
        })
        .collect()
}

/// Reported against Geek Uninstaller: an uninstaller sitting directly in Program Files made
/// the whole of Program Files a "leftover" (Hikvision iVMS-4200, 300 GB lost).
#[test]
fn uninstaller_in_program_files_does_not_offer_program_files() {
    let s = Sandbox::new("hik");
    let roots = s.roots();
    let mut a = app("HKLM:32:iVMS", "iVMS-4200 Client DiskSoraTest");
    a.uninstall_string = s.file(r"PF86\uninstall.exe").to_string_lossy().into_owned();
    assert_eq!(dirs(&scan(&a, &[a.clone()], &roots)), []);
    // Its uninstaller does not own unrelated sibling programs.
    let mut other = app("HKLM:32:other", "DiskSoraTestSibling");
    other.install_location = s
        .dir(r"PF86\DiskSoraTestSibling")
        .to_string_lossy()
        .into_owned();
    assert_eq!(
        dirs(&scan(&other, &[a, other.clone()], &roots)),
        [(s.0.join(r"PF86\DiskSoraTestSibling"), true)]
    );
}

#[test]
fn folder_inferred_from_uninstaller_is_certain_only_when_named_after_the_program() {
    let s = Sandbox::new("infer");
    let roots = s.roots();
    let mut named = app("HKLM:64:a", "DiskSoraTestEverything 1.2.1");
    named.uninstall_string = format!(
        "\"{}\" /S",
        s.file(r"Apps\DiskSoraTestEverything\Uninstall.exe")
            .display()
    );
    assert_eq!(
        dirs(&scan(&named, &[named.clone()], &roots)),
        [(s.0.join(r"Apps\DiskSoraTestEverything"), true)]
    );

    let mut unnamed = app("HKLM:64:b", "DiskSoraTestEverything 1.2.1");
    unnamed.uninstall_string = s.file(r"Stuff\unins000.exe").to_string_lossy().into_owned();
    assert_eq!(
        dirs(&scan(&unnamed, &[unnamed.clone()], &roots)),
        [(s.0.join("Stuff"), false)]
    );
}

/// Reported against Uninstall Tool (Teams took Office with it) and Revo (other games listed).
#[test]
fn folder_holding_another_program_is_not_offered() {
    let s = Sandbox::new("suite");
    let roots = s.roots();
    let mut suite = app("HKLM:64:suite", "DiskSoraTestSuite");
    suite.install_location = s.dir("Suite").to_string_lossy().into_owned();
    let mut part = app("HKLM:64:part", "DiskSoraTestSuite Component");
    part.install_location = s.dir(r"Suite\Component").to_string_lossy().into_owned();
    let all = [suite.clone(), part.clone()];

    assert_eq!(dirs(&scan(&suite, &all, &roots)), []);
    // A nested component shares an installation tree. Refuse either direction.
    assert!(dirs(&scan(&part, &all, &roots)).is_empty());
}

/// Reported against Geek Uninstaller: Autodesk offered as a leftover of ToDesk.
#[test]
fn data_folders_match_by_whole_name() {
    let s = Sandbox::new("names");
    let roots = s.roots();
    s.dir(r"Profile\Roaming\DiskSoraTestToDesk");
    s.dir(r"Profile\Roaming\AutoDiskSoraTestToDesk");
    s.dir(r"Profile\Local\DiskSoraTestToDesk_Lite");
    s.dir(r"ProgramData\DiskSoraTestToDesk");
    let a = app("HKLM:64:todesk", "DiskSoraTestToDesk 4.7.2");
    let mut found = dirs(&scan(&a, &[a.clone()], &roots));
    found.sort();
    assert_eq!(
        found,
        [
            (s.0.join(r"Profile\Roaming\DiskSoraTestToDesk"), false),
            (s.0.join(r"ProgramData\DiskSoraTestToDesk"), false)
        ]
    );
}

#[test]
fn name_shared_with_another_installed_program_is_not_preselected() {
    let s = Sandbox::new("shared");
    let roots = s.roots();
    s.dir(r"Profile\Roaming\DiskSoraTestPlayer");
    let a = app("HKLM:64:a", "DiskSoraTestPlayer 1.0");
    let b = app("HKCU:64:b", "DiskSoraTestPlayer 2.0");
    assert_eq!(
        dirs(&scan(&a, &[a.clone(), b], &roots)),
        [(s.0.join(r"Profile\Roaming\DiskSoraTestPlayer"), false)]
    );
}

/// Reported against Uninstall Tool: the shared `ProgramData\NVIDIA\NGX` offered for another NVIDIA tool.
#[test]
fn publisher_folder_yields_only_the_program_subfolder() {
    let s = Sandbox::new("vendor");
    let roots = s.roots();
    s.dir(r"ProgramData\DiskSoraTestVendor\NGX");
    s.dir(r"ProgramData\DiskSoraTestVendor\Shared Runtime");
    s.dir(r"ProgramData\DiskSoraTestVendor\Nsight Graphics");
    let mut a = app(
        "HKLM:64:nsight",
        "DiskSoraTestVendor Nsight Graphics 2024.1",
    );
    a.publisher = "DiskSoraTestVendor Corporation".into();
    assert_eq!(
        dirs(&scan(&a, &[a.clone()], &roots)),
        [(
            s.0.join(r"ProgramData\DiskSoraTestVendor\Nsight Graphics"),
            true
        )]
    );
}

#[test]
fn start_menu_folder_with_foreign_files_is_kept() {
    let s = Sandbox::new("menu");
    let roots = s.roots();
    let mut a = app("HKLM:64:menu", "DiskSoraTestMenuApp");
    a.install_location = s
        .dir(r"Apps\DiskSoraTestMenuApp")
        .to_string_lossy()
        .into_owned();
    // Not shortcuts into the program, so neither the files nor their folder are leftovers.
    s.file(r"Profile\Roaming\Microsoft\Windows\Start Menu\Programs\Shared Group\Other.lnk");
    s.file(r"Profile\Roaming\Microsoft\Windows\Start Menu\Programs\Shared Group\readme.txt");
    assert_eq!(
        dirs(&scan(&a, &[a.clone()], &roots)),
        [(s.0.join(r"Apps\DiskSoraTestMenuApp"), true)]
    );
    assert!(
        scan(&a, &[a.clone()], &roots)
            .iter()
            .all(|l| !matches!(l.target, Target::File { .. }))
    );
}

/// A folder holding the user's own documents is offered but never pre-selected.
#[test]
fn folders_with_user_documents_are_not_preselected() {
    let s = Sandbox::new("docs");
    let roots = s.roots();
    let mut a = app("HKLM:64:docs", "DiskSoraTestWriter");
    a.install_location = s
        .dir(r"Apps\DiskSoraTestWriter")
        .to_string_lossy()
        .into_owned();
    s.file(r"Apps\DiskSoraTestWriter\writer.exe");
    s.file(r"Profile\Roaming\DiskSoraTestWriter\settings.json");
    s.file(r"Profile\Roaming\DiskSoraTestWriter\Drafts\Thesis.DOCX");
    let found = scan(&a, &[a.clone()], &roots);
    let by_path = |end: &str| {
        found
            .iter()
            .find(|l| matches!(&l.target, Target::Dir { path } if path.ends_with(end)))
            .unwrap()
    };
    assert_eq!(
        (
            by_path(r"Apps\DiskSoraTestWriter").certain,
            by_path(r"Apps\DiskSoraTestWriter").documents
        ),
        (true, 0)
    );
    assert_eq!(
        (
            by_path(r"Roaming\DiskSoraTestWriter").certain,
            by_path(r"Roaming\DiskSoraTestWriter").documents
        ),
        (false, 1)
    );
}

#[test]
fn command_lines_are_matched_against_the_program_folder() {
    let dir = norm(Path::new(r"C:\Program Files\App")).unwrap();
    assert!(runs_from(r#""C:\Program Files\App\app.exe" --tray"#, &dir));
    assert!(runs_from(r"C:\PROGRAM FILES\App\bin\svc.exe", &dir));
    assert!(runs_from(r"\??\C:\Program Files\App\drv.sys", &dir));
    assert!(!runs_from(r"C:\Program Files\App2\app.exe", &dir));
    assert!(!runs_from(r"C:\Program Files\App", &dir));
    assert!(!runs_from(r"\SystemRoot\System32\drivers\x.sys", &dir));
}

#[test]
fn unregistered_shortcut_reviews_only_specific_files_and_rechecks_ownership() {
    use crate::links::Com;
    use windows::{
        Win32::{
            System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IPersistFile},
            UI::Shell::{IShellLinkW, ShellLink},
        },
        core::{HSTRING, Interface},
    };
    let _com = Com::init();
    let s = Sandbox::new("shortcut-review");
    let roots = s.roots();
    let exe = s.file(r"Workspace\installed\DiskSoraTestRadar.exe");
    let link = roots.desktops[0].join("测试雷达.lnk");
    let data = s.dir(r"Profile\Roaming\DiskSoraTestRadar");
    let unrelated = s.file(r"Workspace\installed\uninstall.exe");
    let sibling = s.file(r"Workspace\installed\Other.exe");
    // SAFETY: COM is initialized for this thread and only a sandbox link is saved.
    let save = |path: &Path| unsafe {
        let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).unwrap();
        l.SetPath(&HSTRING::from(path.as_os_str())).unwrap();
        l.cast::<IPersistFile>()
            .unwrap()
            .Save(&HSTRING::from(link.as_os_str()), true)
            .unwrap();
    };
    save(&exe);
    let review = || shortcut_items(&link, &exe, &[], &roots, &|_| Ok(()));
    let rows = review().unwrap();
    let paths: Vec<_> = rows
        .iter()
        .map(|r| PathBuf::from(r.target.location()))
        .collect();
    assert!(paths.contains(&exe) && paths.contains(&link) && paths.contains(&data));
    assert!(!paths.contains(&unrelated) && !paths.contains(&sibling));
    assert!(!paths.contains(&exe.parent().unwrap().to_path_buf()));
    assert!(rows.iter().all(|r| !r.certain));
    let mut owner = app("test", "DiskSoraTestRadar");
    owner.install_location = exe.parent().unwrap().display().to_string();
    assert!(shortcut_items(&link, &exe, &[owner], &roots, &|_| Ok(())).is_err());
    save(&sibling);
    assert!(review().is_err());

    let program = s.file(r"Workspace\测试雷达\测试雷达.exe");
    let unrelated = s.file(r"Workspace\测试雷达\uninstall.exe");
    for ext in ["bat", "CMD"] {
        let script = s.file(&format!(r"Workspace\测试雷达\测试雷达Path.{ext}"));
        save(&script);
        let rows = shortcut_items(&link, &script, &[], &roots, &|_| Ok(())).unwrap();
        let paths: Vec<_> = rows
            .iter()
            .map(|r| PathBuf::from(r.target.location()))
            .collect();
        assert!(paths.contains(&link) && paths.contains(&script) && paths.contains(&program));
        assert!(!paths.contains(&unrelated));
        assert!(rows.iter().all(|r| !r.certain));
    }
    // A filename alone was insufficient above. A corroborated script and an
    // installer marker can add a candidate, but it must never be preselected.
    std::fs::write(&unrelated, b"fixture Nullsoft.NSIS").unwrap();
    let script = s.file(r"Workspace\测试雷达\测试雷达Path.bat");
    save(&script);
    let rows = shortcut_items(&link, &script, &[], &roots, &|_| Ok(())).unwrap();
    assert!(rows.iter().any(|r| r.evidence == Evidence::LocalUninstaller
        && PathBuf::from(r.target.location()) == unrelated
        && !r.certain));
    save(&s.file(r"Workspace\测试雷达\readme.txt"));
    assert!(shortcut_target(&link).is_none());
}

#[test]
fn local_uninstallers_preserve_case_and_stay_in_the_target_directory() {
    let s = Sandbox::new("local-uninstallers");
    let roots = s.roots();
    let dir = s.dir(r"Workspace\NASM");
    let single = s.file(r"Workspace\NASM\Uninstall.exe");
    s.file(r"Workspace\NASM\nasmpath.bat");
    s.file(r"Workspace\NASM\unins999.exe.config");
    s.file(r"Workspace\NASM\uninstall.exe.bat");
    s.file(r"Workspace\NASM\uninsXYZ.exe");
    s.file(r"Workspace\NASM\Other\uninstall.exe");
    s.file(r"Workspace\uninstall.exe");
    let find = || local_uninstallers(&dir, &roots, &[]).unwrap();
    assert_eq!(find(), [single.clone()]);
    let more = s.file(r"Workspace\NASM\unins043.EXE");
    let found = find();
    assert_eq!(found.len(), 2);
    assert!(found.contains(&single) && found.contains(&more));
    assert!(
        local_uninstallers(&dir, &roots, std::slice::from_ref(&dir))
            .unwrap()
            .is_empty()
    );
    s.file(r"Windows\Uninstall.exe");
    assert!(
        local_uninstallers(&roots.windows, &roots, &[])
            .unwrap()
            .is_empty()
    );
    assert!(
        local_uninstallers(Path::new("relative"), &roots, &[])
            .unwrap()
            .is_empty()
    );
}
