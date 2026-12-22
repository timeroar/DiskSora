pub mod common;

/// 本产品补丁：协作暂停（见 common::progress_stop_handler）
pub use common::progress_stop_handler::{check_stop_with_pause, external_pause, set_external_pause};
pub mod helpers;
pub mod localizer_core;
pub mod tools;

pub mod re_exported {
    pub use fast_image_resize::FilterType as FirFilterType;
    pub use image_hasher::{FilterType, HashAlg};
}

pub const CZKAWKA_VERSION: &str = env!("CARGO_PKG_VERSION");
pub const TOOLS_NUMBER: usize = 14;
