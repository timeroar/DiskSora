use anyhow::{Result, ensure};
use disksora_engine::config::AppConfig;
#[cfg(test)]
use disksora_engine::config::Preset;
use std::path::PathBuf;

pub fn load(portable: Option<PathBuf>) -> (AppConfig, Option<bool>) {
    let mut cfg = AppConfig {
        portable_root: portable.clone(),
        ..Default::default()
    };
    let mut theme = None;
    if let Ok(data) = std::fs::read(cfg.config_dir().join("settings.json"))
        && let Ok(json) = serde_json::from_slice::<serde_json::Value>(&data)
        && let Ok(saved) = serde_json::from_value::<AppConfig>(json.clone())
    {
        cfg = saved;
        cfg.portable_root = portable;
        theme = match json.get("desktop_theme").and_then(|v| v.as_str()) {
            Some("light") => Some(false),
            Some("dark") => Some(true),
            Some("system") => None,
            _ => cfg.dark_theme.then_some(true),
        };
    }
    (cfg, theme)
}

pub fn save(cfg: &AppConfig, theme: Option<bool>) -> Result<()> {
    let dir = cfg.config_dir();
    std::fs::create_dir_all(&dir)?;
    let path = dir.join("settings.json");
    let mut json = if path.exists() {
        let data = std::fs::read(&path)?;
        ensure!(
            serde_json::from_slice::<AppConfig>(&data).is_ok(),
            "原配置无法读取，未覆盖"
        );
        serde_json::from_slice(&data)?
    } else {
        serde_json::json!({})
    };
    let obj = json
        .as_object_mut()
        .ok_or_else(|| anyhow::anyhow!("配置格式无效"))?;
    obj.extend(serde_json::to_value(cfg)?.as_object().unwrap().clone());
    let mode = match theme {
        Some(true) => "dark",
        Some(false) => "light",
        None => "system",
    };
    obj.insert("desktop_theme".into(), mode.into());
    let tmp = dir.join(format!("settings-{}.tmp", std::process::id()));
    std::fs::write(&tmp, serde_json::to_vec_pretty(&json)?)?;
    std::fs::rename(tmp, path)?;
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn settings_compatible_with_legacy_and_preserve_extra_fields() {
        let tmp = tempfile::tempdir().unwrap();
        let root = Some(tmp.path().to_owned());
        let (mut cfg, _) = load(root.clone());
        cfg.language = "zh-TW".into();
        cfg.accent_index = 3;
        cfg.tree_name_width = Some(415.);
        let cache = tmp.path().join("custom");
        cfg.cache_override = Some(cache.clone());
        cfg.presets.push(Preset {
            name: "样本".into(),
            ..Default::default()
        });
        save(&cfg, Some(false)).unwrap();
        let path = cfg.config_dir().join("settings.json");
        let mut json: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        json["extra"] = 42.into();
        std::fs::write(&path, serde_json::to_vec(&json).unwrap()).unwrap();
        let (read, theme) = load(root);
        assert_eq!(read.language, "zh-TW");
        assert_eq!(read.cache_dir(), cache);
        assert_eq!(read.accent_index, 3);
        assert_eq!(read.tree_name_width, Some(415.));
        assert_eq!(read.presets[0].name, "样本");
        assert_eq!(theme, Some(false));
        save(&read, None).unwrap();
        let data = std::fs::read(&path).unwrap();
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&data).unwrap()["extra"],
            42
        );
        assert!(serde_json::from_slice::<AppConfig>(&data).is_ok());
        std::fs::write(&path, b"broken").unwrap();
        assert!(save(&read, None).is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"broken");
    }
}
