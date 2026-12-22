//! 图片缩略图（RGBA 原始字节，供界面显示）
use anyhow::Result;
use std::path::Path;

#[derive(Debug, Clone)]
pub struct ThumbRgba {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

pub fn load_thumb(path: &Path, max_side: u32) -> Result<ThumbRgba> {
    crate::cloud_file::require_local(path)?;
    let img = image::open(path)?;
    let img = img.thumbnail(max_side, max_side);
    let rgba = img.to_rgba8();
    Ok(ThumbRgba {
        width: rgba.width(),
        height: rgba.height(),
        rgba: rgba.into_raw(),
    })
}

pub fn is_image_path(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_ascii_lowercase())
            .as_deref(),
        Some("jpg" | "jpeg" | "png" | "gif" | "bmp" | "webp" | "tif" | "tiff")
    )
}
