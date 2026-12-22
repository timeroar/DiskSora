use crate::model::DiskNode;
use crate::progress::ScanControl;
use crate::tools::options::DiskUsageOptions;
use anyhow::Result;
use std::path::{Path, PathBuf};

use super::space_tree::LiveSpace;
use crate::scan::expand_excludes;
use crate::util::walk_filtered;

fn allocated_size(meta: &std::fs::Metadata) -> u64 {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        meta.blocks().saturating_mul(512)
    }
    // Windows: keep the legacy field but never open a file for allocation data.
    #[cfg(not(unix))]
    meta.len()
}

pub fn scan_disk_usage(root: &Path, control: &ScanControl) -> Result<(DiskNode, bool)> {
    scan_disk_usage_live(root, &[], None, control)
}

/// Fold each finished branch into the snapshot while publishing every entry
/// immediately. No second traversal, and no tree lock during disk I/O or pause.
pub(crate) fn scan_disk_usage_live(
    root: &Path,
    excluded: &[PathBuf],
    live: Option<&LiveSpace>,
    control: &ScanControl,
) -> Result<(DiskNode, bool)> {
    if let Some(space) = live {
        *space.lock() = Default::default();
    }
    crate::cloud_file::require_local(root)?;
    let meta = root.symlink_metadata()?;
    let skip = expand_excludes(excluded);
    let excluded = skip.for_walk(root);
    let mut parents: Vec<(DiskNode, usize)> = Vec::new();
    let entries = walk_filtered(root, true, control, 0, |e| {
        (e.file_type().is_dir() || e.file_type().is_file()) && !excluded(e.path())
    });
    for entry in entries {
        while parents.len() > entry.depth {
            close_branch(&mut parents);
        }
        let is_dir = entry.metadata.is_dir();
        let name = entry.path.file_name().unwrap_or(entry.path.as_os_str());
        let size = if is_dir { 0 } else { entry.metadata.len() };
        let id = live.map_or(0, |space| {
            let parent = parents.last().map_or(0, |p| p.1);
            space.lock().push_entry(parent, &entry)
        });
        let node = DiskNode {
            name: name.to_string_lossy().into_owned(),
            path: entry.path,
            logical_size: size,
            allocated_size: if is_dir { 0 } else { allocated_size(&entry.metadata) },
            is_dir,
            children: Vec::new(),
        };
        if !is_dir && let Some((parent, _)) = parents.last_mut() {
            parent.children.push(node);
        } else {
            parents.push((node, id));
        }
    }
    while parents.len() > 1 {
        close_branch(&mut parents);
    }
    let mut result = parents.pop().map(|p| p.0).unwrap_or_else(|| DiskNode {
        name: root.file_name().unwrap_or(root.as_os_str()).to_string_lossy().into_owned(),
        path: root.to_owned(),
        logical_size: 0,
        allocated_size: 0,
        is_dir: meta.is_dir(),
        children: Vec::new(),
    });
    finish_node(&mut result);
    Ok((result, control.is_stop_requested()))
}

fn close_branch(stack: &mut Vec<(DiskNode, usize)>) {
    let (mut child, _) = stack.pop().expect("open branch");
    finish_node(&mut child);
    stack.last_mut().expect("parent branch").0.children.push(child);
}

fn finish_node(node: &mut DiskNode) {
    if node.is_dir {
        node.children.sort_by_key(|c| std::cmp::Reverse(c.logical_size));
        for child in &node.children {
            node.logical_size = node.logical_size.saturating_add(child.logical_size);
            node.allocated_size = node.allocated_size.saturating_add(child.allocated_size);
        }
    }
}

/// 矩形树图 / 旭日图共用的可视单元。
#[derive(Debug, Clone)]
pub struct TreemapRect {
    pub path: PathBuf,
    pub name: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub size: u64,
    pub is_dir: bool,
}

/// 旭日图扇区（极坐标）。
#[derive(Debug, Clone)]
pub struct SunburstSector {
    pub path: PathBuf,
    pub name: String,
    pub size: u64,
    pub is_dir: bool,
    pub depth: u32,
    pub start_angle: f32, // radians, 0 = top, clockwise
    pub end_angle: f32,
    pub inner_r: f32, // 0..1
    pub outer_r: f32,
}

