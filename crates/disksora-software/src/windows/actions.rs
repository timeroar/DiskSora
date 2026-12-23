use super::*;
use disksora_uninstall::quarantine::{expired, parse_days};
use disksora_uninstall::{
    installer, inventory, ops,
    review::{self, Origin},
    safety::{self, Roots},
    scan::Target,
    startup, trace, traced, uninstall, updates,
};
use rfd::{FileDialog, MessageButtons, MessageDialog, MessageDialogResult, MessageLevel};
use std::path::{Path, PathBuf};

pub(super) fn confirm(title: &str, description: &str) -> bool {
    MessageDialog::new()
        .set_level(MessageLevel::Warning)
        .set_title(format!("DiskSora · {title}"))
        .set_description(description)
        .set_buttons(MessageButtons::YesNo)
        .show()
        == MessageDialogResult::Yes
}

pub(super) fn has_uninstall_command(app: &App) -> bool {
    if app.broken {
        return false;
    }
    if app.id.starts_with("APPX:") || app.id.starts_with("STEAM:") {
        return true;
    }
    disksora_uninstall::cmdline::exe_of(&app.uninstall_string)
        .map(Path::new)
        .is_some_and(|path| !path.is_absolute() || path.is_file())
}

pub(super) fn ask_shortcut_review(req: &Request, dir: &Path, files: &[PathBuf]) -> bool {
    let Some(prompt) = &req.prompt else {
        return false;
    };
    let (title, body) = if files.is_empty() {
        (t("shortcut.absent"), msg!("shortcut.ask", dir.display()))
    } else {
        let list = files
            .iter()
            .map(|p| p.display().to_string())
            .collect::<Vec<_>>()
            .join("\n");
        (t("shortcut.found"), msg!("shortcut.local", list))
    };
    let folder = files.first().and_then(|p| p.parent()).map(Path::to_owned);
    prompt(&title, &body, PromptKind::ReviewShortcut { folder })
}

fn choose_file(install: bool) -> io::Result<Option<String>> {
    let extensions: &[&str] = if install {
        &["msi", "exe"]
    } else {
        &["exe", "bat", "cmd"]
    };
    let Some(path) = FileDialog::new()
        .add_filter(t("file.windows"), extensions)
        .pick_file()
    else {
        return Ok(None);
    };
    if safety::norm(&path).is_none()
        || !path.is_file()
        || !extensions.iter().any(|ext| {
            path.extension()
                .is_some_and(|e| e.eq_ignore_ascii_case(ext))
        })
    {
        return Err(io::Error::other(t("file.invalid")));
    }
    Ok(Some(path.to_string_lossy().into_owned()))
}

fn pick<T>(list: &[T], index: usize) -> io::Result<&T> {
    list.get(index)
        .ok_or_else(|| io::Error::other(t("changed")))
}

fn summary(names: &[String]) -> String {
    let mut body = names
        .iter()
        .take(10)
        .cloned()
        .collect::<Vec<_>>()
        .join("\n");
    if names.len() > 10 {
        body.push_str(&msg!("more", names.len() - 10));
    }
    body
}

fn review_page() -> Page {
    page("leftovers").expect("内置残留页")
}

impl Session {
    fn review(&self) -> io::Result<&Review> {
        self.review
            .as_ref()
            .ok_or_else(|| io::Error::other(t("review.first")))
    }

    fn title(&self, target: Page, i: usize) -> io::Result<String> {
        Ok(match target.id {
            "associate" => pick(
                &self
                    .pending
                    .as_ref()
                    .ok_or_else(|| io::Error::other(t("trace.no_data")))?
                    .apps,
                i,
            )?
            .name
            .clone(),
            "updates" => pick(&self.updates, i)?.name.clone(),
            "startup" => pick(&self.startup, i)?.title.clone(),
            "trace" => pick(&self.records, i)?.name.clone(),
            "quarantine" => {
                let b = pick(&self.batches, i)?;
                msg!("batch.label", b.label, b.items, b.id)
            }
            "leftovers" => pick(&self.review()?.items, i)?.target.location(),
            _ => pick(&self.apps, i)?.name.clone(),
        })
    }

