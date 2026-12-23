use super::*;
use crate::inventory::{self, App};
use crate::orphans::Reason;
use crate::safety::Roots;
use crate::{ops, orphans, scan, traced};

#[derive(Clone)]
pub enum Origin {
    Independent,
    Shortcut {
        link: std::path::PathBuf,
        exe: std::path::PathBuf,
    },
    Programs {
        apps: Vec<App>,
        force: bool,
    },
    Recording(traced::Record),
}

pub struct Review {
    pub origin: Origin,
    pub items: Vec<Finding>,
    pub warnings: Vec<String>,
}

fn reason(why: Reason) -> &'static str {
    match why {
        Reason::BrokenShortcut => "reason.BrokenShortcut",
        Reason::StartupTargetMissing => "reason.StartupTargetMissing",
        Reason::TaskTargetMissing => "reason.TaskTargetMissing",
        Reason::ServiceBinaryMissing => "reason.ServiceBinaryMissing",
        Reason::UninstallEntryBroken => "reason.UninstallEntryBroken",
        Reason::FolderEmpty => "reason.FolderEmpty",
        Reason::FolderNoOwner => "reason.FolderNoOwner",
        Reason::FolderPreviousProgram => "reason.FolderPreviousProgram",
        Reason::RegistryNoOwner => "reason.RegistryNoOwner",
        Reason::StoreDataUnregistered => "reason.StoreDataUnregistered",
        Reason::SteamFolderUnowned => "reason.SteamFolderUnowned",
        Reason::MsiCacheOrphan => "reason.MsiCacheOrphan",
        Reason::DevCache => "reason.DevCache",
    }
}

pub fn same_program(old: &App, new: &App) -> bool {
    old.id == new.id
        && old.name == new.name
        && old.version == new.version
        && old.publisher == new.publisher
        && old.install_location == new.install_location
        && old.uninstall_string == new.uninstall_string
        && old.quiet_uninstall_string == new.quiet_uninstall_string
}

impl Origin {
    fn programs(&self) -> &[App] {
        match self {
            Self::Programs { apps, .. } => apps,
            _ => &[],
        }
    }

    fn label(&self) -> String {
        match self {
            Self::Independent => "独立残留扫描".into(),
            Self::Shortcut { link, .. } => link
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            Self::Programs { apps, .. } => apps
                .iter()
                .map(|a| a.name.as_str())
                .collect::<Vec<_>>()
                .join("、"),
            Self::Recording(r) => format!("安装追踪 · {}", r.name),
        }
    }

    fn inspect(
        &self,
        installed: &[App],
        roots: &Roots,
        progress: &dyn Fn(scan::ShortcutStage) -> io::Result<()>,
    ) -> io::Result<(Vec<Finding>, Vec<String>)> {
        if matches!(self, Self::Independent) {
            let report = orphans::scan(installed, roots);
            let rows = report
                .items
                .into_iter()
                .map(|o| Finding {
                    target: o.target,
                    owner: o.label,
                    reason: reason(o.reason),
                    related: o.related,
                    executable: o.contains_executable,
                    recommended: o.certain && o.documents == 0,
                    size_kb: o.size_kb,
                    documents: o.documents,
                    traced: false,
                })
                .collect();
            return Ok((rows, report.warnings));
        }
        let mut found: Vec<Finding> = Vec::new();
        let mut add = |owner: &str, row: scan::Leftover| {
            if found.iter().any(|f| covered_by(&row.target, &f.target)) {
                return;
            }
            found.push(Finding {
                target: row.target,
                owner: owner.to_string(),
                reason: row.evidence.reason(),
                related: None,
                executable: false,
                recommended: row.evidence.select_by_default(row.certain, row.documents),
                documents: row.documents,
                size_kb: row.size_kb,
                traced: row.evidence == Evidence::Traced,
            });
        };
        if let Self::Shortcut { link, exe } = self {
            let name = self.label();
            for row in scan::shortcut_items(link, exe, installed, roots, progress)? {
                add(&name, row);
            }
        }
        if let Self::Recording(record) = self {
            let others = scan::other_program_dirs(&[], installed, roots);
            let fresh = traced::load(&record.app_id)
                .filter(|r| r == record)
                .ok_or_else(|| io::Error::other("追踪记录已经变化"))?;
            if fresh.has_installed_dependent(installed)
                || installed.iter().any(|a| a.id == fresh.app_id)
            {
                return Err(io::Error::other(
                    "程序仍已安装，请从程序区卸载或选择强制删除",
                ));
            }
            for row in scan::traced(&fresh.items, roots, &others) {
                add(&fresh.name, row);
            }
        }
        for app in self.programs() {
            let current = installed.iter().find(|a| a.id == app.id);
            let force = matches!(self, Self::Programs { force: true, .. });
            if current.is_some_and(|a| !force || !same_program(app, a)) {
                return Err(io::Error::other(format!(
                    "{} 仍在清单中或已经变化，请刷新后核实",
                    app.name
                )));
            }
            let others = scan::other_program_dirs(&[&app.id], installed, roots);
            if let Some(record) = traced::load(&app.id)
                && !record.has_installed_dependent(installed)
            {
                for row in scan::traced(&record.items, roots, &others) {
                    add(&app.name, row);
                }
            }
            for row in scan::scan(app, installed, roots) {
                add(&app.name, row);
            }
        }
        Ok((found, Vec::new()))
    }

    pub fn review(self) -> io::Result<Review> {
        inventory::warm_up();
        self.review_inventory(inventory::list_full(), &|_| Ok(()))
    }

    pub fn review_inventory(
        self,
        inv: inventory::Inventory,
        progress: &dyn Fn(scan::ShortcutStage) -> io::Result<()>,
    ) -> io::Result<Review> {
        let (items, mut warnings) = self.inspect(&inv.apps, &Roots::from_system(), progress)?;
        warnings.extend(inv.warnings);
        Ok(Review {
            origin: self,
            items,
            warnings,
        })
    }
}

impl Review {
    pub fn quarantine(&self, selected: &[usize]) -> io::Result<ops::Report> {
        inventory::warm_up();
        let inv = inventory::list_full();
        inv.require_complete()?;
        let roots = Roots::from_system();
        let (fresh, _) = self.origin.inspect(&inv.apps, &roots, &|_| Ok(()))?;
        let targets = checked(&self.items, selected, &fresh)?;
        let ids: Vec<_> = self
            .origin
            .programs()
            .iter()
            .map(|a| a.id.as_str())
            .collect();
        let others = scan::other_program_dirs(&ids, &inv.apps, &roots);
        let keys: Vec<_> = fresh
            .iter()
            .filter(|f| f.traced)
            .filter_map(|f| match &f.target {
                Target::RegKey { key } => Some(key.clone()),
                _ => None,
            })
            .collect();
        ops::remove(&self.origin.label(), &targets, &roots, &others, &keys)
    }
}
