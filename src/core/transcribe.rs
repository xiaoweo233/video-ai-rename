use crate::types::*;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use tokio::process::Command;

use crate::state::*;
use crate::dependencies::*;

pub(crate) struct CacheDir(PathBuf);

impl Drop for CacheDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub(crate) fn srt_time(seconds: f64) -> String {
    let ms = (seconds.max(0.0) * 1000.0).round() as u64;
    format!(
        "{:02}:{:02}:{:02},{:03}",
        ms / 3_600_000,
        ms / 60_000 % 60,
        ms / 1000 % 60,
        ms % 1000
    )
}

pub(crate) fn whisper_srt(data: &[u8]) -> Result<String, String> {
    let value: serde_json::Value =
        serde_json::from_slice(data).map_err(|_| "Whisper 输出不是有效 JSON")?;
    let segments = value
        .get("segments")
        .and_then(|s| s.as_array())
        .ok_or("Whisper 未返回字幕片段")?;
    let mut out = String::new();
    let mut index = 0;
    for seg in segments {
        let start = seg
            .get("start")
            .and_then(|v| v.as_f64())
            .ok_or("字幕起始时间无效")?;
        let end = seg
            .get("end")
            .and_then(|v| v.as_f64())
            .ok_or("字幕结束时间无效")?;
        if !start.is_finite() || !end.is_finite() || start < 0.0 || end <= start {
            return Err("字幕时间范围无效".into());
        }
        let text = seg
            .get("text")
            .and_then(|v| v.as_str())
            .ok_or("字幕文本无效")?
            .trim();
        if text.is_empty() {
            continue;
        }
        index += 1;
        out.push_str(&format!(
            "{}\n{} --> {}\n{}\n\n",
            index,
            srt_time(start),
            srt_time(end),
            wrap_subtitle_lines(&text.replace('\r', "").replace('\0', ""))
        ));
    }
    if out.is_empty() {
        return Err("Whisper 没有识别出可用字幕".into());
    }
    Ok(out)
}

pub(crate) fn stderr_tail(bytes: &[u8], max_chars: usize) -> String {
    let text = String::from_utf8_lossy(bytes);
    let mut tail: String = text.trim().chars().rev().take(max_chars).collect();
    tail = tail.chars().rev().collect();
    tail.replace(['\r', '\n'], " ")
}

// transcribe-cli 会往 stderr 打大量 ggml [debug]/[info] 噪声；报错时只保留真正的错误行，
// 避免把 "memory mapping unsupported on this platform" 这类无害信息误当成失败原因。
pub(crate) fn stderr_signal(bytes: &[u8], max_chars: usize) -> String {
    let text = String::from_utf8_lossy(bytes);
    let mut picked: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('['))
        .collect();
    if picked.is_empty() {
        picked = text
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .collect();
    }
    let joined = picked.join(" ");
    let joined = joined.trim();
    if joined.is_empty() {
        return "无错误输出".into();
    }
    let mut tail: String = joined.chars().rev().take(max_chars).collect();
    tail = tail.chars().rev().collect();
    tail.replace(['\r', '\n'], " ")
}


pub(crate) fn subtitle_text(input: &str) -> String {
    input
        .replace('\0', "")
        .split(['\r', '\n'])
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}


pub(crate) async fn run_capture(
    mut command: Command,
    timeout: u64,
    label: &str,
    flag: &std::sync::atomic::AtomicBool,
) -> Result<std::process::Output, String> {
    command
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(0x0800_0000);
    let child = command
        .spawn()
        .map_err(|e| format!("无法启动{label}：{e}"))?;
    tokio::select! {
        result = child.wait_with_output() => result.map_err(|e| format!("{label}执行失败：{e}")),
        _ = async { loop { if flag.load(std::sync::atomic::Ordering::Relaxed) { break; } tokio::time::sleep(Duration::from_millis(100)).await } } => Err("已取消".into()),
        _ = tokio::time::sleep(Duration::from_secs(timeout)) => Err(format!("{label}超时")),
    }
}


