//! What a traced installation left on the machine, and the per-program records of it.

#[cfg(windows)]
mod platform;
#[cfg(any(windows, test))]
use crate::safety::{self, norm, within};
use crate::scan::Target;
#[cfg(any(windows, test))]
use crate::trace::{Change, Event};
#[cfg(windows)]
pub use platform::*;
use serde::{Deserialize, Serialize};
#[cfg(any(windows, test))]
use std::{collections::BTreeMap, path::Path};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Record {
    /// The installed program this recording belongs to (an inventory id), or `TRACE:<name>`
    /// for an installation that registered no uninstall entry.
    pub app_id: String,
    pub name: String,
    pub created: u64,
    pub items: Vec<Target>,
    /// Other programs the same installation registered; removed together on request.
    #[serde(default)]
    pub dependents: Vec<String>,
}

impl Record {
    /// IDs come from the captured inventory, never from editable text.
    pub fn associate(
        main: Option<&crate::inventory::App>,
        custom_name: &str,
        related: &[&crate::inventory::App],
        created: u64,
        items: Vec<Target>,
    ) -> Option<Self> {
        let (app_id, name) = match main {
            Some(app) => (app.id.clone(), app.name.clone()),
            None => {
                let name = custom_name.trim();
                if name.is_empty()
                    || name.chars().any(char::is_control)
                    || name.contains(['\\', '/', ':', '*', '?', '"', '<', '>', '|'])
                {
                    return None;
                }
                // Do not put a potentially long, user-editable name in the file name.
                (
                    format!("TRACE:{created}-{}", std::process::id()),
                    name.to_owned(),
                )
            }
        };
        let mut dependents = Vec::new();
        for app in related {
            if app.id != app_id && !dependents.contains(&app.id) {
                dependents.push(app.id.clone());
            }
        }
        Some(Self {
            app_id,
            name,
            created,
            items,
            dependents,
        })
    }

    pub fn merge(&mut self, items: Vec<Target>) {
        for item in items {
            if !self.items.contains(&item) {
                self.items.push(item);
            }
        }
    }

    pub fn has_installed_dependent(&self, installed: &[crate::inventory::App]) -> bool {
        installed
            .iter()
            .any(|app| self.dependents.contains(&app.id))
    }
}

#[cfg(any(windows, test))]
fn key_within(inner: &str, outer: &str) -> bool {
    let (inner, outer) = (inner.to_lowercase(), outer.to_lowercase());
    inner == outer
        || inner
            .strip_prefix(&outer)
            .is_some_and(|rest| rest.starts_with('\\'))
}

