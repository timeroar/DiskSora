use super::*;
use anyhow::ensure;
use dupclean_engine::{
    CleanDestination, ToolResult, actions, export, i18n::t, snapshot::DiskSnapshot,
};
use rfd::{FileDialog, MessageButtons, MessageDialog, MessageDialogResult, MessageLevel};
use std::path::Path;

pub enum Outcome {
    Info(String),
    External(Box<dupclean_engine::external_tools::ToolStatus>, String),
    Archive(String),
    Details(String, Vec<String>),
    Disk(Box<Disk>),

    Removed(String, Vec<PathBuf>, Vec<String>),
}

pub fn confirm(title: &str, detail: &str) -> bool {
    MessageDialog::new()
        .set_level(MessageLevel::Warning)
        .set_buttons(MessageButtons::YesNo)
        .set_title(title)
        .set_description(detail)
        .show()
        == MessageDialogResult::Yes
}
pub fn info(title: &str, detail: &str) {
    MessageDialog::new()
        .set_title(title)
        .set_description(detail)
        .show();
}

impl Desktop {
    pub fn export(&mut self, cx: &mut Context<Self>) {
        self.export_to(None, cx)
    }
    pub fn export_to(&mut self, destination: Option<PathBuf>, cx: &mut Context<Self>) {
        if self.running() {
            return;
        }
        let Some(tool) = self.current() else { return };
        let Some(data) = self.results.get(&tool).and_then(|r| r.data.clone()) else {
            return;
        };
        let disk = (tool == ToolKind::DiskUsage)
            .then(|| self.disk.as_ref().map(|d| d.tree.unfiltered()))
            .flatten();
        let Some(dir) = destination.or_else(|| FileDialog::new().pick_folder()) else {
            return;
        };
        self.run(cx, move || {
            std::fs::create_dir_all(&dir)?;
            let path = dir.join(
                chrono::Local::now()
                    .format("Clearwell-%Y%m%d-%H%M%S-%3f")
                    .to_string(),
            );
            let full;
            let result = if let Some(tree) = disk {
                let root = if tree.nodes[0].folder.as_ref().unwrap().children.len() > 1 {
                    0
                } else {
                    tree.first_root()
                        .ok_or_else(|| anyhow::anyhow!("目录为空"))?
                };
                full = ToolResult::DiskUsage {
                    root: tree.disk_node(root, true),
                    incomplete: matches!(
                        &*data,
                        ToolResult::DiskUsage {
                            incomplete: true,
                            ..
                        }
                    ),
                };
                &full
            } else {
                &*data
            };
            export::export_csv(result, &path.with_extension("csv"))?;
            export::export_txt(result, &path.with_extension("txt"))?;
            export::export_json(result, &path.with_extension("json"), true)?;
            Ok(Outcome::Info(format!(
                "{}   {}",
                t("btn.export"),
                dir.display()
            )))
        });
    }
    pub fn snapshot(&mut self, compare: bool, cx: &mut Context<Self>) {
        let Some(d) = self.disk.as_ref() else { return };
        let tree = d.tree.unfiltered();
        let id = d.focus;
        let dir = DiskSnapshot::snapshots_dir(&self.config);
        self.run(cx, move || {
            let now = DiskSnapshot::from_space("Clearwell", &tree, id);
            if compare {
                let (_, prev) = DiskSnapshot::load_latest_for_root(&dir, &now.root_path)?
                    .ok_or_else(|| anyhow::anyhow!("{}", t("btn.save_snap")))?;
                let diff = prev.diff(&now);
                let mut lines = Vec::new();
                for (sign, items) in [("+", &diff.added), ("−", &diff.removed)] {
                    lines.extend(
                        items
                            .iter()
                            .map(|(p, n)| format!("{sign}  {}    {p}", ui::bytes(*n))),
                    );
                }
                for (sign, items) in [("↑", &diff.grew), ("↓", &diff.shrank)] {
                    lines.extend(items.iter().map(|(p, old, new)| {
                        format!("{sign}  {} → {}    {p}", ui::bytes(*old), ui::bytes(*new))
                    }));
                }
                Ok(Outcome::Details(
                    format!(
                        "{}   +{}   −{}   ↑{}   ↓{}",
                        t("btn.compare_snap"),
                        diff.added.len(),
                        diff.removed.len(),
                        diff.grew.len(),
                        diff.shrank.len()
                    ),
                    lines,
                ))
            } else {
                Ok(Outcome::Info(now.save(&dir)?.display().to_string()))
            }
        })
    }
    pub fn hidden_checks(&self, r: &Results) -> bool {
        !self.query.is_empty()
            && self
                .visible
                .iter()
                .filter(|i| r.checked.contains(i))
                .count()
                != r.checked.len()
    }
    pub fn clean(&mut self, dest: CleanDestination, cx: &mut Context<Self>) {
        if self.running() {
            return;
        }
        let Some(tool) = self.current() else { return };
        let Some(r) = self.results.get(&tool) else {
            return;
        };

        let mut plan = match r.plan(dest, &self.preset) {
            Ok(p) => p,
            Err(e) => {
                self.status = e.to_string();
                cx.notify();
                return;
            }
        };
        plan.preserve_structure = self.preserve_structure;
        if self.hidden_checks(r) {
            info(
                "Clearwell",
                "有已勾选的项目被筛选隐藏，请清空搜索后再确认。",
            );
            return;
        }
        self.sheet = Some(ui::Sheet::Clean(plan));
        cx.notify();
    }
    pub fn accept_clean(&mut self, cx: &mut Context<Self>) {
        if self.running() {
            return;
        }
        let Some(tool) = self.current() else { return };
        let Some(ui::Sheet::Clean(pending)) = &self.sheet else {
            return;
        };
        let Some(rows) = self.results.get(&tool) else {
            return;
        };
        let Ok(mut plan) = rows.plan(pending.destination.clone(), &self.preset) else {
            return;
        };
        if plan.paths != pending.paths || self.hidden_checks(rows) {
            return;
        }
        plan.preserve_structure = pending.preserve_structure;
        let title = match &plan.destination {
            CleanDestination::RecycleBin => t("btn.trash"),
            CleanDestination::PermanentDelete => t("btn.confirm_perm"),
            CleanDestination::Copy(_) => t("btn.copy_dest"),
            CleanDestination::Move(_) => t("btn.move"),
        };
        if matches!(plan.destination, CleanDestination::PermanentDelete)
            && !confirm(&t("label.confirm_perm_title"), &t("label.confirm_perm"))
        {
            return;
        }
        self.preserve_structure = plan.preserve_structure;
        self.sheet = None;
        let progress = self.begin_batch(plan.paths.len(), cx);
        self.run(cx, move || {
            for p in &plan.paths {
                let meta = p.symlink_metadata()?;
                if meta.is_dir() {
                    ensure!(
                        tool == ToolKind::EmptyFolders && p.read_dir()?.next().is_none(),
                        "目录非空，已取消操作 {}",
                        p.display()
                    );
                }
            }
            let mut report = actions::ActionReport::default();
            for p in std::mem::take(&mut plan.paths) {
                if progress.stop.load(std::sync::atomic::Ordering::Relaxed) {
                    break;
                }
                plan.paths.clear();
                plan.paths.push(p);
                if tool == ToolKind::EmptyFolders
                    && matches!(plan.destination, CleanDestination::PermanentDelete)
                {
                    let path = &plan.paths[0];
                    match std::fs::remove_dir(path) {
                        Ok(()) => report.ok.push(path.clone()),
                        Err(e) => report.failed.push((path.clone(), e.to_string())),
                    }
                    progress
                        .count
                        .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    continue;
                }
                let one = match actions::execute_clean(&plan) {
                    Ok(one) => one,
                    Err(e) => {
                        report.failed.push((plan.paths[0].clone(), e.to_string()));
                        progress
                            .count
                            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                        continue;
                    }
                };
                report.ok.extend(one.ok);
                report.failed.extend(one.failed);
                progress
                    .count
                    .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            }
            let mut status = format!(
                "{title}   ✓ {}   × {}",
                report.ok.len(),
                report.failed.len()
            );
            if let Some((path, err)) = report.failed.first() {
                status.push_str(&format!("   {}   {err}", path.display()));
            }
            let removed = if matches!(plan.destination, CleanDestination::Copy(_)) {
                vec![]
            } else {
                report.ok
            };
            Ok(Outcome::Removed(
                status,
                removed,
                report
                    .failed
                    .into_iter()
                    .map(|(p, e)| format!("{}   {e}", p.display()))
                    .collect(),
            ))
        });
    }
    pub fn open_folder(&mut self, p: &Path, cx: &mut Context<Self>) {
        let folder = if p.is_dir() {
            p
        } else {
            p.parent().unwrap_or(p)
        };
        if let Err(e) = open::that(folder) {
            self.status = e.to_string();
            cx.notify();
        }
    }

    pub fn save(&mut self, cx: &mut Context<Self>) {
        let dir = self.config.config_dir();
        let result = preferences::save(&self.config, self.dark);
        self.status = result
            .map(|_| format!("✓  {}", dir.display()))
            .unwrap_or_else(|e| e.to_string());
        cx.notify();
    }
}
