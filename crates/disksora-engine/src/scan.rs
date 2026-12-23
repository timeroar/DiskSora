use crate::model::DiskNode;
use std::path::{Path, PathBuf};
use crate::model::ToolResult;
use crate::progress::{ProgressEvent, ScanControl};
use crate::tools::bad_names::{find_bad_names, BadNameOptions};
use crate::tools::big_files::BigMode;
use crate::tools::space_tree::LiveSpace;
use crate::tools::duplicates::{find_duplicates, DuplicateOptions};
use crate::tools::empty_files::EmptyFileOptions;
use crate::tools::free_space::scan_free_space_group;
use crate::tools::invalid_symlinks::find_invalid_symlinks;
use crate::tools::temporary::DEFAULT_TEMP_SUFFIXES;
use crate::tools::options::{
    BrokenFilesOptions, DiskUsageOptions, ExifOptions, SameMusicOptions, SimilarImagesOptions,
    SimilarVideosOptions, VideoOptimizerOptions,
};
use crate::tools::czkawka_bridge;
use anyhow::Result;
use crossbeam_channel::Sender;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ToolKind {
    Duplicates,
    SimilarImages,
    SimilarVideos,
    SameMusic,
    DiskUsage,
    BigFiles,
    EmptyFiles,
    EmptyFolders,
    Temporary,
    BrokenFiles,
    BadExtensions,
    BadNames,
    InvalidSymlinks,
    ExifRemover,
    VideoOptimizer,
}

impl ToolKind {
    pub fn zh_name(self) -> &'static str {
        match self {
            Self::Duplicates => "重复文件",
            Self::SimilarImages => "相似图片",
            Self::SimilarVideos => "相似视频",
            Self::SameMusic => "相同音乐",
            Self::DiskUsage => "磁盘占用",
            Self::BigFiles => "大文件",
            Self::EmptyFiles => "空文件",
            Self::EmptyFolders => "空文件夹",
            Self::Temporary => "临时文件",
            Self::BrokenFiles => "损坏文件",
            Self::BadExtensions => "错误扩展名",
            Self::BadNames => "不良文件名",
            Self::InvalidSymlinks => "无效符号链接",
            Self::ExifRemover => "Exif 清理",
            Self::VideoOptimizer => "视频优化",
        }
    }

    pub fn is_free_space(self) -> bool {
        crate::tools::free_space::is_free_space_tool(self)
    }

    pub fn all() -> &'static [ToolKind] {
        &[
            Self::Duplicates,
            Self::SimilarImages,
            Self::SimilarVideos,
            Self::SameMusic,
            Self::DiskUsage,
            Self::BigFiles,
            Self::EmptyFiles,
            Self::EmptyFolders,
            Self::Temporary,
            Self::BrokenFiles,
            Self::BadExtensions,
            Self::BadNames,
            Self::InvalidSymlinks,
            Self::ExifRemover,
            Self::VideoOptimizer,
        ]
    }
}

#[derive(Debug, Clone)]
pub struct ScanRequest {
    pub tool: ToolKind,
    pub included: Vec<PathBuf>,
    pub excluded: Vec<PathBuf>,
    pub reference: Vec<PathBuf>,
    pub recursive: bool,
    pub use_cache: bool,
    pub duplicate: DuplicateOptions,
    pub empty_files: EmptyFileOptions,
    pub bad_names: BadNameOptions,
    pub big_mode: BigMode,
    pub big_count: usize,
    /// Prefer the NTFS volume index for free-space scans when available.
    pub prefer_mft: bool,
    /// Optional per-scan index for the interactive space explorer.
    pub big_space: Option<LiveSpace>,
    /// With big_space, return root totals only. The UI builds a complete
    /// DiskNode on demand from SpaceTree::unfiltered instead of retaining two trees.
    pub defer_disk_tree: bool,
    /// 腾出空间一组共用遍历的输出槽（UI 在扫描中/结束后读取）。
    pub free_space_out: Option<std::sync::Arc<parking_lot::Mutex<crate::tools::free_space::FreeSpaceBundle>>>,
    pub temp_suffixes: Vec<String>,
    pub allowed_extensions: Vec<String>,
    pub excluded_extensions: Vec<String>,
    pub similar_images: SimilarImagesOptions,
    pub similar_videos: SimilarVideosOptions,
    pub same_music: SameMusicOptions,
    pub broken_files: BrokenFilesOptions,
    pub exif: ExifOptions,
    pub video_optimizer: VideoOptimizerOptions,
    pub disk_usage: DiskUsageOptions,
}

