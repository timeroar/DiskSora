use crate::{Entry, Page, page, t};
use disksora_uninstall::{
    inventory::App, ops::BatchInfo, review::Review, scan::Target, startup::Item, traced::Record,
    updates::Update,
};
use std::{
    io,
    sync::atomic::{AtomicBool, Ordering},
};
mod actions;
mod batch;
pub use batch::{OperationReport, Progress};
mod lists;
pub mod preferences;

struct Pending {
    apps: Vec<App>,
    new_count: usize,
    reliable: bool,
    custom_name: String,
    items: Vec<Target>,
}

#[derive(Default)]
pub struct Session {
    displayed: Option<Page>,
    apps: Vec<App>,
    startup: Vec<Item>,
    records: Vec<Record>,
    pending: Option<Pending>,
    batches: Vec<BatchInfo>,
    updates: Vec<Update>,
    update_icons: std::collections::HashMap<String, String>,
    update_status: Option<String>,
    review: Option<Review>,
    unfinished: Option<(Page, Vec<App>)>,
}

pub struct View {
    pub shortcut_review: bool,
    pub page: Page,
    pub rows: Vec<Entry>,
    pub status: String,
    pub empty: String,
    pub days: Option<u32>,
    pub custom_name: Option<String>,
}

pub enum PromptKind {
    Message,
    Confirm,
    ReviewShortcut { folder: Option<std::path::PathBuf> },
}

pub type Prompt = Box<dyn Fn(&str, &str, PromptKind) -> bool + Send>;

pub struct Request {
    pub prompt: Option<Prompt>,
    pub dialog: Box<dyn Fn(Vec<Entry>, String, bool) -> bool + Send>,
    pub page: Page,
    pub action: String,
    pub indices: Vec<usize>,
    pub quiet: bool,
    pub scan_after: bool,
    pub days: String,
    pub launch_path: String,
    pub manual: bool,
    pub main_index: Option<usize>,
    pub custom_name: String,
    pub startup_target: i32,
    pub startup_name: String,
    pub startup_args: String,
}

impl Request {
    fn confirm(&self, title: &str, text: &str) -> bool {
        match &self.prompt {
            Some(prompt) => prompt(title, text, PromptKind::Confirm),
            None => actions::confirm(title, text),
        }
    }

    fn message(&self, title: &str, text: &str) {
        if let Some(prompt) = &self.prompt {
            prompt(title, text, PromptKind::Message);
        } else {
            message(title, text);
        }
    }

    fn dialog(&self, rows: Vec<Entry>, text: String, confirming: bool) -> bool {
        !rows.is_empty() && (self.dialog)(rows, text, confirming)
    }
}
impl Session {
    /// A row number only has meaning in the view that produced it.
    pub fn run(&mut self, mut req: Request, cancel: &AtomicBool) -> io::Result<Option<View>> {
        // The legacy client's confirmation UI always says “uninstall”. Keep its update
        // prompt separate. The progress-aware desktop renders both prompts itself.
        if req.page.id == "updates" && matches!(req.action.as_str(), "refresh" | "upgrade") {
            req.dialog = Box::new(|rows, mut text, _| {
                let title = if rows.is_empty() {
                    t("updates.check")
                } else {
                    t("upgrade")
                };
                for row in rows {
                    text.push_str(&format!("\n{}  {}", row.title, row.meta));
                }
                actions::confirm(&title, &text)
            });
        }
        self.run_with_progress(req, cancel, &|_| {})
    }

    pub fn run_with_progress(
        &mut self,
        req: Request,
        cancel: &AtomicBool,
        notify: &dyn Fn(Progress),
    ) -> io::Result<Option<View>> {
        if self.pending.is_some()
            && (req.page.id != "associate"
                || !matches!(
                    req.action.as_str(),
                    "details" | "save-record" | "discard" | "load"
                ))
        {
            return Err(io::Error::other(t("trace.finish")));
        }
        if (!req.indices.is_empty() || req.main_index.is_some())
            && self.displayed != Some(req.page)
            && !matches!(req.action.as_str(), "load" | "refresh")
        {
            return Err(io::Error::other(t("changed")));
        }
        let view = self.execute(req, cancel, notify)?;
        if let Some(view) = &view {
            self.displayed = Some(view.page);
        }
        Ok(view)
    }

    pub fn has_updates_report(&self) -> bool {
        self.update_status.is_some()
    }
    pub fn has_review(&self) -> bool {
        self.review.is_some()
    }
}
fn message(title: &str, body: &str) {
    rfd::MessageDialog::new()
        .set_title(format!("DiskSora · {title}"))
        .set_description(body)
        .show();
}

#[cfg(test)]
mod tests;
