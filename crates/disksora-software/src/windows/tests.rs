use super::*;
use crate::Selection;
use disksora_uninstall::review::{Finding, Origin};
use std::sync::atomic::AtomicUsize;

fn request(id: &str, action: &str) -> Request {
    Request {
        page: page(id).unwrap(),
        action: action.into(),
        indices: Vec::new(),
        prompt: Some(Box::new(|_, _, _| panic!("unexpected prompt"))),
        dialog: Box::new(|_, _, _| panic!("unexpected dialog")),
        quiet: false,
        scan_after: true,
        manual: false,
        days: String::new(),
        launch_path: String::new(),
        main_index: None,
        custom_name: String::new(),
        startup_target: 0,
        startup_name: String::new(),
        startup_args: String::new(),
    }
}

fn sample(name: &str) -> App {
    App {
        name: name.into(),
        id: format!("fixture:{name}"),
        ..App::default()
    }
}

#[test]
fn uninstall_reviews_all_original_rows_and_cancel_returns_before_system_access() {
    let mut s = Session {
        displayed: page("apps"),
        apps: vec![sample("A {}"), sample("B"), sample("C")],
        ..Default::default()
    };
    let mut req = request("apps", "uninstall");
    req.indices = vec![0, 2];
    req.quiet = true;
    let seen = std::sync::Arc::new(AtomicUsize::new(0));
    let count = seen.clone();
    req.dialog = Box::new(move |rows, _, confirming| {
        assert!(confirming);
        assert_eq!(
            rows.iter().map(|r| r.title.as_str()).collect::<Vec<_>>(),
            ["A {}", "C"]
        );
        count.fetch_add(1, Ordering::Relaxed);
        false
    });
    assert!(
        s.run_with_progress(req, &AtomicBool::new(false), &|_| panic!(
            "progress before confirmation"
        ))
        .unwrap()
        .is_none()
    );
    assert_eq!(seen.load(Ordering::Relaxed), 1);
    assert!(s.review.is_none());
}

#[test]
fn stale_and_out_of_bounds_rows_are_rejected_before_any_dialog() {
    let mut s = Session {
        displayed: page("apps"),
        apps: vec![sample("A")],
        ..Default::default()
    };
    for (id, i) in [("hidden", 0), ("apps", 1)] {
        let mut req = request(id, "uninstall");
        req.indices = vec![i];
        assert!(s.run(req, &AtomicBool::new(false)).is_err());
    }
}

#[test]
fn viewing_updates_and_leftovers_does_not_refresh_or_contact_sources() {
    let mut s = Session::default();
    for id in ["updates", "leftovers"] {
        let view = s
            .run(request(id, "load"), &AtomicBool::new(false))
            .unwrap()
            .unwrap();
        assert!(view.rows.is_empty());
        assert_eq!(view.page.id, id);
    }
    assert!(!s.has_updates_report() && !s.has_review());
}

fn review_session() -> Session {
    let item = |owner: &str, recommended| Finding {
        owner: owner.into(),
        target: Target::File {
            path: format!(r"C:\fixtures\{owner}.tmp"),
        },
        reason: "reason.InstallLocation",
        related: None,
        executable: false,
        recommended,
        documents: if recommended { 0 } else { 1 },
        size_kb: 1,
        traced: false,
    };
    Session {
        review: Some(Review {
            origin: Origin::Independent,
            items: vec![item("A", true), item("B", false)],
            warnings: vec![],
        }),
        ..Default::default()
    }
}

#[test]
fn declining_in_app_quarantine_prompt_never_starts_moving_files() {
    let mut s = review_session();
    s.displayed = page("leftovers");
    let mut req = request("leftovers", "quarantine");
    req.indices = vec![1];
    let (tx, rx) = std::sync::mpsc::channel();
    req.prompt = Some(Box::new(move |title, text, confirming| {
        assert!(matches!(confirming, PromptKind::Confirm));
        assert_eq!(title, t("move"));
        assert!(text.contains("B.tmp") && !text.contains("A.tmp"));
        tx.send(()).unwrap();
        false
    }));
    let result = s.run_with_progress(req, &AtomicBool::new(false), &|_| panic!("unexpected move"));
    assert!(result.unwrap().is_none());
    rx.try_recv().unwrap();
}