/// 仅布局当前层子项（目录与文件都可点），便于缩放进入。
pub fn layout_treemap(node: &DiskNode, x: f32, y: f32, w: f32, h: f32, out: &mut Vec<TreemapRect>) {
    layout_treemap_with_detail(node, x, y, w, h, 0.0, out);
}

pub fn layout_treemap_with_detail(
    node: &DiskNode,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    group_ratio: f64,
    out: &mut Vec<TreemapRect>,
) {
    if !node.is_dir || node.children.is_empty() {
        out.push(TreemapRect {
            path: node.path.clone(),
            name: node.name.clone(),
            x,
            y,
            w,
            h,
            size: node.logical_size,
            is_dir: node.is_dir,
        });
        return;
    }
    let children = group_small_children(node, group_ratio);
    let total: u64 = children.iter().map(|c| c.logical_size.max(1)).sum::<u64>().max(1);
    let mut cursor = 0.0f32;
    let horizontal = w >= h;
    for child in &children {
        let ratio = child.logical_size.max(1) as f64 / total as f64;
        if horizontal {
            let cw = (w as f64 * ratio) as f32;
            out.push(TreemapRect {
                path: child.path.clone(),
                name: child.name.clone(),
                x: x + cursor,
                y,
                w: cw.max(0.002),
                h,
                size: child.logical_size,
                is_dir: child.is_dir,
            });
            cursor += cw;
        } else {
            let ch = (h as f64 * ratio) as f32;
            out.push(TreemapRect {
                path: child.path.clone(),
                name: child.name.clone(),
                x,
                y: y + cursor,
                w,
                h: ch.max(0.002),
                size: child.logical_size,
                is_dir: child.is_dir,
            });
            cursor += ch;
        }
    }
}

fn group_small_children(node: &DiskNode, group_ratio: f64) -> Vec<std::borrow::Cow<'_, DiskNode>> {
    use std::borrow::Cow;
    if group_ratio <= 0.0 || !node.is_dir {
        return node.children.iter().map(Cow::Borrowed).collect();
    }
    let parent = node.logical_size.max(1) as f64;
    let threshold = (parent * group_ratio).max(1.0);
    let mut kept = Vec::new();
    let mut other_logical = 0u64;
    let mut other_alloc = 0u64;
    let mut other_count = 0usize;
    for c in &node.children {
        if c.logical_size as f64 >= threshold {
            kept.push(Cow::Borrowed(c));
        } else {
            other_logical += c.logical_size;
            other_alloc += c.allocated_size;
            other_count += 1;
        }
    }
    if other_count > 0 && other_logical > 0 {
        kept.push(Cow::Owned(DiskNode {
            path: node.path.join("__other__"),
            name: format!("其他({other_count})"),
            logical_size: other_logical,
            allocated_size: other_alloc,
            is_dir: false,
            children: vec![],
        }));
    }
    kept.sort_by(|a, b| b.logical_size.cmp(&a.logical_size));
    kept
}

/// 构建多层旭日/环形扇区。
pub fn layout_sunburst(
    node: &DiskNode,
    max_levels: u32,
    group_ratio: f64,
    out: &mut Vec<SunburstSector>,
) {
    let levels = max_levels.clamp(2, 8);
    let inner_hole = 0.18f32;
    let ring_span = (0.98 - inner_hole) / levels as f32;
    layout_sunburst_rec(
        node,
        0,
        levels,
        0.0, // from top, clockwise
        std::f32::consts::TAU,
        inner_hole,
        ring_span,
        group_ratio,
        out,
    );
}

