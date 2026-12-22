//! 27 语界面字符串（自研翻译表；默认 zh-CN；缺键回退 en）
//! 不拷贝 GPL-3.0 Krokiet 界面源码。
use once_cell::sync::Lazy;
use rust_embed::Embed;
use std::collections::HashMap;
use std::sync::RwLock;

#[derive(Embed)]
#[folder = "i18n/"]
struct LangAssets;

static LANG: RwLock<String> = RwLock::new(String::new());
static TABLES: Lazy<HashMap<String, HashMap<String, String>>> = Lazy::new(|| {
    let mut all = HashMap::new();
    for path in LangAssets::iter() {
        let code = path.trim_end_matches(".json").to_string();
        if let Some(file) = LangAssets::get(&path) {
            if let Ok(map) = serde_json::from_slice::<HashMap<String, String>>(file.data.as_ref()) {
                all.insert(code, map);
            }
        }
    }
    all
});

pub fn supported_codes() -> Vec<&'static str> {
    crate::config::SUPPORTED_LANGS.to_vec()
}

pub fn set_language(code: &str) {
    let code = if crate::config::SUPPORTED_LANGS.contains(&code) {
        code.to_string()
    } else {
        "zh-CN".into()
    };
    if let Ok(mut g) = LANG.write() {
        *g = code;
    }
}

pub fn language() -> String {
    let g = LANG.read().map(|g| g.clone()).unwrap_or_default();
    if g.is_empty() {
        "zh-CN".into()
    } else {
        g
    }
}

pub fn lang_display_name(code: &str) -> String {
    TABLES
        .get(code)
        .and_then(|m| m.get("meta.lang_name"))
        .cloned()
        .unwrap_or_else(|| code.to_string())
}

pub fn t(key: &str) -> String {
    let lang = language();
    if let Some(v) = TABLES.get(&lang).and_then(|m| m.get(key)) {
        return v.clone();
    }
    if let Some(v) = TABLES.get("en").and_then(|m| m.get(key)) {
        return v.clone();
    }
    if let Some(v) = TABLES.get("zh-CN").and_then(|m| m.get(key)) {
        return v.clone();
    }
    key.to_string()
}

pub fn window_title(brand: &str, subtitle: &str) -> String {
    format!("{brand} — {subtitle}")
}

pub fn tf(key: &str, pairs: &[(&str, &str)]) -> String {
    let mut s = t(key);
    for (k, v) in pairs {
        s = s.replace(&format!("{{{k}}}"), v);
    }
    s
}

pub fn tool_key(kind: crate::scan::ToolKind) -> &'static str {
    use crate::scan::ToolKind::*;
    match kind {
        Duplicates => "tool.duplicates",
        SimilarImages => "tool.similar_images",
        SimilarVideos => "tool.similar_videos",
        SameMusic => "tool.same_music",
        DiskUsage => "tool.disk_usage",
        BigFiles => "tool.big_files",
        EmptyFiles => "tool.empty_files",
        EmptyFolders => "tool.empty_folders",
        Temporary => "tool.temporary",
        BrokenFiles => "tool.broken_files",
        BadExtensions => "tool.bad_extensions",
        BadNames => "tool.bad_names",
        InvalidSymlinks => "tool.invalid_symlinks",
        ExifRemover => "tool.exif_remover",
        VideoOptimizer => "tool.video_optimizer",
    }
}

pub fn tool_name(kind: crate::scan::ToolKind) -> String {
    t(tool_key(kind))
}

#[test]
fn disksora_titles_in_every_language() {
    assert_eq!(crate::PRODUCT_NAME, "DiskSora");
    assert_eq!(crate::PRODUCT_NAME_EN, "DiskSora");
    for code in supported_codes() {
        // 直接检查各语言表，避免回退译文掩盖缺键。完整匹配可排除新旧名称并存。
        let table = &TABLES[code];
        let brand = &table["app.title"];
        let subtitle = &table["app.subtitle"];
        assert_eq!(brand, "DiskSora", "{code}");
        assert!(!subtitle.trim().is_empty(), "{code}");
        let expected = format!("DiskSora — {subtitle}");
        assert_eq!(window_title(brand, subtitle), expected, "{code}");
        let about = match code {
            "ar" => "حول DiskSora",
            "bg" => "Относно DiskSora",
            "cs" => "O aplikaci DiskSora",
            "de" => "Über DiskSora",
            "el" => "Σχετικά με τον DiskSora",
            "en" => "About DiskSora",
            "es-ES" => "Acerca de DiskSora",
            "fa" => "دربارهٔ DiskSora",
            "fr" => "À propos de DiskSora",
            "hi" => "DiskSora के बारे में",
            "id" => "Tentang DiskSora",
            "it" => "Informazioni su DiskSora",
            "ja" => "DiskSoraについて",
            "ko" => "DiskSora 정보",
            "nl" => "Over DiskSora",
            "no" | "sv-SE" => "Om DiskSora",
            "pl" => "O programie DiskSora",
            "pt-BR" | "pt-PT" => "Sobre DiskSora",
            "ro" => "Despre DiskSora",
            "ru" => "О программе «DiskSora»",
            "tr" => "DiskSora hakkında",
            "uk" => "Про «DiskSora»",
            "vi" => "Giới thiệu DiskSora",
            "zh-CN" => "关于 DiskSora",
            "zh-TW" => "關於 DiskSora",
            _ => panic!("missing expected About title for {code}"),
        };
        assert_eq!(table["label.about_title"], about, "{code}");
    }
}

#[test]
fn app_update_and_uninstaller_translations_match_placeholders() {
    fn placeholders(text: &str) -> Vec<&str> {
        let mut names: Vec<_> = text
            .split('{')
            .skip(1)
            .map(|s| s.split_once('}').unwrap().0)
            .collect();
        names.sort_unstable();
        names
    }

    let en = &TABLES["en"];
    for code in ["zh-CN", "zh-TW"] {
        let table = &TABLES[code];
        for (key, value) in en
            .iter()
            .filter(|(key, _)| key.starts_with("update.") || key.starts_with("software."))
        {
            assert!(!table[key].is_empty(), "{code} {key}");
            assert_eq!(
                placeholders(value),
                placeholders(&table[key]),
                "{code} {key}"
            );
        }
    }
}

#[test]
fn software_navigation_is_complete_and_help_keeps_its_word_joiners() {
    for id in [
        "apps",
        "system",
        "hidden",
        "store",
        "packages",
        "recent",
        "updates",
        "startup",
        "trace",
        "associate",
        "leftovers",
        "quarantine",
    ] {
        for suffix in ["title", "hint", "empty"] {
            let key = format!("software.{id}.{suffix}");
            for locale in ["zh-CN", "zh-TW", "en"] {
                assert!(!TABLES[locale][&key].is_empty(), "{locale} {key}");
            }
        }
    }
    for locale in ["zh-CN", "zh-TW"] {
        assert_eq!(
            TABLES[locale]["help.tool.bad_names"]
                .matches('\u{2060}')
                .count(),
            2
        );
    }
}
