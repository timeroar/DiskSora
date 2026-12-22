use super::*;
use disksora_engine::thumb;
use std::{path::Path, sync::Arc};

fn is_video_path(path: &Path) -> bool {
    matches!(
        path.extension()
            .and_then(|e| e.to_str())
            .map(|s| s.to_ascii_lowercase())
            .as_deref(),
        Some(
            "mp4"
                | "m4v"
                | "mov"
                | "mkv"
                | "avi"
                | "webm"
                | "wmv"
                | "flv"
                | "mpg"
                | "mpeg"
                | "ts"
                | "m2ts"
                | "3gp"
                | "ogv"
        )
    )
}

/// 用本机 ffmpeg 抽一帧做预览缩略图。失败返回 None，不阻塞调用方以外的界面逻辑。
fn load_video_frame(path: &Path, max: u32) -> Option<disksora_engine::thumb::ThumbRgba> {
    disksora_engine::cloud_file::require_local(path).ok()?;
    let scale = format!("scale={max}:{max}:force_original_aspect_ratio=decrease");
    let output = std::process::Command::new(
        disksora_engine::external_tools::locate(
            disksora_engine::external_tools::ExternalTool::Ffmpeg,
        )
        .0?
        .join(disksora_engine::external_tools::exe_name("ffmpeg")),
    )
    .args([
        "-nostdin",
        "-v",
        "error",
        "-protocol_whitelist",
        "file,pipe",
        "-ss",
        "0.4",
        "-i",
    ])
    .arg(path)
    .args([
        "-frames:v",
        "1",
        "-vf",
        &scale,
        "-f",
        "image2pipe",
        "-vcodec",
        "png",
        "-",
    ])
    .stdout(std::process::Stdio::piped())
    .stderr(std::process::Stdio::null())
    .output()
    .ok()?;
    if !output.status.success() || output.stdout.is_empty() {
        return None;
    }
    let img = image::load_from_memory(&output.stdout).ok()?;
    let rgba = img.to_rgba8();
    Some(disksora_engine::thumb::ThumbRgba {
        width: rgba.width(),
        height: rgba.height(),
        rgba: rgba.into_raw(),
    })
}

pub fn render(w: u32, h: u32, mut rgba: Vec<u8>) -> Option<Arc<RenderImage>> {
    for p in rgba.chunks_exact_mut(4) {
        p.swap(0, 2)
    }
    image::RgbaImage::from_raw(w, h, rgba)
        .map(|img| Arc::new(RenderImage::new(vec![image::Frame::new(img)])))
}
pub fn supported(path: &Path) -> bool {
    thumb::is_image_path(path) || is_video_path(path)
}
pub struct Preview {
    pub path: PathBuf,
    pub image: Option<Arc<RenderImage>>,
}
fn load(path: PathBuf) -> Preview {
    let thumb = if is_video_path(&path) {
        load_video_frame(&path, 1080)
    } else {
        thumb::load_thumb(&path, 1080).ok()
    };
    Preview {
        path,
        image: thumb.and_then(|t| render(t.width, t.height, t.rgba)),
    }
}
impl Desktop {
    pub fn previews(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        if paths.is_empty() {
            self.status = i18n::t("label.no_preview");
            cx.notify();
            return;
        }
        let token = Arc::new(());
        self.sheet = Some(ui::Sheet::Preview(token.clone(), vec![]));
        let work = cx
            .background_executor()
            .spawn(async move { paths.into_iter().take(2).map(load).collect::<Vec<_>>() });
        cx.spawn(async move |weak, cx| {
            let data = work.await;
            let _ = weak.update(cx, |this, cx| {
                if let Some(ui::Sheet::Preview(id, preview)) = &mut this.sheet
                    && Arc::ptr_eq(&token, id)
                {
                    *preview = data;
                    cx.notify()
                }
            });
        })
        .detach();
        cx.notify()
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn local_thumbnail_and_missing_input() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("图像.png");
        image::RgbImage::new(12, 9).save(&file).unwrap();
        assert!(super::load(file).image.is_some());
        assert!(super::load(dir.path().join("gone.png")).image.is_none());
    }
}
