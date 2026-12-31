//! Whisper transcription: whisper-cli (preferred) and an openai-whisper Python fallback.

use crate::config::{app_dir, cache_dir, unique_id};
use crate::dto::Settings;
use crate::jobs;
use crate::speech::subtitle::format_timestamp;
use crate::tools::{hidden_command, run_capture, stderr_tail, whisper_cli_path};
use serde_json::{json, Value};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

pub const WHISPER_ENGINE_TAG: &str = "b5907";
pub const WHISPER_ENGINE_FILE: &str = "whisper-bin-win-cuda-12.4.0-x64.zip";
pub const WHISPER_ENGINE_MIN: u64 = 600_000_000;
pub const WHISPER_ENGINE_MAX: u64 = 800_000_000;

pub const WHISPER_VAD_REL: &str = "ggml-org/silero-v5.1.2/resolve/main/ggml-silero-v5.1.2.bin";
pub const WHISPER_VAD_FILE: &str = "ggml-silero-v5.1.2.bin";
pub const WHISPER_VAD_MIN: u64 = 700_000;
pub const WHISPER_VAD_MAX: u64 = 1_500_000;

pub const WHISPER_LANGUAGES: &[&str] = &[
    "auto", "zh", "en", "ja", "ko", "fr", "de", "es", "ru", "pt", "it", "pl", "tr", "ar", "hi",
    "th", "vi", "id", "uk", "nl",
];

pub fn whisper_model_size(model: &str) -> Option<(u64, u64)> {
    match model {
        "tiny" => Some((70_000_000, 90_000_000)),
        "base" => Some((140_000_000, 165_000_000)),
        "small" => Some((470_000_000, 530_000_000)),
        "large-v3" => Some((3_000_000_000, 3_400_000_000)),
        "large-v3-turbo" => Some((1_450_000_000, 1_800_000_000)),
        _ => None,
    }
}

pub fn whisper_dir() -> Result<PathBuf, String> {
    Ok(app_dir()?.join("engine").join("whisper"))
}

pub fn whisper_model_path(model: &str) -> Result<PathBuf, String> {
    if whisper_model_size(model).is_none() {
        return Err("不支持的 Whisper 模型；可选 tiny/base/small/large-v3/large-v3-turbo".into());
    }
    Ok(app_dir()?.join("models").join("whisper").join(format!("ggml-{model}.bin")))
}

pub fn valid_whisper_model(path: &Path, model: &str) -> bool {
    let Some((lo, hi)) = whisper_model_size(model) else { return false };
    fs::metadata(path)
        .map(|m| m.is_file() && m.len() >= lo && m.len() <= hi)
        .unwrap_or(false)
}

