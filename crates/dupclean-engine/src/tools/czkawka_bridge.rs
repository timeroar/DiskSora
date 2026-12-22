//! 通过 MIT 许可的 `czkawka_core` 运行媒体/修复类工具。
//! 不引用、不拷贝任何 GPL-3.0 Krokiet 界面源码。

use crate::model::FlatItem;
use crate::model::ToolResult;
use crate::progress::{ProgressEvent, ScanControl};
use crate::scan::{ScanRequest, ToolKind};
use crate::util::file_modified_unix;
use anyhow::{bail, Result};
use std::path::{Path, PathBuf};
use crossbeam_channel::Sender;
use czkawka_core::common::model::{CheckingMethod, HashType};
use czkawka_core::common::tool_data::CommonData;
use czkawka_core::common::traits::Search;
use czkawka_core::re_exported::{FilterType, HashAlg};
use czkawka_core::tools::bad_extensions::{BadExtensions, BadExtensionsParameters};
use czkawka_core::tools::broken_files::{BrokenFiles, BrokenFilesParameters, CheckedTypes};
use czkawka_core::tools::duplicate::{DuplicateFinder, DuplicateFinderParameters};
use czkawka_core::tools::exif_remover::{ExifRemover, ExifRemoverParameters};
use czkawka_core::tools::same_music::{MusicSimilarity, SameMusic, SameMusicParameters};
use czkawka_core::tools::similar_images::{
    GeometricInvariance, SimilarImages, SimilarImagesParameters,
};
use czkawka_core::tools::similar_videos::{
    SimilarVideos, SimilarVideosParameters, DEFAULT_THUMBNAIL_GRID_TILES_PER_SIDE,
    DEFAULT_VIDEO_PERCENTAGE_FOR_THUMBNAIL,
};
use czkawka_core::tools::video_optimizer::{
    VideoOptimizer, VideoOptimizerParameters, VideoTranscodeParams,
};

fn apply_common<T: CommonData>(tool: &mut T, req: &ScanRequest) {
    let mut included = req.included.clone();
    if !req.reference.is_empty() {
        let reference: Vec<_> = req.reference.iter().filter(|p| crate::cloud_file::is_local(p)).cloned().collect();
        included.extend(reference.clone());
        tool.set_reference_paths(reference);
    }
    included.retain(|p| crate::cloud_file::is_local(p));
    tool.set_included_paths(included);
    tool.set_excluded_paths(req.excluded.clone());
    tool.set_recursive_search(req.recursive);
    tool.set_use_cache(req.use_cache);
    tool.set_hide_hard_links(req.duplicate.hide_hard_links);
    tool.set_minimal_file_size(req.duplicate.min_size.max(1));
    tool.set_maximal_file_size(req.duplicate.max_size);
    let allowed = crate::util::expand_extension_tokens(&req.allowed_extensions);
    let excluded = crate::util::expand_extension_tokens(&req.excluded_extensions);
    if !allowed.is_empty() {
        tool.set_allowed_extensions(allowed);
    }
    if !excluded.is_empty() {
        tool.set_excluded_extensions(excluded);
    }
}

fn map_hash_type(algo: crate::model::HashAlgorithm) -> HashType {
    match algo {
        crate::model::HashAlgorithm::Blake3 => HashType::Blake3,
        crate::model::HashAlgorithm::Xxh3 => HashType::Xxh3,
        crate::model::HashAlgorithm::Crc32 => HashType::Crc32,
    }
}

fn map_check_method(m: crate::model::DuplicateMethod) -> CheckingMethod {
    match m {
        crate::model::DuplicateMethod::Hash => CheckingMethod::Hash,
        crate::model::DuplicateMethod::Size => CheckingMethod::Size,
        crate::model::DuplicateMethod::Name => CheckingMethod::Name,
        crate::model::DuplicateMethod::SizeAndName => CheckingMethod::SizeName,
    }
}

fn map_hash_alg(s: &str) -> HashAlg {
    match s.to_ascii_lowercase().as_str() {
        "gradient" => HashAlg::Gradient,
        "blockhash" => HashAlg::Blockhash,
        "doublegradient" | "double_gradient" => HashAlg::DoubleGradient,
        "vertgradient" | "vert_gradient" => HashAlg::VertGradient,
        "median" => HashAlg::Median,
        _ => HashAlg::Mean,
    }
}

