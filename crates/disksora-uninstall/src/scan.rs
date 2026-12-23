//! Finds what a program left behind. Every finding is backed by evidence that ties it to
//! this one program, and has already passed the `safety` checks.

use crate::safety::{norm, within};
use serde::{Deserialize, Serialize};
use std::path::Path;

#[cfg(windows)]
mod platform;
#[cfg(all(windows, test))]
use crate::inventory::App;
#[cfg(windows)]
pub use platform::*;
#[cfg(all(windows, test))]
mod tests;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Target {
    Dir {
        path: String,
    },
    File {
        path: String,
    },
    /// `HKLM\...` or `HKCU\...`, 64-bit view, `WOW6432Node` spelled out.
    RegKey {
        key: String,
    },
    RegValue {
        key: String,
        name: String,
    },
    Service {
        name: String,
    },
    /// Scheduled task path as Task Scheduler reports it, e.g. `\Vendor\Name`.
    Task {
        path: String,
    },
}

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Evidence {
    ShortcutTarget,
    ScriptProgram,
    MatchingUninstaller,
    LocalUninstaller,
    ExactCommand,
    /// The folder the installer registered as the program's location.
    InstallLocation,
    /// The folder holding the program's uninstaller.
    UninstallerFolder,
    /// A shortcut pointing into the program's folder, or a Start Menu folder holding only those.
    Shortcut,
    /// Named exactly like the program.
    NameMatch,
    /// Named like the program, inside a folder or key named like its publisher.
    PublisherAndName,
    /// The program's own entry in the installed-programs list.
    UninstallEntry,
    /// An App Paths entry, autostart entry or service that runs a file from the program's folder.
    RunsFromFolder,
    /// Windows Installer bookkeeping for this exact product code.
    InstallerRecord,
    /// Recorded by the install tracer while the program was being installed.
    Traced,
}

#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
pub struct Leftover {
    pub target: Target,
    pub evidence: Evidence,
    /// Selected by default. `false` when the evidence leaves room for doubt.
    pub certain: bool,
    pub size_kb: u64,
    /// Files inside that look like the user's own work. Any at all and the item is not
    /// selected by default, whatever the evidence.
    pub documents: u32,
}

impl Evidence {
    pub fn select_by_default(self, certain: bool, documents: u32) -> bool {
        certain && documents == 0 && self != Self::NameMatch
    }
}

/// Is `inner` the same item as `outer`, or inside the folder or key `outer` names?
pub fn covered_by(inner: &Target, outer: &Target) -> bool {
    match (inner, outer) {
        (
            Target::Dir { path: i } | Target::File { path: i },
            Target::Dir { path: o } | Target::File { path: o },
        ) => norm(Path::new(i))
            .zip(norm(Path::new(o)))
            .is_some_and(|(i, o)| within(&i, &o)),
        (
            Target::RegKey { key: i } | Target::RegValue { key: i, .. },
            Target::RegKey { key: o },
        ) => {
            let (i, o) = (i.to_lowercase(), o.to_lowercase());
            i == o
                || i.strip_prefix(&o)
                    .is_some_and(|rest| rest.starts_with('\\'))
        }
        _ => inner == outer,
    }
}

#[test]
fn weak_matches_and_user_files_require_review() {
    assert!(!Evidence::NameMatch.select_by_default(true, 0));
    assert!(!Evidence::InstallLocation.select_by_default(true, 1));
    assert!(!Evidence::UninstallerFolder.select_by_default(false, 0));
    assert!(Evidence::Traced.select_by_default(true, 0));
}