pub fn whisper_model_detect(settings: &Settings) -> Option<PathBuf> {
    let manual = settings.whisper_model_path.trim();
    if !manual.is_empty() {
        let p = PathBuf::from(manual);
        if p.is_file() {
            return Some(p);
        }
        if p.is_dir() {
            let cand = p.join(format!("ggml-{}.bin", settings.whisper_model));
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    if let Ok(p) = whisper_model_path(&settings.whisper_model)
        && valid_whisper_model(&p, &settings.whisper_model) {
            return Some(p);
        }
    for m in ["base", "small", "tiny"] {
        if let Ok(p) = whisper_model_path(m)
            && valid_whisper_model(&p, m) {
                return Some(p);
            }
    }
    None
}

pub fn whisper_vad_model_path() -> Result<PathBuf, String> {
    Ok(app_dir()?.join("models").join("whisper").join(WHISPER_VAD_FILE))
}

pub fn valid_whisper_vad(path: &Path) -> bool {
    fs::metadata(path)
        .map(|m| m.is_file() && (WHISPER_VAD_MIN..=WHISPER_VAD_MAX).contains(&m.len()))
        .unwrap_or(false)
}

pub fn whisper_vad_detect(settings: &Settings) -> Option<PathBuf> {
    let manual = settings.whisper_vad_path.trim();
    if !manual.is_empty() {
        let p = PathBuf::from(manual);
        if p.is_file() {
            return Some(p);
        }
        if p.is_dir() {
            let cand = p.join(WHISPER_VAD_FILE);
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    let p = whisper_vad_model_path().ok()?;
    valid_whisper_vad(&p).then_some(p)
}

pub fn status(settings: &Settings) -> Value {
    let cli = whisper_cli_path(settings);
    let model = whisper_model_detect(settings);
    let vad = whisper_vad_detect(settings);
    let ready = cli.is_some() && model.is_some();
    let engine_ready = cli.is_some();
    let model_ready = model.is_some();
    let message = match (&cli, &model) {
        (Some(_), Some(_)) => "Whisper 引擎与模型均已就绪。".to_string(),
        (Some(_), None) => format!("已找到 whisper-cli，但缺少 ggml-{} 模型；可下载模型到数据目录 models/whisper。", settings.whisper_model),
        (None, Some(_)) => "已找到 Whisper 模型，但缺少 whisper-cli 引擎；请下载引擎。".into(),
        (None, None) => "Whisper 引擎与模型均缺失；可分别下载。".into(),
    };
    json!({
        "model": "whisper",
        "requestedModel": settings.whisper_model,
        "language": settings.whisper_language,
        "ready": ready,
        "engineReady": engine_ready,
        "modelReady": model_ready,
        "vadReady": vad.is_some(),
        "enginePath": cli.map(|p| p.to_string_lossy().into_owned()).unwrap_or_default(),
        "modelPath": model.map(|p| p.to_string_lossy().into_owned()).unwrap_or_default(),
        "vadPath": vad.map(|p| p.to_string_lossy().into_owned()).unwrap_or_default(),
        "message": message,
    })
}

pub fn whisper_language_supported(value: &str) -> bool {
    let value = value.trim();
    WHISPER_LANGUAGES.contains(&value)
}

fn split_args(input: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_quote = false;
    let mut has = false;
    for ch in input.chars() {
        match ch {
            '^' => {
                if has {
                    out.push(std::mem::take(&mut cur));
                    has = false;
                }
            }
            '"' => {
                in_quote = !in_quote;
                has = true;
            }
            c if c.is_whitespace() && !in_quote => {
                if has {
                    out.push(std::mem::take(&mut cur));
                    has = false;
                }
            }
            c => {
                has = true;
                cur.push(c);
            }
        }
    }
    if has {
        out.push(cur);
    }
    out
}

fn render_args(input: &str, vad_model: Option<&str>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for token in split_args(input) {
        if token.contains("%VAD_MODEL%") {
            match vad_model {
                Some(p) => out.push(token.replace("%VAD_MODEL%", p)),
                None => {
                    if matches!(out.last().map(|s| s.as_str()), Some("-vm") | Some("--vad-model")) {
                        out.pop();
                    }
                }
            }
        } else {
            out.push(token);
        }
    }
    out
}

struct CacheDir(PathBuf);
impl Drop for CacheDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn threads(settings: &Settings) -> usize {
    if settings.transcribe_workers > 0 {
        settings.transcribe_workers.clamp(1, 16)
    } else {
        std::thread::available_parallelism().map(|n| n.get().min(8)).unwrap_or(4).max(1)
    }
}

fn extract_wav(path: &str, ffmpeg: &Path, cache: &Path, cancel: Option<&AtomicBool>) -> Result<PathBuf, String> {
    let wav = cache.join("audio.wav");
    let mut cmd = hidden_command(ffmpeg);
    cmd.args(["-nostdin", "-n", "-v", "error", "-i", path, "-vn", "-ar", "16000", "-ac", "1", "-c:a", "pcm_s16le"]).arg(&wav);
    let out = run_capture(cmd, 1800, cancel)?;
    if !out.success {
        return Err(format!("FFmpeg 提取音频失败：{}", stderr_tail(&out.stderr, 300)));
    }
    Ok(wav)
}

fn transcribe_cli(job_id: &str, path: &str, settings: &Settings, ffmpeg: &Path, cancel: &AtomicBool) -> Result<Value, String> {
    let cli = whisper_cli_path(settings).ok_or("未找到 whisper-cli 引擎；请在设置页下载或指定路径")?;
    let model = whisper_model_detect(settings).ok_or("未找到 Whisper 模型；请在设置页下载")?;
    let cache = cache_dir().join(format!("whisper-{}", unique_id()));
    fs::create_dir_all(&cache).map_err(|_| "无法创建 Whisper 缓存目录")?;
    let _cleanup = CacheDir(cache.clone());
    jobs::set_stage(job_id, "FFmpeg 提取音频", 25.0);
    let wav = extract_wav(path, ffmpeg, &cache, Some(cancel))?;
    let of = cache.join("subtitle");
    let language = settings.whisper_language.trim().to_string();
    let language = if whisper_language_supported(&language) { language } else { "auto".to_string() };
    let mut cmd = hidden_command(&cli);
    cmd.arg("-m").arg(&model).arg("-f").arg(&wav);
    cmd.arg("-l").arg(&language);
    cmd.args(["-t"]).arg(threads(settings).to_string());
    cmd.arg("-osrt").args(["-of"]).arg(&of);
    if settings.whisper_gpu {
        cmd.args(["-dev", "0"]);
    } else {
        cmd.arg("-ng");
    }
    let vad = whisper_vad_detect(settings);
    let vad_str = vad.as_deref().map(|p| p.to_string_lossy().into_owned());
    cmd.args(render_args(&settings.whisper_args, vad_str.as_deref()));
    if settings.whisper_vad
        && let Some(vad) = &vad_str {
            cmd.args(render_args(&settings.whisper_vad_args, Some(vad)));
        }
    jobs::set_stage(job_id, "Whisper 转写", 45.0);
    let out = run_capture(cmd, 3600, Some(cancel))?;
    if !out.success {
        return Err(format!("whisper-cli 转写失败：{}", stderr_tail(&out.stderr, 400)));
    }
    let srt_path = of.with_extension("srt");
    let text = fs::read_to_string(&srt_path).unwrap_or_default();
    if text.trim().is_empty() {
        return Err(format!("whisper-cli 未生成字幕：{}", stderr_tail(&out.stderr, 300)));
    }
    jobs::set_progress(job_id, 95.0);
    Ok(json!({
        "engine": "whisper-cli",
        "requestedEngine": settings.transcribe_engine,
        "language": language,
        "model": model.file_name().and_then(|n| n.to_str()).unwrap_or("whisper").to_string(),
        "transcript": plain_from_srt(&text),
        "srtText": text.trim_end().to_string() + "\n",
    }))
}

fn python_program() -> String {
    std::env::var("VAIR_PYTHON").unwrap_or_else(|_| "python".to_string())
}

fn python_model(settings: &Settings) -> String {
    let m = settings.whisper_model.trim();
    if matches!(m, "tiny" | "base" | "small" | "medium" | "large" | "large-v3" | "large-v3-turbo" | "turbo") {
        m.to_string()
    } else {
        "tiny".to_string()
    }
}

fn transcribe_python(job_id: &str, path: &str, settings: &Settings, ffmpeg: &Path, cancel: &AtomicBool) -> Result<Value, String> {
    let cache = cache_dir().join(format!("whisper-py-{}", unique_id()));
    let models = app_dir()?.join("models").join("whisper");
    fs::create_dir_all(&models).map_err(|_| "无法创建 Whisper 模型目录")?;
    fs::create_dir_all(&cache).map_err(|_| "无法创建 Whisper 缓存目录")?;
    let _cleanup = CacheDir(cache.clone());
    jobs::set_stage(job_id, "Whisper（openai-whisper）转写", 35.0);
    let python = python_program();
    let mut cmd = hidden_command(&python);
    if let Some(ffmpeg_dir) = ffmpeg.parent() {
        let mut paths = vec![ffmpeg_dir.to_path_buf()];
        paths.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()));
        if let Ok(joined) = std::env::join_paths(paths) {
            cmd.env("PATH", joined);
        }
    }
    let model = python_model(settings);
    cmd.args(["-m", "whisper", path, "--model", &model, "--model_dir"]).arg(&models);
    cmd.arg("--output_dir").arg(&cache);
    cmd.args(["--output_format", "json", "--verbose", "False"]);
    let language = settings.whisper_language.trim();
    let language = if whisper_language_supported(language) && language != "auto" { language } else { "auto" };
    if language != "auto" {
        cmd.args(["--language", language]);
    }
    let out = match run_capture(cmd, 3600, Some(cancel)) {
        Ok(o) => o,
        Err(e) if e.contains("启动进程失败") => {
            return Err("找不到 Python；请安装 Python 和 openai-whisper（不会自动安装依赖）".into());
        }
        Err(e) => return Err(e),
    };
    if !out.success {
        return Err(format!(
            "Whisper 转写失败；请确认已在 Python 安装 openai-whisper、PyTorch，且模型可下载。不会自动安装依赖。{}",
            stderr_tail(&out.stderr, 260)
        ));
    }
    let stem = Path::new(path).file_stem().ok_or("视频文件名无效")?;
    let json_path = cache.join(stem).with_extension("json");
    let data = fs::read(&json_path).map_err(|_| "Whisper 未生成转写 JSON")?;
    let srt = whisper_srt(&data)?;
    jobs::set_progress(job_id, 95.0);
    Ok(json!({
        "engine": "openai-whisper",
        "requestedEngine": settings.transcribe_engine,
        "language": language,
        "model": model,
        "transcript": plain_from_srt(&srt),
        "srtText": srt,
    }))
}

fn whisper_srt(data: &[u8]) -> Result<String, String> {
    let value: Value = serde_json::from_slice(data).map_err(|_| "Whisper 输出不是有效 JSON")?;
    let segments = value
        .get("segments")
        .and_then(|s| s.as_array())
        .ok_or("Whisper 未返回字幕片段")?;
    let mut out = String::new();
    let mut index = 0;
    for seg in segments {
        let start = seg.get("start").and_then(|v| v.as_f64()).ok_or("字幕起始时间无效")?;
        let end = seg.get("end").and_then(|v| v.as_f64()).ok_or("字幕结束时间无效")?;
        if !start.is_finite() || !end.is_finite() || start < 0.0 || end <= start {
            return Err("字幕时间范围无效".into());
        }
        let text = seg.get("text").and_then(|v| v.as_str()).ok_or("字幕文本无效")?.trim();
        if text.is_empty() {
            continue;
        }
        index += 1;
        out.push_str(&format!(
            "{index}\n{} --> {}\n{}\n\n",
            format_timestamp(start as f32),
            format_timestamp(end as f32),
            text
        ));
    }
    if index == 0 {
        return Err("Whisper 未返回非空字幕".into());
    }
    Ok(out)
}

pub fn plain_from_srt(srt: &str) -> String {
    let mut lines = Vec::new();
    for line in srt.lines() {
        let t = line.trim();
        if t.is_empty() || t.contains("-->") || t.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        lines.push(t);
    }
    lines.join(" ")
}

/// `python_only = false`: whisper-cli first. `fallback_on_cli_failure` controls whether a failed
/// CLI run falls back to openai-whisper (`auto`) or is reported as the error (explicit `whisper`).
pub fn transcribe(
    job_id: &str,
    path: &str,
    settings: &Settings,
    ffmpeg: &Path,
    cancel: Arc<AtomicBool>,
    python_only: bool,
    fallback_on_cli_failure: bool,
) -> Result<Value, String> {
    if cancel.load(Ordering::Relaxed) {
        return Err("已取消".into());
    }
    if python_only {
        return transcribe_python(job_id, path, settings, ffmpeg, &cancel);
    }
    let cli_ready = whisper_cli_path(settings).is_some() && whisper_model_detect(settings).is_some();
    if cli_ready {
        match transcribe_cli(job_id, path, settings, ffmpeg, &cancel) {
            Ok(v) => return Ok(v),
            Err(e) if e.contains("已取消") => return Err(e),
            Err(e) => {
                if !fallback_on_cli_failure {
                    return Err(e);
                }
                jobs::set_stage(job_id, "Whisper CLI 失败，尝试 openai-whisper", 45.0);
                match transcribe_python(job_id, path, settings, ffmpeg, &cancel) {
                    Ok(mut v) => {
                        if let Some(obj) = v.as_object_mut() {
                            obj.insert("fallbackReason".into(), Value::String(e));
                        }
                        return Ok(v);
                    }
                    Err(py_err) => return Err(format!("whisper-cli 失败：{e}；openai-whisper 回退也失败：{py_err}")),
                }
            }
        }
    }
    transcribe_python(job_id, path, settings, ffmpeg, &cancel)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn args_split_with_quotes_and_caret_and_vad_placeholder() {
        let parts = split_args("-mc 0 --foo \"a b\"^--bar ^ --baz");
        assert_eq!(parts, vec!["-mc", "0", "--foo", "a b", "--bar", "--baz"]);
        let out = render_args("--vad --vad-model \"%VAD_MODEL%\" -mc 0", Some("/tmp/vad.bin"));
        assert_eq!(out, vec!["--vad", "--vad-model", "/tmp/vad.bin", "-mc", "0"]);
        let out = render_args("--vad --vad-model \"%VAD_MODEL%\" -mc 0", None);
        assert_eq!(out, vec!["--vad", "-mc", "0"]);
    }

    #[test]
    fn openai_whisper_json_turns_into_srt() {
        let data = br#"{"segments":[{"start":0.0,"end":1.25,"text":" Hello "},{"start":2.0,"end":3.5,"text":"world"}]}"#;
        let srt = whisper_srt(data).unwrap();
        assert!(srt.contains("1\n00:00:00,000 --> 00:00:01,250\nHello"));
        assert!(srt.contains("2\n00:00:02,000 --> 00:00:03,500\nworld"));
        assert_eq!(plain_from_srt(&srt), "Hello world");
        assert!(whisper_srt(br#"{"segments":[{"start":2.0,"end":1.0,"text":"x"}]}"#).is_err());
    }

    #[test]
    fn language_validation() {
        assert!(whisper_language_supported("zh"));
        assert!(whisper_language_supported("auto"));
        assert!(!whisper_language_supported("zh; rm -rf"));
        assert!(!whisper_language_supported("../en"));
    }
}