fn map_filter(s: &str) -> FilterType {
    match s.to_ascii_lowercase().as_str() {
        "nearest" => FilterType::Nearest,
        "triangle" => FilterType::Triangle,
        "catmullrom" | "catmull_rom" => FilterType::CatmullRom,
        "gaussian" => FilterType::Gaussian,
        _ => FilterType::Lanczos3,
    }
}

fn map_geometric(s: &str) -> GeometricInvariance {
    match s {
        "MirrorFlip" | "mirror_flip" | "镜像翻转" => GeometricInvariance::MirrorFlip,
        "MirrorFlipRotate90" | "mirror_flip_rotate90" | "+Rotate90" => {
            GeometricInvariance::MirrorFlipRotate90
        }
        _ => GeometricInvariance::Off,
    }
}

/// 用户设置、已下载版本、程序目录、系统路径按同一顺序解析。
pub fn ensure_ffmpeg_on_path() {
    crate::external_tools::apply_all();
}

pub fn ffmpeg_available() -> bool {
    crate::external_tools::is_available(crate::external_tools::ExternalTool::Ffmpeg)
}

fn install_live_hooks(kind: ToolKind, control: &ScanControl) {
    use czkawka_core::common::live_hook::{set_live_flat, set_live_groups};
    czkawka_core::common::live_hook::clear_live_hooks();
    let flat_tools = matches!(
        kind,
        ToolKind::BrokenFiles | ToolKind::BadExtensions
    );
    let group_tools = matches!(
        kind,
        ToolKind::SimilarImages | ToolKind::SimilarVideos | ToolKind::SameMusic
    );
    if flat_tools {
        let ctrl = control.clone();
        let tool = kind.zh_name().to_string();
        let acc = std::sync::Arc::new(parking_lot::Mutex::new(Vec::<crate::model::FlatItem>::new()));
        let acc2 = std::sync::Arc::clone(&acc);
        let last = std::sync::Arc::new(parking_lot::Mutex::new(std::time::Instant::now() - std::time::Duration::from_secs(1)));
        set_live_flat(Some(Box::new(move |path, size, extra| {
            let item = crate::model::FlatItem {
                path,
                size,
                modified: 0,
                extra,
                suggested_name: None,
                is_reference: false,
            };
            let mut v = acc2.lock();
            v.push(item);
            let due = last.lock().elapsed() >= std::time::Duration::from_millis(200);
            if v.len() == 1 || due {
                ctrl.publish_live(crate::model::ToolResult::Flat {
                    items: v.clone(),
                    incomplete: true,
                    tool: tool.clone(),
                });
                *last.lock() = std::time::Instant::now();
            }
        })));
    }
    if group_tools {
        let ctrl = control.clone();
        let last = std::sync::Arc::new(parking_lot::Mutex::new(std::time::Instant::now() - std::time::Duration::from_secs(1)));
        set_live_groups(Some(Box::new(move |groups| {
            let due = last.lock().elapsed() >= std::time::Duration::from_millis(250);
            let mut out = Vec::new();
            for g in groups {
                if g.len() < 2 {
                    continue;
                }
                let files: Vec<_> = g
                    .into_iter()
                    .map(|(path, size, modified)| crate::model::FileItem {
                        path: path.clone(),
                        size,
                        modified,
                        hash: None,
                        hardlink_id: crate::hardlink::hardlink_id(&path),
                        is_reference: false,
                        suggested_keep: false,
                    })
                    .collect();
                if files.len() >= 2 {
                    out.push(crate::reclaim::finalize_group(files));
                }
            }
            if out.is_empty() {
                return;
            }
            if !due {
                // 阶段边界首次仍推送；过近的重复快照跳过
                let mut lg = last.lock();
                if lg.elapsed() < std::time::Duration::from_millis(80) {
                    return;
                }
                *lg = std::time::Instant::now();
            } else {
                *last.lock() = std::time::Instant::now();
            }
            ctrl.publish_live(crate::model::ToolResult::Duplicates {
                groups: out,
                incomplete: true,
            });
        })));
    }
}

fn clear_live_hooks() {
    czkawka_core::common::live_hook::clear_live_hooks();
}

