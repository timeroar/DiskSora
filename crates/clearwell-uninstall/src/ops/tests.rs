use std::cell::RefCell;
use std::fs;
use std::path::PathBuf;

use winreg::RegKey;
use winreg::enums::HKEY_CURRENT_USER;

use super::*;
use crate::testutil::Sandbox;
use crate::{orphans, startup};

thread_local! {
    /// Redirects quarantine storage into the test's sandbox (each test runs on its own thread).
    pub(super) static BASE: RefCell<Option<PathBuf>> = const { RefCell::new(None) };
}

fn sandbox(name: &str) -> Sandbox {
    let s = Sandbox::new(name);
    BASE.with(|b| *b.borrow_mut() = Some(s.0.join("quarantine")));
    s
}

fn dir(path: &std::path::Path) -> Target {
    Target::Dir {
        path: path.to_string_lossy().into_owned(),
    }
}

#[test]
fn removed_files_come_back_on_restore() {
    let s = sandbox("roundtrip");
    let roots = s.roots();
    let app = s.dir(r"Apps\Thing");
    let deep = s.file(r"Apps\Thing\bin\x64\thing.exe");
    let data = s.file(r"Profile\Roaming\Vendor\Thing\settings.json");
    let targets = [dir(&app), dir(data.parent().unwrap())];

    let report = remove("Thing", &targets, &roots, &[], &[]).unwrap();
    assert!(report.log.iter().all(|l| l.ok), "{:?}", report.log);
    assert!(!app.exists() && !data.exists());
    // An unselected parent stays intact even when it has become empty.
    assert!(s.0.join(r"Profile\Roaming\Vendor").exists());
    assert!(roots.roaming.exists());

    let id = report.batch.expect("something was removed");
    let listed = list().unwrap().0;
    assert_eq!(listed.len(), 1);
    assert_eq!(
        (
            listed[0].id.as_str(),
            listed[0].label.as_str(),
            listed[0].items
        ),
        (id.as_str(), "Thing", 2)
    );

    assert_eq!(restore(&id).unwrap(), Vec::<String>::new());
    assert_eq!(
        fs::read_to_string(&deep).unwrap(),
        r"Apps\Thing\bin\x64\thing.exe"
    );
    assert_eq!(
        fs::read_to_string(&data).unwrap(),
        r"Profile\Roaming\Vendor\Thing\settings.json"
    );
    assert!(list().unwrap().0.is_empty());
}

#[test]
fn restore_never_overwrites_what_is_there_now() {
    let s = sandbox("nooverwrite");
    let roots = s.roots();
    let file = s.file(r"Apps\Thing\config.ini");
    let id = remove("Thing", &[dir(file.parent().unwrap())], &roots, &[], &[])
        .unwrap()
        .batch
        .unwrap();

    // The program was reinstalled in the meantime.
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(&file, "new").unwrap();

    let problems = restore(&id).unwrap();
    assert_eq!(problems.len(), 1, "{problems:?}");
    assert_eq!(fs::read_to_string(&file).unwrap(), "new");
    assert_eq!(
        list().unwrap().0.len(),
        1,
        "the unrestored batch stays in quarantine"
    );

    purge(&id).unwrap();
    assert!(list().unwrap().0.is_empty());
    assert!(!s.0.join(r"quarantine\payload").exists());
}

/// The UI only proposes; a request for a protected folder is refused when it is carried out.
#[test]
fn protected_targets_are_refused_at_removal_time() {
    let s = sandbox("guard");
    let roots = s.roots();
    let other = s.dir(r"Apps\Suite\Other");
    let suite = other.parent().unwrap().to_path_buf();
    let targets = [
        dir(&roots.program_files[0]),
        dir(&roots.roaming),
        dir(&suite),
        Target::Dir {
            path: r"..\x".into(),
        },
    ];

    let report = remove("bad", &targets, &roots, &[other.clone()], &[]).unwrap();
    assert!(report.log.iter().all(|l| !l.ok), "{:?}", report.log);
    assert_eq!(report.batch, None);
    assert!(roots.program_files[0].exists() && roots.roaming.exists() && other.exists());
    assert!(list().unwrap().0.is_empty());

    for key in [
        r"HKLM\SOFTWARE\Microsoft",
        r"HKLM\SYSTEM\CurrentControlSet\Services\Tcpip",
        r"HKCU\Software",
    ] {
        let report = remove(
            "bad",
            &[Target::RegKey { key: key.into() }],
            &roots,
            &[],
            &[],
        )
        .unwrap();
        assert!(!report.log[0].ok, "{key}");
    }
    let report = remove(
        "bad",
        &[Target::Service {
            name: "Tcpip".into(),
        }],
        &roots,
        &[],
        &[],
    )
    .unwrap();
    assert!(
        !report.log[0].ok,
        "a Windows service must be refused: {:?}",
        report.log
    );
}

