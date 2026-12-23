use super::*;
use chrono::{DateTime, Days, Local};
use disksora_engine::util::format_bytes;
use disksora_uninstall::quarantine;
use disksora_uninstall::{
    icons,
    inventory::{self, Source},
    ops, paths,
    review::Origin,
    safety::Roots,
    startup, traced, updates,
};

fn size(kb: u64) -> String {
    format_bytes(kb.saturating_mul(1024))
}

fn date(seconds: u64) -> String {
    DateTime::from_timestamp(seconds as i64, 0)
        .map(|d| d.with_timezone(&Local).format("%Y-%m-%d %H:%M").to_string())
        .unwrap_or_default()
}

fn source(value: Source) -> String {
    match value {
        Source::Registry => return t("registry"),
        Source::Store => "Store",
        Source::Steam => "Steam",
        Source::Scoop => "Scoop",
        Source::Chocolatey => "Chocolatey",
        Source::Winget => "WinGet",
        Source::Npm => "npm",
        Source::Pip => "pip",
        Source::Cargo => "Cargo",
        Source::Dotnet => ".NET Tool",
        Source::Vcpkg => "vcpkg",
    }
    .into()
}

pub(super) fn app_row(app: &App) -> Entry {
    let mut tag = if app.is_msi {
        "MSI".to_string()
    } else {
        source(app.source)
    };
    if app.broken {
        tag.push_str(&t("app.broken"));
    }
    if app.traced {
        tag.push_str(&t("app.traced"));
    }
    if let Some(version) = &app.update {
        tag.push_str(&msg!("app.update", version));
    }
    Entry {
        icon_key: icons::app_sources(app),
        title: app.name.clone(),
        tag,
        caution: app.broken,
        meta: [
            app.version.clone(),
            app.install_date.clone().unwrap_or_default(),
            app.size_kb.map(size).unwrap_or_default(),
        ]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("   ·   "),
        subtitle: [&app.publisher, &app.install_location]
            .into_iter()
            .filter(|s| !s.is_empty())
            .map(|s| s.as_str())
            .collect::<Vec<_>>()
            .join("   ·   "),
        ..Default::default()
    }
}

pub(super) fn startup_row(item: &Item) -> Entry {
    use startup::{Source::*, Status::*};
    let label = match item.source {
        HkcuRun => t("to.user"),
        HklmRun | HklmRun32 => t("to.machine"),
        HkcuRunOnce | HklmRunOnce | HklmRunOnce32 => t("startup.once"),
        FolderUser => t("to.folder"),
        FolderCommon => t("to.common"),
        Task => t("to.task"),
        StoreApp => t("startup.store"),
    };
    let status = match item.status {
        Running => t("running"),
        NotRunning => t("enabled"),
        Disabled => t("disabled"),
        Invalid => t("missing"),
    };
    Entry {
        icon_key: if item.source == StoreApp && item.exe.is_empty() {
            icons::store_task_sources(&item.name)
        } else {
            icons::startup_sources(&item.exe)
        },
        title: item.title.clone(),
        tag: status,
        caution: item.status == Invalid,
        meta: label,
        subtitle: if item.exe.is_empty() {
            item.name.clone()
        } else {
            item.exe.clone()
        },
        can_toggle: item.can_disable,
        can_remove: item.source != StoreApp,
        suggested: false,
    }
}

pub(super) fn retention_path() -> io::Result<std::path::PathBuf> {
    Ok(paths::secure_dir()?.join("retention-days.txt"))
}

pub(super) fn reason(row: &disksora_uninstall::review::Finding) -> String {
    let mut label = t(row.reason);
    if let Some(value) = &row.related {
        label.push_str(&format!(" · {value}"));
    }
    if row.executable {
        label.push_str(&t("reason.executable"));
    }
    label
}

impl Session {
    pub(super) fn cache_update_icons(&mut self, mut apps: Vec<App>) {
        // Reuse the inventory's exact-ID / unique-name match. Never use a display
        // match for the upgrade command, or read installed software while painting.
        let matches = updates::attach(&mut apps, &self.updates);
        let by_id: std::collections::HashMap<_, _> = apps.iter().map(|a| (&a.id, a)).collect();
        self.update_icons = matches
            .into_iter()
            .filter_map(|(id, update)| Some((update.id, icons::update_sources(by_id.get(&id)?))))
            .collect();
    }

    /// Rebuild only labels from the cached inventory on a language change.
    pub fn rows(&self, page: Page, keep: u32) -> Vec<Entry> {
        match page.id {
            "updates" => self
                .updates
                .iter()
                .map(|u| Entry {
                    icon_key: self.update_icons.get(&u.id).cloned().unwrap_or_default(),
                    title: u.name.clone(),
                    subtitle: u.id.clone(),
                    tag: source(u.source),
                    meta: format!("{}  →  {}", u.installed, u.available),
                    ..Default::default()
                })
                .collect(),
            "startup" => self.startup.iter().map(startup_row).collect(),
            "leftovers" => self
                .review
                .iter()
                .flat_map(|review| &review.items)
                .map(|f| Entry {
                    title: f.owner.clone(),
                    tag: reason(f),
                    subtitle: f.target.location(),
                    meta: if f.documents > 0 {
                        msg!("documents", f.documents, size(f.size_kb))
                    } else if f.size_kb > 0 {
                        size(f.size_kb)
                    } else {
                        String::new()
                    },
                    suggested: f.recommended,
                    caution: !f.recommended,
                    ..Default::default()
                })
                .collect(),
            "trace" => self
                .records
                .iter()
                .map(|r| Entry {
                    title: r.name.clone(),
                    subtitle: r.app_id.clone(),
                    tag: msg!("trace.count", r.items.len(), r.dependents.len()),
                    meta: date(r.created),
                    ..Default::default()
                })
                .collect(),
            "associate" => self
                .pending
                .iter()
                .flat_map(|p| {
                    p.apps.iter().enumerate().map(|(i, a)| {
                        let mut row = app_row(a);
                        row.subtitle = a.id.clone();
                        if i < p.new_count {
                            row.tag = t("trace.new");
                            row.suggested = p.reliable && p.new_count > 1;
                        }
                        row
                    })
                })
                .collect(),
            "quarantine" => self
                .batches
                .iter()
                .map(|b| {
                    let expired = quarantine::expired(b.created, traced::now(), keep);
                    Entry {
                        title: b.label.clone(),
                        subtitle: msg!("batch", date(b.created), b.id),
                        tag: t(if expired { "expired" } else { "restorable" }),
                        caution: expired,
                        meta: msg!("batch.size", b.items, size(b.size_kb)),
                        ..Default::default()
                    }
                })
                .collect(),
            _ => self.apps.iter().map(app_row).collect(),
        }
    }