fn search_with_progress<T>(tool: &mut T, stop: &std::sync::Arc<std::sync::atomic::AtomicBool>, control: &ScanControl)
where
    T: czkawka_core::common::traits::Search + czkawka_core::common::tool_data::CommonData,
{
    use czkawka_core::common::progress_data::ProgressData;
    let (ptx, prx) = crossbeam_channel::unbounded::<ProgressData>();
    let ctrl = control.clone();
    let pump = std::thread::spawn(move || {
        for pd in prx {
            let stage = stage_key(&pd.stage);
            let msg = if pd.bytes_to_check > 0 {
                format!(
                    "条目 {}/{} · 字节 {}/{}",
                    pd.entries_checked, pd.entries_to_check, pd.bytes_checked, pd.bytes_to_check
                )
            } else {
                format!("条目 {}/{}", pd.entries_checked, pd.entries_to_check)
            };
            ctrl.set_total(pd.entries_to_check as u64);
            ctrl.report_bridge(
                &stage,
                pd.entries_checked as u64,
                pd.bytes_checked,
                pd.bytes_to_check,
                &msg,
            );
        }
    });
    tool.search(stop, Some(&ptx));
    drop(ptx);
    let _ = pump.join();
    let msgs = tool.get_text_messages();
    control.error_log().extend(msgs.errors.iter().cloned());
    control.error_log().extend(msgs.warnings.iter().cloned());
    if let Some(c) = &msgs.critical {
        control.error_log().push(format!("严重: {c}"));
    }
}