#[test]
fn only_review_recommendations_are_marked_and_search_removes_hidden_targets() {
    let mut s = review_session();
    let view = s
        .run(request("leftovers", "load"), &AtomicBool::new(false))
        .unwrap()
        .unwrap();
    let mut selection = Selection::default();
    selection.filter("", &view.rows);
    selection.select(&view.rows, true);
    assert_eq!(selection.marked, [0].into());
    assert!(view.rows[1].caution);
    selection.search(view.page, "B.tmp", &view.rows);
    assert_eq!(selection.visible, [1]);
    assert!(selection.marked.is_empty());
}

#[test]
fn pending_links_survive_search_and_cannot_be_discarded_by_navigation() {
    let mut s = Session {
        pending: Some(Pending {
            apps: vec![sample("A"), sample("B"), sample("C")],
            reliable: true,
            new_count: 2,
            custom_name: "Suite".into(),
            items: vec![],
        }),
        ..Default::default()
    };
    let view = s
        .run(request("associate", "load"), &AtomicBool::new(false))
        .unwrap()
        .unwrap();
    let mut selection = Selection::default();
    selection.filter("", &view.rows);
    selection.select(&view.rows, true);
    selection.search(view.page, "fixture:C", &view.rows);
    assert_eq!(selection.visible, [2]);
    assert_eq!(selection.marked, [0, 1].into());
    assert!(
        s.run(request("apps", "load"), &AtomicBool::new(false))
            .is_err()
    );
    assert!(s.pending.is_some());
}

#[test]
fn quarantine_labels_respect_retention_without_automatic_removal() {
    let batch = |id: &str, created| BatchInfo {
        id: id.into(),
        created,
        label: "fixture".into(),
        items: 1,
        size_kb: 40,
    };
    let s = Session {
        batches: vec![
            batch("1-1", 0),
            batch("2-1", disksora_uninstall::traced::now()),
        ],
        ..Default::default()
    };
    let rows = s.rows(page("quarantine").unwrap(), 30);
    assert!(rows[0].caution && !rows[1].caution);
    assert!(rows.iter().all(|row| !row.suggested));
    assert_eq!(s.batches.len(), 2);
}

use disksora_uninstall::{inventory::Inventory, uninstall::Outcome};

fn inventory(names: &[&str]) -> Inventory {
    Inventory {
        apps: names.iter().map(|name| sample(name)).collect(),
        ..Default::default()
    }
}

#[test]
fn silent_first_is_stable_and_opt_in() {
    let mut apps = inventory(&["A", "B", "C", "D"]).apps;
    apps[1].is_msi = true;
    apps[3].quiet_uninstall_string = "example".into();
    let order = |quiet| {
        batch::queue(apps.clone(), quiet)
            .into_iter()
            .map(|(a, _)| a.name)
            .collect::<Vec<_>>()
    };
    assert_eq!(order(false), ["A", "B", "C", "D"]);
    assert_eq!(order(true), ["B", "D", "A", "C"]);
}

#[test]
fn stopping_during_inventory_check_never_launches_the_item() {
    let cancel = AtomicBool::new(false);
    let (apps, result) = batch::run(
        batch::queue(inventory(&["A", "B"]).apps, false),
        &cancel,
        &|_| {},
        || {
            cancel.store(true, Ordering::Relaxed);
            inventory(&["A", "B"])
        },
        |_, _, _| panic!("started after stop"),
        || panic!("nothing to verify"),
    );
    assert!(apps.is_empty());
    assert_eq!(result.skipped, ["A", "B"]);
}

#[test]
fn stopping_during_vendor_wait_preserves_the_current_result_and_skips_the_rest() {
    let cancel = AtomicBool::new(false);
    let events = std::cell::RefCell::new(Vec::new());
    let (apps, result) = batch::run(
        batch::queue(inventory(&["A", "B", "C"]).apps, false),
        &cancel,
        &|e| events.borrow_mut().push(e),
        || inventory(&["A", "B", "C"]),
        |app, _, signal| {
            assert_eq!(app.name, "A");
            cancel.store(true, Ordering::Relaxed);
            assert!(!signal.load(Ordering::Relaxed));
            Ok(Outcome {
                exit_code: 3010,
                cancelled: false,
            })
        },
        || inventory(&["B", "C"]),
    );
    assert!(matches!(
        events.borrow().as_slice(),
        [
            Progress::Checking {
                done: 0,
                total: 3,
                ..
            },
            Progress::Running { steam: false, .. },
            Progress::Verifying
        ]
    ));
    assert_eq!(apps.len(), 1);
    assert!(result.restart);
    assert_eq!(result.verified.len(), 1);
    assert_eq!(result.skipped, ["B", "C"]);
}