/// A broken startup shortcut offered by the global scan is removed through the normal
/// quarantine and restored like any other leftover.
#[test]
fn orphan_scan_targets_go_through_quarantine_and_restore() {
    let s = sandbox("orphan-roundtrip");
    let roots = s.roots();
    let exe = s.file(r"Apps\GoneApp\gone.exe");
    startup::add(
        startup::AddTo::FolderUser,
        "GoneApp",
        &exe.to_string_lossy(),
        "",
        &roots,
    )
    .unwrap();
    fs::remove_file(&exe).unwrap();
    let link = roots.start_menus[0].join("Startup").join("GoneApp.lnk");
    assert!(link.exists());

    let report = orphans::scan(&[], &roots);
    let found = report
        .items
        .into_iter()
        .find(|item| item.category == orphans::Category::Startup)
        .expect("broken startup shortcut should be offered");
    assert!(found.certain);

    let removed = remove("Leftovers", &[found.target], &roots, &[], &[]).unwrap();
    assert!(removed.log.iter().all(|l| l.ok), "{:?}", removed.log);
    assert!(!link.exists());
    let batch = removed.batch.expect("removal should create an undo batch");
    assert_eq!(restore(&batch).unwrap(), Vec::<String>::new());
    assert!(
        link.exists(),
        "restore should put the startup shortcut back"
    );
}

#[test]
fn batch_ids_cannot_escape_the_quarantine_folder() {
    let _s = sandbox("ids");
    for id in ["", "..", r"..\..\Windows", "1/2", "abc", "1-2\\3"] {
        assert!(restore(id).is_err(), "{id}");
        assert!(purge(id).is_err(), "{id}");
    }
}

/// Uses a key of its own under HKCU\Software and deletes it afterwards.
#[test]
fn registry_keys_and_values_come_back_on_restore() {
    let s = sandbox("registry");
    let roots = s.roots();
    let name = format!("ClearwellOpsTest{}", std::process::id());
    let key = format!(r"HKCU\Software\{name}");
    let software = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey("Software")
        .unwrap();
    let (k, _) = software.create_subkey(format!(r"{name}\Sub")).unwrap();
    k.set_value("text", &"héllo").unwrap();
    k.set_value("number", &42u32).unwrap();

    let report = remove(
        "reg",
        &[Target::RegKey { key: key.clone() }],
        &roots,
        &[],
        &[],
    )
    .unwrap();
    assert!(report.log[0].ok, "{:?}", report.log);
    assert!(software.open_subkey(&name).is_err(), "key should be gone");

    let problems = restore(&report.batch.unwrap()).unwrap();
    let restored = software.open_subkey(format!(r"{name}\Sub"));
    let values = restored.as_ref().map(|k| {
        (
            k.get_value::<String, _>("text").ok(),
            k.get_value::<u32, _>("number").ok(),
        )
    });
    let _ = software.delete_subkey_all(&name);
    assert_eq!(problems, Vec::<String>::new());
    assert_eq!(values.unwrap(), (Some("héllo".to_string()), Some(42)));
}

#[test]
fn locked_target_is_not_split_or_reported_as_quarantined() {
    use std::os::windows::fs::OpenOptionsExt;
    let s = sandbox("locked-target");
    let path = s.file(r"Apps\Shelly\locked.txt");
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&path)
        .unwrap();
    let target = Target::File {
        path: path.display().to_string(),
    };
    let report = remove("Shelly", &[target], &s.roots(), &[], &[]).unwrap();
    assert!(report.batch.is_none() && !report.log[0].ok);
    drop(held);
    assert_eq!(fs::read_to_string(path).unwrap(), r"Apps\Shelly\locked.txt");
    assert!(list().unwrap().0.is_empty());
}

