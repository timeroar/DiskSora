//! Clearwell — 引擎层
//!
//! - 自研算法：重复判定、硬链接占用、可释放空间、目录合计、空文件策略、取消标记
//! - 依赖 MIT `czkawka_core` 12.0.2 对齐媒体/修复类工具
//! - 不包含任何 GPL-3.0 Krokiet 界面代码

pub mod actions;
pub mod app_update;
pub mod cache;
pub use czkawka_core::common::cloud_file;
pub mod config;
pub mod export;
pub mod external_tools;
pub mod hardlink;
pub mod i18n;
pub mod model;
pub mod live_publish;
pub mod progress;
pub mod reclaim;
pub mod scan;
pub mod selection;
pub mod snapshot;
pub mod thumb;
pub mod tools;
pub mod util;
pub mod mft;

pub use model::*;
pub use progress::{ProgressEvent, ScanControl, ScanErrorLog, ScanState};
pub use scan::{ScanRequest, ScanRunner, ToolKind};

pub const PRODUCT_NAME: &str = "Clearwell";
pub const PRODUCT_NAME_EN: &str = "Clearwell";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub fn product_info() -> String {
    format!(
        "{PRODUCT_NAME} {VERSION} · {} · {}",
        env!("CARGO_PKG_AUTHORS"),
        env!("CARGO_PKG_LICENSE")
    )
}

/// 初始化 czkawka_core 配置/缓存目录（使用本产品独立名称，避免污染 Krokiet）。
pub fn init_czkawka_paths() {
    // 只能设置一次；重复调用（如并行测试）不应 panic
    static INIT: std::sync::Once = std::sync::Once::new();
    INIT.call_once(|| {
        let _ = czkawka_core::common::config_cache_path::set_config_cache_path("dupclean-cache", "dupclean-config");
        // 由同一解析器设置用户配置、按需下载和本机安装的优先级。
        tools::czkawka_bridge::ensure_ffmpeg_on_path();
    });
}

/// 桥接暂停补丁（MIT czkawka_core 本地修改）
pub use czkawka_core::{check_stop_with_pause, external_pause, set_external_pause};

pub use czkawka_core::common::config_cache_path::set_cache_override;
