//! A vendor process exposes an exit status, not a completion percentage.
//! Report real queue boundaries and verify registration before suggesting any cleanup.
use super::*;
use disksora_uninstall::{
    inventory::Inventory,
    review,
    uninstall::{self, Outcome},
};

#[derive(Debug)]
pub enum Progress {
    Shortcut {
        stage: disksora_uninstall::scan::ShortcutStage,
        path: String,
    },
    Updating {
        name: String,
        done: usize,
        total: usize,
    },
    UpdateOutput(String),
    Updated(bool),
    Checking {
        name: String,
        done: usize,
        total: usize,
    },
    Running {
        quiet: bool,
        steam: bool,
    },
    Verifying,
    Report(OperationReport),
    Scanning,
    Moving,
}

#[derive(Default, Debug)]
pub struct OperationReport {
    pub quarantine: bool,
    pub updates: bool,
    pub verified: Vec<String>,
    pub issues: Vec<String>,
    pub skipped: Vec<String>,
    pub restart: bool,
}

pub(super) fn queue(apps: Vec<App>, quiet: bool) -> Vec<(App, bool)> {
    let mut queue: Vec<_> = apps
        .into_iter()
        .map(|app| {
            let silent = quiet && uninstall::quiet_command(&app).is_some();
            (app, silent)
        })
        .collect();
    // Also use this order in the confirmation dialog. Preserve order within each group.
    queue.sort_by_key(|(_, silent)| !silent);
    queue
}

pub(super) fn run(
    queue: Vec<(App, bool)>,
    cancel: &AtomicBool,
    notify: &dyn Fn(Progress),
    current: impl Fn() -> Inventory,
    launch: impl Fn(&App, bool, &AtomicBool) -> io::Result<Outcome>,
    installed: impl FnOnce() -> Inventory,
) -> (Vec<App>, OperationReport) {
    let mut report = OperationReport::default();
    let mut passed = Vec::new();
    let total = queue.len();
    for (done, (app, quiet)) in queue.into_iter().enumerate() {
        if cancel.load(Ordering::Relaxed) {
            report.skipped.push(app.name);
            continue;
        }
        notify(Progress::Checking {
            name: app.name.clone(),
            done,
            total,
        });
        let matches = current().apps.iter().any(|a| review::same_program(&app, a));
        // Inventory lookup can take seconds. Honour stops received during this lookup too.
        if cancel.load(Ordering::Relaxed) {
            report.skipped.push(app.name);
            continue;
        }
        if !matches {
            report.issues.push(msg!("uninstall.changed", app.name));
            continue;
        }
        let steam = app.id.starts_with("STEAM:");
        notify(Progress::Running { quiet, steam });
        let keep_running = AtomicBool::new(false);
        // Steam can stop waiting. Do not terminate a third-party uninstaller mid-write.
        let signal = if steam { cancel } else { &keep_running };
        match launch(&app, quiet, signal) {
            Ok(out) if out.cancelled => report
                .issues
                .push(msg!("uninstall.wait_cancelled", app.name)),
            Ok(out) if matches!(out.exit_code, 0 | 1641 | 3010) => {
                report.restart |= out.exit_code != 0;
                passed.push((app, out.exit_code));
            }
            Ok(out) => report
                .issues
                .push(msg!("uninstall.exit", app.name, out.exit_code)),
            Err(e) => report.issues.push(format!("{} · {e}", app.name)),
        }
    }
    notify(Progress::Verifying);
    let mut verified = Vec::new();
    if !passed.is_empty() {
        let fresh = installed();
        if let Err(err) = fresh.require_complete() {
            report.issues.extend(
                passed
                    .into_iter()
                    .map(|(app, _)| format!("{} · {err}", app.name)),
            );
        } else {
            for (app, code) in passed {
                if fresh.apps.iter().any(|b| app.id == b.id) {
                    report.issues.push(msg!("uninstall.still", app.name));
                } else {
                    report.verified.push(if code == 0 {
                        app.name.clone()
                    } else {
                        msg!("uninstall.restart_item", app.name, code)
                    });
                    verified.push(app);
                }
            }
        }
    }
    (verified, report)
}

/// Only fresh, unchanged records can be preselected. No command is run here.
pub(super) fn mark_unchanged(before: &[App], current: &[App], rows: &mut [Entry]) -> usize {
    let mut count = 0;
    for (app, row) in current.iter().zip(rows) {
        row.suggested = before.iter().any(|old| review::same_program(old, app));
        count += usize::from(row.suggested);
    }
    count
}