pub fn run_tool(
    kind: ToolKind,
    req: &ScanRequest,
    control: &ScanControl,
    _progress: Option<&Sender<ProgressEvent>>,
) -> Result<ToolResult> {
    let needs_ffmpeg = matches!(kind, ToolKind::SimilarVideos | ToolKind::VideoOptimizer)
        || (kind == ToolKind::BrokenFiles && (req.broken_files.video_ffprobe || req.broken_files.video_ffmpeg));
    if needs_ffmpeg && !ffmpeg_available() {
        bail!("{}", crate::i18n::t("label.ffmpeg"));
    }
    let stop = control.stop_flag();
    // 桥接进度不带当前文件：显示本次扫描位置（首个包含路径）
    control.set_scan_location(req.included.first().cloned());
    // 确保外部暂停标志与本 control 同步
    czkawka_core::set_external_pause(control.is_pause_requested());
    install_live_hooks(kind, control);
    let result = match kind {
        ToolKind::Duplicates => {
            let params = DuplicateFinderParameters::new(
                map_check_method(req.duplicate.method),
                map_hash_type(req.duplicate.hash_algo),
                req.use_cache,
                2_572_864,
                2_572_864,
                req.duplicate.case_sensitive_name,
            );
            let mut tool = DuplicateFinder::new(params);
            apply_common(&mut tool, req);
            search_with_progress(&mut tool, &stop, control);
            let incomplete = tool.get_stopped_search();
            let mut groups = Vec::new();
            for (_size, hash_groups) in tool.get_files_sorted_by_hash() {
                for entries in hash_groups {
                    if entries.len() < 2 {
                        continue;
                    }
                    let files: Vec<_> = entries
                        .iter()
                        .map(|e| crate::model::FileItem {
                            path: e.path.clone(),
                            size: e.size,
                            modified: e.modified_date,
                            hash: Some(e.hash.clone()),
                            hardlink_id: crate::hardlink::hardlink_id(&e.path),
                            is_reference: false,
                            suggested_keep: false,
                        })
                        .collect();
                    groups.push(crate::reclaim::finalize_group(files));
                }
            }
            Ok(ToolResult::Duplicates { groups, incomplete })
        }
        ToolKind::SimilarImages => {
            let o = &req.similar_images;
            let hash_size = if [8u8, 16, 32, 64].contains(&o.hash_size) {
                o.hash_size
            } else {
                16
            };
            let params = SimilarImagesParameters::new(
                o.max_difference,
                hash_size,
                map_hash_alg(&o.hash_alg),
                map_filter(&o.image_filter),
                o.exclude_same_size,
                o.exclude_same_resolution,
                map_geometric(&o.geometric),
            );
            let mut tool = SimilarImages::new(params);
            apply_common(&mut tool, req);
            search_with_progress(&mut tool, &stop, control);
            let incomplete = tool.get_stopped_search();
            let mut groups = Vec::new();
            let refs = req.reference.clone();
            let mut all_groups: Vec<(Vec<_>, bool)> = tool
                .get_similar_images()
                .iter()
                .map(|g| (g.clone(), false))
                .collect();
            for (r, sims) in tool.get_similar_images_referenced() {
                let mut g = vec![r.clone()];
                g.extend(sims.iter().cloned());
                all_groups.push((g, true));
            }
            for (gi, (group, referenced)) in all_groups.into_iter().enumerate() {
                if group.len() < 2 {
                    continue;
                }
                let mut files = Vec::new();
                for (fi, e) in group.into_iter().enumerate() {
                    let is_ref = if referenced { fi == 0 } else { under_any(&e.path, &refs) };
                    files.push(crate::model::FileItem {
                        path: e.path.clone(),
                        size: e.size,
                        modified: e.modified_date,
                        hash: Some(format!("{}x{}#{}", e.width, e.height, e.difference)),
                        hardlink_id: crate::hardlink::hardlink_id(&e.path),
                        is_reference: is_ref,
                        suggested_keep: is_ref || (!referenced && fi == 0),
                    });
                }
                let mut g = crate::reclaim::finalize_group(files);
                g.key = format!("similar-{gi}");
                groups.push(g);
            }
            Ok(ToolResult::Duplicates { groups, incomplete })
        }
        ToolKind::SimilarVideos => {
            let o = &req.similar_videos;
            let params = SimilarVideosParameters::new(
                o.tolerance,
                o.exclude_same_size,
                o.exclude_same_resolution,
                o.skip_forward_amount,
                o.window_duration,
                o.crop_detect,
                o.window_count,
                o.duration_tolerance_pct,
                o.min_matching_windows,
                o.subclip_min_match,
                o.generate_thumbnails,
                DEFAULT_VIDEO_PERCENTAGE_FOR_THUMBNAIL,
                false,
                DEFAULT_THUMBNAIL_GRID_TILES_PER_SIDE,
                o.audio_mode,
                o.audio_similarity_percent,
                o.audio_maximum_difference,
                o.audio_length_ratio,
                o.audio_min_duration_seconds,
            );
            let mut tool = SimilarVideos::new(params);
            apply_common(&mut tool, req);
            search_with_progress(&mut tool, &stop, control);
            let incomplete = tool.get_stopped_search();
            let mut items = Vec::new();
            let refs = req.reference.clone();
            let mut vgroups: Vec<(Vec<_>, bool)> =
                tool.get_similar_videos().iter().map(|g| (g.clone(), false)).collect();
            for (r, sims) in tool.get_similar_videos_referenced() {
                let mut g = vec![r.clone()];
                g.extend(sims.iter().cloned());
                vgroups.push((g, true));
            }
            for (group, referenced) in vgroups {
                for (fi, e) in group.into_iter().enumerate() {
                    let is_ref = if referenced { fi == 0 } else { under_any(&e.path, &refs) };
                    items.push(FlatItem {
                        path: e.path.clone(),
                        size: e.size,
                        modified: e.modified_date,
                        extra: if is_ref { "相似视频 [参考]".into() } else { "相似视频".into() },
                        suggested_name: None,
                        is_reference: is_ref,
                    });
                }
            }
            Ok(ToolResult::Flat {
                items,
                incomplete,
                tool: kind.zh_name().into(),
            })
        }
        ToolKind::SameMusic => {
            let o = &req.same_music;
            let mut similarity = MusicSimilarity::NONE;
            if o.tag_title {
                similarity |= MusicSimilarity::TRACK_TITLE;
            }
            if o.tag_artist {
                similarity |= MusicSimilarity::TRACK_ARTIST;
            }
            if o.tag_year {
                similarity |= MusicSimilarity::YEAR;
            }
            if o.tag_length {
                similarity |= MusicSimilarity::LENGTH;
            }
            if o.tag_genre {
                similarity |= MusicSimilarity::GENRE;
            }
            if o.tag_bitrate {
                similarity |= MusicSimilarity::BITRATE;
            }
            if similarity.is_empty() {
                similarity = MusicSimilarity::TRACK_TITLE | MusicSimilarity::TRACK_ARTIST;
            }
            let check = if o.use_fingerprint {
                CheckingMethod::AudioContent
            } else {
                CheckingMethod::AudioTags
            };
            let params = SameMusicParameters::new(
                similarity,
                o.approximate_comparison,
                check,
                o.minimum_segment_duration,
                o.maximum_difference,
                o.filter_by_similar_titles,
            );
            let mut tool = SameMusic::new(params);
            apply_common(&mut tool, req);
            search_with_progress(&mut tool, &stop, control);
            let incomplete = tool.get_stopped_search();
            let mut items = Vec::new();
            let refs = req.reference.clone();
            let mut mgroups: Vec<(Vec<_>, bool)> = tool
                .get_duplicated_music_entries()
                .iter()
                .map(|g| (g.clone(), false))
                .collect();
            for (r, sims) in tool.get_similar_music_referenced() {
                let mut g = vec![r.clone()];
                g.extend(sims.iter().cloned());
                mgroups.push((g, true));
            }
            for (group, referenced) in mgroups {
                for (fi, e) in group.into_iter().enumerate() {
                    let is_ref = if referenced { fi == 0 } else { under_any(&e.path, &refs) };
                    let mut extra = format!("{} - {}", e.track_artist, e.track_title);
                    if is_ref {
                        extra.push_str(" [参考]");
                    }
                    items.push(FlatItem {
                        path: e.path.clone(),
                        size: e.size,
                        modified: e.modified_date,
                        extra,
                        suggested_name: None,
                        is_reference: is_ref,
                    });
                }
            }
            Ok(ToolResult::Flat {
                items,
                incomplete,
                tool: kind.zh_name().into(),
            })
        }
        ToolKind::BrokenFiles => {
            let o = &req.broken_files;
            let mut checked = CheckedTypes::NONE;
            if o.image { checked |= CheckedTypes::IMAGE; }
            if o.audio { checked |= CheckedTypes::AUDIO; }
            if o.pdf { checked |= CheckedTypes::PDF; }
            if o.archive { checked |= CheckedTypes::ARCHIVE; }
            if o.font { checked |= CheckedTypes::FONT; }
            if o.markup { checked |= CheckedTypes::MARKUP; }
            if o.video_ffprobe { checked |= CheckedTypes::VIDEO_FFPROBE; }
            if o.video_ffmpeg { checked |= CheckedTypes::VIDEO_FFMPEG; }
            if checked.is_empty() {
                checked = CheckedTypes::IMAGE
                    | CheckedTypes::AUDIO
                    | CheckedTypes::PDF
                    | CheckedTypes::ARCHIVE
                    | CheckedTypes::FONT
                    | CheckedTypes::MARKUP;
            }
            let params = BrokenFilesParameters::new(checked);
            let mut tool = BrokenFiles::new(params);
            apply_common(&mut tool, req);
            search_with_progress(&mut tool, &stop, control);
            let incomplete = tool.get_stopped_search();
            let items = tool
                .get_broken_files()
                .iter()
                .map(|e| FlatItem {
                    path: e.path.clone(),
                    size: e.size,
                    modified: e.modified_date,
                    extra: e.get_error_string(),
                    suggested_name: None,
                    is_reference: false,
                })
                .collect();
            Ok(ToolResult::Flat {
                items,
                incomplete,
                tool: kind.zh_name().into(),
            })
        }
        ToolKind::BadExtensions => {
            let params = BadExtensionsParameters::new();
            let mut tool = BadExtensions::new(params);
            apply_common(&mut tool, req);
            search_with_progress(&mut tool, &stop, control);
            let incomplete = tool.get_stopped_search();
            let items = tool
                .get_bad_extensions_files()
                .iter()
                .map(|e| FlatItem {
                    path: e.path.clone(),
                    size: e.size,
                    modified: e.modified_date,
                    extra: format!(
                        "当前 .{} → 建议 .{}",
                        e.current_extension, e.proper_extension
                    ),
                    suggested_name: e.path.file_stem().map(|s| {
                        if e.proper_extension.is_empty() {
                            s.to_string_lossy().to_string()
                        } else {
                            format!("{}.{}", s.to_string_lossy(), e.proper_extension)
                        }
                    }),
                    is_reference: false,
                })
                .collect();
            Ok(ToolResult::Flat {
                items,
                incomplete,
                tool: kind.zh_name().into(),
            })
        }
        ToolKind::ExifRemover => {
            let tags = if req.exif.ignored_tags.is_empty() {
                vec!["Orientation".into()]
            } else {
                req.exif.ignored_tags.clone()
            };
            let params = ExifRemoverParameters::new(tags);
            let mut tool = ExifRemover::new(params);
            apply_common(&mut tool, req);
            search_with_progress(&mut tool, &stop, control);
            let incomplete = tool.get_stopped_search();
            let items = tool
                .get_exif_files()
                .iter()
                .map(|e| FlatItem {
                    path: e.path.clone(),
                    size: crate::util::file_size(&e.path),
                    modified: file_modified_unix(&e.path),
                    extra: "含 Exif".into(),
                    suggested_name: None,
                    is_reference: false,
                })
                .collect();
            Ok(ToolResult::Flat {
                items,
                incomplete,
                tool: kind.zh_name().into(),
            })
        }
        ToolKind::VideoOptimizer => {
            let o = &req.video_optimizer;
            let params = if o.crop_mode {
                crop_parameters(o.generate_thumbnails)
            } else {
                let codecs = if o.excluded_codecs.is_empty() {
                    vec!["hevc".into(), "h265".into(), "av1".into(), "vp9".into()]
                } else {
                    o.excluded_codecs.clone()
                };
                VideoOptimizerParameters::VideoTranscode(VideoTranscodeParams::new(
                    codecs,
                    o.generate_thumbnails,
                    10,
                    false,
                    2,
                ))
            };
            let mut tool = VideoOptimizer::new(params);
            apply_common(&mut tool, req);
            search_with_progress(&mut tool, &stop, control);
            let incomplete = tool.get_stopped_search();
            let items = if o.crop_mode {
                tool.get_video_crop_entries().iter().map(|e| {
                    let (x, y, right, bottom) = e.new_image_dimensions;
                    FlatItem {
                        path: e.path.clone(), size: e.size, modified: e.modified_date,
                        extra: format!("{} × {} → {} × {}", e.width, e.height, right.saturating_sub(x), bottom.saturating_sub(y)),
                        suggested_name: None, is_reference: false,
                    }
                }).collect()
            } else {
                tool.get_video_transcode_entries().iter().map(|e| FlatItem {
                    path: e.path.clone(), size: e.size, modified: e.modified_date,
                    extra: format!("可转码 ({})", e.codec), suggested_name: None, is_reference: false,
                }).collect()
            };
            Ok(ToolResult::Flat {
                items,
                incomplete,
                tool: kind.zh_name().into(),
            })
        }
        other => bail!("工具 {:?} 应由自研路径处理", other),
    };
    clear_live_hooks();
    result
}