#[test]
fn only_successful_and_deregistered_targets_enter_review() {
    let names = ["gone", "still", "failed", "changed", "missing"];
    let (apps, report) = batch::run(
        batch::queue(inventory(&names).apps, false),
        &AtomicBool::new(false),
        &|_| {},
        || {
            let mut inv = inventory(&names);
            inv.apps[3].version = "different".into();
            inv
        },
        |app, _, _| match app.name.as_str() {
            "changed" => panic!("stale launch"),
            "missing" => Err(io::Error::other("fixture missing")),
            name => Ok(Outcome {
                exit_code: if name == "failed" { 1603 } else { 0 },
                cancelled: false,
            }),
        },
        || inventory(&["still"]),
    );
    assert_eq!(apps.len(), 1);
    assert_eq!(report.verified, ["gone"]);
    assert_eq!(report.issues.len(), 4);
    assert!(report.issues.iter().any(|s| s.contains("1603")));
}

#[test]
fn incomplete_inventory_retains_a_report_and_blocks_review() {
    let (apps, report) = batch::run(
        batch::queue(vec![sample("A")], false),
        &AtomicBool::new(false),
        &|_| {},
        || inventory(&["A"]),
        |_, _, _| {
            Ok(Outcome {
                exit_code: 0,
                cancelled: false,
            })
        },
        || Inventory {
            apps: vec![],
            warnings: vec!["fixture".into()],
        },
    );
    assert!(apps.is_empty() && report.verified.is_empty());
    assert_eq!(report.issues.len(), 1);
    assert!(report.issues[0].contains("fixture"));
}

#[test]
fn recheck_selects_by_identity_not_name_or_old_position() {
    let original = inventory(&["A", "B", "C"]).apps;
    let mut current = inventory(&["B", "X", "A", "C"]).apps;
    current[0].version = "updated".into();
    current[3].id = "different".into();
    let mut rows = vec![Entry::default(); 4];
    assert_eq!(batch::mark_unchanged(&original, &current, &mut rows), 1);
    assert!(rows[2].suggested);
}

#[test]
fn updates_match_only_unambiguous_local_icons() {
    use disksora_uninstall::inventory::Source;
    let mut app = sample("Birch Reader");
    app.icon = r"C:\Apps\Birch.exe".into();
    let mut session = Session {
        updates: vec![Update {
            source: Source::Winget,
            id: "WINGET:Example.Birch".into(),
            name: app.name.clone(),
            installed: "1".into(),
            available: "2".into(),
        }],
        ..Default::default()
    };
    let p = page("updates").unwrap();
    session.cache_update_icons(vec![app.clone()]);
    assert!(session.rows(p, 0)[0].icon_key.contains("Birch.exe"));
    let mut duplicate = app.clone();
    duplicate.id = "other".into();
    session.cache_update_icons(vec![app, duplicate]);
    assert!(session.rows(p, 0)[0].icon_key.is_empty());
}

fn update_session(count: usize) -> (Session, Request) {
    let mut req = request("updates", "upgrade");
    req.indices = (0..count).collect();
    let updates = (0..count)
        .map(|i| Update {
            source: disksora_uninstall::inventory::Source::Npm,
            id: format!("NPM:test{i}"),
            name: format!("test{i}"),
            installed: "1".into(),
            available: "2".into(),
        })
        .collect();
    (
        Session {
            displayed: Some(req.page),
            updates,
            ..Default::default()
        },
        req,
    )
}

#[test]
fn update_consent_covers_every_row_and_can_be_declined() {
    let (mut session, mut req) = update_session(24);
    req.dialog = Box::new(|rows, text, confirm| {
        assert!(confirm && !text.is_empty() && rows.len() == 24);
        assert_eq!(rows[23].title, "test23");
        assert_eq!(rows[23].meta, "1  →  2");
        false
    });
    assert!(
        session
            .run_with_progress(req, &AtomicBool::new(false), &|_| panic!())
            .unwrap()
            .is_none()
    );
    assert_eq!(session.updates.len(), 24);
    let mut check = request("updates", "refresh");
    check.dialog = Box::new(|rows, text, confirm| {
        assert!(rows.is_empty() && confirm && text == t("updates.network"));
        false
    });
    assert!(
        session
            .run_with_progress(check, &AtomicBool::new(false), &|_| panic!())
            .unwrap()
            .is_none()
    );
}

