use crate::model::{CleanDestination, CleanPlan};
use anyhow::{bail, Result};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Default)]
pub struct ActionReport {
    pub ok: Vec<PathBuf>,
    pub failed: Vec<(PathBuf, String)>,
    /// 成功后的新路径（移动/复制/重命名）；删除/回收站通常为空。
    pub new_paths: Vec<(PathBuf, PathBuf)>,
}

fn conflict_free_target(target: PathBuf) -> PathBuf {
    if !target.exists() {
        return target;
    }
    let parent = target.parent().unwrap_or_else(|| Path::new("."));
    let stem = target
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("file");
    let ext = target.extension().and_then(|s| s.to_str()).unwrap_or("");
    for index in 1u64.. {
        let name = if ext.is_empty() {
            format!("{stem}_{index}")
        } else {
            format!("{stem}_{index}.{ext}")
        };
        let candidate = parent.join(name);
        if !candidate.exists() {
            return candidate;
        }
    }
    unreachable!()
}

fn plan_relative_name(plan: &CleanPlan, src: &Path) -> PathBuf {
    if plan.preserve_structure {
        if let Some(base) = plan.structure_base.as_ref() {
            if let Ok(rel) = src.strip_prefix(base) {
                if !rel.as_os_str().is_empty() {
                    return rel.to_path_buf();
                }
            }
        }
        // 无 base 时尽量保留直接父目录名，避免多文件扁平撞名
        if let (Some(parent), Some(name)) = (src.parent(), src.file_name()) {
            if let Some(pname) = parent.file_name() {
                return PathBuf::from(pname).join(name);
            }
        }
    }
    PathBuf::from(src.file_name().unwrap_or_default())
}

fn ensure_parent(path: &Path) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    Ok(())
}

/// 清理：默认回收站。回收站失败不自动改永久删除。
pub fn execute_clean(plan: &CleanPlan) -> Result<ActionReport> {
    let mut ok = Vec::new();
    let mut failed = Vec::new();
    let mut new_paths = Vec::new();
    match &plan.destination {
        CleanDestination::RecycleBin => {
            for p in &plan.paths {
                match trash::delete(p) {
                    Ok(()) => ok.push(p.clone()),
                    Err(e) => failed.push((
                        p.clone(),
                        format!("回收站失败（未改永久删除）: {e}"),
                    )),
                }
            }
        }
        CleanDestination::Move(dest_root) => {
            if dest_root.as_os_str().is_empty() {
                bail!("未选择移动目标目录");
            }
            std::fs::create_dir_all(dest_root)?;
            for p in &plan.paths {
                let rel = plan_relative_name(plan, p);
                let mut target = conflict_free_target(dest_root.join(&rel));
                if let Err(e) = ensure_parent(&target) {
                    failed.push((p.clone(), e.to_string()));
                    continue;
                }
                // 父目录创建后仍可能撞名
                target = conflict_free_target(target);
                match std::fs::rename(p, &target).or_else(|_| {
                    std::fs::copy(p, &target).and_then(|_| std::fs::remove_file(p))
                }) {
                    Ok(_) => {
                        ok.push(p.clone());
                        new_paths.push((p.clone(), target));
                    }
                    Err(e) => failed.push((p.clone(), e.to_string())),
                }
            }
        }
        CleanDestination::Copy(dest_root) => {
            if dest_root.as_os_str().is_empty() {
                bail!("未选择复制目标目录");
            }
            std::fs::create_dir_all(dest_root)?;
            for p in &plan.paths {
                let rel = plan_relative_name(plan, p);
                let mut target = conflict_free_target(dest_root.join(&rel));
                if let Err(e) = ensure_parent(&target) {
                    failed.push((p.clone(), e.to_string()));
                    continue;
                }
                target = conflict_free_target(target);
                match std::fs::copy(p, &target) {
                    Ok(_) => {
                        ok.push(p.clone());
                        new_paths.push((p.clone(), target));
                    }
                    Err(e) => failed.push((p.clone(), e.to_string())),
                }
            }
        }
        CleanDestination::PermanentDelete => {
            for p in &plan.paths {
                let res = if p.is_dir() {
                    std::fs::remove_dir_all(p)
                } else {
                    std::fs::remove_file(p)
                };
                match res {
                    Ok(()) => ok.push(p.clone()),
                    Err(e) => failed.push((p.clone(), e.to_string())),
                }
            }
        }
    }
    Ok(ActionReport {
        ok,
        failed,
        new_paths,
    })
}

