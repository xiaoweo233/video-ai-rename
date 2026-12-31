//! ffprobe metadata and ffmpeg keyframe extraction.

use crate::dto::MediaInfo;
use crate::tools::{find_ffmpeg, find_ffprobe, hidden_command, run_capture};
use base64::Engine;
use serde_json::{json, Value};
use std::fs;
use std::path::Path;
use std::time::UNIX_EPOCH;

fn fraction_to_decimal(s: &str) -> String {
    if let Some((n, d)) = s.split_once('/')
        && let (Ok(n), Ok(d)) = (n.parse::<f64>(), d.parse::<f64>())
            && d != 0.0 {
                return format!("{:.3}", n / d);
            }
    s.parse::<f64>().map(|v| format!("{:.3}", v)).unwrap_or_else(|_| "0.000".into())
}

fn kbps(s: &str) -> String {
    s.parse::<f64>()
        .map(|v| format!("{}", (v / 1000.0).round() as i64))
        .unwrap_or_else(|_| "0".into())
}

fn aspect_ratio(width: u32, height: u32) -> String {
    fn gcd(a: u32, b: u32) -> u32 {
        if b == 0 { a } else { gcd(b, a % b) }
    }
    if width == 0 || height == 0 {
        return "0:0".into();
    }
    let g = gcd(width, height);
    format!("{}:{}", width / g, height / g)
}

fn h264_profile(p: &str) -> String {
    match p.trim() {
        "Constrained Baseline" | "Baseline" => "66".into(),
        "Main" => "77".into(),
        "Extended" => "88".into(),
        "High" => "100".into(),
        "High 10" => "110".into(),
        "High 4:2:2" => "122".into(),
        "High 4:4:4 Predictive" | "High 4:4:4" => "244".into(),
        other => other.to_string(),
    }
}

fn scan_type(order: &str) -> String {
    match order.trim() {
        "" | "progressive" | "unknown" => "Progressive".into(),
        "tt" | "bb" | "tb" | "bt" => "Interlaced".into(),
        other => {
            let mut chars = other.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => "Progressive".into(),
            }
        }
    }
}

fn probe_media(data: &Value, duration: f64) -> MediaInfo {
    let mut m = MediaInfo::default();
    let streams = data.get("streams").and_then(|v| v.as_array()).cloned().unwrap_or_default();
    let mut have_video = false;
    let mut have_audio = false;
    for st in &streams {
        let codec_type = st.get("codec_type").and_then(|v| v.as_str()).unwrap_or("");
        if codec_type == "video" && !have_video {
            have_video = true;
            m.video_codec = st.get("codec_name").and_then(|v| v.as_str()).unwrap_or("").to_string();
            m.width = st.get("width").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
            m.height = st.get("height").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
            let rate = st
                .get("avg_frame_rate")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty() && *s != "0/0")
                .or_else(|| st.get("r_frame_rate").and_then(|v| v.as_str()))
                .unwrap_or("0");
            m.framerate = fraction_to_decimal(rate);
            m.video_bitrate = kbps(st.get("bit_rate").and_then(|v| v.as_str()).unwrap_or("0"));
            m.pix_fmt = st.get("pix_fmt").and_then(|v| v.as_str()).unwrap_or("").to_string();
            let profile = st.get("profile").and_then(|v| v.as_str()).unwrap_or("");
            m.profile = if m.video_codec.eq_ignore_ascii_case("h264") {
                h264_profile(profile)
            } else {
                profile.to_string()
            };
            m.video_duration = st
                .get("duration")
                .and_then(|v| v.as_str())
                .and_then(|v| v.parse().ok())
                .unwrap_or(duration);
            m.aspect = aspect_ratio(m.width, m.height);
            for (field, key) in [
                (&mut m.color_space, "color_space"),
                (&mut m.color_range, "color_range"),
                (&mut m.color_transfer, "color_transfer"),
                (&mut m.color_primaries, "color_primaries"),
            ] {
                *field = st.get(key).and_then(|v| v.as_str()).unwrap_or("").to_string();
            }
            m.level = st
                .get("level")
                .and_then(|v| v.as_i64())
                .map(|v| v.to_string())
                .unwrap_or_default();
            m.scan_type = scan_type(st.get("field_order").and_then(|v| v.as_str()).unwrap_or(""));
        } else if codec_type == "audio" && !have_audio {
            have_audio = true;
            m.audio_codec = st.get("codec_name").and_then(|v| v.as_str()).unwrap_or("").to_string();
            m.audio_channels = st.get("channels").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
            m.sample_rate = st.get("sample_rate").and_then(|v| v.as_str()).unwrap_or("").to_string();
            m.channel_layout = st.get("channel_layout").and_then(|v| v.as_str()).unwrap_or("").to_string();
            m.audio_language = st
                .get("tags")
                .and_then(|t| t.get("language"))
                .and_then(|v| v.as_str())
                .unwrap_or("und")
                .to_string();
            m.audio_bitrate = kbps(st.get("bit_rate").and_then(|v| v.as_str()).unwrap_or("0"));
        }
    }
    m
}