#[test]
fn update_queue_keeps_failures_and_stops_after_current() {
    let (mut session, mut req) = update_session(4);
    req.indices = vec![2, 0, 3];
    req.dialog = Box::new(|rows, _, _| {
        assert_eq!(rows[0].title, "test2");
        true
    });
    let stop = AtomicBool::new(false);
    let events = std::cell::RefCell::new(Vec::new());
    let view = session
        .upgrade(
            &req,
            &stop,
            &|e| events.borrow_mut().push(e),
            |u, output| {
                output("line".into());
                match &*u.name {
                    "test2" => Ok(Some(0)),
                    "test0" => {
                        stop.store(true, Ordering::Relaxed);
                        Ok(Some(17))
                    }
                    _ => panic!("unselected or stopped task launched"),
                }
            },
        )
        .unwrap()
        .unwrap();
    assert_eq!(view.rows.len(), 3);
    assert!(!view.rows.iter().any(|r| r.title == "test2"));
    let events = events.into_inner();
    assert!(
        matches!(&events[..],[Progress::Updating{done:0,total:3,..}, Progress::UpdateOutput(_),Progress::Updated(true), Progress::Updating{done:1,..}, Progress::UpdateOutput(_),Progress::Updated(false), Progress::Report(r)] if r.updates && r.verified.len()==1 && r.issues[0].contains("17") && r.skipped[0].contains("test3"))
    );
}

#[test]
fn cancelling_a_shortcut_lookup_never_opens_a_dialog() {
    let mut req = request("apps", "shortcut");
    let file = tempfile::Builder::new().suffix(".lnk").tempfile().unwrap();
    req.launch_path = file.path().display().to_string();
    let cancel = AtomicBool::new(false);
    let mut session = Session::default();
    let result = session
        .run_with_progress(req, &cancel, &|event| {
            assert!(matches!(
                event,
                Progress::Shortcut {
                    stage: disksora_uninstall::scan::ShortcutStage::Resolve,
                    ..
                }
            ));
            cancel.store(true, Ordering::Relaxed);
        })
        .unwrap();
    assert!(cancel.load(Ordering::Relaxed));
    assert!(result.is_none() && !session.has_review());
}

#[test]
fn local_candidates_offer_a_folder_but_only_explicit_consent_allows_review() {
    let dir = std::path::Path::new(r"C:\Sample\NASM");
    let file = dir.join("Uninstall.exe");
    for found in [true, false] {
        for allow in [true, false] {
            let mut req = request("apps", "shortcut");
            let (tx, rx) = std::sync::mpsc::channel();
            req.prompt = Some(Box::new(move |title, text, kind| {
                let PromptKind::ReviewShortcut { folder } = kind else {
                    panic!("unexpected prompt")
                };
                assert_eq!(folder.as_deref(), found.then_some(dir));
                assert_eq!(
                    title,
                    t(if found {
                        "shortcut.found"
                    } else {
                        "shortcut.absent"
                    })
                );
                assert!(text.contains(r"C:\Sample\NASM"));
                assert_eq!(text.contains("Uninstall.exe"), found);
                tx.send(()).unwrap();
                allow
            }));
            let files = if found {
                std::slice::from_ref(&file)
            } else {
                &[]
            };
            assert_eq!(actions::ask_shortcut_review(&req, dir, files), allow);
            rx.try_recv().unwrap();
        }
    }
    let mut req = request("apps", "shortcut");
    req.prompt = None;
    assert!(!actions::ask_shortcut_review(&req, dir, &[file]));
}

#[test]
fn registered_uninstallers_require_a_usable_command_or_a_platform_handler() {
    let mut app = sample("App");
    assert!(!actions::has_uninstall_command(&app));
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("Uninstall.exe");
    app.uninstall_string = format!(r#""{}" /interactive"#, file.display());
    assert!(!actions::has_uninstall_command(&app));
    std::fs::write(&file, b"test only").unwrap();
    assert!(actions::has_uninstall_command(&app));
    app.broken = true;
    assert!(!actions::has_uninstall_command(&app));
    app.broken = false;
    app.uninstall_string = "msiexec.exe /x {test}".into();
    assert!(actions::has_uninstall_command(&app));
    app.uninstall_string.clear();
    for id in ["STEAM:123", "APPX:test"] {
        app.id = id.into();
        assert!(actions::has_uninstall_command(&app));
    }
}