fn layout_sunburst_rec(
    node: &DiskNode,
    depth: u32,
    max_levels: u32,
    a0: f32,
    a1: f32,
    inner_hole: f32,
    ring_span: f32,
    group_ratio: f64,
    out: &mut Vec<SunburstSector>,
) {
    if depth >= max_levels || !node.is_dir || node.children.is_empty() {
        return;
    }
    let children = group_small_children(node, group_ratio);
    let total: u64 = children.iter().map(|c| c.logical_size.max(1)).sum::<u64>().max(1);
    let span = a1 - a0;
    let mut cursor = a0;
    let inner_r = inner_hole + depth as f32 * ring_span;
    // 环与环之间不留缝：子环内缘紧贴父环外缘，避免深层扇区看起来像脱离圆环的游离色块
    let outer_r = inner_r + ring_span;
    for child in &children {
        let ratio = child.logical_size.max(1) as f64 / total as f64;
        let next = cursor + span * ratio as f32;
        if next - cursor > 0.0005 {
            // 单子目录链（如 b/sub/small.bin）直接画到文件，避免多一层短弧在外圈伸出成色块
            let display = unwrap_single_child_chain(child);
            out.push(SunburstSector {
                path: display.path.clone(),
                name: display.name.clone(),
                size: display.logical_size,
                is_dir: display.is_dir,
                depth,
                start_angle: cursor,
                end_angle: next,
                inner_r,
                outer_r,
            });
            if display.is_dir && depth + 1 < max_levels {
                layout_sunburst_rec(
                    display,
                    depth + 1,
                    max_levels,
                    cursor,
                    next,
                    inner_hole,
                    ring_span,
                    group_ratio,
                    out,
                );
            }
        }
        cursor = next;
    }
}

/// 若目录只有一个子项，则沿链下钻到文件或多子目录，减少旭日图无意义的薄环。
fn unwrap_single_child_chain(node: &DiskNode) -> &DiskNode {
    let mut cur = node;
    while cur.is_dir && cur.children.len() == 1 {
        cur = &cur.children[0];
    }
    cur
}

/// 把旭日扇区画成 RGBA 图（环形，非矩形）。
pub fn paint_sunburst_rgba(sectors: &[SunburstSector], size: u32) -> Vec<u8> {
    let size = size.max(64);
    let mut buf = vec![0u8; (size as usize) * (size as usize) * 4];
    let cx = (size as f32 - 1.0) / 2.0;
    let cy = (size as f32 - 1.0) / 2.0;
    let max_r = (size as f32) / 2.0 - 1.0;
    for y in 0..size {
        for x in 0..size {
            let dx = x as f32 - cx;
            let dy = y as f32 - cy;
            let r = (dx * dx + dy * dy).sqrt() / max_r;
            if r > 0.99 || r < 0.02 {
                continue;
            }
            // angle: 0 at top, clockwise (match layout)
            let mut ang = dx.atan2(-dy); // [-pi, pi], 0=top, + = clockwise on screen
            if ang < 0.0 {
                ang += std::f32::consts::TAU;
            }
            if let Some((i, s)) = sectors.iter().enumerate().rev().find(|(_, s)| {
                let in_angle = angle_in_span(ang, s.start_angle, s.end_angle);
                in_angle && r >= s.inner_r && r <= s.outer_r
            }) {
                let hue = ((i as f32) * 37.0) % 360.0;
                let (rr, gg, bb) = hsv_to_rgb(hue, 0.55, 0.70 - s.depth as f32 * 0.04);
                let idx = ((y * size + x) * 4) as usize;
                buf[idx] = rr;
                buf[idx + 1] = gg;
                buf[idx + 2] = bb;
                buf[idx + 3] = 255;
            }
        }
    }
    // soft ring separators
    for y in 0..size {
        for x in 0..size {
            let dx = x as f32 - cx;
            let dy = y as f32 - cy;
            let r = (dx * dx + dy * dy).sqrt() / max_r;
            for s in sectors {
                if (r - s.inner_r).abs() < 0.0025 || (r - s.outer_r).abs() < 0.0025 {
                    let idx = ((y * size + x) * 4) as usize;
                    if buf[idx + 3] > 0 {
                        // 分隔线只轻微压暗，避免深层扇区与父环之间出现近黑缝，看起来像脱离圆环
                        buf[idx] = (buf[idx] as u16 * 9 / 10) as u8;
                        buf[idx + 1] = (buf[idx + 1] as u16 * 9 / 10) as u8;
                        buf[idx + 2] = (buf[idx + 2] as u16 * 9 / 10) as u8;
                    }
                }
            }
        }
    }
    buf
}