    fn details(&self, req: &Request, i: usize) -> io::Result<()> {
        let mut header = None;
        let text = match req.page.id {
            "associate" => {
                let a = pick(
                    &self
                        .pending
                        .as_ref()
                        .ok_or_else(|| io::Error::other(t("trace.no_data")))?
                        .apps,
                    i,
                )?;
                header = Some(lists::app_row(a));
                format!(
                    "{} {}\n{}\n{}\n{}",
                    a.name, a.version, a.publisher, a.install_location, a.id
                )
            }
            "updates" => {
                let u = pick(&self.updates, i)?;
                header = Some(pick(&self.rows(req.page, 0), i)?.clone());
                format!("{}\n{}\n{} → {}", u.name, u.id, u.installed, u.available)
            }
            "startup" => {
                let a = pick(&self.startup, i)?;
                header = Some(lists::startup_row(a));
                let toggle = if a.can_disable {
                    t("toggle.yes")
                } else {
                    t("toggle.no")
                };
                format!(
                    "{}\n{:?} · {}\n{}\n{}\n{}",
                    a.title, a.source, a.name, a.company, a.exe, toggle
                )
            }
            "trace" => {
                let r = pick(&self.records, i)?;
                msg!(
                    "trace.details",
                    r.name,
                    r.app_id,
                    r.items.len(),
                    r.dependents.join("\n"),
                    summary(&r.items.iter().map(Target::location).collect::<Vec<_>>())
                )
            }
            "quarantine" => {
                let batch = pick(&self.batches, i)?;
                msg!(
                    "batch.details",
                    batch.label,
                    batch.items,
                    summary(&ops::contents(&batch.id)?)
                )
            }
            "leftovers" => {
                let f = pick(&self.review()?.items, i)?;
                msg!(
                    "review.details",
                    f.owner,
                    f.target.location(),
                    lists::reason(f),
                    f.size_kb,
                    f.documents,
                    if f.recommended {
                        t("review.recommended")
                    } else {
                        t("review.manual")
                    }
                )
            }
            _ => {
                let app = pick(&self.apps, i)?;
                header = Some(lists::app_row(app));
                let kind = installer::of_program(&app.uninstall_string, app.is_msi)
                    .map(|d| d.kind.to_owned())
                    .unwrap_or_else(|| t("unknown"));
                let quiet = if uninstall::quiet_command(app).is_some() {
                    t("yes")
                } else {
                    t("unknown")
                };
                msg!(
                    "app.details",
                    app.name,
                    app.version,
                    app.publisher,
                    app.install_location,
                    app.id,
                    kind,
                    quiet
                )
            }
        };
        if let Some(mut row) = header {
            // The first line already contains the program name and (when present) version.
            let (title, body) = text.split_once('\n').unwrap_or((&text, ""));
            row.title = title.trim_end().to_owned();
            req.dialog(vec![row], body.to_owned(), false);
        } else {
            req.message(&t("details"), &text);
        }
        Ok(())
    }

    fn folder(&self, target: Page, i: usize) -> io::Result<()> {
        let path = match target.id {
            "startup" => PathBuf::from(&pick(&self.startup, i)?.exe),
            "leftovers" => match &pick(&self.review()?.items, i)?.target {
                Target::File { path } | Target::Dir { path } => PathBuf::from(path),
                _ => return Err(io::Error::other(t("folder.none"))),
            },
            _ => {
                let a = pick(&self.apps, i)?;
                if a.install_location.is_empty() {
                    PathBuf::from(
                        disksora_uninstall::cmdline::exe_of(&a.uninstall_string)
                            .unwrap_or_default(),
                    )
                } else {
                    PathBuf::from(&a.install_location)
                }
            }
        };
        if safety::norm(&path).is_none() || !path.exists() {
            return Err(io::Error::other(t("folder.missing")));
        }
        let dir = if path.is_file() {
            path.parent()
                .ok_or_else(|| io::Error::other(t("folder.parent")))?
        } else {
            &path
        };
        open::that(dir)
    }

