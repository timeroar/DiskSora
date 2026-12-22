//! Installed programs, read from the Uninstall registry keys and the current user's AppX packages.

use serde::{Deserialize, Serialize};
#[derive(Serialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "lowercase")]
pub enum Category {
    #[default]
    Apps,
    System,
    Hidden,
    Store,
    /// Installed by a package manager (Scoop, Chocolatey).
    Packages,
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    /// The Windows installed-programs list.
    #[default]
    Registry,
    Store,
    Steam,
    Scoop,
    Chocolatey,
    /// Also listed by the Windows installed-programs list; WinGet is only the one that updates it.
    Winget,
    Npm,
    Pip,
    Cargo,
    Dotnet,
    Vcpkg,
}

#[derive(Serialize, Clone, Debug, Default)]
pub struct App {
    /// Stable across runs: `HKLM:64:<key>`, `HKCU:32:<key>`, `APPX:<package full name>`,
    /// `STEAM:<app id>`, `SCOOP:<name>` or `CHOCO:<package id>`.
    pub id: String,
    pub source: Source,
    pub name: String,
    pub version: String,
    pub publisher: String,
    pub category: Category,
    /// Id of the program this entry is an update of.
    pub parent: Option<String>,
    /// `YYYY-MM-DD`.
    pub install_date: Option<String>,
    pub size_kb: Option<u64>,
    pub install_location: String,
    pub uninstall_string: String,
    pub quiet_uninstall_string: String,
    pub modify_path: String,
    pub icon: String,
    pub url: String,
    pub reg_path: String,
    pub is_msi: bool,
    pub is_32bit: bool,
    /// An install recording exists for this program. Set by the caller from `traced::list`.
    pub traced: bool,
    /// A newer version the package manager offers. Set by the caller from `updates::attach`.
    pub update: Option<String>,
    /// The entry points at an uninstaller and folder that are both gone: a stale list entry.
    pub broken: bool,
}

#[derive(Serialize, Default)]
pub struct Inventory {
    pub apps: Vec<App>,
    /// Sources that could not be read; the list is still usable without them.
    pub warnings: Vec<String>,
}

impl Inventory {
    /// A missing program could own a proposed leftover. A partial inventory is
    /// useful for display, but never enough to authorize a move or deletion.
    pub fn require_complete(&self) -> std::io::Result<()> {
        if self.warnings.is_empty() {
            return Ok(());
        }
        Err(std::io::Error::other(format!(
            "程序清单不完整，无法确认归属，已停止操作。\n{}",
            self.warnings.join("\n")
        )))
    }
}

#[test]
fn inventory_warnings_prevent_cleanup() {
    let mut inv = Inventory::default();
    assert!(inv.require_complete().is_ok());
    inv.warnings.push("AppX".into());
    assert!(inv.require_complete().is_err());
}

#[cfg(windows)]
mod platform;
#[cfg(windows)]
pub use platform::*;

#[cfg(not(windows))]
pub fn list() -> Inventory {
    Inventory {
        apps: Vec::new(),
        warnings: vec![crate::UNSUPPORTED.into()],
    }
}