fn angle_in_span(ang: f32, a0: f32, a1: f32) -> bool {
    let mut span = a1 - a0;
    // 单个子项会占满整圈。终点若是 TAU，先折回 0 会把跨度算成 0，整圈就画不出来。
    if span >= std::f32::consts::TAU - 1e-4 {
        return true;
    }
    if span < 0.0 {
        span += std::f32::consts::TAU;
    }
    let mut d = ang - a0;
    while d < 0.0 {
        d += std::f32::consts::TAU;
    }
    while d >= std::f32::consts::TAU {
        d -= std::f32::consts::TAU;
    }
    d <= span + 1e-4
}

fn hsv_to_rgb(h: f32, s: f32, v: f32) -> (u8, u8, u8) {
    let c = v * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = v - c;
    let (r, g, b) = if h < 60.0 {
        (c, x, 0.0)
    } else if h < 120.0 {
        (x, c, 0.0)
    } else if h < 180.0 {
        (0.0, c, x)
    } else if h < 240.0 {
        (0.0, x, c)
    } else if h < 300.0 {
        (x, 0.0, c)
    } else {
        (c, 0.0, x)
    };
    (
        ((r + m) * 255.0) as u8,
        ((g + m) * 255.0) as u8,
        ((b + m) * 255.0) as u8,
    )
}

/// 把各角度最外层扇区的外缘齐到同一半径，避免个别深层扇区伸出成鳍状色块。
pub fn fill_sunburst_outer_edge(sectors: &mut [SunburstSector], target_outer: f32) {
    if sectors.is_empty() {
        return;
    }
    let target = target_outer.max(0.5);
    let n = sectors.len();
    let mut is_outer = vec![true; n];
    for i in 0..n {
        let a = &sectors[i];
        for (j, b) in sectors.iter().enumerate() {
            if i == j {
                continue;
            }
            if b.inner_r >= a.outer_r - 1e-3
                && angle_spans_overlap(a.start_angle, a.end_angle, b.start_angle, b.end_angle)
            {
                is_outer[i] = false;
                break;
            }
        }
    }
    for (i, s) in sectors.iter_mut().enumerate() {
        if is_outer[i] {
            s.outer_r = target.max(s.outer_r);
        }
    }
}

fn angle_spans_overlap(a0: f32, a1: f32, b0: f32, b1: f32) -> bool {
    // 只用跨度中点判断，避免相邻扇区在边界角上误判为重叠，导致外缘补齐失败、深层扇区仍伸出成鳍状。
    let mid = |x0: f32, x1: f32| -> f32 {
        let mut span = x1 - x0;
        if span >= std::f32::consts::TAU - 1e-4 {
            return x0;
        }
        if span < 0.0 {
            span += std::f32::consts::TAU;
        }
        let mut ang = x0 + span * 0.5;
        while ang < 0.0 {
            ang += std::f32::consts::TAU;
        }
        while ang >= std::f32::consts::TAU {
            ang -= std::f32::consts::TAU;
        }
        ang
    };
    angle_in_span(mid(a0, a1), b0, b1) || angle_in_span(mid(b0, b1), a0, a1)
}


/// 在归一化坐标 (0..1) 下命中旭日扇区。
pub fn hit_test_sunburst(sectors: &[SunburstSector], nx: f32, ny: f32) -> Option<&SunburstSector> {
    let dx = nx - 0.5;
    let dy = ny - 0.5;
    let r = (dx * dx + dy * dy).sqrt() * 2.0; // 0..~1.4, center=0 edge≈1
    if r > 0.99 || r < 0.02 {
        return None;
    }
    let mut ang = dx.atan2(-dy);
    if ang < 0.0 {
        ang += std::f32::consts::TAU;
    }
    sectors.iter().rev().find(|s| {
        angle_in_span(ang, s.start_angle, s.end_angle)
            && r >= s.inner_r
            && r <= s.outer_r
    })
}