    fn explain(&self, req: &Request, i: usize) -> io::Result<()> {
        let target = req.page;
        let provider = preferences::provider()?;
        let title = if target.id == "leftovers" {
            pick(&self.review()?.items, i)?.owner.clone()
        } else {
            self.title(target, i)?
        };
        if !disksora_uninstall::online::short_name(&title) {
            return Err(io::Error::other(t("ai.bad_name")));
        }
        if req.confirm(
            &t("ask"),
            &msg!("ai.confirm", provider.description(), title),
        ) {
            let answer = provider
                .explain(&title, &disksora_engine::i18n::language())
                .map_err(|key| io::Error::other(t(key)))?;
            req.message(&t("ai.result"), &answer);
        }
        Ok(())
    }

    fn shortcut(
        &mut self,
        mut req: Request,
        cancel: &AtomicBool,
        notify: &dyn Fn(Progress),
    ) -> io::Result<Option<View>> {
        use disksora_uninstall::scan::{self, ShortcutStage};
        let path = Path::new(&req.launch_path);
        let progress = |stage| {
            if cancel.load(Ordering::Relaxed) {
                return Err(io::Error::new(
                    io::ErrorKind::Interrupted,
                    t("shortcut.cancelled"),
                ));
            }
            notify(Progress::Shortcut {
                stage,
                path: req.launch_path.clone(),
            });
            Ok(())
        };
        progress(ShortcutStage::Resolve)?;
        if !path.is_file() {
            return Err(io::Error::other(t("shortcut.missing")));
        }
        let exe = scan::shortcut_target(path);
        progress(ShortcutStage::Inventory)?;
        let mut inv = inventory::list();
        inv.require_complete()?;
        progress(ShortcutStage::Components)?;
        inventory::complete(&mut inv.apps);
        progress(ShortcutStage::Match)?;
        let roots = Roots::from_system();
        let app = scan::owner_of_shortcut(path, &inv.apps, &roots).cloned();
        if cancel.load(Ordering::Relaxed) {
            return Ok(None);
        }
        if let Some(app) = app.as_ref().filter(|a| has_uninstall_command(a)) {
            req.page = ["apps", "system", "hidden", "store", "packages"]
                .into_iter()
                .filter_map(page)
                .find(|p| p.category == Some(app.category))
                .ok_or_else(|| io::Error::other(t("changed")))?;
            req.quiet = false;
            // Don't replace the user's displayed inventory before confirmation.
            return self.run_programs(&req, vec![app.clone()], cancel, notify);
        }

        progress(ShortcutStage::Uninstaller)?;
        let dir = exe
            .as_deref()
            .and_then(Path::parent)
            .or_else(|| app.as_ref().map(|a| Path::new(&a.install_location)))
            .filter(|dir| dir.is_absolute())
            .ok_or_else(|| io::Error::other(t("shortcut.unknown")))?;
        let removing = app.iter().map(|a| a.id.as_str()).collect::<Vec<_>>();
        let other = scan::other_program_dirs(&removing, &inv.apps, &roots);
        let mut files = scan::local_uninstallers(dir, &roots, &other)?;
        // A registered application may put its launcher under bin and its
        // uninstaller at the install root. Never guess an arbitrary parent.
        if files.is_empty()
            && let Some(location) = app.as_ref().map(|a| Path::new(&a.install_location))
            && location.is_absolute()
            && safety::norm(location) != safety::norm(dir)
        {
            files = scan::local_uninstallers(location, &roots, &other)?;
        }
        if cancel.load(Ordering::Relaxed)
            || !ask_shortcut_review(&req, dir, &files)
            || cancel.load(Ordering::Relaxed)
        {
            return Ok(None);
        }
        let origin = match app {
            Some(app) => {
                progress(ShortcutStage::Files)?;
                Origin::Programs {
                    apps: vec![app],
                    force: true,
                }
            }
            None => Origin::Shortcut {
                link: path.to_owned(),
                exe: exe.ok_or_else(|| io::Error::other(t("shortcut.unknown")))?,
            },
        };
        let review = origin.review_inventory(inv, &progress)?;
        if cancel.load(Ordering::Relaxed) {
            return Ok(None);
        }
        self.review = Some(review);
        self.load(review_page(), false).map(Some)
    }