impl Default for ScanRequest {
    fn default() -> Self {
        Self {
            tool: ToolKind::Duplicates,
            included: vec![],
            excluded: vec![],
            reference: vec![],
            recursive: true,
            use_cache: true,
            duplicate: DuplicateOptions::default(),
            empty_files: EmptyFileOptions::default(),
            bad_names: BadNameOptions::default(),
            big_mode: BigMode::Biggest,
            big_count: 50,
            prefer_mft: true,
            big_space: None,
            defer_disk_tree: false,
            free_space_out: None,
            temp_suffixes: DEFAULT_TEMP_SUFFIXES.iter().map(|s| (*s).to_string()).collect(),
            allowed_extensions: vec![],
            excluded_extensions: vec![],
            similar_images: SimilarImagesOptions::default(),
            similar_videos: SimilarVideosOptions::default(),
            same_music: SameMusicOptions::default(),
            broken_files: BrokenFilesOptions::default(),
            exif: ExifOptions::default(),
            video_optimizer: VideoOptimizerOptions::default(),
            disk_usage: DiskUsageOptions::default(),
        }
    }
}


fn filter_result_by_ext(result: ToolResult, allowed: &[String], excluded: &[String]) -> ToolResult {
    use crate::util::extension_allowed;
    if allowed.is_empty() && excluded.is_empty() {
        return result;
    }
    match result {
        ToolResult::Duplicates { groups, incomplete } => {
            let mut out = Vec::new();
            for mut g in groups {
                g.files.retain(|f| extension_allowed(&f.path, allowed, excluded));
                if g.files.len() >= 2 {
                    out.push(crate::reclaim::finalize_group(g.files));
                }
            }
            ToolResult::Duplicates {
                groups: out,
                incomplete,
            }
        }
        ToolResult::Flat {
            items,
            incomplete,
            tool,
        } => ToolResult::Flat {
            items: items
                .into_iter()
                .filter(|i| extension_allowed(&i.path, allowed, excluded))
                .collect(),
            incomplete,
            tool,
        },
        other => other,
    }
}

pub struct ScanRunner;

impl ScanRunner {
    pub fn run(
        req: ScanRequest,
        control: ScanControl,
        progress: Option<Sender<ProgressEvent>>,
    ) -> Result<ToolResult> {
        Self::prepare(req, control, progress)()
    }

    /// 在交给后台线程前初始化控制器，保留排队期间用户发出的暂停与停止请求。
    pub fn prepare(
        req: ScanRequest,
        control: ScanControl,
        progress: Option<Sender<ProgressEvent>>,
    ) -> impl FnOnce() -> Result<ToolResult> {
        control.reset();
        if let Some(ref tx) = progress {
            control.attach_progress(tx.clone(), req.tool.zh_name());
        }
        move || {
            control.wait_if_paused();
            let result = if control.is_stop_requested() {
                Err(anyhow::anyhow!("{}", crate::i18n::t("label.stopped")))
            } else {
                Self::execute(req, &control)
            };
            if result.is_err() {
                control.set_state(crate::progress::ScanState::Cancelled);
            }
            control.detach_progress();
            result
        }
    }

