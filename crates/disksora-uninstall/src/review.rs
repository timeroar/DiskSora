//! 审核窗口只传选择序号。隔离前重新扫描，禁止把 UI 提供的路径当作删除目标。
#[cfg(any(windows, test))]
use crate::scan::covered_by;
use crate::scan::{Evidence, Target};
#[cfg(any(windows, test))]
use std::io;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    pub target: Target,
    pub owner: String,
    /// Stable translation key. Keep dynamic data separate from the evidence label.
    pub reason: &'static str,
    pub related: Option<String>,
    pub executable: bool,
    pub recommended: bool,
    pub documents: u32,
    pub size_kb: u64,
    pub traced: bool,
}

impl Target {
    pub fn location(&self) -> String {
        match self {
            Self::File { path } | Self::Dir { path } | Self::Task { path } => path.clone(),
            Self::RegKey { key } => key.clone(),
            Self::RegValue { key, name } => format!(r"{key} → {name}"),
            Self::Service { name } => format!("服务 · {name}"),
        }
    }
}

impl Evidence {
    pub fn reason(self) -> &'static str {
        match self {
            Self::InstallLocation => "reason.InstallLocation",
            Self::UninstallerFolder => "reason.UninstallerFolder",
            Self::ShortcutTarget => "reason.ShortcutTarget",
            Self::ScriptProgram => "reason.ScriptProgram",
            Self::MatchingUninstaller => "reason.MatchingUninstaller",
            Self::LocalUninstaller => "reason.LocalUninstaller",
            Self::ExactCommand => "reason.ExactCommand",
            Self::Shortcut => "reason.Shortcut",
            Self::NameMatch => "reason.NameMatch",
            Self::PublisherAndName => "reason.PublisherAndName",
            Self::UninstallEntry => "reason.UninstallEntry",
            Self::RunsFromFolder => "reason.RunsFromFolder",
            Self::InstallerRecord => "reason.InstallerRecord",
            Self::Traced => "reason.Traced",
        }
    }
}

#[cfg(any(windows, test))]
fn checked(before: &[Finding], selected: &[usize], fresh: &[Finding]) -> io::Result<Vec<Target>> {
    if selected.is_empty() {
        return Err(io::Error::other("请先选择要隔离的项目"));
    }
    let mut targets = Vec::new();
    for &i in selected {
        let item = before
            .get(i)
            .filter(|item| fresh.contains(item))
            .ok_or_else(|| io::Error::other("残留内容或归属已变化，请重新扫描并核对"))?;
        if !targets.iter().any(|t| covered_by(&item.target, t)) {
            targets.retain(|t| !covered_by(t, &item.target));
            targets.push(item.target.clone());
        }
    }
    Ok(targets)
}

#[cfg(windows)]
mod platform;
#[cfg(windows)]
pub use platform::*;

#[cfg(test)]
mod tests {
    use super::*;

    fn item(path: &str) -> Finding {
        Finding {
            target: Target::Dir {
                path: path.to_owned(),
            },
            owner: "应用".into(),
            reason: "reason.InstallLocation",
            related: None,
            executable: false,
            documents: 0,
            size_kb: 12,
            recommended: true,
            traced: false,
        }
    }

    #[test]
    fn a_changed_result_cannot_be_quarantined_by_a_stale_selection() {
        let before = [item(r"D:\App")];
        let mut after = before.clone();
        after[0].documents += 1;
        assert!(checked(&before, &[0], &after).is_err());
        assert!(checked(&before, &[0], &[]).is_err());
        assert!(checked(&before, &[1], &before).is_err());
        assert!(checked(&before, &[], &before).is_err());
    }

    #[test]
    fn only_reviewed_targets_and_no_duplicate_children() {
        let rows = [item(r"D:\App\bin"), item(r"D:\App"), item(r"D:\Other")];
        assert_eq!(
            checked(&rows, &[0], &rows).unwrap(),
            [rows[0].target.clone()]
        );
        for selection in [[0, 1], [1, 0]] {
            assert_eq!(
                checked(&rows, &selection, &rows).unwrap(),
                [rows[1].target.clone()]
            );
        }
    }
}