    fn install(&mut self, req: &Request, cancel: &AtomicBool) -> io::Result<Option<String>> {
        let append = if req.action == "append" {
            let index = *req
                .indices
                .first()
                .ok_or_else(|| io::Error::other(t("select_one")))?;
            Some(pick(&self.records, index)?)
        } else {
            None
        };
        let file = if req.launch_path.is_empty() {
            let Some(file) = choose_file(true)? else {
                return Ok(None);
            };
            file
        } else {
            // shell::launch already checked the local path and EXE/MSI extension.
            if !Path::new(&req.launch_path).is_file() {
                return Err(io::Error::other(t("file.invalid")));
            }
            req.launch_path.clone()
        };
        let description = installer::describe_file(&file);
        let flags = if req.quiet {
            description.silent_install.join(" ")
        } else {
            String::new()
        };
        let mode = if flags.is_empty() {
            t("trace.interactive")
        } else {
            flags.clone()
        };
        let title = append
            .map(|r| msg!("trace.append_to", r.name))
            .unwrap_or_else(|| t("trace.title"));
        if !req.confirm(&title, &msg!("trace.confirm", file, description.kind, mode)) {
            return Ok(None);
        }
        disksora_uninstall::paths::secure_dir()?;
        let before = inventory::list();
        let msi = description.kind == "msi";
        let command = if msi {
            let system = std::env::var_os("SystemRoot")
                .ok_or_else(|| io::Error::other(t("windows.missing")))?;
            format!(
                "\"{}\" /i \"{file}\" {flags}",
                PathBuf::from(system)
                    .join(r"System32\msiexec.exe")
                    .display()
            )
        } else {
            format!("\"{file}\" {flags}")
        };
        if cancel.load(Ordering::Relaxed) {
            return Ok(None);
        }
        let recording = trace::record(command.trim(), msi, cancel, |_| {})?;
        if recording.dropped != 0 || cancel.load(Ordering::Relaxed) {
            return Ok(Some(t("trace.lost")));
        }
        let items = traced::reduce(&recording.events);
        if items.is_empty() {
            return Ok(Some(t("trace.no_data")));
        }
        inventory::warm_up();
        if let Some(previous) = append {
            let n = items.len();
            traced::append_checked(previous, items)?;
            return Ok(Some(msg!("trace.appended", n, previous.name)));
        }
        let mut after = inventory::list();
        let reliable = before.warnings.is_empty() && after.warnings.is_empty();
        let existing = before
            .apps
            .iter()
            .map(|a| &a.id)
            .collect::<std::collections::HashSet<_>>();
        after.apps.sort_by_key(|app| existing.contains(&app.id));
        let new_count = after
            .apps
            .iter()
            .take_while(|app| !existing.contains(&app.id))
            .count();
        if !req.manual && reliable && new_count == 1 {
            let main = &after.apps[0];
            if traced::load(&main.id).is_none() {
                let record = Record::associate(Some(main), "", &[], traced::now(), items).unwrap();
                traced::save(&record)?;
                return Ok(Some(msg!("trace.saved", record.name, record.items.len())));
            }
        }
        let custom_name = Path::new(&file)
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        self.pending = Some(Pending {
            apps: after.apps,
            new_count,
            reliable,
            custom_name,
            items,
        });
        Ok(None)
    }

    fn save_record(&mut self, req: &Request) -> io::Result<Option<String>> {
        let pending = self
            .pending
            .as_ref()
            .ok_or_else(|| io::Error::other(t("trace.no_data")))?;
        let main = req.main_index.map(|i| pick(&pending.apps, i)).transpose()?;
        let linked = req
            .indices
            .iter()
            .map(|&i| pick(&pending.apps, i))
            .collect::<io::Result<Vec<_>>>()?;
        if main.is_some() || !linked.is_empty() {
            let inv = inventory::list();
            inv.require_complete()?;
            if main
                .into_iter()
                .chain(linked.iter().copied())
                .any(|app| !inv.apps.iter().any(|a| review::same_program(app, a)))
            {
                return Err(io::Error::other(t("changed")));
            }
        }
        let record = Record::associate(
            main,
            &req.custom_name,
            &linked,
            traced::now(),
            pending.items.clone(),
        )
        .ok_or_else(|| io::Error::other(t("trace.bad_name")))?;
        if traced::load(&record.app_id).is_some()
            || (main.is_none()
                && self.records.iter().any(|r| {
                    r.app_id.starts_with("TRACE:") && r.name.eq_ignore_ascii_case(&record.name)
                }))
        {
            return Err(io::Error::other(t("trace.exists")));
        }
        let names = linked
            .iter()
            .map(|a| format!("{} · {}", a.name, a.id))
            .collect::<Vec<_>>();
        if !req.confirm(
            &t("trace.save"),
            &msg!(
                "trace.link_confirm",
                record.name,
                record.dependents.len(),
                summary(&names)
            ),
        ) {
            return Ok(None);
        }
        traced::save(&record)?;
        self.pending = None;
        Ok(Some(msg!("trace.saved", record.name, record.items.len())))
    }