/// The net result of a recording: what was created and is still there, outermost items only.
/// `exists` hooks let tests run without touching the machine.
#[cfg(any(windows, test))]
fn reduce_with(
    events: &[Event],
    path_exists: impl Fn(&str) -> bool,
    key_there: impl Fn(&str) -> bool,
    value_there: impl Fn(&str, &str) -> bool,
) -> Vec<Target> {
    // Keyed by normalised path / lower-cased key so that case differences collapse.
    let mut paths: BTreeMap<String, (String, bool)> = BTreeMap::new();
    let mut keys: BTreeMap<String, String> = BTreeMap::new();
    let mut values: BTreeMap<(String, String), (String, String)> = BTreeMap::new();

    for event in events {
        match &event.change {
            Change::Created { path, dir } => {
                if let Some(n) = norm(Path::new(path)) {
                    paths.insert(n, (path.clone(), *dir));
                }
            }
            // An installer typically writes a temporary file and renames it into place.
            Change::Renamed { from, to } => {
                let (Some(from_n), Some(to_n)) = (norm(Path::new(from)), norm(Path::new(to)))
                else {
                    continue;
                };
                let moved: Vec<String> = paths
                    .keys()
                    .filter(|p| within(p, &from_n))
                    .cloned()
                    .collect();
                for old in moved {
                    let Some((original, dir)) = paths.remove(&old) else {
                        continue;
                    };
                    let Some(tail) = original.get(from.len()..) else {
                        continue;
                    };
                    paths.insert(
                        format!("{to_n}{}", &old[from_n.len()..]),
                        (format!("{to}{tail}"), dir),
                    );
                }
            }
            Change::Deleted { path } => {
                if let Some(n) = norm(Path::new(path)) {
                    paths.retain(|p, _| !within(p, &n));
                }
            }
            Change::KeyCreated { key } => {
                keys.insert(key.to_lowercase(), key.clone());
            }
            Change::KeyDeleted { key } => {
                keys.retain(|_, k| !key_within(k, key));
                values.retain(|_, (k, _)| !key_within(k, key));
            }
            Change::ValueSet { key, name } => {
                values.insert(
                    (key.to_lowercase(), name.to_lowercase()),
                    (key.clone(), name.clone()),
                );
            }
            Change::ValueDeleted { key, name } => {
                values.remove(&(key.to_lowercase(), name.to_lowercase()));
            }
            Change::ProcessStarted { .. } | Change::ProcessExited => {}
        }
    }

    let mut out = Vec::new();
    let created_dirs: Vec<&String> = paths
        .iter()
        .filter(|(_, (_, dir))| *dir)
        .map(|(n, _)| n)
        .collect();
    for (n, (path, dir)) in &paths {
        // Whatever lies inside a folder the installation created goes with that folder.
        let nested = created_dirs.iter().any(|d| *d != n && within(n, d));
        if !nested && path_exists(path) {
            out.push(if *dir {
                Target::Dir { path: path.clone() }
            } else {
                Target::File { path: path.clone() }
            });
        }
    }
    for key in keys.values() {
        let nested = keys
            .values()
            .any(|other| other != key && key_within(key, other));
        if !nested && key_there(key) {
            out.push(Target::RegKey { key: key.clone() });
        }
    }
    for (key, name) in values.values() {
        // A value written into a key that already existed may have replaced an earlier one,
        // and the tracer does not know. Only autostart entries, which Clearwell may remove anyway, are kept.
        let in_created_key = keys.values().any(|k| key_within(key, k));
        if !in_created_key && safety::check_value(key).is_ok() && value_there(key, name) {
            out.push(Target::RegValue {
                key: key.clone(),
                name: name.clone(),
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn event(change: Change) -> Event {
        Event { pid: 1, change }
    }
    fn created(path: &str, dir: bool) -> Event {
        event(Change::Created {
            path: path.into(),
            dir,
        })
    }
    fn key(k: &str) -> Event {
        event(Change::KeyCreated { key: k.into() })
    }
    fn all(events: &[Event]) -> Vec<Target> {
        reduce_with(events, |_| true, |_| true, |_, _| true)
    }
    fn dir(p: &str) -> Target {
        Target::Dir { path: p.into() }
    }
    fn file(p: &str) -> Target {
        Target::File { path: p.into() }
    }

    #[test]
    fn contents_of_a_created_folder_collapse_into_it() {
        let got = all(&[
            created(r"C:\Program Files\App", true),
            created(r"C:\Program Files\App\app.exe", false),
            created(r"C:\Program Files\App\Lang", true),
            created(r"C:\Program Files\App\Lang\en.txt", false),
            created(
                r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\App.lnk",
                false,
            ),
        ]);
        assert_eq!(
            got,
            [
                dir(r"C:\Program Files\App"),
                file(r"C:\ProgramData\Microsoft\Windows\Start Menu\Programs\App.lnk")
            ]
        );
    }

    #[test]
    fn temporary_files_and_renames_are_followed() {
        let got = all(&[
            created(r"C:\Users\me\AppData\Local\Temp\setup.tmp", false),
            event(Change::Deleted {
                path: r"C:\Users\me\AppData\Local\Temp\setup.tmp".into(),
            }),
            created(r"C:\Windows\System32\drv.sys.new", false),
            event(Change::Renamed {
                from: r"C:\Windows\System32\drv.sys.new".into(),
                to: r"C:\Windows\System32\drv.sys".into(),
            }),
            created(r"C:\Stage", true),
            created(r"C:\Stage\a.dll", false),
            event(Change::Renamed {
                from: r"C:\Stage".into(),
                to: r"C:\Apps\Final".into(),
            }),
            // A file that existed before and is merely renamed is not the installation's.
            event(Change::Renamed {
                from: r"C:\Existing\old.ini".into(),
                to: r"C:\Existing\old.bak".into(),
            }),
        ]);
        assert_eq!(
            got,
            [dir(r"C:\Apps\Final"), file(r"C:\Windows\System32\drv.sys")]
        );
    }

    #[test]
    fn only_what_still_exists_is_kept() {
        let events = [
            created(r"C:\Apps\Gone", true),
            created(r"C:\Apps\Here", true),
            key(r"HKLM\SOFTWARE\Gone"),
            key(r"HKLM\SOFTWARE\Here"),
        ];
        let got = reduce_with(
            &events,
            |p| p.ends_with("Here"),
            |k| k.ends_with("Here"),
            |_, _| true,
        );
        assert_eq!(
            got,
            [
                dir(r"C:\Apps\Here"),
                Target::RegKey {
                    key: r"HKLM\SOFTWARE\Here".into()
                }
            ]
        );
    }

    #[test]
    fn registry_keys_and_values() {
        let run = r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Run";
        let got = all(&[
            key(r"HKLM\SOFTWARE\Vendor"),
            key(r"HKLM\SOFTWARE\Vendor\App"),
            event(Change::ValueSet {
                key: r"HKLM\SOFTWARE\Vendor\App".into(),
                name: "Path".into(),
            }),
            key(r"HKLM\SOFTWARE\Classes\CLSID\{A}"),
            key(r"HKLM\SOFTWARE\Temp"),
            event(Change::KeyDeleted {
                key: r"HKLM\SOFTWARE\Temp".into(),
            }),
            event(Change::ValueSet {
                key: run.into(),
                name: "App".into(),
            }),
            // Written into a key that existed before: may have replaced something, so it is left alone.
            event(Change::ValueSet {
                key: r"HKLM\SOFTWARE\Classes\.txt".into(),
                name: "".into(),
            }),
            event(Change::ValueSet {
                key: run.into(),
                name: "Once".into(),
            }),
            event(Change::ValueDeleted {
                key: run.into(),
                name: "once".into(),
            }),
        ]);
        assert_eq!(
            got,
            [
                Target::RegKey {
                    key: r"HKLM\SOFTWARE\Classes\CLSID\{A}".into()
                },
                Target::RegKey {
                    key: r"HKLM\SOFTWARE\Vendor".into()
                },
                Target::RegValue {
                    key: run.into(),
                    name: "App".into()
                },
            ]
        );
    }
}

#[test]
fn association_and_append_keep_identity_and_unique_links() {
    use crate::inventory::App;
    let [a, b, c] = ["a", "b", "c"].map(|id| App {
        id: id.into(),
        name: id.to_uppercase(),
        ..Default::default()
    });
    let file = |p: &str| Target::File { path: p.into() };
    let mut record =
        Record::associate(Some(&a), "", &[&b, &a, &c, &b], 1, vec![file("x")]).unwrap();
    record.merge(vec![file("x"), file("y"), file("y")]);
    assert_eq!(record.app_id, "a");
    assert_eq!(record.created, 1);
    assert_eq!(record.items, [file("x"), file("y")]);
    assert_eq!(record.dependents, ["b", "c"]);
    assert!(record.has_installed_dependent(&[c]));
    assert!(!record.has_installed_dependent(&[a]));
    assert!(Record::associate(None, "   ", &[], 1, vec![]).is_none());
    let independent = Record::associate(None, " Demo ", &[], 2, vec![file("a")]).unwrap();
    assert!(independent.app_id.starts_with("TRACE:"));
    assert_eq!(independent.name, "Demo");
    let legacy: Record =
        serde_json::from_str(r#"{"name":"A","app_id":"a","created":0,"items":[]}"#).unwrap();
    assert!(legacy.dependents.is_empty());
}