/// 目录逻辑大小合计（用于测试）
pub fn sum_logical(node: &DiskNode) -> u64 {
    if !node.is_dir {
        return node.logical_size;
    }
    node.children.iter().map(sum_logical).sum()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DiskFileKind {
    Folder,
    Audio,
    Video,
    Image,
    Archive,
    Document,
    Code,
    DiskImage,
    Binary,
    Other,
}

pub fn classify_by_extension(path: &Path) -> DiskFileKind {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "mp3" | "flac" | "wav" | "aac" | "ogg" | "m4a" | "wma" | "opus" | "aiff" => DiskFileKind::Audio,
        "mp4" | "mkv" | "avi" | "mov" | "wmv" | "webm" | "m4v" | "flv" | "mpeg" | "mpg" => {
            DiskFileKind::Video
        }
        "jpg" | "jpeg" | "png" | "gif" | "webp" | "bmp" | "tiff" | "tif" | "heic" | "jxl" | "svg" => {
            DiskFileKind::Image
        }
        "zip" | "rar" | "7z" | "tar" | "gz" | "bz2" | "xz" | "tgz" | "cab" => DiskFileKind::Archive,
        "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "txt" | "rtf" | "odt" | "ods"
        | "odp" | "md" | "epub" => DiskFileKind::Document,
        "rs" | "py" | "js" | "ts" | "jsx" | "tsx" | "java" | "c" | "cpp" | "h" | "hpp" | "go"
        | "cs" | "php" | "rb" | "swift" | "kt" | "scala" | "sh" | "bat" | "ps1" | "html" | "css"
        | "json" | "xml" | "yml" | "yaml" | "toml" | "sql" => DiskFileKind::Code,
        "iso" | "img" | "vhd" | "vhdx" | "vmdk" | "dmg" | "qcow2" => DiskFileKind::DiskImage,
        "exe" | "dll" | "so" | "dylib" | "bin" | "o" | "a" | "lib" | "wasm" => DiskFileKind::Binary,
        _ => DiskFileKind::Other,
    }
}

fn classify_by_content(path: &Path) -> DiskFileKind {
    if !crate::cloud_file::is_local(path) {
        return DiskFileKind::Other;
    }
    match infer::get_from_path(path) {
        Ok(Some(info)) => {
            let mime = info.mime_type();
            if mime.starts_with("audio/") {
                DiskFileKind::Audio
            } else if mime.starts_with("video/") {
                DiskFileKind::Video
            } else if mime.starts_with("image/") {
                DiskFileKind::Image
            } else if matches!(
                mime,
                "application/zip"
                    | "application/x-rar-compressed"
                    | "application/x-7z-compressed"
                    | "application/gzip"
                    | "application/x-tar"
                    | "application/x-bzip2"
                    | "application/x-xz"
            ) {
                DiskFileKind::Archive
            } else if matches!(
                mime,
                "application/pdf"
                    | "application/msword"
                    | "application/vnd.openxmlformats-officedocument.wordprocessingml.document"
                    | "application/vnd.ms-excel"
                    | "application/epub+zip"
                    | "text/plain"
            ) {
                DiskFileKind::Document
            } else if matches!(
                mime,
                "application/x-iso9660-image" | "application/x-apple-diskimage"
            ) {
                DiskFileKind::DiskImage
            } else if matches!(
                mime,
                "application/x-executable"
                    | "application/x-msdownload"
                    | "application/x-sharedlib"
                    | "application/x-mach-binary"
            ) {
                DiskFileKind::Binary
            } else if mime.starts_with("text/") {
                DiskFileKind::Document
            } else {
                DiskFileKind::Other
            }
        }
        _ => DiskFileKind::Other,
    }
}

pub fn classify_disk_path(path: &Path, is_dir: bool, size: u64, opts: &DiskUsageOptions) -> DiskFileKind {
    if is_dir {
        return DiskFileKind::Folder;
    }
    let by_ext = classify_by_extension(path);
    if by_ext != DiskFileKind::Other {
        return by_ext;
    }
    // 仅对「扩展名未知」的文件做内容探测（对标 Krokiet）
    match opts.type_detect_mode {
        0 => DiskFileKind::Other,
        1 => {
            if size >= 1024 * 1024 {
                classify_by_content(path)
            } else {
                DiskFileKind::Other
            }
        }
        _ => classify_by_content(path),
    }
}