/// 对勾选路径执行 Exif 清理（默认写 `*.cleaned_exif.*` 副本）。
pub fn fix_exif_selected(
    paths: &[PathBuf],
    override_file: bool,
) -> crate::actions::ActionReport {
    let mut ok = Vec::new();
    let mut failed = Vec::new();
    let mut new_paths = Vec::new();
    for p in paths {
        if override_file {
            match crate::actions::strip_exif_inplace(p) {
                Ok(()) => ok.push(p.clone()),
                Err(e) => {
                    log::warn!("exif strip {}: {e}", p.display());
                    failed.push((p.clone(), e.to_string()));
                }
            }
        } else {
            match crate::actions::strip_exif_to_copy(p) {
                Ok(out) => {
                    ok.push(p.clone());
                    new_paths.push((p.clone(), out));
                }
                Err(e) => {
                    log::warn!("exif strip {}: {e}", p.display());
                    failed.push((p.clone(), e.to_string()));
                }
            }
        }
    }
    crate::actions::ActionReport {
        ok,
        failed,
        new_paths,
    }
}

/// 对目录跑视频优化扫描并执行转码。选项来自界面/预设。
pub fn fix_video_optimize(included: &[PathBuf], opts: &crate::tools::options::VideoOptimizerOptions) -> Result<usize> {
    if !ffmpeg_available() {
        bail!("{}", crate::i18n::t("label.ffmpeg"));
    }
    let codecs = if opts.excluded_codecs.is_empty() {
        vec!["hevc".into(), "h265".into(), "av1".into(), "vp9".into()]
    } else {
        opts.excluded_codecs.clone()
    };
    let params = VideoOptimizerParameters::VideoTranscode(VideoTranscodeParams::new(
        codecs,
        opts.generate_thumbnails,
        10,
        false,
        2,
    ));
    let mut tool = VideoOptimizer::new(params);
    tool.set_included_paths(included.to_vec());
    tool.set_recursive_search(true);
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    tool.search(&stop, None);
    let mut completed = 0;
    for entry in tool.get_video_transcode_entries() {
        optimize_video_file(&entry.path, opts)?;
        completed += 1;
    }
    Ok(completed)
}