    fn programs(
        &mut self,
        req: &Request,
        cancel: &AtomicBool,
        notify: &dyn Fn(Progress),
    ) -> io::Result<Option<View>> {
        let apps = req
            .indices
            .iter()
            .map(|&i| pick(&self.apps, i).cloned())
            .collect::<io::Result<Vec<_>>>()?;
        self.run_programs(req, apps, cancel, notify)
    }

    fn run_programs(
        &mut self,
        req: &Request,
        mut apps: Vec<App>,
        cancel: &AtomicBool,
        notify: &dyn Fn(Progress),
    ) -> io::Result<Option<View>> {
        let force = req.action == "force";
        let mut issues = Vec::new();
        let mut restart = false;
        if !force {
            let queue = batch::queue(apps, req.quiet);
            let rows = queue
                .iter()
                .map(|(app, quiet)| {
                    let mut row = lists::app_row(app);
                    if req.quiet {
                        row.tag = t(if *quiet {
                            "uninstall.silent"
                        } else {
                            "uninstall.interactive"
                        });
                    }
                    row
                })
                .collect();
            if !req.dialog(rows, msg!("uninstall.confirm", queue.len()), true) {
                return Ok(None);
            }
            let mut original: Vec<_> = queue.iter().map(|(app, _)| app.clone()).collect();
            inventory::warm_up();
            let (verified, report) = batch::run(
                queue,
                cancel,
                notify,
                inventory::list_full,
                uninstall::uninstall,
                inventory::list,
            );
            apps = verified;
            original.retain(|a| !apps.iter().any(|b| a.id == b.id));
            self.unfinished = (!original.is_empty()).then_some((req.page, original));
            issues.clone_from(&report.issues);
            if !report.skipped.is_empty() {
                issues.push(t("uninstall.stopped"));
            }
            restart = report.restart;
            notify(Progress::Report(report));
            // Never reuse an earlier review when the user skips scanning or verification fails.
            self.review = None;
            if apps.is_empty() || !req.scan_after {
                let mut view = self.load(req.page, true)?;
                if view.status == t("local") {
                    view.status = msg!("uninstall.count", apps.len());
                }
                if restart {
                    issues.push(t("uninstall.restart"));
                }
                if !issues.is_empty() {
                    view.status.push_str(&format!("\n{}", issues.join("\n")));
                }
                return Ok(Some(view));
            }
        }
        notify(Progress::Scanning);
        self.review = Some(Origin::Programs { apps, force }.review()?);
        let mut view = self.load(review_page(), false)?;
        if restart {
            view.status
                .push_str(&format!(" · {}", t("uninstall.restart")));
        }
        if !issues.is_empty() {
            view.status = msg!("partial", view.status, issues.join("\n"));
        }
        Ok(Some(view))
    }

    fn startup_action(&self, req: &Request) -> io::Result<String> {
        let roots = Roots::from_system();
        let current = startup::list(&roots);
        let mut targets = Vec::new();
        let mut messages = Vec::new();
        for &i in &req.indices {
            let entry = pick(&self.startup, i)?;
            if !current.iter().any(|a| {
                a.name == entry.name
                    && a.source == entry.source
                    && a.command == entry.command
                    && a.exe == entry.exe
                    && a.can_disable == entry.can_disable
            }) {
                messages.push(msg!("startup.changed", entry.title));
                continue;
            }
            let result = if req.action == "remove-startup" {
                startup::removal_target(entry.source, &entry.name, &roots).map(|t| targets.push(t))
            } else if entry.can_disable {
                startup::set_enabled(entry.source, &entry.name, req.action == "enable", &roots)
            } else {
                Err(io::Error::other(t("toggle.no")))
            };
            if let Err(e) = result {
                messages.push(format!("{} · {e}", entry.title));
            }
        }
        if !targets.is_empty() {
            inventory::warm_up();
            let installed = inventory::list_full();
            installed.require_complete()?;
            let others = disksora_uninstall::scan::other_program_dirs(&[], &installed.apps, &roots);
            let report = ops::remove(&t("startup.title"), &targets, &roots, &others, &[])?;
            messages.extend(report.log.into_iter().filter(|l| !l.ok).map(|l| l.message));
        }
        Ok(outcome(req.indices.len(), &messages))
    }