#[test]
fn purging_a_batch_with_a_file_in_use_leaves_nothing_behind_in_quarantine() {
    use std::os::windows::fs::OpenOptionsExt;
    let s = sandbox("purge-in-use");
    let app = s.dir(r"Apps\Shelly");
    s.file(r"Apps\Shelly\readme.txt");
    s.file(r"Apps\Shelly\ext\shell.dll");
    let report = remove("Shelly", &[dir(&app)], &s.roots(), &[], &[]).unwrap();
    let id = report.batch.expect("something was removed");
    // Acquire the lock after quarantine. A pre-existing lock can prevent the
    // atomic rename, in which case this test would never reach purge.
    let manifest = read_manifest(&id).unwrap();
    let Stored::Path { stored, .. } = &manifest.items[0] else {
        panic!("expected a quarantined folder")
    };
    let path = PathBuf::from(stored).join(r"ext\shell.dll");
    let held = fs::OpenOptions::new()
        .read(true)
        .share_mode(0)
        .open(&path)
        .unwrap();
    // Exercise both scheduler outcomes without modifying Windows reboot tasks.
    let mut requests = Vec::new();
    assert!(purge_with(&id, |_| false).is_err());
    assert_eq!(list().unwrap().0.len(), 1);
    let at_restart = purge_with(&id, |p| {
        requests.push(p.to_owned());
        true
    })
    .unwrap();
    assert_eq!(requests.first(), Some(&path));
    drop(held);

    assert_eq!(at_restart.len(), 1, "{at_restart:?}");
    assert!(at_restart[0].ends_with("shell.dll"));
    assert!(
        list().unwrap().0.is_empty(),
        "the batch is gone from the list"
    );
    let stored = std::path::Path::new(&at_restart[0]);
    assert!(stored.exists(), "the file in use waits for the restart");
    assert!(
        !stored
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("readme.txt")
            .exists(),
        "everything else is deleted now"
    );
}

#[test]
fn selective_restore_rejects_stale_choices_and_keeps_conflicts() {
    let s = sandbox("selective");
    let a = s.dir(r"Apps\One");
    let b = s.dir(r"Apps\Two");
    let c = s.dir(r"Apps\Three");
    let id = remove("Suite", &[dir(&a), dir(&b), dir(&c)], &s.roots(), &[], &[])
        .unwrap()
        .batch
        .unwrap();
    let snapshot = inspect_batch(&id).unwrap();
    assert!(snapshot.restore(&[]).is_err());
    assert!(snapshot.restore(&[3]).is_err());
    assert_eq!(snapshot.locations().len(), 3);
    assert!(snapshot.restore(&[1]).unwrap().is_empty());
    assert!(!a.exists() && b.exists() && !c.exists());
    assert_eq!(list().unwrap().0[0].items, 2);
    assert!(snapshot.restore(&[1]).is_err());
    assert!(!c.exists());
    fs::create_dir_all(&a).unwrap();
    assert_eq!(
        inspect_batch(&id).unwrap().restore(&[0, 1]).unwrap().len(),
        1
    );
    assert!(c.exists());
    assert_eq!(contents(&id).unwrap(), [a.display().to_string()]);
    fs::remove_dir(&a).unwrap();
    assert!(restore(&id).unwrap().is_empty());
    assert!(a.exists() && list().unwrap().0.is_empty());
}

#[test]
fn partial_restore_keeps_manifest_readable_when_one_item_is_missing() {
    let s = sandbox("missing-item");
    let a = s.dir(r"Apps\First");
    let b = s.dir(r"Apps\Second");
    let id = remove("Suite", &[dir(&a), dir(&b)], &s.roots(), &[], &[])
        .unwrap()
        .batch
        .unwrap();
    let snapshot = inspect_batch(&id).unwrap();
    let m = read_manifest(&id).unwrap();
    let Stored::Path { stored, .. } = &m.items[1] else {
        unreachable!()
    };
    fs::remove_dir(stored).unwrap();
    let issues = snapshot.restore(&[0, 1]).unwrap();
    assert_eq!(issues.len(), 1);
    assert!(a.exists() && !b.exists());
    assert_eq!(contents(&id).unwrap(), [b.display().to_string()]);
}