pub fn probe(path: &str, settings: &crate::dto::Settings) -> Result<Value, String> {
    let p = Path::new(path);
    if !p.is_file() {
        return Err("文件不存在".into());
    }
    let ffprobe = find_ffprobe(settings).ok_or("找不到 ffprobe；请安装 FFmpeg 或在设置中指定 ffprobe 路径")?;
    let mut cmd = hidden_command(&ffprobe);
    cmd.args(["-v", "error", "-print_format", "json", "-show_format", "-show_streams"]).arg(p);
    let out = run_capture(cmd, 60, None)?;
    if !out.success {
        return Err(format!("ffprobe 读取失败：{}", crate::tools::stderr_tail(&out.stderr, 240)));
    }
    let data: Value = serde_json::from_slice(&out.stdout).map_err(|e| format!("ffprobe 输出无法解析：{e}"))?;
    let duration = data
        .pointer("/format/duration")
        .and_then(|v| v.as_str())
        .and_then(|v| v.parse::<f64>().ok())
        .unwrap_or(0.0);
    let media = probe_media(&data, duration);
    let duration = if duration > 0.0 { duration } else { media.video_duration };
    let creation = data
        .pointer("/format/tags/creation_time")
        .and_then(|v| v.as_str())
        .map(str::to_owned)
        .unwrap_or_else(|| {
            fs::metadata(p)
                .and_then(|m| m.modified())
                .ok()
                .map(|t| {
                    let d: chrono::DateTime<chrono::Local> = t.into();
                    d.to_rfc3339()
                })
                .unwrap_or_default()
        });
    let size = fs::metadata(p).map(|m| m.len()).unwrap_or(0);
    let _ = UNIX_EPOCH;
    Ok(json!({
        "duration": duration,
        "creationTime": creation,
        "sizeBytes": size,
        "media": media,
    }))
}

fn single_frame(ffmpeg: &Path, path: &str, ts: f64, max_side: u32) -> Result<String, String> {
    let scale = format!(
        "scale='min({m},iw)':'min({m},ih)':force_original_aspect_ratio=decrease",
        m = max_side.clamp(64, 2048)
    );
    let mut cmd = hidden_command(ffmpeg);
    cmd.args(["-v", "error", "-nostdin", "-ss", &format!("{ts:.3}"), "-i", path, "-frames:v", "1", "-vf", &scale, "-f", "image2pipe", "-vcodec", "mjpeg", "-q:v", "4", "pipe:1"]);
    let out = run_capture(cmd, 45, None)?;
    if !out.success || out.stdout.is_empty() {
        return Err(format!("ffmpeg 抽帧失败：{}", crate::tools::stderr_tail(&out.stderr, 200)));
    }
    if out.stdout.len() > 2_500_000 {
        return Err("关键帧体积过大，已跳过".into());
    }
    Ok(format!(
        "data:image/jpeg;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(&out.stdout)
    ))
}

pub fn frames(path: &str, count: usize, max_side: u32, settings: &crate::dto::Settings) -> Result<Value, String> {
    if !Path::new(path).is_file() {
        return Err("文件不存在".into());
    }
    let info = probe(path, settings)?;
    let duration = info.get("duration").and_then(|v| v.as_f64()).unwrap_or(0.0);
    let ffmpeg = find_ffmpeg(settings).ok_or("找不到 ffmpeg；请安装 FFmpeg 或在设置中指定 ffmpeg 路径")?;
    let count = count.clamp(1, 20);
    let mut images = Vec::new();
    let mut errors = Vec::new();
    if duration <= 0.0 {
        match single_frame(&ffmpeg, path, 0.0, max_side) {
            Ok(img) => images.push(img),
            Err(e) => errors.push(e),
        }
    } else {
        for i in 0..count {
            let frac = (i as f64 + 0.5) / count as f64;
            let ts = (duration * frac).clamp(0.0, (duration - 0.05).max(0.0));
            match single_frame(&ffmpeg, path, ts, max_side) {
                Ok(img) => images.push(img),
                Err(e) => errors.push(e),
            }
        }
    }
    if images.is_empty() {
        return Err(errors.into_iter().next().unwrap_or_else(|| "未能抽取任何关键帧".into()));
    }
    let thumbnail = images.first().cloned();
    Ok(json!({ "frames": images, "thumbnail": thumbnail, "duration": duration }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn media_helpers_match_prototype() {
        assert_eq!(fraction_to_decimal("30000/1001"), "29.970");
        assert_eq!(kbps("450000"), "450");
        assert_eq!(aspect_ratio(1920, 1080), "16:9");
        assert_eq!(h264_profile("High"), "100");
        assert_eq!(scan_type("tt"), "Interlaced");
    }
}