    fn execute(req: ScanRequest, control: &ScanControl) -> Result<ToolResult> {
        control.emit_stage("start", "开始扫描");

        let result = match req.tool {
            ToolKind::Duplicates => {
                let mut opts = req.duplicate.clone();
                opts.reference_paths = req.reference.clone();
                opts.excluded_paths = req.excluded.clone();
                opts.recursive = req.recursive;
                let (groups, incomplete) = find_duplicates(&req.included, &opts, control)?;
                ToolResult::Duplicates { groups, incomplete }
            }
            ToolKind::EmptyFiles
            | ToolKind::EmptyFolders
            | ToolKind::Temporary
            | ToolKind::BigFiles
            | ToolKind::DiskUsage => scan_free_space_group(&req, control)?,
            ToolKind::BadNames => {
                let mut opts = req.bad_names.clone();
                opts.recursive = req.recursive;
                let (items, incomplete) = find_bad_names(&req.included, &opts, control)?;
                ToolResult::Flat {
                    items,
                    incomplete,
                    tool: req.tool.zh_name().into(),
                }
            }
            ToolKind::InvalidSymlinks => {
                let (items, incomplete) =
                    find_invalid_symlinks(&req.included, req.recursive, control)?;
                ToolResult::Flat {
                    items,
                    incomplete,
                    tool: req.tool.zh_name().into(),
                }
            }
            // 其余工具走 czkawka_core 桥接
            other => czkawka_bridge::run_tool(other, &req, control, None)?,
        };

        // Space tools prune excluded branches before publishing any children.
        let result = if req.tool.is_free_space() {
            result
        } else {
            let result = filter_result_by_excluded(result, &req.excluded);
            filter_result_by_ext(result, &req.allowed_extensions, &req.excluded_extensions)
        };
        if control.is_stop_requested() {
            control.set_state(crate::progress::ScanState::Cancelled);
        } else {
            control.set_state(crate::progress::ScanState::Finished);
        }
        control.emit_stage("done", "扫描结束");
        Ok(result)
    }
}

/// 拆分排除项：普通路径，与 glob 模式（含 `*`/`?`/`[`；`DEFAULT` 展开为常见排除项）。
pub(crate) struct ExcludeSpec {
    paths: Vec<PathBuf>,
    globs: Vec<glob::Pattern>,
}

pub(crate) fn expand_excludes(excluded: &[PathBuf]) -> ExcludeSpec {
    let mut paths = Vec::new();
    let mut raw: Vec<String> = Vec::new();
    for e in excluded {
        let s = e.to_string_lossy().to_string();
        if s.trim().eq_ignore_ascii_case("DEFAULT") {
            for d in ["*/.git/*", "*/node_modules/*", "*/$RECYCLE.BIN/*", "*/.Trash-*/*", "C:/Windows/*", "C:/Program Files/*", "C:/Program Files (x86)/*"] {
                raw.push(d.to_string());
            }
        } else if s.contains('*') || s.contains('?') || s.contains('[') {
            raw.push(s.replace('\\', "/"));
        } else {
            paths.push(e.clone());
        }
    }
    let mut globs = Vec::new();
    for g in &raw {
        if let Ok(p) = glob::Pattern::new(g) {
            globs.push(p);
        }
        // `*/dir/*` 形式：中间的 `*/` 允许为零层目录，例如根下直接的 node_modules
        if g.contains("*/") {
            let alt = g.replace("*/", "");
            if let Ok(p) = glob::Pattern::new(&alt) {
                globs.push(p);
            }
        }
    }
    // Compile the matching directory itself once as well (`*/dir/*` → `*/dir`).
    let dirs: Vec<_> = globs.iter()
        .filter(|g| g.as_str().ends_with("/*"))
        .filter_map(|g| glob::Pattern::new(g.as_str().trim_end_matches("/*")).ok())
        .collect();
    globs.extend(dirs);
    ExcludeSpec { paths, globs }
}

fn glob_matches(spec: &ExcludeSpec, path: &Path) -> bool {
    if spec.globs.is_empty() {
        return false;
    }
    let s = path.to_string_lossy().replace('\\', "/");
    let opts = glob::MatchOptions { case_sensitive: !cfg!(windows), require_literal_separator: false, require_literal_leading_dot: false };
    spec.globs.iter().any(|g| g.matches_with(&s, opts))
}

