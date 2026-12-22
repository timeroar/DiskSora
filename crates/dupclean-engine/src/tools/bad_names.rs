use serde::{Deserialize, Serialize};
use crate::model::FlatItem;
use crate::live_publish::LiveFlatPublisher;
use crate::progress::ScanControl;
use crate::util::{file_modified_unix, file_size};
use anyhow::Result;
use std::path::PathBuf;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BadNameOptions {
    pub uppercase_ext: bool,
    pub emoji: bool,
    pub trailing_spaces: bool,
    pub non_ascii: bool,
    pub restricted_chars: bool,
    pub repeated_chars: bool,
    pub recursive: bool,
}

impl Default for BadNameOptions {
    fn default() -> Self {
        Self {
            uppercase_ext: true,
            emoji: true,
            trailing_spaces: true,
            non_ascii: false,
            restricted_chars: true,
            repeated_chars: true,
            recursive: true,
        }
    }
}

fn has_emoji(s: &str) -> bool {
    s.chars().any(|c| {
        let u = c as u32;
        (0x1F300..=0x1FAFF).contains(&u) || (0x2600..=0x27BF).contains(&u)
    })
}

fn suggest_name(name: &str, opts: &BadNameOptions) -> String {
    let mut s = name.to_string();
    if opts.trailing_spaces {
        s = s.trim().to_string();
    }
    if opts.restricted_chars {
        s = s
            .chars()
            .map(|c| match c {
                '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*' => '_',
                _ => c,
            })
            .collect();
    }
    if opts.repeated_chars {
        let mut out = String::new();
        let mut prev: Option<char> = None;
        for c in s.chars() {
            if c.is_ascii_alphanumeric() {
                out.push(c);
                prev = Some(c);
                continue;
            }
            if prev == Some(c) {
                continue;
            }
            out.push(c);
            prev = Some(c);
        }
        s = out;
    }
    if opts.uppercase_ext {
        if let Some((stem, ext)) = s.rsplit_once('.') {
            s = format!("{}.{}", stem, ext.to_lowercase());
        }
    }
    if opts.emoji {
        s = s
            .chars()
            .filter(|c| {
                let u = *c as u32;
                !((0x1F300..=0x1FAFF).contains(&u) || (0x2600..=0x27BF).contains(&u))
            })
            .collect();
    }
    if s.is_empty() {
        s = "renamed".into();
    }
    s
}

pub fn find_bad_names(
    roots: &[PathBuf],
    opts: &BadNameOptions,
    control: &ScanControl,
) -> Result<(Vec<FlatItem>, bool)> {
    let mut items = Vec::new();
    let mut incomplete = false;
    let mut live = LiveFlatPublisher::new("不良文件名");
    'outer: for root in roots {
        for entry in crate::util::walk_entries(root, opts.recursive, control) {
            if control.is_stop_requested() {
                incomplete = true;
                break 'outer;
            }
            if !entry.file_type().is_file() {
                continue;
            }
            let path = entry.path().to_path_buf();
            let name = path
                .file_name()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default();
            let mut reasons = Vec::new();
            if opts.uppercase_ext {
                if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
                    if ext.chars().any(|c| c.is_ascii_uppercase()) {
                        reasons.push("大写扩展名");
                    }
                }
            }
            if opts.emoji && has_emoji(&name) {
                reasons.push("Emoji");
            }
            if opts.trailing_spaces && (name.starts_with(' ') || name.ends_with(' ')) {
                reasons.push("首尾空格");
            }
            if opts.non_ascii && name.chars().any(|c| !c.is_ascii()) {
                reasons.push("非ASCII");
            }
            if opts.restricted_chars && name.chars().any(|c| "<>:\"/\\|?*".contains(c)) {
                reasons.push("受限字符");
            }
            if opts.repeated_chars {
                let chars: Vec<char> = name.chars().collect();
                for w in chars.windows(2) {
                    if w[0] == w[1] && !w[0].is_ascii_alphanumeric() {
                        reasons.push("连续重复符号");
                        break;
                    }
                }
            }
            if reasons.is_empty() {
                continue;
            }
            let suggested = suggest_name(&name, opts);
            items.push(FlatItem {
                size: file_size(&path),
                modified: file_modified_unix(&path),
                path,
                extra: reasons.join(", "),
                suggested_name: Some(suggested),
                is_reference: false,
            });
            live.note(control, &items);
        }
    }
    live.flush(control, &items);
    Ok((items, incomplete || control.is_stop_requested()))
}
