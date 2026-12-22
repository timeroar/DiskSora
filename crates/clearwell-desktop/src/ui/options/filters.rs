use super::*;

const UNITS: [(&str, u64); 5] = [
    ("TiB", 1 << 40),
    ("GiB", 1 << 30),
    ("MiB", 1 << 20),
    ("KiB", 1 << 10),
    ("B", 1),
];

fn size_text(key: &str, value: &Value, optional: bool) -> String {
    let Some(n) = value.as_u64() else {
        return String::new();
    };
    if (key == "max_size" && n == u64::MAX) || (!optional && key == "min_size" && n == 1) {
        return String::new();
    }
    for (label, factor) in UNITS {
        if n >= factor && n % factor == 0 {
            return format!("{} {label}", n / factor);
        }
    }
    format!("{n} B")
}

fn size_value(key: &str, raw: &str, optional: bool) -> anyhow::Result<Value> {
    let text = raw.trim();
    if text.is_empty() {
        return Ok(if optional {
            Value::Null
        } else if key == "max_size" {
            u64::MAX.into()
        } else {
            1.into()
        });
    }
    let (digits, unit) = text.split_at(
        text.find(|c: char| !c.is_ascii_digit() && c != '.')
            .unwrap_or(text.len()),
    );
    let factor: u128 = match unit.trim().to_ascii_lowercase().as_str() {
        "" | "b" => 1,
        "k" | "kb" | "kib" => 1 << 10,
        "m" | "mb" | "mib" => 1 << 20,
        "g" | "gb" | "gib" => 1 << 30,
        "t" | "tb" | "tib" => 1 << 40,
        _ => anyhow::bail!("unit"),
    };
    let (whole, fraction) = digits.split_once('.').unwrap_or((digits, ""));
    anyhow::ensure!(!whole.is_empty() && fraction.len() <= 10 && !digits.ends_with('.'));
    let denominator = 10u128.pow(fraction.len() as u32);
    let numerator = if fraction.is_empty() {
        0
    } else {
        fraction.parse::<u64>()? as u128 * factor
    };
    // Round inward so an inclusive range cannot admit files outside the typed bounds.
    let fractional = if key == "min_size" {
        numerator.div_ceil(denominator)
    } else {
        numerator / denominator
    };
    anyhow::ensure!(factor > 1 || numerator == 0);
    let bytes = whole.parse::<u64>()? as u128 * factor + fractional;
    Ok(u64::try_from(bytes)?.into())
}

fn paths_text(paths: &[PathBuf]) -> String {
    paths
        .iter()
        .map(|p| {
            let name = p.display().to_string();
            if name.contains(';') || name.contains('"') {
                format!("\"{}\"", name.replace('"', "\"\""))
            } else {
                name
            }
        })
        .collect::<Vec<_>>()
        .join("; ")
}

pub(super) fn input_text(key: &str, value: &Value, section: Section) -> String {
    match key {
        "min_size" | "max_size" => size_text(key, value, section == Section::Select),
        "included" | "excluded" | "reference" | "excluded_globs" => {
            paths_text(&serde_json::from_value::<Vec<PathBuf>>(value.clone()).unwrap_or_default())
        }
        "allowed_extensions" | "excluded_extensions" => display(value).replace('\n', "; "),
        _ => display(value),
    }
}

pub(super) fn read_input(f: &Field, raw: &str, section: Section) -> anyhow::Result<Value> {
    if raw == input_text(f.key, &f.value, section) {
        return Ok(f.value.clone());
    }
    match f.key {
        "min_size" | "max_size" => size_value(f.key, raw, section == Section::Select),
        "included" | "excluded" | "reference" | "excluded_globs" => {
            anyhow::ensure!(raw.matches('"').count().is_multiple_of(2));
            Ok(serde_json::to_value(launch::parse_paths(raw))?)
        }
        "allowed_extensions" | "excluded_extensions" => Ok(serde_json::to_value(
            dupclean_engine::util::extension_tokens(raw).collect::<Vec<_>>(),
        )?),
        _ => parse(&f.value, raw, false),
    }
}

pub(super) fn hint(key: &str, section: Section) -> String {
    match key {
        "name" => t("prefs.name_example"),
        "included" => t("ph.include"),
        "excluded" => t("ph.exclude"),
        "reference" => t("ph.reference"),
        "excluded_globs" => "*.tmp; *.bak; DEFAULT".into(),
        "allowed_extensions" => t("ph.allow_ext"),
        "excluded_extensions" => t("ph.deny_ext"),
        "min_size" if section.has_filters() => "1 B".into(),
        "min_size" | "max_size" => t("filter.any"),
        _ => String::new(),
    }
}

pub(super) fn visible(tool: ToolKind, key: &str) -> bool {
    match key {
        "reference" => matches!(tool, Duplicates | SimilarImages | SimilarVideos | SameMusic),
        "min_size" | "max_size" => !matches!(tool, BadNames | InvalidSymlinks),
        _ => true,
    }
}

pub(super) fn browse(i: usize, input: Entity<InputState>, cx: &Context<Desktop>) -> Button {
    button(("add-folders", i))
        .label(t("btn.browse"))
        .on_click(cx.listener(move |_, _, window, cx| {
            if let Some(picked) = rfd::FileDialog::new().pick_folders() {
                let mut paths = launch::parse_paths(&input.read(cx).value());
                for path in picked {
                    if !paths.contains(&path) {
                        paths.push(path);
                    }
                }
                input.update(cx, |s, cx| s.set_value(paths_text(&paths), window, cx));
            }
        }))
}

#[cfg(test)]
mod tests {
    use super::{PathBuf, Value, launch, paths_text, size_text, size_value};
    #[test]
    fn readable_size_bounds_round_trip_without_precision_loss() {
        for (key, n) in [("min_size", 1), ("max_size", u64::MAX)] {
            assert_eq!(size_text(key, &n.into(), false), "");
            assert_eq!(size_value(key, "", false).unwrap(), n);
        }
        for n in [0, 127, 1024, 100 << 20, 5 << 30, u64::MAX - 1] {
            let text = size_text("max_size", &n.into(), false);
            assert_eq!(size_value("max_size", &text, false).unwrap(), n);
        }
        assert_eq!(size_value("min_size", "1.5 GB", false).unwrap(), 1536 << 20);
        assert_eq!(size_value("max_size", "", true).unwrap(), Value::Null);
        for input in [
            "-2",
            "9999999999999999999 GB",
            "0.1B",
            "2MiBa",
            "4..2",
            "1.",
        ] {
            assert!(size_value("max_size", input, false).is_err());
        }
    }
    #[test]
    fn paths_preserve_spaces_and_semicolons() {
        let paths = [
            PathBuf::from(r"F:\work; 2026"),
            PathBuf::from(r"F:\two words"),
        ];
        assert_eq!(launch::parse_paths(&paths_text(&paths)), paths);
    }
}
