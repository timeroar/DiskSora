use super::*;
use clearwell_uninstall::{
    inventory,
    ops, review,
    safety::Roots,
    scan::{self, Evidence},
    shell, startup, trace, uninstall, updates,
};
use std::io::{self, Write};
use std::sync::atomic::AtomicBool;

fn confirm(opts: &Options, question: &str) -> Result<(), Failure> {
    if opts.yes {
        return Ok(());
    }
    eprint!("{question} [y/N] ");
    io::stderr().flush()?;
    let mut answer = String::new();
    io::stdin().read_line(&mut answer)?;
    consent(&answer)
}

fn fresh(app: &App, removed: bool) -> Result<Vec<App>, Failure> {
    inventory::warm_up();
    let inv = inventory::list_full();
    inv.require_complete()?;
    let current = inv.apps.iter().find(|a| a.id == app.id);
    if removed && current.is_some() {
        return Err("program still registered, stopping before cleanup"
            .to_string()
            .into());
    }
    if !removed
        && !current.is_some_and(|a| review::same_program(app, a) && app.reg_path == a.reg_path)
    {
        return Err("program registration changed, please rescan"
            .to_string()
            .into());
    }
    Ok(inv.apps)
}

fn program(opts: &Options, out: &mut Value) -> Result<(), Failure> {
    let roots = Roots::from_system();
    let cmd = opts.command.as_str();
    let inv = inventory::list_full();
    let app = find(&inv.apps, &opts.arg)?;
    if cmd != "scan" {
        inv.require_complete()?;
    }
    let mut installed = &inv.apps;
    let after;
    let mut removed = false;
    if !opts.json {
        println!("{} ({})", app.name, app.id);
    }
    out["program"] = json!({"id":app.id, "name":app.name});
    if cmd == "uninstall" {
        let command = if opts.quiet {
            uninstall::quiet_command(app)
                .ok_or_else(|| format!("{} has no silent uninstall mode", app.name))?
        } else {
            app.uninstall_string.clone()
        };
        out["command"] = json!(command);
        out["uninstalled"] = json!(false);
        if !opts.json {
            println!("Runs: {command}");
        }
        if !opts.dry_run {
            confirm(opts, &format!("Run the uninstaller for '{}'?", app.name))?;
            fresh(app, false)?;
            let result = uninstall::uninstall(app, opts.quiet, &AtomicBool::new(false))?;
            out["exit_code"] = json!(result.exit_code);
            if result.cancelled || !matches!(result.exit_code, 0 | 1641 | 3010) {
                return Err(format!("uninstaller exited with code {}", result.exit_code).into());
            }
            after = fresh(app, true)?;
            installed = &after;
            removed = true;
            out["uninstalled"] = json!(true);
            if !opts.json {
                println!("Uninstalled");
            }
        }
        if opts.no_clean {
            return Ok(());
        }
    }
    let mut found = scan::scan(app, installed, &roots);
    if cmd == "remove-entry" {
        found.retain(|l| l.evidence == Evidence::UninstallEntry);
        if found.len() != 1 {
            return Err("no removable uninstall registration".to_string().into());
        }
        out["entry"] = json!(app.reg_path);
    }
    let selected: Vec<_> = found.iter().filter(|l| chosen(l, opts)).collect();
    if !opts.json {
        for row in &found {
            println!(
                "[{}] {} ({:?}, {} KB, {} documents)",
                if chosen(row, opts) { "x" } else { " " },
                row.target.location(),
                row.evidence,
                row.size_kb,
                row.documents
            );
        }
        if found.is_empty() {
            println!("No leftovers found");
        }
    }
    if cmd == "scan" {
        *out = json!(found);
        return Ok(());
    }
    if cmd != "remove-entry" {
        out["leftovers"] = json!(found);
    }
    if opts.only.is_some() {
        let skipped = not_offered(&found, opts);
        for t in &skipped {
            eprintln!("skipped, not in fresh scan: {}", t.location());
        }
        out["skipped"] = json!(skipped);
    }
    out["selected"] = json!(selected.iter().map(|l| &l.target).collect::<Vec<_>>());
    if opts.dry_run || selected.is_empty() {
        return Ok(());
    }
    if opts.json && !opts.yes {
        for row in &selected {
            eprintln!(
                "  {} ({:?}, {} documents)",
                row.target.location(),
                row.evidence,
                row.documents
            );
        }
    }
    confirm(
        opts,
        &format!(
            "Move {} marked items for '{}' to quarantine?",
            selected.len(),
            app.name
        ),
    )?;
    // Revalidate registration, ownership and every reviewed row after the prompt.
    let now = fresh(app, removed)?;
    let checked = scan::scan(app, &now, &roots);
    let mut targets = Vec::new();
    for row in selected {
        if !checked.contains(row) {
            return Err("leftovers changed, please rescan".to_string().into());
        }
        if !targets
            .iter()
            .any(|outer| scan::covered_by(&row.target, outer))
        {
            targets.retain(|t| !scan::covered_by(t, &row.target));
            targets.push(row.target.clone());
        }
    }
    let others = scan::other_program_dirs(&[&app.id], &now, &roots);
    let report = ops::remove(&app.name, &targets, &roots, &others, &[])?;
    out["removal"] = json!(report);
    if !opts.json {
        for row in &report.log {
            println!(
                "{} {} {}",
                if row.ok { "ok" } else { "FAILED" },
                row.target.location(),
                row.message
            );
        }
        if let Some(batch) = &report.batch {
            println!("Undo with clearwell-uninstall restore {batch}");
        }
    }
    let failed = report.log.iter().filter(|row| !row.ok).count();
    if failed > 0 {
        return Err(partly(format!("{failed} items failed")));
    }
    Ok(())
}