// Split the source into 16 kHz mono WAV chunks of at most 29 seconds, then call
// transcribe.cpp's CLI once per chunk. SenseVoice emits no delta timestamps, so
// the SRT timestamps are the chunk boundaries, not word-level alignment.
// Chunks fully inside silence are skipped (silencedetect), and a worker pool
// sized by `workers` parallelizes the rest; each CLI invocation reloads the
// GGUF model, so more workers cut wall-clock time on long videos.
pub(crate) async fn transcribe_sensevoice(
    path: &str,
    ffmpeg: &str,
    config: &Path,
    flag: Arc<std::sync::atomic::AtomicBool>,
    duration: f64,
    cli: &Path,
    model: &Path,
    workers: usize,
) -> Result<String, String> {
    let root = config.parent().ok_or("配置目录无效")?;
    let cache = root.join("cache").join(unique_id());
    fs::create_dir_all(&cache).map_err(|_| "无法创建 SenseVoice 缓存目录")?;
    let _cleanup = CacheDir(cache.clone());
    let pattern = cache.join("chunk_%05d.wav");
    let mut command = Command::new(ffmpeg);
    command
        .args([
            "-nostdin",
            "-n",
            "-v",
            "error",
            "-i",
            path,
            "-vn",
            "-ar",
            "16000",
            "-ac",
            "1",
            "-c:a",
            "pcm_s16le",
            "-f",
            "segment",
            "-segment_time",
            "29",
            "-reset_timestamps",
            "1",
        ])
        .arg(&pattern);
    let output = run_capture(command, 600, "FFmpeg 音频切分", flag.as_ref()).await?;
    if !output.status.success() {
        return Err(format!(
            "FFmpeg 提取/切分音频失败：{}",
            stderr_tail(&output.stderr, 300)
        ));
    }
    let mut chunks = fs::read_dir(&cache)
        .map_err(|_| "无法读取 SenseVoice 缓存目录")?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("wav"))
        .collect::<Vec<_>>();
    chunks.sort();
    if chunks.is_empty() {
        return Err("FFmpeg 未生成 16 kHz WAV 分片".into());
    }
    // 静音区间：完全落在静音里的分片直接跳过，省掉模型加载与推理开销。
    let speech = detect_speech_intervals(ffmpeg, path, duration, flag.as_ref()).await;
    let language = std::env::var("VAIR_TRANSCRIBE_LANGUAGE")
        .ok()
        .map(|value| value.trim().to_owned())
        .filter(|value| {
            !value.is_empty()
                && value.len() <= 16
                && value.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        });
    let mut srt = String::new();
    let mut entries = 0usize;
    // Parallel chunk transcription: each CLI invocation reloads the model, so a
    // worker pool cuts wall-clock time on long videos without excessive memory.
    let workers = workers.clamp(1, 16);
    let semaphore = Arc::new(tokio::sync::Semaphore::new(workers));
    let language = Arc::new(language);
    let mut handles = Vec::new();
    for (index, chunk) in chunks.iter().enumerate() {
        let start = index as f64 * SENSEVOICE_CHUNK_SEC;
        if duration > 0.0 && start >= duration {
            break;
        }
        if let Some(speech) = &speech {
            let chunk_end = start + SENSEVOICE_CHUNK_SEC;
            if !speech.iter().any(|(a, b)| start < *b && *a < chunk_end) {
                continue;
            }
        }
        let permit = semaphore
            .clone()
            .acquire_owned()
            .await
            .map_err(|e| e.to_string())?;
        let (cli, model, language, cache) = (
            cli.to_path_buf(),
            model.to_path_buf(),
            language.clone(),
            cache.clone(),
        );
        let flag = flag.clone();
        let chunk = chunk.to_path_buf();
        handles.push(tokio::spawn(async move {
            let _permit = permit;
            let text_path = cache.join(format!("chunk_{index:05}.txt"));
            let mut command = Command::new(&cli);
            command.arg("-m").arg(&model);
            if let Some(language) = language.as_ref() {
                command.arg("--language").arg(language);
            }
            // 让 CLI 把文本写进 -o 文件（存在该路径的读取逻辑），同时保留 stdout 兜底。
            command.arg("-o").arg(&text_path);
            command.arg(&chunk);
            let output = run_capture(command, 300, "transcribe-cli", flag.as_ref()).await?;
            let mut text = fs::read_to_string(&text_path)
                .map(|text| subtitle_text(&text))
                .unwrap_or_default();
            if text.is_empty() {
                let stdout = String::from_utf8_lossy(&output.stdout);
                if let Some(line) = stdout
                    .lines()
                    .find(|line| line.trim_start().to_ascii_lowercase().starts_with("text:"))
                {
                    text = subtitle_text(line.trim_start()[5..].trim());
                }
            }
            // 注意：transcribe-cli(transcribefile 0.10.7) 在进程退出时会崩溃 0xC0000005，
            // 但文本已完整产出；只要拿到非空文本就视为成功，不能因退出码丢弃结果。
            if text.is_empty() && !output.status.success() {
                return Err(format!(
                    "transcribe-cli 转写失败（模型 {}，退出码 {:?}）：{}",
                    model.display(),
                    output.status.code(),
                    stderr_signal(&output.stderr, 200)
                ));
            }
            Ok::<String, String>(text)
        }));
    }
    let mut results = Vec::new();
    for handle in handles {
        cancelled(flag.as_ref())?;
        match handle.await {
            Ok(Ok(text)) => results.push(text),
            Ok(Err(e)) => return Err(e),
            Err(e) => return Err(format!("转写任务异常：{e}")),
        }
    }
    for (index, text) in results.iter().enumerate() {
        if text.is_empty() {
            continue;
        }
        let start = index as f64 * SENSEVOICE_CHUNK_SEC;
        let end = if duration > 0.0 {
            (start + SENSEVOICE_CHUNK_SEC).min(duration)
        } else {
            start + SENSEVOICE_CHUNK_SEC
        };
        // SenseVoice has no per-sentence timestamps; split the chunk text into
        // short subtitle entries and spread them across the span proportionally
        // to their length, so no entry holds a whole sentence on screen for
        // 29 seconds.
        let span = (end - start).max(0.001);
        let mut entries_text: Vec<String> = Vec::new();
        for sentence in split_sentences(text) {
            entries_text.extend(split_subtitle_entries(&sentence));
        }
        let total_chars: usize = entries_text.iter().map(|s| s.chars().count()).sum();
        let mut cursor = start;
        for entry in &entries_text {
            let share = if total_chars == 0 {
                span / entries_text.len() as f64
            } else {
                span * (entry.chars().count() as f64 / total_chars as f64)
            };
            let seg_end = (cursor + share).min(end);
            entries += 1;
            srt.push_str(&format!(
                "{}\n{} --> {}\n{}\n\n",
                entries,
                srt_time(cursor),
                srt_time(seg_end.max(cursor + 0.001)),
                wrap_subtitle_lines(entry)
            ));
            cursor = seg_end;
        }
    }
    if entries == 0 {
        return Err("SenseVoice 没有识别出可用字幕".into());
    }
    Ok(srt)
}


