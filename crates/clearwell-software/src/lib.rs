//! Shared software inventory, selection and Windows actions for both desktop frontends.
use clearwell_uninstall::inventory::Category;
use dupclean_engine::i18n;

pub fn t(key: &str) -> String {
    i18n::t(&format!("software.{key}"))
}

#[cfg(any(windows, test))]
// Format the template only. Registry values and filenames may contain literal braces.
fn interpolate(template: &str, args: &[&dyn std::fmt::Display]) -> String {
    let mut parts = template.split("{}");
    let mut text = parts.next().unwrap_or_default().to_owned();
    for (part, arg) in parts.zip(args) {
        use std::fmt::Write;
        let _ = write!(text, "{arg}{part}");
    }
    text
}

#[cfg(windows)]
macro_rules! msg {
    ($key:expr, $($arg:expr),+ $(,)?) => {
        crate::interpolate(&crate::t($key), &[$(&$arg),+])
    };
}

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::{OperationReport, Progress, Request, Session, View, preferences};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Page {
    pub id: &'static str,
    pub category: Option<Category>,
}

pub fn page(id: &str) -> Option<Page> {
    let (id, category) = match id {
        "apps" => ("apps", Some(Category::Apps)),
        "system" => ("system", Some(Category::System)),
        "hidden" => ("hidden", Some(Category::Hidden)),
        "store" => ("store", Some(Category::Store)),
        "packages" => ("packages", Some(Category::Packages)),
        "recent" => ("recent", None),
        "updates" => ("updates", None),
        "startup" => ("startup", None),
        "leftovers" => ("leftovers", None),
        "trace" => ("trace", None),
        "quarantine" => ("quarantine", None),
        "associate" => ("associate", None),
        _ => return None,
    };
    Some(Page { id, category })
}

impl Page {
    pub fn label(self, suffix: &str) -> String {
        t(&format!("{}.{}", self.id, suffix))
    }

    pub fn program(self) -> bool {
        self.category.is_some() || self.id == "recent"
    }

    fn includes(
        self,
        app: &clearwell_uninstall::inventory::App,
        cutoff: &str,
        today: &str,
    ) -> bool {
        if self.id == "recent" {
            app.category != Category::Hidden
                && app
                    .install_date
                    .as_deref()
                    .is_some_and(|d| d >= cutoff && d <= today)
        } else {
            self.category == Some(app.category)
        }
    }
}

#[derive(Default)]
pub struct Selection {
    pub visible: Vec<usize>,
    pub marked: std::collections::BTreeSet<usize>,
}

impl Selection {
    /// Associations may span searches. All other actions are scoped to the visible rows.
    pub fn search(&mut self, page: Page, text: &str, entries: &[Entry]) {
        let links = (page.id == "associate").then(|| std::mem::take(&mut self.marked));
        self.filter(text, entries);
        if let Some(links) = links {
            self.marked = links;
        }
    }

    pub fn filter(&mut self, text: &str, entries: &[Entry]) {
        let needle = text.trim().to_lowercase();
        self.visible = entries
            .iter()
            .enumerate()
            .filter(|(_, row)| {
                needle.is_empty()
                    || [&row.title, &row.subtitle, &row.tag, &row.meta]
                        .iter()
                        .any(|s| s.to_lowercase().contains(&needle))
            })
            .map(|(index, _)| index)
            .collect();
        self.marked
            .retain(|i| self.visible.binary_search(i).is_ok());
    }

    pub fn select(&mut self, entries: &[Entry], suggested_only: bool) {
        self.marked = self
            .visible
            .iter()
            .copied()
            .filter(|&i| !suggested_only || entries[i].suggested)
            .collect();
    }

    pub fn toggle(&mut self, index: i32) -> Option<usize> {
        let &id = self.visible.get(usize::try_from(index).ok()?)?;
        if !self.marked.remove(&id) {
            self.marked.insert(id);
        }
        Some(id)
    }
}

#[derive(Default, Clone)]
pub struct Entry {
    pub icon_key: String,
    pub title: String,
    pub subtitle: String,
    pub tag: String,
    pub meta: String,
    pub suggested: bool,
    pub caution: bool,
    pub can_toggle: bool,
    pub can_remove: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use clearwell_uninstall::inventory::App;

    #[test]
    fn arguments_cannot_change_the_template() {
        assert_eq!(interpolate("{} {}!", &[&"{}", &"two"]), "{} two!");
    }

    #[test]
    fn navigation_is_distinct_from_scanner_and_recent_excludes_hidden_apps() {
        for id in [
            "apps",
            "system",
            "hidden",
            "store",
            "packages",
            "recent",
            "updates",
            "startup",
            "leftovers",
            "trace",
            "quarantine",
        ] {
            assert_eq!(page(id).unwrap().id, id);
        }
        assert!(page("duplicates").is_none());
        let mut app = App {
            install_date: Some("2026-12-14".into()),
            ..Default::default()
        };
        let recent = page("recent").unwrap();
        assert!(recent.includes(&app, "2026-12-14", "2026-12-21"));
        app.category = Category::Hidden;
        assert!(!recent.includes(&app, "2026-12-14", "2026-12-21"));
        assert!(page("hidden").unwrap().includes(&app, "", ""));
        app.category = Category::Store;
        app.install_date = None;
        assert!(!recent.includes(&app, "2026-12-14", "2026-12-21"));
    }

    #[test]
    fn filtering_loses_hidden_selections_and_clicks_use_original_indices() {
        let rows = [
            Entry {
                title: "Alpha".into(),
                suggested: true,
                ..Default::default()
            },
            Entry {
                title: "Beta".into(),
                ..Default::default()
            },
        ];
        let mut selection = Selection::default();
        selection.filter("", &rows);
        selection.select(&rows, true);
        assert_eq!(selection.marked, [0].into());
        selection.filter("BETA", &rows);
        assert!(selection.marked.is_empty());
        assert_eq!(selection.toggle(0), Some(1));
        assert_eq!(selection.toggle(-1), None);
        assert_eq!(selection.toggle(1), None);
        selection.filter("", &rows);
        assert_eq!(selection.marked, [1].into());
    }
}