fn update(opts: &Options, out: &mut Value) -> Result<(), Failure> {
    let found = updates::list();
    for w in &found.warnings {
        eprintln!("warning: {w}");
    }
    if !opts.json {
        for u in &found.updates {
            println!(
                "{:?}  {}  {} -> {}",
                u.source, u.name, u.installed, u.available
            );
        }
    }
    *out = json!(found);
    if !opts.all || opts.dry_run || found.updates.is_empty() {
        return Ok(());
    }
    confirm(
        opts,
        "Install all listed package updates and accept package agreements?",
    )?;
    let mut results = Vec::new();
    let mut failed = 0;
    for u in &found.updates {
        let result = updates::upgrade_command(u)
            .ok_or_else(|| io::Error::other("no upgrade command"))
            .and_then(|cmd| uninstall::run(&cmd, &AtomicBool::new(false)));
        let status = match result {
            Ok(r) if r.exit_code == 0 => "ok".to_owned(),
            Ok(r) => format!("exit {}", r.exit_code),
            Err(e) => e.to_string(),
        };
        if status != "ok" {
            failed += 1;
        }
        if !opts.json {
            println!("{}  {status}", u.id);
        }
        results.push(json!({"id":u.id,"status":status}));
    }
    out["results"] = json!(results);
    if failed > 0 {
        return Err(partly(format!("{failed} updates failed")));
    }
    Ok(())
}

pub fn run(opts: &Options, out: &mut Value) -> Result<(), Failure> {
    let arg = &opts.arg;
    let cmd = opts.command.as_str();
    match cmd {
        "list" => {
            let inv = inventory::list();
            for w in &inv.warnings {
                eprintln!("warning: {w}");
            }
            if opts.json {
                *out = json!(inv);
            } else if opts.csv {
                println!("name,version,publisher,category,installed,size_kb,location");
                for a in &inv.apps {
                    println!("{}", csv_row(a));
                }
            } else {
                for a in &inv.apps {
                    println!(
                        "{:?}  {}  {}  {}",
                        a.category,
                        a.name,
                        a.version,
                        a.install_date.as_deref().unwrap_or("-")
                    );
                }
                eprintln!("{} programs", inv.apps.len());
            }
        }
        "scan" | "uninstall" | "force-remove" | "remove-entry" => {
            return program(opts, out).map_err(|e| {
                if e.code == 1 && out["uninstalled"] == true {
                    partly(e.message)
                } else {
                    e
                }
            });
        }
        "history" => {
            let (batches, warnings) = ops::list()?;
            for w in &warnings {
                eprintln!("warning: {w}");
            }
            if opts.json {
                *out = json!(batches);
            } else {
                for b in batches {
                    println!("{}  {} items, {} KB  {}", b.id, b.items, b.size_kb, b.label);
                }
            }
            if !warnings.is_empty() {
                return Err(partly("some batches could not be read".into()));
            }
        }
        "startup" => {
            let items = startup::list(&Roots::from_system());
            if opts.json {
                *out = json!(items);
            } else {
                for i in items {
                    println!("{:?}  {:?}  {}  {}", i.status, i.source, i.title, i.command);
                }
            }
        }
        "update" => return update(opts, out),
        "trace" => {
            if opts.dry_run {
                *out = json!({"command":arg,"msi":opts.msi,"dry_run":true});
                if !opts.json {
                    println!("Would trace {arg} (MSI: {})", opts.msi);
                }
                return Ok(());
            }
            confirm(opts, &format!("Run and trace {arg}?"))?;
            let recording = trace::record(arg, opts.msi, &AtomicBool::new(false), |e| {
                if !opts.json {
                    println!("{} {}", e.pid, json!(e.change));
                }
            })?;
            eprintln!(
                "{} events, {} dropped",
                recording.events.len(),
                recording.dropped
            );
            if opts.json {
                *out = json!(recording);
            }
            if recording.dropped != 0 {
                return Err(partly("trace incomplete".into()));
            }
        }
        "context-menu" => {
            let cli = std::env::current_exe()?;
            let packaged = cli.with_file_name("clearwell-uninstall-dev2.exe");
            let gui = if packaged.is_file() {
                packaged
            } else {
                cli.with_file_name("dupclean.exe")
            };
            let plan = format!("Explorer context menu {arg} ({})", gui.display());
            if !opts.json {
                println!("{plan}");
            }
            *out = json!({"enabled":arg=="on","gui":gui,"dry_run":opts.dry_run});
            if !opts.dry_run {
                confirm(opts, &format!("{plan}?"))?;
                shell::set_context_menu(
                    arg == "on",
                    &gui,
                    "Install and trace with Clearwell",
                    "Uninstall with Clearwell",
                )?;
            }
        }
        "restore" | "purge" => {
            let plan = format!("{cmd} quarantine batch {arg}");
            if !opts.json {
                println!("{plan}");
            }
            out["batch"] = json!(arg);
            if opts.dry_run {
                out["dry_run"] = json!(true);
                return Ok(());
            }
            confirm(opts, &format!("{plan}?"))?;
            if cmd == "restore" {
                let problems = ops::restore(arg)?;
                out["problems"] = json!(problems);
                if !problems.is_empty() {
                    return Err(partly(problems.join("\n")));
                }
            } else {
                confirm(opts, "Permanently delete backups? This cannot be undone.")?;
                let pending = ops::purge(arg)?;
                out["pending_reboot"] = json!(pending);
                for f in pending {
                    eprintln!("pending reboot: {f}");
                }
            }
        }
        _ => return Err(usage()),
    }
    Ok(())
}
