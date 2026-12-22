use anyhow::Result;
use dupclean_engine::{
    CleanDestination, CleanPlan,
    actions::execute_clean,
    i18n::{self, t},
};
use std::{
    io,
    path::{Path, PathBuf},
};

#[cfg(windows)]
use crate::space_shell;
use crate::{
    Desktop, Outcome,
    ui::{Sheet, Target},
};
mod files;
#[cfg(windows)]
pub(crate) use files::send_copy;
pub fn valid_name(name: &str) -> bool {
    files::valid_name(name)
}
pub fn protected(path: &Path, refs: &[PathBuf]) -> bool {
    files::protected(path, refs)
}
pub fn archive_name(path: &Path, is_dir: bool) -> String {
    files::zip_name(path, is_dir)
}
impl Desktop {
    pub fn library(&mut self, shelf: bool, cx: &mut gpui_kit::Context<Self>) {
        match files::Saved::read(&self.config.config_dir()) {
            Ok(mut saved) => {
                self.sheet = Some(Sheet::Library(shelf, std::mem::take(saved.list(shelf))))
            }
            Err(e) => self.status = e.to_string(),
        }
        cx.notify()
    }
    pub fn save_location(
        &mut self,
        path: PathBuf,
        shelf: bool,
        remove: bool,
        cx: &mut gpui_kit::Context<Self>,
    ) {
        let dir = self.config.config_dir();
        match files::Saved::read(&dir).and_then(|mut saved| {
            if remove {
                saved.list(shelf).retain(|p| p != &path)
            } else {
                saved.add(path, shelf)
            }
            saved.write(&dir)
        }) {
            Ok(()) => self.library(shelf, cx),
            Err(e) => {
                self.status = e.to_string();
                cx.notify()
            }
        }
    }
    pub fn menu_locked(&self, path: &Path) -> bool {
        protected(path, &self.preset.reference)
            || self.preset.included.iter().any(|p| p.starts_with(path))
            || !self.preset.included.iter().any(|p| path.starts_with(p))
            || self
                .current()
                .and_then(|k| self.results.get(&k))
                .is_some_and(|r| r.partial)
    }
    pub fn context_action(
        &mut self,
        path: PathBuf,
        target: Target,
        key: &'static str,
        data: String,
        cx: &mut gpui_kit::Context<Self>,
    ) {
        use gpui_kit::ClipboardItem;
        if self.running() {
            return;
        }
        let parent = path.parent().unwrap_or(&path).to_owned();
        let dir = self.config.config_dir();
        let tool = self
            .current()
            .unwrap_or(dupclean_engine::ToolKind::DiskUsage);
        match key {
            "menu.add_shelf" | "menu.add_favorite" => {
                return self.save_location(path, key == "menu.add_shelf", false, cx);
            }
            "label.ctx_copy_full" | "label.ctx_copy_parent" | "label.ctx_copy_name" => {
                let value = match key {
                    "label.ctx_copy_parent" => parent.as_os_str(),
                    "label.ctx_copy_name" => path.file_name().unwrap_or_default(),
                    _ => path.as_os_str(),
                };
                let value = value.to_string_lossy().into_owned();
                self.status = i18n::tf("status.copied", &[("text", &value)]);
                cx.write_to_clipboard(ClipboardItem::new_string(value));
            }
            "label.ctx_exclude" => {
                if !self.preset.excluded.contains(&parent) {
                    self.preset.excluded.push(parent.clone())
                }
                self.status = parent.display().to_string()
            }
            "label.ctx_check_folder" | "label.ctx_remove_folder" | "label.ctx_remove" => {
                if let Some(r) = self.results.get_mut(&tool) {
                    if protected(&path, &self.preset.reference) {
                        self.status = t("status.ref_protected_remove");
                        cx.notify();
                        return;
                    }
                    let mut remove = std::collections::HashSet::new();
                    for i in 0..r.rows.len() {
                        if let Some(e) = r.entry(i)
                            && !e.reference
                            && (if key == "label.ctx_remove" {
                                e.path == path
                            } else {
                                e.path.parent() == Some(&parent)
                            })
                        {
                            if key == "label.ctx_check_folder" {
                                if !r.checked.contains(&i) {
                                    r.toggle(i)
                                }
                            } else {
                                remove.insert(e.path.to_owned());
                            }
                        }
                    }
                    if !remove.is_empty() {
                        r.remove(&remove);
                        self.filter()
                    }
                }
            }
            _ => {
                let mutation = matches!(
                    key,
                    "btn.rename" | "menu.move" | "menu.delete" | "btn.permanent" | "menu.cut"
                );
                if mutation
                    && (self.menu_locked(&path)
                        || target == Target::Group
                        || (target == Target::Result && key != "btn.rename"))
                {
                    self.status = t("space.open_blocked");
                    cx.notify();
                    return;
                }
                self.run(cx, move || {
                    let meta = files::check(&path)?;
                    if mutation
                        && target != Target::Result
                        && meta.is_dir() != (target == Target::Directory)
                    {
                        anyhow::bail!("{}", t("menu.changed"))
                    }
                    let mut changed = false;
                    let dest = match key {
                        "btn.rename" | "menu.move" => {
                            changed = true;
                            Some(files::relocate(&path, &data, key == "menu.move")?)
                        }
                        "menu.delete" | "btn.permanent" => {
                            files::delete(&path, key == "btn.permanent")?;
                            changed = true;
                            None
                        }
                        "menu.zip" => Some(files::archive(&path)?),
                        "label.ctx_open" | "label.ctx_open_parent" => {
                            files::check(&parent)?;
                            open::that(parent)?;
                            None
                        }
                        #[cfg(windows)]
                        "menu.cut" | "menu.copy" => {
                            space_shell::file_clipboard(&path, key == "menu.cut")?;
                            None
                        }
                        #[cfg(windows)]
                        "space.properties" | "space.open_with" | "menu.reveal" | "space.open" => {
                            space_shell::dialog(
                                match key {
                                    "space.properties" => "properties",
                                    "space.open_with" => "open-with",
                                    "menu.reveal" => "reveal",
                                    _ => "open",
                                },
                                &path,
                            )?;
                            None
                        }
                        #[cfg(not(windows))]
                        "space.open" => {
                            open::that(&path)?;
                            None
                        }
                        _ => anyhow::bail!("{}", t("menu.invalid")),
                    };
                    let mut message = dest
                        .as_ref()
                        .map(|p| p.display().to_string())
                        .unwrap_or_else(|| {
                            t(match key {
                                "menu.cut" => "menu.cut_ready",
                                "menu.copy" => "menu.copy_ready",
                                _ => "menu.done",
                            })
                        });
                    if changed {
                        if let Err(err) = files::Saved::read(&dir).and_then(|mut s| {
                            if s.update(&path, dest.as_deref()) {
                                s.write(&dir)
                            } else {
                                Ok(())
                            }
                        }) {
                            message = format!("{} {err}", t("menu.list_error"))
                        }
                        Ok(Outcome::Removed(message, vec![path], vec![]))
                    } else if key == "menu.zip" {
                        Ok(Outcome::Archive(message))
                    } else {
                        Ok(Outcome::Info(message))
                    }
                });
                return;
            }
        }
        cx.notify()
    }
}