    pub(super) fn upgrade(
        &mut self,
        req: &Request,
        cancel: &AtomicBool,
        notify: &dyn Fn(Progress),
        install: impl Fn(&Update, &dyn Fn(String)) -> io::Result<Option<i32>>,
    ) -> io::Result<Option<View>> {
        // Validate the complete selection before asking for consent. The queue order is
        // identical to the dialog order, even for a filtered selection.
        let all = self.rows(req.page, 0);
        let rows = req
            .indices
            .iter()
            .map(|&i| pick(&all, i).cloned())
            .collect::<io::Result<Vec<_>>>()?;
        if !req.dialog(rows, t("updates.agreement"), true) {
            return Ok(None);
        }
        let mut report = OperationReport {
            updates: true,
            ..Default::default()
        };
        let mut completed = std::collections::HashSet::new();
        for (done, &i) in req.indices.iter().enumerate() {
            let u = &self.updates[i];
            let label = format!(
                "{}  ·  {}  ·  {} → {}",
                u.name, u.id, u.installed, u.available
            );
            if cancel.load(Ordering::Relaxed) {
                report.skipped.push(label);
                continue;
            }
            notify(Progress::Updating {
                name: u.name.clone(),
                done,
                total: req.indices.len(),
            });
            let result = install(u, &|text| notify(Progress::UpdateOutput(text)));
            let ok = matches!(result, Ok(Some(0)));
            match result {
                Ok(Some(0)) => {
                    completed.insert(u.id.clone());
                    report.verified.push(label);
                }
                Ok(Some(code)) => report.issues.push(msg!("updates.exit", label, code)),
                Ok(None) => report.issues.push(msg!("updates.no_cmd", label)),
                Err(e) => report.issues.push(format!("{label} · {e}")),
            }
            notify(Progress::Updated(ok));
        }
        self.updates.retain(|u| !completed.contains(&u.id));
        if !completed.is_empty() {
            inventory::warm_up();
        }
        let mut notes = report.issues.join("\n");
        if !report.skipped.is_empty() {
            notes.push_str(&format!("\n{}", t("updates.stopped")));
        }
        self.update_status = Some(msg!("updates.done", completed.len(), notes.trim()));
        notify(Progress::Report(report));
        self.load(req.page, false).map(Some)
    }

    pub fn review_batch(
        &mut self,
        index: usize,
        choose: impl FnOnce(String, String, Vec<(ops::ItemKind, String)>) -> Option<Vec<usize>>,
    ) -> io::Result<Option<View>> {
        let target = page("quarantine").unwrap();
        if self.displayed != Some(target) || self.pending.is_some() {
            return Err(io::Error::other(t("changed")));
        }
        let batch = pick(&self.batches, index)?;
        let snapshot = ops::inspect_batch(&batch.id)?;
        let Some(indices) = choose(batch.label.clone(), batch.id.clone(), snapshot.locations())
        else {
            return Ok(None);
        };
        let issues = snapshot.restore(&indices)?;
        inventory::warm_up();
        let mut view = self.load(target, false)?;
        let mut status = msg!("batch.restored", indices.len() - issues.len(), issues.len());
        for issue in issues {
            status.push('\n');
            status.push_str(&issue);
        }
        if view.status.contains('\n') {
            status.push_str(&format!("\n{}", view.status));
        }
        view.status = status;
        Ok(Some(view))
    }