// Split on sentence-ending punctuation, keeping the punctuation with the sentence.
pub(crate) fn split_sentences(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    for ch in text.chars() {
        current.push(ch);
        if matches!(ch, '。' | '！' | '？' | '!' | '?' | '；' | ';' | '…') {
            let trimmed = current.trim();
            if !trimmed.is_empty() {
                out.push(trimmed.to_owned());
            }
            current.clear();
        }
    }
    let trimmed = current.trim();
    if !trimmed.is_empty() {
        out.push(trimmed.to_owned());
    }
    if out.is_empty() {
        out.push(text.trim().to_owned());
    }
    out
}


// 单条字幕最多 SUB_MAX_ENTRY 字，条目内每行最多 SUB_MAX_LINE 字，
// 避免长句整句压在一行、在播放器里占满整个屏幕。
pub(crate) const SUB_MAX_LINE: usize = 16;

pub(crate) const SUB_MAX_ENTRY: usize = 24;


// 把字幕文本按行宽换行，显式插入换行符，兼容不自动换行的播放器。
pub(crate) fn wrap_subtitle_lines(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= SUB_MAX_LINE {
        return text.to_owned();
    }
    let mut lines: Vec<String> = Vec::new();
    let mut current = String::new();
    for ch in chars {
        current.push(ch);
        if current.chars().count() >= SUB_MAX_LINE {
            lines.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines.join("\n")
}


// 把一句话拆成 ≤ SUB_MAX_ENTRY 的短字幕条目，优先在句内标点处断开。
pub(crate) fn split_subtitle_entries(sentence: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut token = String::new();
    for ch in sentence.chars() {
        token.push(ch);
        if matches!(ch, '，' | '、' | '；' | '：' | ',' | ';' | ':' | '。' | '！' | '？' | '!' | '?' | '…') {
            append_token(&mut current, &mut token, &mut out);
        }
    }
    if !token.trim().is_empty() {
        append_token(&mut current, &mut token, &mut out);
    }
    if !current.trim().is_empty() {
        out.push(current);
    }
    // 兜底：无标点的长句按字数硬切。
    out.into_iter()
        .flat_map(|entry| {
            if entry.chars().count() <= SUB_MAX_ENTRY {
                vec![entry]
            } else {
                entry
                    .chars()
                    .collect::<Vec<_>>()
                    .chunks(SUB_MAX_ENTRY)
                    .map(|piece| piece.iter().collect::<String>())
                    .collect()
            }
        })
        .collect()
}


pub(crate) fn append_token(current: &mut String, token: &mut String, out: &mut Vec<String>) {
    if current.chars().count() + token.chars().count() > SUB_MAX_ENTRY && !current.is_empty() {
        out.push(std::mem::take(current));
    }
    current.push_str(token);
    token.clear();
}


// 转写并发数：0 表示自动，按 CPU 核数在 2–8 之间取值。每个 SenseVoiceSmall
// 进程约占 0.5 GB，8 并发对常规内存通常安全。
pub(crate) fn transcribe_worker_count(configured: usize) -> usize {
    if configured > 0 {
        return configured.clamp(1, 16);
    }
    std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
        .clamp(2, 8)
}


// 用 ffmpeg silencedetect 求语音区间（静音区间的补集）。检测失败或无结果时
// 返回 None，表示不做静音跳过、按原逻辑转写全部分片。
pub(crate) async fn detect_speech_intervals(
    ffmpeg: &str,
    path: &str,
    duration: f64,
    flag: &std::sync::atomic::AtomicBool,
) -> Option<Vec<(f64, f64)>> {
    let mut command = Command::new(ffmpeg);
    command.args([
        "-nostdin",
        "-n",
        "-v",
        "info",
        "-i",
        path,
        // 只解码音频：不加 -vn 会把整段视频流一起解码，长视频静音检测会因此极慢。
        "-vn",
        "-af",
        "silencedetect=noise=-35dB:d=1.0",
        "-f",
        "null",
        "-",
    ]);
    let output = run_capture(command, 300, "FFmpeg 静音检测", flag).await.ok()?;
    if !output.status.success() {
        return None;
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    let mut silences: Vec<(f64, f64)> = Vec::new();
    let mut start: Option<f64> = None;
    for line in stderr.lines() {
        if let Some(pos) = line.find("silence_start:") {
            let value = line[pos + "silence_start:".len()..].trim();
            if let Ok(v) = value.parse::<f64>() {
                start = Some(v);
            }
        } else if let Some(pos) = line.find("silence_end:") {
            let rest = &line[pos + "silence_end:".len()..];
            let end = rest.split('|').next().unwrap_or("").trim();
            if let (Some(s), Ok(e)) = (start.take(), end.parse::<f64>()) {
                silences.push((s, e));
            }
        }
    }
    if silences.is_empty() {
        return Some(vec![(0.0, duration)]);
    }
    // 静音区间的补集即语音区间，裁剪到 [0, duration]。
    let mut speech = Vec::new();
    let mut cursor = 0.0f64;
    for (s, e) in silences {
        if s > cursor {
            speech.push((cursor, s.min(duration)));
        }
        cursor = cursor.max(e);
    }
    if cursor < duration {
        speech.push((cursor, duration));
    }
    Some(speech)
}



pub(crate) async fn transcribe(
    path: &str,
    ffmpeg: &str,
    config: &Path,
    settings: &Settings,
    flag: &Arc<std::sync::atomic::AtomicBool>,
    duration: f64,
) -> Result<String, String> {
    let engine = settings.transcribe_engine.trim();
    let sense_ok = transcribe_cli_path(settings).is_some() && sensevoice_model(settings).is_some();
    let whisper_ok = whisper_cli_path(settings).is_some() && whisper_model_detect(settings).is_some();
    if engine == "sensevoice" || (engine != "whisper" && sense_ok) {
        if let (Some(cli), Some(model)) = (transcribe_cli_path(settings), sensevoice_model(settings)) {
            let workers = transcribe_worker_count(settings.transcribe_workers);
            return transcribe_sensevoice(path, ffmpeg, config, flag.clone(), duration, &cli, &model, workers).await;
        }
        if engine == "sensevoice" {
            return Err("未找到 SenseVoice 引擎或模型；请在设置页下载或切换引擎".into());
        }
    }
    if whisper_ok {
        match transcribe_whisper_cli(path, ffmpeg, config, settings, flag, duration).await {
            Ok(text) => return Ok(text),
            Err(e) if e == "已取消" => return Err(e),
            Err(e) => {
                if engine == "whisper" {
                    return Err(e);
                }
            }
        }
    }
    transcribe_whisper(path, ffmpeg, config, flag).await
}


pub(crate) async fn transcribe_whisper(
    path: &str,
    ffmpeg: &str,
    config: &Path,
    flag: &std::sync::atomic::AtomicBool,
) -> Result<String, String> {
    let root = config.parent().ok_or("配置目录无效")?;
    let models = root.join("models");
    let cache = root.join("cache").join(unique_id());
    fs::create_dir_all(&models).map_err(|_| "无法创建 Whisper 模型目录")?;
    fs::create_dir_all(&cache).map_err(|_| "无法创建 Whisper 缓存目录")?;
    let _cleanup = CacheDir(cache.clone());
    let python = std::env::var("VAIR_PYTHON").unwrap_or_else(|_| "python".into());
    let mut command = Command::new(&python);
    let ffmpeg_dir = Path::new(ffmpeg).parent().ok_or("FFmpeg 路径无效")?;
    let mut paths = vec![ffmpeg_dir.to_path_buf()];
    paths.extend(std::env::split_paths(
        &std::env::var_os("PATH").unwrap_or_default(),
    ));
    command.env(
        "PATH",
        std::env::join_paths(paths).map_err(|_| "FFmpeg PATH 配置失败")?,
    );
    command
        .args(["-m", "whisper", path, "--model", "tiny", "--model_dir"])
        .arg(&models)
        .arg("--output_dir")
        .arg(&cache)
        .args(["--output_format", "json", "--verbose", "False"])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true);
    #[cfg(windows)]
    command.creation_flags(0x0800_0000);
    let mut child = command
        .spawn()
        .map_err(|_| "找不到 Python；请安装 Python 和 openai-whisper（不会自动安装依赖）")?;
    let status = tokio::select! {
        result = child.wait() => result.map_err(|_| "Whisper 进程执行失败")?,
        _ = async { loop { if flag.load(std::sync::atomic::Ordering::Relaxed) { break; } tokio::time::sleep(Duration::from_millis(100)).await } } => { let _ = child.kill().await; return Err("已取消".into()); },
        _ = tokio::time::sleep(Duration::from_secs(3600)) => { let _ = child.kill().await; return Err("Whisper 转写超时".into()); }
    };
    if !status.success() {
        return Err("Whisper 转写失败；请确认已在 Python 安装 openai-whisper、PyTorch，且模型可下载。不会自动安装依赖".into());
    }
    let stem = Path::new(path).file_stem().ok_or("视频文件名无效")?;
    let json = cache.join(stem).with_extension("json");
    let data = fs::read(json).map_err(|_| "Whisper 未生成转写 JSON")?;
    whisper_srt(&data)
}

// Whisper 支持的语言白名单；自动识别用 "auto"。其余取值一律回退 auto，
// 避免把非法语言码传给 whisper-cli。
pub(crate) const WHISPER_LANGUAGES: &[&str] = &[
    "auto", "zh", "en", "ja", "ko", "fr", "de", "es", "ru", "pt", "it", "pl", "tr", "ar", "hi",
    "th", "vi", "id", "uk", "nl",
];

pub(crate) fn whisper_language_supported(value: &str) -> bool {
    let value = value.trim();
    !value.is_empty()
        && value.len() <= 16
        && value.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
        && WHISPER_LANGUAGES.contains(&value)
}

// 把自定义参数字符串拆成 argv：`^` 视为分隔符（兼容批处理续行符），
// 支持双引号包裹含空格路径，忽略多余空白。
pub(crate) fn split_args(input: &str) -> Vec<String> {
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
                cur.push(c);
                has = true;
            }
        }
    }
    if has {
        out.push(cur);
    }
    out
}

