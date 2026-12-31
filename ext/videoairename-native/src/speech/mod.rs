//! Transcription façade: selects TinyASR, whisper-cli or openai-whisper according to settings.

pub mod subtitle;
pub mod tinyasr;
pub mod whisper;

use crate::dto::Settings;
use crate::jobs;
use crate::tools::find_ffmpeg;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

pub fn engine_name(settings: &Settings) -> String {
    let value = settings.transcribe_engine.trim().to_ascii_lowercase();
    match value.as_str() {
        "tinyasr" | "whisper" => value,
        _ => "auto".into(),
    }
}

/// Always finishes `job_id` exactly once with the outcome. An explicit TinyASR selection never falls back.
pub fn transcribe(job_id: &str, path: &str, settings: &Settings, cancel: Arc<AtomicBool>) -> Result<Value, String> {
    let result = run(job_id, path, settings, &cancel);
    jobs::finish(job_id, result.as_ref().err().cloned());
    result
}

fn run(job_id: &str, path: &str, settings: &Settings, cancel: &Arc<AtomicBool>) -> Result<Value, String> {
    if !settings.enable_whisper {
        jobs::set_progress(job_id, 100.0);
        return Ok(json!({
            "engine": "none",
            "requestedEngine": engine_name(settings),
            "language": "",
            "model": "",
            "transcript": "",
            "srtText": "",
        }));
    }
    if cancel.load(Ordering::Relaxed) {
        return Err("已取消".into());
    }
    let ffmpeg = find_ffmpeg(settings).ok_or("找不到 ffmpeg；请安装 FFmpeg 或在设置中指定 ffmpeg 路径")?;
    let requested = engine_name(settings);
    match requested.as_str() {
        "tinyasr" => tinyasr::transcribe(job_id, path, settings, &ffmpeg, cancel.clone()),
        // Explicit Whisper uses whisper-cli when ready; a CLI failure is reported, not silently
        // replaced by openai-whisper (only `auto` falls back). Without the CLI it uses Python.
        "whisper" => whisper::transcribe(job_id, path, settings, &ffmpeg, cancel.clone(), false, false),
        _ => run_auto(job_id, path, settings, &ffmpeg, cancel),
    }
}

fn run_auto(
    job_id: &str,
    path: &str,
    settings: &Settings,
    ffmpeg: &std::path::Path,
    cancel: &Arc<AtomicBool>,
) -> Result<Value, String> {
    let mut reasons: Vec<String> = Vec::new();
    let ts = tinyasr::status(settings);
    if ts.get("ready").and_then(|v| v.as_bool()).unwrap_or(false) {
        match tinyasr::transcribe(job_id, path, settings, ffmpeg, cancel.clone()) {
            Ok(mut v) => {
                if !reasons.is_empty()
                    && let Some(obj) = v.as_object_mut() {
                        obj.insert("fallbackReason".into(), Value::String(reasons.join("；")));
                    }
                return Ok(v);
            }
            Err(e) if e.contains("已取消") => return Err(e),
            Err(e) => reasons.push(format!("TinyASR 失败：{e}")),
        }
    } else {
        let message = ts.get("message").and_then(|v| v.as_str()).unwrap_or("模型未就绪");
        reasons.push(format!("TinyASR 未就绪：{message}"));
    }
    if cancel.load(Ordering::Relaxed) {
        return Err("已取消".into());
    }
    let wh = whisper::status(settings);
    let cli_ready = wh.get("ready").and_then(|v| v.as_bool()).unwrap_or(false);
    jobs::set_stage(job_id, "尝试 Whisper 转写", 10.0);
    match whisper::transcribe(job_id, path, settings, ffmpeg, cancel.clone(), !cli_ready, true) {
        Ok(mut v) => {
            if let Some(obj) = v.as_object_mut() {
                obj.insert("fallbackReason".into(), Value::String(reasons.join("；")));
            }
            Ok(v)
        }
        Err(e) if e.contains("已取消") => Err(e),
        Err(e) => {
            reasons.push(format!("Whisper 失败：{e}"));
            Err(format!("没有可用的转写引擎：{}", reasons.join("；")))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::engine_name;
    use crate::dto::Settings;

    #[test]
    fn engine_names_keep_only_supported_engines() {
        let mut settings = Settings::default();
        for (input, expected) in [
            ("auto", "auto"),
            ("tinyasr", "tinyasr"),
            ("whisper", "whisper"),
            (" Whisper ", "whisper"),
            ("openai-whisper", "auto"),
            ("sensevoice", "auto"),
            ("", "auto"),
        ] {
            settings.transcribe_engine = input.into();
            assert_eq!(engine_name(&settings), expected, "input={input}");
        }
    }
}
