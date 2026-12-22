use dupclean_engine::i18n;

pub fn stage_label(stage: &str) -> String {
    let key = format!("stage.{stage}");
    let v = i18n::t(&key);
    if v == key { stage.to_string() } else { v }
}

pub fn localize_scan_error(raw: &str) -> String {
    if let Some(rest) = raw.strip_prefix("scanerr:") {
        let (code, path) = rest.split_once('\t').unwrap_or(("unreadable", rest));
        let kind = match code {
            "permission" => i18n::t("err.permission"),
            _ => i18n::t("err.unreadable"),
        };
        return format!("{kind}: {path}");
    }
    let mut out = raw.to_string();
    if let Some(rest) = out.strip_prefix("严重: ") {
        out = format!("{}: {}", i18n::t("err.critical"), rest);
    }
    // 图片打开失败：保留路径，原因收成短中文
    const IMG_OPEN: &str = "Cannot open image file \"";
    if let Some(idx) = out.find(IMG_OPEN) {
        let after = &out[idx + IMG_OPEN.len()..];
        if let Some((path, reason)) = after.split_once("\": ") {
            let mut reason = reason;
            if let Some(rest) = reason.strip_prefix(IMG_OPEN) {
                if let Some((_, r2)) = rest.split_once("\": ") {
                    reason = r2;
                }
            }
            return format!(
                "{} \"{}\": {}",
                i18n::t("err.image_open"),
                path,
                localize_tool_extra(reason)
            );
        }
    }
    out = localize_tool_extra(&out);
    let map: &[(&str, &str)] = &[
        ("Permission denied", "err.permission"),
        ("permission denied", "err.permission"),
        ("No such file or directory", "err.not_found"),
        ("Access is denied", "err.permission"),
        ("Operation not permitted", "err.not_permitted"),
        ("Cannot open image file", "err.image_open"),
        ("cannot open image file", "err.image_open"),
    ];
    for (en, key) in map {
        if out.contains(en) {
            out = out.replace(en, &i18n::t(key));
        }
    }
    // 去掉 "(os error N)" 这类系统错误码
    while let Some(i) = out.find("(os error ") {
        if let Some(j) = out[i..].find(')') {
            out.replace_range(i..i + j + 1, "");
        } else {
            break;
        }
    }
    out.replace("  ", " ").trim_end().to_string()
}
pub fn localize_tool_extra(raw: &str) -> String {
    if raw.is_empty() {
        return String::new();
    }
    // 大文件工具按「最大/最小」模式列出 N 个文件，标记列说明所列模式，不再把小文件叫「大文件」
    match raw.trim() {
        "大文件" | "最大的文件" => return i18n::t("mark.big_biggest"),
        "小文件" | "最小的文件" => return i18n::t("mark.big_smallest"),
        _ => {}
    }
    let mut out = raw.to_string();
    let map: &[(&str, &str)] = &[
        (
            "probe info not available/file not recognized",
            "err.probe_unavailable",
        ),
        ("probe info not available", "err.probe_unavailable"),
        ("couldn't parse input", "err.parse_failed"),
        ("couldn't parse", "err.parse_failed"),
        ("invalid file structure", "err.parse_failed"),
        ("invalid file", "err.parse_failed"),
        ("Format error decoding Png", "err.format_decode_png"),
        ("Format error decoding Jpeg", "err.format_decode_jpeg"),
        ("Format error decoding", "err.format_decode"),
        ("CRC error", "err.crc"),
        ("Failed to run ffprobe", "err.ffprobe_failed"),
        ("Failed to run ffmpeg", "err.ffmpeg_failed"),
        ("file not recognized", "err.unrecognized"),
        (
            "A panic/crash occurred while processing",
            "err.panic_processing",
        ),
        // 截断/残缺文件：勿把英文半截塞进标记列
        ("unexpected end of file", "err.incomplete_file"),
        ("Unexpected end of file", "err.incomplete_file"),
        ("unexpected end of", "err.incomplete_file"),
        ("Unexpected end of", "err.incomplete_file"),
        ("UnexpectedEof", "err.incomplete_file"),
        ("unexpected eof", "err.incomplete_file"),
        ("failed to fill whole buffer", "err.incomplete_file"),
        ("insufficient image data", "err.incomplete_file"),
    ];
    // 命中已知模式时只回短中文，避免标记列出现「中文: 英文半截」
    for (en, key) in map {
        if out.contains(en) {
            return i18n::t(key);
        }
    }
    for marker in [
        "ChunkType",
        "expected 0x",
        "invalid fi",
        "invalid file",
        "while decoding",
    ] {
        if let Some(i) = out.find(marker) {
            out.truncate(i);
            out = out.trim_end_matches(':').trim().to_string();
            if !out.is_empty() && !out.ends_with('…') {
                out.push('…');
            }
        }
    }
    // 标记列只保留面向用户的短句：中文短语后若仍跟大段英文，截到冒号前的中文
    if let Some(i) = out.find(':') {
        let (head, tail) = out.split_at(i);
        let tail = tail.trim_start_matches(':').trim();
        let asciiish = tail.chars().filter(|c| c.is_ascii_alphabetic()).count();
        let total = tail.chars().count().max(1);
        if asciiish * 100 / total > 50 {
            out = head.trim().to_string();
        }
    }
    out.replace("  ", " ").trim().to_string()
}
