use super::*;
use anyhow::{Result, ensure};
use dupclean_engine::{CleanDestination, ToolResult, actions, i18n::t, tools::czkawka_bridge};
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};

#[derive(Clone)]
pub struct Progress {
    pub stop: Arc<AtomicBool>,
    pub count: Arc<AtomicUsize>,
    pub total: usize,
}

#[derive(Clone, Copy, Debug)]
pub enum Action {
    Hard,
    Soft,
    Rename,
    Exif,
    Video,
}

fn identical(a: &std::path::Path, b: &std::path::Path) -> Result<bool> {
    use std::io::Read;
    dupclean_engine::cloud_file::require_local(a)?;
    dupclean_engine::cloud_file::require_local(b)?;
    let mut left = std::fs::File::open(a)?;
    let mut right = std::fs::File::open(b)?;
    let mut x = [0u8; 32768];
    let mut y = [0u8; 32768];
    loop {
        let n = left.read(&mut x)?;
        if n == 0 {
            return Ok(right.read(&mut y)? == 0);
        }
        right.read_exact(&mut y[..n])?;
        if x[..n] != y[..n] {
            return Ok(false);
        }
    }
}
impl Desktop {
    pub fn begin_batch(&mut self, total: usize, cx: &mut Context<Self>) -> Progress {
        let p = Progress {
            stop: Arc::default(),
            count: Arc::default(),
            total,
        };
        self.batch = Some(p.clone());
        cx.spawn(async move |weak, cx| {
            loop {
                async_io::Timer::after(Duration::from_millis(180)).await;
                if !weak
                    .update(cx, |this, cx| {
                        cx.notify();
                        this.batch.is_some()
                    })
                    .unwrap_or(false)
                {
                    break;
                }
            }
        })
        .detach();
        p
    }
    pub fn special(&mut self, op: Action, cx: &mut Context<Self>) {
        if self.running() {
            return;
        }
        let Some(tool) = self.current() else { return };
        let Some(rows) = self.results.get(&tool) else {
            return;
        };
        if self.hidden_checks(rows) {
            operations::info("Clearwell", "请先清空筛选，再确认全部勾选项。");
            return;
        }
        let plan = match rows.plan(CleanDestination::RecycleBin, &self.preset) {
            Ok(p) => p,
            Err(e) => {
                self.status = e.to_string();
                cx.notify();
                return;
            }
        };
        let selected: std::collections::HashSet<_> = plan.paths.iter().collect();
        let mut sources = HashMap::new();
        let mut names = HashMap::new();
        match rows.data.as_deref() {
            Some(ToolResult::Duplicates { groups, .. }) => {
                for g in groups {
                    if let Some(keep) = g
                        .files
                        .iter()
                        .filter(|f| !selected.contains(&f.path))
                        .max_by_key(|f| f.suggested_keep)
                    {
                        for f in &g.files {
                            if selected.contains(&f.path) {
                                sources.insert(f.path.clone(), keep.path.clone());
                            }
                        }
                    }
                }
            }
            Some(ToolResult::Flat { items, .. }) => {
                for item in items {
                    if selected.contains(&item.path)
                        && let Some(name) = &item.suggested_name
                    {
                        names.insert(item.path.clone(), name.clone());
                    }
                }
            }
            _ => return,
        }
        let preset = self.preset.clone();
        let title = t(match op {
            Action::Hard => "btn.hardlink",
            Action::Soft => "btn.symlink",
            Action::Rename => "btn.rename",
            Action::Exif => "btn.exif",
            Action::Video => "tool.video_optimizer",
        });
        let detail = plan
            .paths
            .iter()
            .take(10)
            .map(|p| {
                format!(
                    "{}  {}",
                    p.display(),
                    names.get(p).cloned().unwrap_or_default()
                )
            })
            .collect::<Vec<_>>()
            .join("\n");
        let warning = if matches!(op, Action::Hard | Action::Soft) {
            "原文件会移至回收站，再创建链接。"
        } else {
            ""
        };
        if !operations::confirm(
            &title,
            &format!("{warning}\n{}\n{detail}", plan.paths.len()),
        ) {
            return;
        }
        let overwrite = matches!(op, Action::Exif) && preset.exif.overwrite
            || matches!(op, Action::Video) && preset.video_optimizer.overwrite;
        if overwrite && !operations::confirm(&t("opt.override_file"), &detail) {
            return;
        }
        let progress = self.begin_batch(plan.paths.len(), cx);
        self.run(cx, move || {
            let mut completed = vec![];
            let mut failed = vec![];
            for path in &plan.paths {
                if progress.stop.load(Ordering::Relaxed) {
                    break;
                }
                let result = (|| -> Result<()> {
                    match op {
                        Action::Hard | Action::Soft => {
                            let keep = sources
                                .get(path)
                                .ok_or_else(|| anyhow::anyhow!("未找到保留文件"))?;
                            ensure!(identical(path, keep)?, "内容不一致，跳过");
                            let paths = std::slice::from_ref(path);
                            let r = if matches!(op, Action::Hard) {
                                actions::replace_duplicates_with_hardlinks(keep, paths)
                            } else {
                                actions::replace_duplicates_with_symlinks(keep, paths)
                            };
                            if let Some((_, err)) = r.failed.into_iter().next() {
                                anyhow::bail!("{err}")
                            }
                        }
                        Action::Rename => {
                            let name = names
                                .get(path)
                                .ok_or_else(|| anyhow::anyhow!("无建议名称"))?;
                            let dest = std::path::Path::new(name);
                            ensure!(
                                crate::space_menu::valid_name(name)
                                    && dest.file_name() == Some(dest.as_os_str())
                                    && !path.with_file_name(name).exists(),
                                "名称无效或已存在"
                            );
                            actions::rename_to_suggested(path, name)?;
                        }
                        Action::Exif => {
                            if overwrite {
                                actions::strip_exif_inplace(path)?
                            } else {
                                actions::strip_exif_to_copy(path)?;
                            }
                        }
                        Action::Video => {
                            czkawka_bridge::optimize_video_file(path, &preset.video_optimizer)?;
                        }
                    }
                    Ok(())
                })();
                match result {
                    Ok(()) => completed.push(path.clone()),
                    Err(e) => failed.push(format!("{}   {e}", path.display())),
                }
                progress.count.fetch_add(1, Ordering::Relaxed);
            }
            let ok = completed.len();
            Ok(Outcome::Removed(
                format!(
                    "{title}   ✓ {ok}   × {}    {}    {}",
                    failed.len(),
                    progress.total - ok - failed.len(),
                    failed.first().cloned().unwrap_or_default()
                ),
                completed,
                failed,
            ))
        });
    }
}