// 拆分并替换 %VAD_MODEL%；无 VAD 模型时丢弃引用占位符的 token，避免把字面量传给 whisper-cli。
pub(crate) fn render_args(input: &str, vad_model: Option<&str>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for token in split_args(input) {
        if token.contains("%VAD_MODEL%") {
            match vad_model {
                Some(p) => out.push(token.replace("%VAD_MODEL%", p)),
                None => {
                    // 丢弃占位符时连带前置的 --vad-model/-vm，避免残留无值选项导致 whisper-cli 报错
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

pub(crate) async fn transcribe_whisper_cli(
    path: &str,
    ffmpeg: &str,
    config: &Path,
    settings: &Settings,
    flag: &Arc<std::sync::atomic::AtomicBool>,
    _duration: f64,
) -> Result<String, String> {
    let cli = whisper_cli_path(settings).ok_or("未找到 whisper-cli 引擎；请在设置页下载或指定路径")?;
    let model = whisper_model_detect(settings).ok_or("未找到 Whisper 模型；请在设置页下载")?;
    let root = config.parent().ok_or("配置目录无效")?;
    let cache = root.join("cache").join(unique_id());
    fs::create_dir_all(&cache).map_err(|_| "无法创建 Whisper 缓存目录")?;
    let _cleanup = CacheDir(cache.clone());
    let wav = cache.join("audio.wav");
    let mut ff = Command::new(ffmpeg);
    ff.args(["-nostdin", "-n", "-v", "error", "-i", path, "-vn", "-ar", "16000", "-ac", "1", "-c:a", "pcm_s16le"]);
    ff.arg(&wav);
    let out = run_capture(ff, 1800, "FFmpeg 提取音频", flag.as_ref()).await?;
    if !out.status.success() {
        return Err(format!("FFmpeg 提取音频失败：{}", stderr_tail(&out.stderr, 300)));
    }
    let of = cache.join("subtitle");
    let threads = transcribe_worker_count(settings.transcribe_workers).to_string();
    let mut cmd = Command::new(&cli);
    cmd.arg("-m").arg(&model).arg("-f").arg(&wav);
    // 语言：白名单内用用户选择，否则回退 auto 自动识别。
    let language = settings.whisper_language.trim().to_owned();
    let language = if whisper_language_supported(&language) {
        language
    } else {
        "auto".to_owned()
    };
    cmd.arg("-l").arg(&language).args(["-t"]).arg(&threads).arg("-osrt").arg("-of").arg(&of);
    // GPU：CUDA 构建默认用设备 0；关闭或无 CUDA 环境时强制 CPU。
    if settings.whisper_gpu {
        cmd.args(["-dev", "0"]);
    } else {
        cmd.arg("-ng");
    }
    let vad_opt = whisper_vad_path(settings);
    // 自定义参数：始终追加；含 %VAD_MODEL% 且无模型时自动丢弃该 token。
    cmd.args(render_args(
        &settings.whisper_args,
        vad_opt.as_deref().and_then(|p| p.to_str()),
    ));
    // 跳过静音参数：仅 VAD 开启且 Silero 模型就绪时追加，%VAD_MODEL% 替换为实际路径。
    if settings.whisper_vad {
        if let Some(vad) = &vad_opt {
            let vad_str = vad.to_string_lossy();
            cmd.args(render_args(&settings.whisper_vad_args, Some(&vad_str)));
        }
    }
    let out = run_capture(cmd, 3600, "whisper-cli", flag.as_ref()).await?;
    let srt_path = of.with_extension("srt");
    let text = fs::read_to_string(&srt_path).unwrap_or_default();
    if text.trim().is_empty() {
        return Err(format!("whisper-cli 未生成字幕：{}", stderr_tail(&out.stderr, 300)));
    }
    Ok(text)
}


pub(crate) fn timestamps(duration: f64, n: usize) -> Vec<f64> {
    if duration > 0.0 && duration < 10.0 {
        return vec![0.0, duration / 2.0, (duration - 0.1).max(0.0)];
    }
    if duration > 0.0 {
        let n = n.min(duration.max(1.0) as usize).max(1);
        return (1..=n)
            .map(|i| duration * i as f64 / (n + 1) as f64)
            .collect();
    }
    vec![0.0]
}

pub(crate) fn cancelled(flag: &std::sync::atomic::AtomicBool) -> Result<(), String> {
    if flag.load(std::sync::atomic::Ordering::Relaxed) {
        Err("已取消".into())
    } else {
        Ok(())
    }
}
