//! Filename sanitizing and proposal rules shared with the TSX pipeline.

use crate::dto::Settings;
use std::fs;
use std::path::Path;

/// Makes a single filename component safe on Windows and trims dots, spaces and underscores.
pub fn clean(input: &str, max: usize) -> String {
    let mut s = String::new();
    for c in input.trim().chars().take(max) {
        if c.is_control() || "<>:\"/\\|?*".contains(c) || c.is_whitespace() {
            s.push('_');
        } else {
            s.push(c);
        }
    }
    let s = s.trim_matches(|c| " ._-".contains(c)).to_string();
    if matches!(
        s.split('_')
            .next()
            .unwrap_or("")
            .split('.')
            .next()
            .unwrap_or("")
            .to_ascii_uppercase()
            .as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    ) {
        format!("{s}_")
    } else {
        s
    }
}

/// Checks whether a stem already contains the processed marker on `_` boundaries, case-insensitively.
pub fn has_marker(stem: &str, marker: &str) -> bool {
    let m = clean(marker, 30);
    if m.is_empty() {
        return false;
    }
    let hay = format!("_{}_", stem.to_lowercase());
    let needle = format!("_{}_", m.to_lowercase());
    hay.contains(&needle)
}

pub fn aux_reference(file_name: &str, duration: f64, speech: &str) -> String {
    format!("[辅助参考信息] 原始文件名: {}，时长: {:.1} 秒{}", file_name, duration, speech)
}

pub fn proposed(settings: &Settings, path: &str, creation: &str, title: &str) -> String {
    let p = Path::new(path);
    let mut parts = Vec::new();
    if settings.include_date {
        let date = chrono::DateTime::parse_from_rfc3339(creation)
            .ok()
            .map(|d| d.format("%Y%m%d-%H%M").to_string())
            .or_else(|| {
                fs::metadata(p).ok()?.modified().ok().map(|t| {
                    let d: chrono::DateTime<chrono::Local> = t.into();
                    d.format("%Y%m%d-%H%M").to_string()
                })
            })
            .unwrap_or_default();
        if !date.is_empty() {
            parts.push(date);
        }
    }
    parts.push(clean(title, 50));
    if settings.enable_marker && !settings.processed_marker.is_empty() {
        parts.push(clean(&settings.processed_marker, 30));
    }
    if settings.include_original {
        parts.push(clean(&p.file_stem().unwrap_or_default().to_string_lossy(), 30));
    }
    parts.into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("_")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_replaces_forbidden_characters_and_reserved_names() {
        assert_eq!(clean(" a/b:c*? \"d\" ", 50), "a_b_c____d");
        assert_eq!(clean("CON", 50), "CON_");
        assert_eq!(clean("...___", 50), "");
        assert_eq!(clean("中文标题-01", 50), "中文标题-01");
    }

    #[test]
    fn marker_matches_on_underscore_boundaries() {
        assert!(has_marker("20260101-1200_标题_AI_RENAMED", "AI_RENAMED"));
        assert!(has_marker("20260101-1200_标题_ai_renamed", "AI_RENAMED"));
        assert!(!has_marker("20260101-1200_AI_RENAMEDX", "AI_RENAMED"));
        assert!(!has_marker("abc", ""));
    }

    #[test]
    fn proposed_joins_parts_in_order() {
        let mut c = Settings {
            include_date: false,
            include_original: true,
            processed_marker: "AI_RENAMED".into(),
            ..Default::default()
        };
        let out = proposed(&c, "D:/clips/狐狸 跳跃.mp4", "", "雪地-狐狸");
        assert_eq!(out, "雪地-狐狸_AI_RENAMED_狐狸_跳跃");
        c.enable_marker = false;
        let out = proposed(&c, "D:/clips/狐狸 跳跃.mp4", "", "雪地-狐狸");
        assert_eq!(out, "雪地-狐狸_狐狸_跳跃");
    }
}