/// 兼容旧调用：仅扩展名。
pub fn classify_disk_path_simple(path: &Path, is_dir: bool) -> DiskFileKind {
    if is_dir {
        DiskFileKind::Folder
    } else {
        classify_by_extension(path)
    }
}

pub(super) fn kind_allowed(kind: DiskFileKind, opts: &DiskUsageOptions) -> bool {
    match kind {
        DiskFileKind::Folder => opts.type_folder,
        DiskFileKind::Audio => opts.type_audio,
        DiskFileKind::Video => opts.type_video,
        DiskFileKind::Image => opts.type_image,
        DiskFileKind::Archive => opts.type_archive,
        DiskFileKind::Document => opts.type_document,
        DiskFileKind::Code => opts.type_code,
        DiskFileKind::DiskImage => opts.type_disk_image,
        DiskFileKind::Binary => opts.type_binary,
        DiskFileKind::Other => opts.type_other,
    }
}

/// 按类型开关过滤磁盘树；关闭的类型从显示中剔除并重算目录合计。
pub fn filter_by_types(node: &DiskNode, opts: &DiskUsageOptions) -> DiskNode {
    if !node.is_dir {
        let kind = classify_disk_path(&node.path, false, node.logical_size, opts);
        if kind_allowed(kind, opts) {
            return node.clone();
        }
        return DiskNode {
            path: node.path.clone(),
            name: node.name.clone(),
            logical_size: 0,
            allocated_size: 0,
            is_dir: false,
            children: vec![],
        };
    }
    let mut children = Vec::new();
    for c in &node.children {
        if c.is_dir {
            if !opts.type_folder {
                let filtered = filter_by_types(c, opts);
                if filtered.logical_size > 0 || !filtered.children.is_empty() {
                    for gc in filtered.children {
                        children.push(gc);
                    }
                }
            } else {
                let filtered = filter_by_types(c, opts);
                if filtered.logical_size > 0 || !filtered.children.is_empty() || opts.type_folder {
                    children.push(filtered);
                }
            }
        } else {
            let kind = classify_disk_path(&c.path, false, c.logical_size, opts);
            if kind_allowed(kind, opts) {
                children.push(c.clone());
            }
        }
    }
    children.sort_by(|a, b| b.logical_size.cmp(&a.logical_size));
    let logical_size = children.iter().map(|c| c.logical_size).sum();
    let allocated_size = children.iter().map(|c| c.allocated_size).sum();
    DiskNode {
        path: node.path.clone(),
        name: node.name.clone(),
        logical_size,
        allocated_size,
        is_dir: true,
        children,
    }
}

/// 在树中按路径查找子节点（缩放进入）。
pub fn find_child<'a>(node: &'a DiskNode, path: &Path) -> Option<&'a DiskNode> {
    if node.path == path {
        return Some(node);
    }
    for c in &node.children {
        if path == c.path || path.starts_with(&c.path) {
            if let Some(f) = find_child(c, path) {
                return Some(f);
            }
        }
    }
    None
}