    fn manage_batches(&self, req: &Request) -> io::Result<Option<String>> {
        let mut selected = Vec::new();
        let restore = req.action == "restore";
        if req.action == "expire" {
            let days = parse_days(&req.days)?;
            let now = traced::now();
            selected.extend(
                self.batches
                    .iter()
                    .filter(|b| expired(b.created, now, days)),
            );
        } else {
            for &i in &req.indices {
                selected.push(pick(&self.batches, i)?);
            }
        }
        if selected.is_empty() {
            return Err(io::Error::other(t("batch.none")));
        }
        let labels: Vec<_> = selected
            .iter()
            .map(|b| msg!("batch.label", b.label, b.items, b.id))
            .collect();
        let title = if restore {
            t("batch.restore")
        } else {
            t("batch.purge")
        };
        let warning = if restore {
            t("batch.conflict")
        } else {
            t("batch.warning")
        };
        if !req.confirm(
            &title,
            &msg!(
                "batch.confirm",
                title,
                selected.len(),
                warning,
                summary(&labels)
            ),
        ) {
            return Ok(None);
        }
        if !restore && !req.confirm(&t("batch.last"), &t("batch.last_confirm")) {
            return Ok(None);
        }
        let mut issues = Vec::new();
        let mut pending = 0;
        let count = selected.len();
        for batch in selected {
            let result = if restore {
                ops::restore(&batch.id)
            } else {
                ops::purge(&batch.id)
            };
            match result {
                Ok(info) if restore && !info.is_empty() => {
                    issues.push(msg!("batch.failed", batch.label, info.join("\n")))
                }
                Ok(info) => pending += info.len(),
                Err(e) => issues.push(format!("{} · {e}", batch.label)),
            }
        }
        inventory::warm_up();
        Ok(Some(msg!(
            "batch.reboot",
            title,
            outcome(count, &issues),
            pending
        )))
    }