pub fn rename_to_suggested(path: &Path, suggested: &str) -> Result<PathBuf> {
    let parent = path.parent().unwrap_or(Path::new("."));
    let target = parent.join(suggested);
    if target.exists() {
        bail!("目标已存在: {}", target.display());
    }
    std::fs::rename(path, &target)?;
    Ok(target)
}

pub fn create_hardlink(src: &Path, dst: &Path) -> Result<()> {
    std::fs::hard_link(src, dst)?;
    Ok(())
}

pub fn create_symlink_file(src: &Path, dst: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(src, dst)?;
        Ok(())
    }
    #[cfg(windows)]
    {
        std::os::windows::fs::symlink_file(src, dst)?;
        Ok(())
    }
    #[cfg(not(any(unix, windows)))]
    {
        bail!("不支持的平台");
    }
}

/// 组内：保留 keep，其余路径删除后硬链接到 keep（失败则报告，不静默永久删）。
pub fn replace_duplicates_with_hardlinks(keep: &Path, others: &[PathBuf]) -> ActionReport {
    let mut ok = Vec::new();
    let mut failed = Vec::new();
    for p in others {
        if p == keep {
            continue;
        }
        // 先移到回收站再链，避免占用；回收站失败则跳过该文件
        if let Err(e) = trash::delete(p) {
            failed.push((p.clone(), format!("回收站失败，未建硬链接: {e}")));
            continue;
        }
        match create_hardlink(keep, p) {
            Ok(()) => ok.push(p.clone()),
            Err(e) => failed.push((p.clone(), format!("硬链接失败（原文件已在回收站）: {e}"))),
        }
    }
    ActionReport {
        ok,
        failed,
        new_paths: vec![],
    }
}

pub fn replace_duplicates_with_symlinks(keep: &Path, others: &[PathBuf]) -> ActionReport {
    let mut ok = Vec::new();
    let mut failed = Vec::new();
    for p in others {
        if p == keep {
            continue;
        }
        if let Err(e) = trash::delete(p) {
            failed.push((p.clone(), format!("回收站失败，未建符号链接: {e}")));
            continue;
        }
        match create_symlink_file(keep, p) {
            Ok(()) => ok.push(p.clone()),
            Err(e) => failed.push((p.clone(), format!("符号链接失败: {e}"))),
        }
    }
    ActionReport {
        ok,
        failed,
        new_paths: vec![],
    }
}

/// 简易 Exif 清理：对 JPEG/PNG 等用 image 重编码去掉元数据（写副本）。
pub fn strip_exif_to_copy(path: &Path) -> Result<PathBuf> {
    crate::cloud_file::require_local(path)?;
    let img = image::open(path)?;
    let parent = path.parent().unwrap_or(Path::new("."));
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("image");
    let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("jpg");
    let out = conflict_free_target(parent.join(format!("{stem}.cleaned_exif.{ext}")));
    match ext.to_ascii_lowercase().as_str() {
        "png" => img.save_with_format(&out, image::ImageFormat::Png)?,
        "jpg" | "jpeg" => {
            let rgb = img.to_rgb8();
            let mut f = std::fs::File::create(&out)?;
            let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut f, 90);
            enc.encode(
                rgb.as_raw(),
                rgb.width(),
                rgb.height(),
                image::ExtendedColorType::Rgb8,
            )?;
        }
        _ => img.save(&out)?,
    }
    Ok(out)
}

/// Exif 清理并覆盖原文件（先写临时副本再替换）。
pub fn strip_exif_inplace(path: &Path) -> Result<()> {
    let copy = strip_exif_to_copy(path)?;
    std::fs::rename(&copy, path)?;
    Ok(())
}