/// 细节滑块指数 → 相对父项的归并比例（1/10^exp）。
pub fn detail_group_ratio(opts: &DiskUsageOptions) -> f64 {
    let exp = opts.detail_group_exp.clamp(2, 7);
    10f64.powi(-(exp as i32))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn treemap_shows_directories_at_level() {
        let dir = tempdir().unwrap();
        fs::create_dir(dir.path().join("a")).unwrap();
        fs::write(dir.path().join("a/one.bin"), vec![1u8; 100]).unwrap();
        fs::write(dir.path().join("file.bin"), vec![1u8; 50]).unwrap();
        let control = ScanControl::default();
        let (node, _) = scan_disk_usage(dir.path(), &control).unwrap();
        let mut rects = Vec::new();
        layout_treemap(&node, 0.0, 0.0, 1.0, 1.0, &mut rects);
        assert!(rects.iter().any(|r| r.is_dir && r.name == "a"));
        assert!(rects.iter().any(|r| !r.is_dir && r.name == "file.bin"));
    }

    #[test]
    fn sunburst_has_annular_sectors() {
        let dir = tempdir().unwrap();
        fs::create_dir(dir.path().join("a")).unwrap();
        fs::write(dir.path().join("a/one.bin"), vec![1u8; 200]).unwrap();
        fs::create_dir(dir.path().join("b")).unwrap();
        fs::write(dir.path().join("b/two.bin"), vec![1u8; 100]).unwrap();
        let control = ScanControl::default();
        let (node, _) = scan_disk_usage(dir.path(), &control).unwrap();
        let mut sectors = Vec::new();
        layout_sunburst(&node, 4, 0.0, &mut sectors);
        assert!(sectors.len() >= 2);
        assert!(sectors.iter().all(|s| s.outer_r > s.inner_r));
        assert!(sectors.iter().any(|s| s.inner_r > 0.1));
        let img = paint_sunburst_rgba(&sectors, 64);
        assert_eq!(img.len(), 64 * 64 * 4);
        assert!(img.chunks(4).any(|p| p[3] > 0));
    }

    #[test]
    fn content_detect_classifies_png_without_ext() {
        let dir = tempdir().unwrap();
        // minimal 1x1 PNG
        let png: &[u8] = &[
            0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48,
            0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00,
            0x00, 0x90, 0x77, 0x53, 0xDE, 0x00, 0x00, 0x00, 0x0C, 0x49, 0x44, 0x41, 0x54, 0x08,
            0xD7, 0x63, 0xF8, 0xCF, 0xC0, 0x00, 0x00, 0x00, 0x03, 0x00, 0x01, 0x00, 0x05, 0xFE,
            0xD4, 0xEF, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
        ];
        let p = dir.path().join("noext");
        fs::write(&p, png).unwrap();
        let mut opts = DiskUsageOptions::default();
        opts.type_detect_mode = 2;
        assert_eq!(
            classify_disk_path(&p, false, png.len() as u64, &opts),
            DiskFileKind::Image
        );
        opts.type_detect_mode = 0;
        assert_eq!(
            classify_disk_path(&p, false, png.len() as u64, &opts),
            DiskFileKind::Other
        );
    }
}

#[derive(Debug, Clone)]
pub struct LargestFile {
    pub path: PathBuf,
    pub name: String,
    pub logical_size: u64,
}

#[derive(Debug, Clone)]
pub struct TypeSummary {
    pub kind: DiskFileKind,
    pub count: usize,
    pub logical_size: u64,
}

impl DiskFileKind {
    /// 界面文案键（目录本身不进入类型汇总）。
    pub fn i18n_key(self) -> &'static str {
        match self {
            DiskFileKind::Folder => "opt.type_folder",
            DiskFileKind::Audio => "opt.type_audio",
            DiskFileKind::Video => "opt.type_video",
            DiskFileKind::Image => "opt.type_image",
            DiskFileKind::Archive => "opt.type_archive",
            DiskFileKind::Document => "opt.type_doc",
            DiskFileKind::Code => "opt.type_code",
            DiskFileKind::DiskImage => "opt.type_diskimg",
            DiskFileKind::Binary => "opt.type_bin",
            DiskFileKind::Other => "opt.type_other",
        }
    }

    pub(super) fn file_kinds() -> &'static [DiskFileKind] {
        &[
            DiskFileKind::Audio,
            DiskFileKind::Video,
            DiskFileKind::Image,
            DiskFileKind::Archive,
            DiskFileKind::Document,
            DiskFileKind::Code,
            DiskFileKind::DiskImage,
            DiskFileKind::Binary,
            DiskFileKind::Other,
        ]
    }
}

