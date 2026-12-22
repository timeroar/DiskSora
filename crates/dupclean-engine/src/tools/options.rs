//! 各工具可调选项（界面与预设共用）。
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SimilarImagesOptions {
    /// 最大汉明差，需求默认 10
    pub max_difference: u32,
    /// 8/16/32/64，默认 16
    pub hash_size: u8,
    /// Mean / Gradient / Blockhash / DoubleGradient / VertGradient / Median
    pub hash_alg: String,
    /// Lanczos3 / Nearest / Triangle / CatmullRom / Gaussian
    pub image_filter: String,
    pub exclude_same_size: bool,
    pub exclude_same_resolution: bool,
    /// Off / MirrorFlip / MirrorFlipRotate90
    pub geometric: String,
}

impl Default for SimilarImagesOptions {
    fn default() -> Self {
        Self {
            max_difference: 10,
            hash_size: 16,
            hash_alg: "Mean".into(),
            image_filter: "Lanczos3".into(),
            exclude_same_size: false,
            exclude_same_resolution: false,
            geometric: "Off".into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SimilarVideosOptions {
    /// 画面 / 音频
    pub audio_mode: bool,
    /// 预设：NearIdentical / Similar / Movies / Custom
    pub preset: String,
    /// 差阈值（画面）
    pub tolerance: i32,
    pub exclude_same_size: bool,
    pub exclude_same_resolution: bool,
    pub skip_forward_amount: u32,
    pub window_duration: u32,
    pub crop_detect: bool,
    pub window_count: u32,
    pub duration_tolerance_pct: f64,
    pub min_matching_windows: f64,
    pub subclip_min_match: f64,
    pub generate_thumbnails: bool,
    pub audio_similarity_percent: f64,
    pub audio_maximum_difference: f64,
    pub audio_length_ratio: f64,
    pub audio_min_duration_seconds: u32,
}

impl Default for SimilarVideosOptions {
    fn default() -> Self {
        Self {
            audio_mode: false,
            preset: "Similar".into(),
            tolerance: 15,
            exclude_same_size: false,
            exclude_same_resolution: false,
            skip_forward_amount: 15,
            window_duration: 10,
            crop_detect: false,
            window_count: 3,
            duration_tolerance_pct: 0.1,
            min_matching_windows: 0.5,
            subclip_min_match: 0.5,
            generate_thumbnails: false,
            audio_similarity_percent: 85.0,
            audio_maximum_difference: 0.2,
            audio_length_ratio: 0.2,
            audio_min_duration_seconds: 10,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SameMusicOptions {
    pub use_fingerprint: bool,
    pub tag_title: bool,
    pub tag_artist: bool,
    pub tag_year: bool,
    pub tag_bitrate: bool,
    pub tag_genre: bool,
    pub tag_length: bool,
    pub approximate_comparison: bool,
    pub maximum_difference: f64,
    pub minimum_segment_duration: f32,
    pub filter_by_similar_titles: bool,
}

impl Default for SameMusicOptions {
    fn default() -> Self {
        Self {
            use_fingerprint: false,
            tag_title: true,
            tag_artist: true,
            tag_year: false,
            tag_bitrate: false,
            tag_genre: false,
            tag_length: false,
            approximate_comparison: false,
            maximum_difference: 2.0,
            minimum_segment_duration: 10.0,
            filter_by_similar_titles: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct BrokenFilesOptions {
    pub image: bool,
    pub audio: bool,
    pub pdf: bool,
    pub archive: bool,
    pub font: bool,
    pub markup: bool,
    pub video_ffprobe: bool,
    pub video_ffmpeg: bool,
}

impl Default for BrokenFilesOptions {
    fn default() -> Self {
        Self {
            image: true,
            audio: true,
            pdf: true,
            archive: true,
            font: true,
            markup: true,
            video_ffprobe: false,
            video_ffmpeg: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ExifOptions {
    /// 忽略标签，默认保留 Orientation
    pub ignored_tags: Vec<String>,
    /// 清理时是否覆盖原文件（默认 false，写副本）
    pub overwrite: bool,
}

impl Default for ExifOptions {
    fn default() -> Self {
        Self {
            ignored_tags: vec!["Orientation".into()],
            overwrite: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct VideoOptimizerOptions {
    /// false=转码 true=裁切
    pub crop_mode: bool,
    pub excluded_codecs: Vec<String>,
    pub overwrite: bool,
    pub generate_thumbnails: bool,
    /// CRF / quality（软件编码走 -crf）
    pub crf: u32,
    /// None / Nvenc / Vaapi / Qsv / VideoToolbox / Amf
    pub hardware_encoder: String,
    /// None / Hqdn3d
    pub noise_reduction: String,
    pub noise_reduction_strength: u32,
    /// 失败时若输出更大则视为失败
    pub fail_if_not_smaller: bool,
    pub limit_video_size: bool,
    pub max_width: u32,
    pub max_height: u32,
    /// 帧率上限；上游 FixParams 无对应字段，仅作界面/预设保存，Optimize 时若>0且无自定义命令则尝试 -filter:v fps=
    pub max_fps: u32,
    /// 自定义 ffmpeg 参数串；空=使用内置转码参数
    pub custom_ffmpeg_command: String,
    /// H264 / H265 / Av1 / Vp9
    pub codec: String,
}

impl Default for VideoOptimizerOptions {
    fn default() -> Self {
        Self {
            crop_mode: false,
            excluded_codecs: vec!["hevc".into(), "h265".into(), "av1".into(), "vp9".into()],
            overwrite: false,
            generate_thumbnails: false,
            crf: 23,
            hardware_encoder: "None".into(),
            noise_reduction: "None".into(),
            noise_reduction_strength: 3,
            fail_if_not_smaller: true,
            limit_video_size: false,
            max_width: 1920,
            max_height: 1080,
            max_fps: 0,
            custom_ffmpeg_command: String::new(),
            codec: "H264".into(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct DiskUsageOptions {
    pub type_folder: bool,
    pub type_audio: bool,
    pub type_video: bool,
    pub type_image: bool,
    pub type_archive: bool,
    pub type_document: bool,
    pub type_code: bool,
    pub type_disk_image: bool,
    pub type_binary: bool,
    pub type_other: bool,
    /// 0=仅扩展名 1=大文件内容(≥1MiB) 2=全部未知扩展名内容探测
    pub type_detect_mode: u8,
    /// 归并小于父项 1/10^exp 的条目，范围 2..=7，默认 6
    pub detail_group_exp: u8,
    /// 旭日图层数 2..=8，默认 6
    pub sunburst_levels: u8,
}

impl DiskUsageOptions {
    pub fn filters_types(&self) -> bool {
        !(self.type_folder && self.type_audio && self.type_video && self.type_image
            && self.type_archive && self.type_document && self.type_code
            && self.type_disk_image && self.type_binary && self.type_other)
    }
}

impl Default for DiskUsageOptions {
    fn default() -> Self {
        Self {
            type_folder: true,
            type_audio: true,
            type_video: true,
            type_image: true,
            type_archive: true,
            type_document: true,
            type_code: true,
            type_disk_image: true,
            type_binary: true,
            type_other: true,
            type_detect_mode: 0,
            detail_group_exp: 6,
            sunburst_levels: 6,
        }
    }
}

impl SimilarVideosOptions {
    /// 应用 Near-identical / Similar / Movies 预设到数值字段。
    pub fn apply_named_preset(&mut self, name: &str) {
        match name {
            "NearIdentical" | "Near-identical" => {
                self.preset = "NearIdentical".into();
                self.tolerance = 5;
                self.skip_forward_amount = 0;
                self.window_duration = 10;
                self.window_count = 5;
                self.duration_tolerance_pct = 0.05;
                self.min_matching_windows = 0.8;
                self.subclip_min_match = 0.8;
            }
            "Movies" => {
                self.preset = "Movies".into();
                self.tolerance = 20;
                self.skip_forward_amount = 60;
                self.window_duration = 20;
                self.window_count = 4;
                self.duration_tolerance_pct = 0.15;
                self.min_matching_windows = 0.4;
                self.subclip_min_match = 0.4;
            }
            "Similar" => {
                self.preset = "Similar".into();
                self.tolerance = 15;
                self.skip_forward_amount = 15;
                self.window_duration = 10;
                self.window_count = 3;
                self.duration_tolerance_pct = 0.1;
                self.min_matching_windows = 0.5;
                self.subclip_min_match = 0.5;
            }
            other => {
                self.preset = if other.is_empty() { "Custom".into() } else { other.into() };
            }
        }
    }
}
