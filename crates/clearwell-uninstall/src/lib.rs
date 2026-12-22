//! Clearwell 软件卸载。程序清单和扫描离线运行，联网仅由用户主动检查或安装更新、确认自定义 AI 分析触发。
pub const SUPPORTED: bool = cfg!(windows);
pub const UNSUPPORTED: &str = "仅 Windows 可用";
pub mod cmdline;
pub mod icons;
pub mod installer;
pub mod inventory;
#[cfg(windows)]
pub mod links;
pub mod msi;
pub mod names;
pub mod online;
#[cfg(windows)]
pub mod ops;
#[cfg(windows)]
pub mod orphans;
#[cfg(windows)]
pub mod paths;
#[cfg(windows)]
pub mod procs;
pub mod quarantine;
pub mod review;
pub mod safety;
pub mod scan;
pub mod shell;
#[cfg(windows)]
pub mod sources;
#[cfg(windows)]
pub mod startup;
#[cfg(windows)]
pub mod tasks;
#[cfg(all(windows, test))]
mod testutil;
pub mod trace;
pub mod traced;
#[cfg(windows)]
pub mod uninstall;
pub mod updates;