/// 当前目录树下的文件（不含目录节点），按逻辑大小降序取前 `limit` 个。
pub fn collect_largest_files(node: &DiskNode, limit: usize) -> Vec<LargestFile> {
    let mut files = Vec::new();
    fn walk(n: &DiskNode, out: &mut Vec<LargestFile>) {
        if !n.is_dir {
            out.push(LargestFile {
                path: n.path.clone(),
                name: n.name.clone(),
                logical_size: n.logical_size,
            });
            return;
        }
        for c in &n.children {
            walk(c, out);
        }
    }
    walk(node, &mut files);
    files.sort_by(|a, b| b.logical_size.cmp(&a.logical_size).then_with(|| a.path.cmp(&b.path)));
    if files.len() > limit {
        files.truncate(limit);
    }
    files
}

/// 按类型汇总当前目录树下的文件数与逻辑大小；目录节点不计入。
pub fn summarize_by_type(node: &DiskNode, opts: &DiskUsageOptions) -> Vec<TypeSummary> {
    use std::collections::HashMap;
    let mut map: HashMap<DiskFileKind, (usize, u64)> = HashMap::new();
    fn walk(n: &DiskNode, opts: &DiskUsageOptions, map: &mut HashMap<DiskFileKind, (usize, u64)>) {
        if !n.is_dir {
            let kind = classify_disk_path(&n.path, false, n.logical_size, opts);
            let e = map.entry(kind).or_insert((0, 0));
            e.0 += 1;
            e.1 = e.1.saturating_add(n.logical_size);
            return;
        }
        for c in &n.children {
            walk(c, opts, map);
        }
    }
    walk(node, opts, &mut map);
    let mut out = Vec::new();
    for &kind in DiskFileKind::file_kinds() {
        if let Some(&(count, logical_size)) = map.get(&kind) {
            if count > 0 {
                out.push(TypeSummary {
                    kind,
                    count,
                    logical_size,
                });
            }
        }
    }
    out.sort_by(|a, b| b.logical_size.cmp(&a.logical_size));
    out
}

#[cfg(test)]
mod largest_type_tests {
    use super::*;
    use std::path::PathBuf;

    fn file(path: &str, size: u64) -> DiskNode {
        let p = PathBuf::from(path);
        DiskNode {
            name: p.file_name().unwrap().to_string_lossy().into(),
            path: p,
            logical_size: size,
            allocated_size: size,
            is_dir: false,
            children: vec![],
        }
    }

    #[test]
    fn largest_files_sorted_and_limited() {
        let root = DiskNode {
            path: PathBuf::from("/r"),
            name: "r".into(),
            logical_size: 60,
            allocated_size: 60,
            is_dir: true,
            children: vec![
                file("/r/a.bin", 10),
                file("/r/b.bin", 40),
                DiskNode {
                    path: PathBuf::from("/r/sub"),
                    name: "sub".into(),
                    logical_size: 10,
                    allocated_size: 10,
                    is_dir: true,
                    children: vec![file("/r/sub/c.txt", 10)],
                },
            ],
        };
        let top = collect_largest_files(&root, 2);
        assert_eq!(top.len(), 2);
        assert_eq!(top[0].path, PathBuf::from("/r/b.bin"));
        assert_eq!(top[1].logical_size, 10);
    }

    #[test]
    fn type_summary_skips_directories() {
        let root = DiskNode {
            path: PathBuf::from("/r"),
            name: "r".into(),
            logical_size: 30,
            allocated_size: 30,
            is_dir: true,
            children: vec![
                file("/r/a.mp3", 10),
                file("/r/b.png", 20),
                DiskNode {
                    path: PathBuf::from("/r/sub"),
                    name: "sub".into(),
                    logical_size: 0,
                    allocated_size: 0,
                    is_dir: true,
                    children: vec![],
                },
            ],
        };
        let opts = DiskUsageOptions::default();
        let s = summarize_by_type(&root, &opts);
        assert!(s.iter().all(|x| x.kind != DiskFileKind::Folder));
        let audio = s.iter().find(|x| x.kind == DiskFileKind::Audio).unwrap();
        assert_eq!(audio.count, 1);
        assert_eq!(audio.logical_size, 10);
        let image = s.iter().find(|x| x.kind == DiskFileKind::Image).unwrap();
        assert_eq!(image.count, 1);
        assert_eq!(image.logical_size, 20);
    }
}