    pub(super) fn execute(
        &mut self,
        req: Request,
        cancel: &AtomicBool,
        notify: &dyn Fn(Progress),
    ) -> io::Result<Option<View>> {
        let target = req.page;
        let command = req.action.as_str();
        if command == "recheck" {
            let (page, original) = self
                .unfinished
                .clone()
                .ok_or_else(|| io::Error::other(t("changed")))?;
            let mut view = self.load(page, true)?;
            let count = batch::mark_unchanged(&original, &self.apps, &mut view.rows);
            let text = msg!("uninstall.rechecked", count, original.len());
            view.status = if view.status == t("local") {
                text
            } else {
                format!("{text}\n{}", view.status)
            };
            return Ok(Some(view));
        }
        if command == "shortcut" {
            return match self.shortcut(req, cancel, notify) {
                Err(e) if e.kind() == io::ErrorKind::Interrupted => Ok(None),
                result => result,
            };
        }
        if matches!(command, "load" | "refresh") {
            let refresh = command == "refresh";
            if refresh
                && target.id == "updates"
                && !(req.dialog)(Vec::new(), t("updates.network"), true)
            {
                return Ok(None);
            }
            if refresh && target.id == "leftovers" {
                notify(Progress::Scanning);
            }
            return self.load(target, refresh).map(Some);
        }
        let index = || {
            req.indices
                .first()
                .copied()
                .ok_or_else(|| io::Error::other(t("select_one")))
        };
        let titles = || {
            req.indices
                .iter()
                .map(|&i| self.title(target, i))
                .collect::<io::Result<Vec<_>>>()
        };
        let note = match command {
            "details" => {
                self.details(&req, index()?)?;
                return Ok(None);
            }
            "folder" => {
                self.folder(target, index()?)?;
                return Ok(None);
            }
            "ai" => {
                self.explain(&req, index()?)?;
                return Ok(None);
            }
            "uninstall" | "force" if target.program() => {
                index()?;
                return self.programs(&req, cancel, notify);
            }
            "upgrade" if target.id == "updates" => {
                index()?;
                return self.upgrade(&req, cancel, notify, updates::install_update);
            }
            "install" | "append" if target.id == "trace" => {
                let note = self.install(&req, cancel)?;
                if self.pending.is_some() {
                    return self.load(page("associate").unwrap(), false).map(Some);
                }
                let Some(note) = note else {
                    if !req.launch_path.is_empty() {
                        return self.load(target, false).map(Some);
                    }
                    return Ok(None);
                };
                note
            }
            "save-record" | "discard" if target.id == "associate" => {
                let status = if command == "discard" {
                    if !req.confirm(&t("trace.discard"), &t("trace.discard_confirm")) {
                        return Ok(None);
                    }
                    self.pending = None;
                    t("trace.discarded")
                } else {
                    let Some(note) = self.save_record(&req)? else {
                        return Ok(None);
                    };
                    note
                };
                let mut view = self.load(page("trace").unwrap(), false)?;
                view.status = status;
                return Ok(Some(view));
            }
            "review-record" if target.id == "trace" => {
                self.review =
                    Some(Origin::Recording(pick(&self.records, index()?)?.clone()).review()?);
                return self.load(review_page(), false).map(Some);
            }
            "add" if target.id == "startup" => {
                let Some(exe) = choose_file(false)? else {
                    return Ok(None);
                };
                use startup::AddTo::*;
                let (to, label) = match req.startup_target {
                    0 => (HkcuRun, "to.user"),
                    1 => (HklmRun, "to.machine"),
                    2 => (FolderUser, "to.folder"),
                    3 => (FolderCommon, "to.common"),
                    4 => (Task, "to.task"),
                    5 => (TaskElevated, "to.highest"),
                    _ => return Err(io::Error::other(t("unsupported"))),
                };
                let name = if req.startup_name.trim().is_empty() {
                    Path::new(&exe)
                        .file_stem()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .into_owned()
                } else {
                    req.startup_name.trim().to_owned()
                };
                let mut prompt = msg!("startup.confirm", t(label), name, exe, req.startup_args);
                if to == TaskElevated {
                    prompt.push_str(&format!("\n\n{}", t("startup.elevated")));
                }
                if !req.confirm(&t("startup.add"), &prompt) {
                    return Ok(None);
                }
                startup::add(to, &name, &exe, &req.startup_args, &Roots::from_system())?;
                msg!("startup.added", name)
            }
            "enable" | "disable" | "remove-startup" if target.id == "startup" => {
                index()?;
                for &i in &req.indices {
                    let item = pick(&self.startup, i)?;
                    if (command == "remove-startup" && item.source == startup::Source::StoreApp)
                        || (command != "remove-startup" && !item.can_disable)
                    {
                        return Err(io::Error::other(t("startup.hint")));
                    }
                }
                let action = match command {
                    "enable" => t("enable"),
                    "disable" => t("disable"),
                    _ => t("move"),
                };
                if !req.confirm(
                    &t("startup.edit"),
                    &msg!(
                        "startup.change",
                        action,
                        req.indices.len(),
                        summary(&titles()?)
                    ),
                ) {
                    return Ok(None);
                }
                self.startup_action(&req)?
            }
            "quarantine" if target.id == "leftovers" => {
                index()?;
                if !req.confirm(
                    &t("move"),
                    &msg!("move.confirm", req.indices.len(), summary(&titles()?)),
                ) {
                    return Ok(None);
                }
                notify(Progress::Moving);
                let report = self.review()?.quarantine(&req.indices)?;
                let failures = report
                    .log
                    .iter()
                    .filter(|l| !l.ok)
                    .map(|l| format!("{} · {}", l.target.location(), l.message))
                    .collect::<Vec<_>>();
                let status = outcome(report.log.len(), &failures);
                notify(Progress::Report(OperationReport {
                    quarantine: true,
                    verified: report
                        .log
                        .iter()
                        .filter(|entry| entry.ok)
                        .map(|entry| entry.target.location())
                        .collect(),
                    issues: failures,
                    ..Default::default()
                }));
                self.review = None;
                let mut view = self.load(page("quarantine").unwrap(), false)?;
                view.status = msg!("move.done", status);
                return Ok(Some(view));
            }
            "restore" | "purge" | "expire" if target.id == "quarantine" => {
                let Some(status) = self.manage_batches(&req)? else {
                    return Ok(None);
                };
                status
            }
            "save-days" if target.id == "quarantine" => {
                let days = parse_days(&req.days)?;
                std::fs::write(lists::retention_path()?, days.to_string())?;
                msg!("batch.keep", days)
            }
            _ => return Err(io::Error::other(t("unsupported"))),
        };
        let mut view = self.load(target, false)?;
        view.status = note;
        Ok(Some(view))
    }
}

fn outcome(total: usize, issues: &[String]) -> String {
    if issues.is_empty() {
        msg!("done", total)
    } else {
        msg!("issues", total, issues.len(), issues.join("\n"))
    }
}