fn crop_parameters(thumbnails: bool) -> VideoOptimizerParameters {
    use czkawka_core::tools::video_optimizer::{VideoCropParams, VideoCroppingMechanism};
    VideoOptimizerParameters::VideoCrop(VideoCropParams::with_custom_params(
        VideoCroppingMechanism::BlackBars, 16, 70, 20, 8, thumbnails, 10, false, 2,
    ))
}

/// 只处理调用方选定的单个视频，不重新扫描父目录。
pub fn optimize_video_file(path: &Path, opts: &crate::tools::options::VideoOptimizerOptions) -> Result<PathBuf> {
    use czkawka_core::tools::video_optimizer::{
        core::process_video, HardwareEncoder, NoiseReductionMethod, VideoCodec, VideoTranscodeFixParams,
    };
    crate::cloud_file::require_local(path)?;
    let output = if opts.crop_mode {
        let ext = path.extension().and_then(|v| v.to_str()).unwrap_or_default();
        path.with_extension(format!("czkawka_cropped_blackbars.{ext}"))
    } else {
        path.with_extension("czkawka_optimized.mp4")
    };
    if output.symlink_metadata().is_ok() {
        bail!("{}: {}", crate::i18n::t("batch.exists"), output.display());
    }
    let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let codec = match opts.codec.to_ascii_lowercase().as_str() {
        "h265" | "hevc" => VideoCodec::H265,
        "av1" => VideoCodec::Av1,
        "vp9" => VideoCodec::Vp9,
        _ => VideoCodec::H264,
    };
    if opts.crop_mode {
        use czkawka_core::tools::video_optimizer::{core::fix_video_crop, VideoCropSingleFixParams, VideoCroppingMechanism};
        let mut tool = VideoOptimizer::new(crop_parameters(false));
        tool.set_included_paths(vec![path.to_path_buf()]);
        tool.search(&stop, None);
        let [entry] = tool.get_video_crop_entries().as_slice() else {
            bail!("{}", crate::i18n::t("status.video_no_entry"));
        };
        let params = VideoCropSingleFixParams {
            overwrite_original: opts.overwrite, target_codec: Some(codec), quality: Some(opts.crf),
            crop_rectangle: entry.new_image_dimensions, crop_mechanism: VideoCroppingMechanism::BlackBars,
        };
        fix_video_crop(path, &params, &stop, &entry.codec).map_err(anyhow::Error::msg)?;
        return Ok(if opts.overwrite { path.to_owned() } else { output });
    }
    let hardware_encoder = opts
        .hardware_encoder
        .parse::<HardwareEncoder>()
        .unwrap_or(HardwareEncoder::None);
    let noise_reduction = match opts.noise_reduction.to_ascii_lowercase().as_str() {
        "hqdn3d" => NoiseReductionMethod::Hqdn3d,
        _ => NoiseReductionMethod::None,
    };
    let mut custom = opts.custom_ffmpeg_command.trim().to_string();
    // 上游 FixParams 无独立帧率字段；未填自定义命令且设置了 max_fps 时追加 fps 滤镜说明性参数
    if custom.is_empty() && opts.max_fps > 0 {
        custom = format!("ffmpeg -nostdin -i {{PATH}} -filter:v fps={} -c:v {} -crf {}", opts.max_fps, codec.as_str(), opts.crf);
    }
    let custom_ffmpeg_command = if custom.is_empty() { None } else { Some(custom) };
    let params = VideoTranscodeFixParams {
        codec,
        quality: opts.crf,
        fail_if_not_smaller: opts.fail_if_not_smaller,
        overwrite_original: opts.overwrite,
        limit_video_size: opts.limit_video_size,
        max_width: if opts.limit_video_size { opts.max_width } else { 0 },
        max_height: if opts.limit_video_size { opts.max_height } else { 0 },
        noise_reduction,
        noise_reduction_strength: opts.noise_reduction_strength,
        custom_ffmpeg_command,
        hardware_encoder,
    };
    let input = path.to_str().ok_or_else(|| anyhow::anyhow!("{}", path.display()))?;
    process_video(&stop, input, path.metadata()?.len(), &params).map_err(anyhow::Error::msg)?;
    Ok(if opts.overwrite { path.to_path_buf() } else { output })
}