impl ExcludeSpec {
    /// A non-link-following walk can resolve each scan root and exclusion once
    /// instead of opening every file just to compare canonical path prefixes.
    pub(crate) fn for_walk(&self, root: &Path) -> impl Fn(&Path) -> bool {
        let resolved = (!self.paths.is_empty()).then(|| root.canonicalize().ok()).flatten();
        let mut prefixes = self.paths.clone();
        if let Some(base) = resolved {
            for path in &self.paths {
                if crate::cloud_file::is_local(path) && let Ok(excluded) = path.canonicalize() {
                    if let Ok(relative) = excluded.strip_prefix(&base) {
                        prefixes.push(root.join(relative));
                    } else if base.starts_with(excluded) {
                        prefixes.push(root.to_path_buf());
                    }
                }
            }
        }
        move |path| prefixes.iter().any(|p| path.starts_with(p)) || glob_matches(self, path)
    }
}

fn is_under_excluded_spec(path: &Path, spec: &ExcludeSpec) -> bool {
    if glob_matches(spec, path) {
        return true;
    }
    spec.paths.iter().any(|e| {
        if path.starts_with(e) {
            return true;
        }
        // 排除项可能是相对写法或含 ..，做一次规范化比较
        if !crate::cloud_file::is_local(path) || !crate::cloud_file::is_local(e) { return false; }
        match (path.canonicalize(), e.canonicalize()) {
            (Ok(p), Ok(x)) => p.starts_with(&x),
            _ => false,
        }
    })
}

/// 对所有工具统一应用排除路径（含自实现工具与磁盘占用）。
pub fn filter_result_by_excluded(result: ToolResult, excluded: &[PathBuf]) -> ToolResult {
    if excluded.is_empty() {
        return result;
    }
    let spec = expand_excludes(excluded);
    match result {
        ToolResult::Duplicates { groups, incomplete } => {
            let mut out = Vec::new();
            for g in groups {
                let key = g.key.clone();
                let any_ref = g.files.iter().any(|f| f.is_reference);
                let files: Vec<_> = g
                    .files
                    .into_iter()
                    .filter(|f| { !is_under_excluded_spec(&f.path, &spec) })
                    .collect();
                let non_ref = files.iter().filter(|f| !f.is_reference).count();
                if files.len() >= 2 && (!any_ref || non_ref >= 1) {
                    let mut ng = crate::reclaim::finalize_group(files);
                    ng.key = key;
                    out.push(ng);
                }
            }
            ToolResult::Duplicates { groups: out, incomplete }
        }
        ToolResult::Flat { items, incomplete, tool } => ToolResult::Flat {
            items: items
                .into_iter()
                .filter(|i| !is_under_excluded_spec(&i.path, &spec))
                .collect(),
            incomplete,
            tool,
        },
        ToolResult::DiskUsage { root, incomplete } => {
            if is_under_excluded_spec(&root.path, &spec) {
                let mut r = root;
                r.logical_size = 0;
                r.allocated_size = 0;
                r.children.clear();
                return ToolResult::DiskUsage { root: r, incomplete };
            }
            ToolResult::DiskUsage { root: prune_disk(root, &spec), incomplete }
        }
        other => other,
    }
}

fn prune_disk(mut node: DiskNode, spec: &ExcludeSpec) -> DiskNode {
    node.children.retain(|c| !is_under_excluded_spec(&c.path, spec));
    node.children = node
        .children
        .into_iter()
        .map(|c| if c.is_dir { prune_disk(c, spec) } else { c })
        .collect();
    if node.is_dir {
        node.logical_size = node.children.iter().map(|c| c.logical_size).sum();
        node.allocated_size = node.children.iter().map(|c| c.allocated_size).sum();
    }
    node
}