    pub(super) fn load(&mut self, page: Page, refresh: bool) -> io::Result<View> {
        self.load_with_inventory(page, refresh, None)
    }

    pub(super) fn load_with_inventory(
        &mut self,
        page: Page,
        refresh: bool,
        inventory: Option<inventory::Inventory>,
    ) -> io::Result<View> {
        let mut status = t("local");
        let mut empty = page.label("empty");
        let mut days = None;
        let mut custom_name = None;
        match page.id {
            "updates" => {
                if refresh {
                    let report = updates::list();
                    self.updates = report.updates;
                    self.update_icons.clear();
                    if !self.updates.is_empty() {
                        self.cache_update_icons(inventory::list().apps);
                    }
                    let mut summary = msg!("updates.count", self.updates.len());
                    if !report.warnings.is_empty() {
                        summary.push_str(&msg!(
                            "updates.warnings",
                            report.warnings.len(),
                            report.warnings.join("\n")
                        ));
                    }
                    self.update_status = Some(summary);
                }
                if let Some(summary) = &self.update_status {
                    status = summary.clone();
                    empty = t("updates.none");
                } else {
                    status = t("updates.offline");
                }
            }
            "startup" => {
                self.startup = startup::list(&Roots::from_system());
            }
            "leftovers" => {
                if refresh {
                    self.review = Some(Origin::Independent.review()?);
                }
                if let Some(review) = &self.review {
                    let kind = t(match &review.origin {
                        Origin::Independent => "review.independent",
                        Origin::Shortcut { .. } => "shortcut.review",
                        Origin::Programs { force: true, .. } => "review.force",
                        Origin::Programs { .. } => "review.after",
                        Origin::Recording(_) => "review.trace",
                    });
                    status = msg!("review.count", kind, review.items.len());
                    if !review.warnings.is_empty() {
                        status.push_str(&msg!(
                            "review.warnings",
                            review.warnings.len(),
                            review.warnings.join("\n")
                        ));
                    }
                    empty = t("review.none");
                } else {
                    status = t("review.local");
                }
            }
            "trace" => {
                paths::secure_dir()?;
                self.records = traced::list();
                self.records.sort_by_key(|r| std::cmp::Reverse(r.created));
            }
            "associate" => {
                let p = self
                    .pending
                    .as_ref()
                    .ok_or_else(|| io::Error::other(t("trace.no_data")))?;
                custom_name = Some(p.custom_name.clone());
                status = msg!("trace.pending", p.items.len(), p.new_count);
                if !p.reliable {
                    status.push_str(&t("trace.incomplete"));
                }
            }
            "quarantine" => {
                let keep = std::fs::read_to_string(retention_path()?)
                    .ok()
                    .and_then(|s| quarantine::parse_days(&s).ok())
                    .unwrap_or(quarantine::DEFAULT_DAYS);
                days = Some(keep);
                let (batches, warnings) = ops::list()?;
                self.batches = batches;
                status = msg!("batch.keep", keep);
                if !warnings.is_empty() {
                    empty = t("batch.incomplete");
                    status = msg!("batch.warnings", warnings.len(), warnings.join("\n"));
                }
            }
            _ if page.program() => {
                if refresh {
                    inventory::warm_up();
                }
                let mut inv = inventory.unwrap_or_else(inventory::list_full);
                let today = Local::now().date_naive();
                let cutoff = (today - Days::new(6)).to_string();
                let today = today.to_string();
                inv.apps.retain(|a| page.includes(a, &cutoff, &today));
                if page.id == "recent" {
                    inv.apps
                        .sort_by_key(|a| std::cmp::Reverse(a.install_date.clone()));
                }
                let traces = traced::list();
                for a in &mut inv.apps {
                    a.traced = traces.iter().any(|r| r.app_id == a.id);
                }
                updates::attach(&mut inv.apps, &self.updates);
                if !inv.warnings.is_empty() {
                    status = msg!("app.warnings", inv.warnings.join("\n"));
                }
                self.apps = inv.apps;
            }
            _ => return Err(io::Error::other(t("unsupported"))),
        };
        Ok(View {
            shortcut_review: page.id == "leftovers"
                && self
                    .review
                    .as_ref()
                    .is_some_and(|review| matches!(review.origin, Origin::Shortcut { .. })),
            page,
            rows: self.rows(page, days.unwrap_or_default()),
            custom_name,
            status,
            empty,
            days,
        })
    }
}