fn under_any(path: &std::path::Path, roots: &[std::path::PathBuf]) -> bool {
    roots.iter().any(|r| path.starts_with(r))
}

/// 桥接阶段 → 稳定键（界面按 `stage.<key>` 翻译；不使用 Debug 英文名）。
pub fn stage_key(stage: &czkawka_core::common::progress_data::ToolStage) -> &'static str {
    use czkawka_core::common::progress_data::*;
    match stage {
        ToolStage::CollectingFiles(_) => "collecting_files",
        ToolStage::CollectingFolders => "collecting_folders",
        ToolStage::DeletingFiles => "deleting",
        ToolStage::RenamingFiles => "renaming",
        ToolStage::MovingFiles => "moving",
        ToolStage::HardlinkingFiles => "hardlinking",
        ToolStage::SymlinkingFiles => "symlinking",
        ToolStage::OptimizingVideos => "optimizing_videos",
        ToolStage::CleaningExif => "cleaning_exif",
        ToolStage::Duplicate(d) => match d {
            DuplicateStage::HidingHardLinks => "hiding_hardlinks",
            DuplicateStage::LoadingPreHashCache(_) => "loading_cache",
            DuplicateStage::PreHashing => "prehashing",
            DuplicateStage::SavingPreHashCache => "saving_cache",
            DuplicateStage::LoadingHashCache(_) => "loading_cache",
            DuplicateStage::FullHashing => "hashing",
            DuplicateStage::SavingHashCache => "saving_cache",
        },
        ToolStage::SameMusic(_, m) => match m {
            SameMusicStage::LoadingTagsCache(_) => "loading_cache",
            SameMusicStage::ReadingTags => "reading_tags",
            SameMusicStage::SavingTagsCache => "saving_cache",
            SameMusicStage::ComparingTags => "comparing",
            SameMusicStage::LoadingFingerprintCache(_) => "loading_cache",
            SameMusicStage::CalculatingFingerprints => "fingerprints",
            SameMusicStage::SavingFingerprintCache => "saving_cache",
            SameMusicStage::ComparingFingerprints => "comparing",
        },
        ToolStage::SimilarImages(s) => match s {
            SimilarImagesStage::HidingHardLinks => "hiding_hardlinks",
            SimilarImagesStage::CalculatingHashes => "hashing",
            SimilarImagesStage::ComparingHashes => "comparing",
        },
        ToolStage::SimilarVideos(_, s) => match s {
            SimilarVideosStage::HidingHardLinks => "hiding_hardlinks",
            SimilarVideosStage::CalculatingHashes => "hashing",
            SimilarVideosStage::CreatingThumbnails => "thumbnails",
            SimilarVideosStage::LoadingAudioCache(_) => "loading_cache",
            SimilarVideosStage::CalculatingAudioFingerprints => "fingerprints",
            SimilarVideosStage::SavingAudioCache => "saving_cache",
            SimilarVideosStage::ComparingAudioFingerprints => "comparing",
            SimilarVideosStage::CreatingAudioThumbnails => "thumbnails",
        },
        ToolStage::ExifRemover(s) => match s {
            ExifRemoverStage::LoadingCache(_) => "loading_cache",
            ExifRemoverStage::ExtractingTags => "extracting_tags",
            ExifRemoverStage::SavingCache => "saving_cache",
        },
        ToolStage::VideoOptimizer(s) => match s {
            VideoOptimizerStage::ProcessingVideos => "processing_videos",
            VideoOptimizerStage::CreatingThumbnails => "thumbnails",
        },
        ToolStage::BrokenFilesChecking => "checking_broken",
        ToolStage::BadExtensionsChecking => "checking_extensions",
        ToolStage::BadNamesChecking => "checking_names",
        ToolStage::EmptyFilesCheckingContent => "checking_content",
    }
}

#[cfg(test)]
mod stage_key_tests {
    use super::stage_key;
    use czkawka_core::common::progress_data::*;
    #[test]
    fn keys_are_stable_ascii() {
        for st in [
            ToolStage::BrokenFilesChecking,
            ToolStage::BadExtensionsChecking,
            ToolStage::Duplicate(DuplicateStage::FullHashing),
            ToolStage::SimilarImages(SimilarImagesStage::ComparingHashes),
        ] {
            let k = stage_key(&st);
            assert!(k.chars().all(|c| c.is_ascii_lowercase() || c == '_'), "{k}");
        }
    }
}
