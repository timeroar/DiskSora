use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use crate::tools::options::{
    BrokenFilesOptions, DiskUsageOptions, ExifOptions, SameMusicOptions, SimilarImagesOptions,
    SimilarVideosOptions, VideoOptimizerOptions,
};
use crate::selection::CustomSelectRule;
use crate::tools::duplicates::DuplicateOptions;
use crate::tools::empty_files::EmptyFileOptions;
use crate::tools::bad_names::BadNameOptions;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppConfig {
    pub language: String,
    pub dark_theme: bool,
    pub ui_scale: f32,
    pub play_sound_on_complete: bool,
    pub hide_hard_links: bool,
    pub default_to_trash: bool,
    pub portable_root: Option<PathBuf>,
    pub thread_number: usize,
    pub recent_paths: Vec<PathBuf>,
    pub recent_scan_times: Vec<String>,
    pub presets: Vec<Preset>,
    #[serde(default = "default_true")]
    pub remember_window_size: bool,
    #[serde(default)]
    pub toolbar_icons_only: bool,
    #[serde(default = "default_true")]
    pub use_cache: bool,
    #[serde(default)]
    pub cache_override: Option<PathBuf>,
    #[serde(default)]
    pub accent_index: usize,
    #[serde(default)]
    pub notify_on_complete: bool,
    #[serde(default)]
    pub window_width: f32,
    #[serde(default)]
    pub window_height: f32,
    #[serde(default = "default_col_name")]
    pub col_name_width: f32,
    #[serde(default)]
    pub tree_name_width: Option<f32>,
    #[serde(default = "default_col_meta")]
    pub col_meta_width: f32,
    #[serde(default)]
    pub custom_select: CustomSelectRule,
}

fn default_col_name() -> f32 { 360.0 }
fn default_col_meta() -> f32 { 160.0 }


fn default_true() -> bool { true }

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Preset {
    pub name: String,
    pub included: Vec<PathBuf>,
    pub excluded: Vec<PathBuf>,
    pub excluded_globs: Vec<String>,
    pub reference: Vec<PathBuf>,
    pub allowed_extensions: Vec<String>,
    pub excluded_extensions: Vec<String>,
    pub min_size: u64,
    pub max_size: u64,
    pub recursive: bool,
    #[serde(default)]
    pub duplicate: DuplicateOptions,
    #[serde(default)]
    pub empty_files: EmptyFileOptions,
    #[serde(default)]
    pub bad_names: BadNameOptions,
    #[serde(default)]
    pub big_mode: String,
    #[serde(default = "default_big_count")]
    pub big_count: usize,
    #[serde(default)]
    pub temp_suffixes: Vec<String>,
    #[serde(default)]
    pub similar_images: SimilarImagesOptions,
    #[serde(default)]
    pub similar_videos: SimilarVideosOptions,
    #[serde(default)]
    pub same_music: SameMusicOptions,
    #[serde(default)]
    pub broken_files: BrokenFilesOptions,
    #[serde(default)]
    pub exif: ExifOptions,
    #[serde(default)]
    pub video_optimizer: VideoOptimizerOptions,
    #[serde(default)]
    pub disk_usage: DiskUsageOptions,
}

fn default_big_count() -> usize { 50 }

impl Default for Preset {
    fn default() -> Self {
        Self {
            name: String::new(),
            included: vec![],
            excluded: vec![],
            excluded_globs: vec![],
            reference: vec![],
            allowed_extensions: vec![],
            excluded_extensions: vec![],
            min_size: 1,
            max_size: u64::MAX,
            recursive: true,
            duplicate: Default::default(),
            empty_files: Default::default(),
            bad_names: Default::default(),
            big_mode: "Biggest".into(),
            big_count: 50,
            temp_suffixes: vec![],
            similar_images: Default::default(),
            similar_videos: Default::default(),
            same_music: Default::default(),
            broken_files: Default::default(),
            exif: Default::default(),
            video_optimizer: Default::default(),
            disk_usage: Default::default(),
        }
    }
}


impl Default for AppConfig {
    fn default() -> Self {
        Self {
            language: "zh-CN".into(),
            dark_theme: false,
            ui_scale: 1.0,
            play_sound_on_complete: false,
            hide_hard_links: true,
            default_to_trash: true,
            portable_root: None,
            thread_number: 0,
            recent_paths: vec![],
            recent_scan_times: vec![],
            presets: vec![],
            remember_window_size: true,
            toolbar_icons_only: false,
            use_cache: true,
            cache_override: None,
            accent_index: 0,
            notify_on_complete: true,
            window_width: 1360.0,
            window_height: 860.0,
            col_name_width: 360.0,
            tree_name_width: None,
            col_meta_width: 160.0,
            custom_select: CustomSelectRule::default(),
        }
    }
}

impl AppConfig {
    pub fn config_dir(&self) -> PathBuf {
        if let Some(root) = &self.portable_root {
            return root.join("config");
        }
        directories::ProjectDirs::from("cn", "timeroar", "DiskSora")
            .map(|d| d.config_dir().to_path_buf())
            .unwrap_or_else(|| PathBuf::from(".").join("config"))
    }

    pub fn cache_dir(&self) -> PathBuf {
        if let Some(path) = &self.cache_override {
            return path.clone();
        }
        if let Some(root) = &self.portable_root {
            return root.join("cache");
        }
        directories::ProjectDirs::from("cn", "timeroar", "DiskSora")
            .map(|d| d.cache_dir().to_path_buf())
            .unwrap_or_else(|| PathBuf::from(".").join("cache"))
    }
}

/// Krokiet 12.0.2 对齐的 27 种语言代码（显示名由界面层翻译）。
pub const SUPPORTED_LANGS: &[&str] = &[
    "zh-CN", "zh-TW", "en", "ar", "bg", "cs", "de", "el", "es-ES", "fa", "fr", "hi", "id",
    "it", "ja", "ko", "nl", "no", "pl", "pt-BR", "pt-PT", "ro", "ru", "sv-SE", "tr", "uk", "vi",
];
