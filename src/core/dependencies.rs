use crate::types::*;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::sync::Mutex;
use std::time::Duration;
use std::time::Instant;


use crate::state::*;
use crate::rename::*;

pub(crate) fn tool(name: &str, override_path: &str, app: &Shared) -> Option<String> {
    let mut paths = Vec::new();
    if !override_path.trim().is_empty() {
        paths.push(PathBuf::from(override_path));
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            paths.push(
                dir.join("vair-app")
                    .join("ffmpeg")
                    .join(format!("{name}.exe")),
            );
            paths.push(dir.join("ffmpeg").join(format!("{name}.exe")));
            paths.push(dir.join(format!("{name}.exe")));
        }
    }
    paths.push(PathBuf::from(format!(
        "D:/qita/kaifa/ffmpeg/bin/{name}.exe"
    )));
    paths.push(PathBuf::from(format!("D:/qita/kaifa/ffmpeg/{name}.exe")));
    if let Some(var) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&var) {
            paths.push(dir.join(format!("{name}.exe")));
            paths.push(dir.join(name));
        }
    }
    let _ = app;
    paths
        .into_iter()
        .find(|p| p.is_file())
        .map(|p| p.to_string_lossy().into_owned())
}

pub(crate) fn dependencies(app: &Shared, c: &Settings) -> Dependencies {
    let ffmpeg = tool("ffmpeg", &c.ffmpeg_path, app);
    let ffprobe = tool("ffprobe", &c.ffprobe_path, app);
    let ready = ffmpeg.is_some() && ffprobe.is_some();
    Dependencies {
        ffmpeg,
        ffprobe,
        ready,
    }
}

pub(crate) fn check_dependencies(app: Shared) -> Dependencies {
    dependencies(&app, &app.inner.lock().unwrap().settings)
}

// Model downloads are intentionally limited to fixed, auditable model IDs and URLs.
pub(crate) const SENSEVOICE_MODEL: &str =
    "handy-computer/SenseVoiceSmall-gguf/resolve/main/SenseVoiceSmall-Q8_0.gguf";

pub(crate) const SENSEVOICE_FILE: &str = "SenseVoiceSmall-Q8_0.gguf";

pub(crate) const SENSEVOICE_MIN_SIZE: u64 = 200_000_000;

// SenseVoice accepts at most 30 seconds per call; leave a small safety margin.
pub(crate) const SENSEVOICE_CHUNK_SEC: f64 = 29.0;

// transcribe.cpp 官方发布只提供原生库（无 CLI 可执行文件）；这里下载由其派生的
// Mozilla AI transcribefile 单文件 CLI（内置 transcribe.cpp 与 ggml），保存为 transcribe-cli.exe。
pub(crate) const ENGINE_TAG: &str = "0.10.7";

pub(crate) const ENGINE_FILE: &str = "transcribefile-0.10.7";

pub(crate) const ENGINE_MIN_SIZE: u64 = 2_000_000;

pub(crate) const ENGINE_MAX_SIZE: u64 = 120_000_000;

pub(crate) const DOWNLOAD_CHUNK: u64 = 8 * 1024 * 1024;

pub(crate) const SENSEVOICE_LOCAL: &str = "D:/qita/ai/Hammy-rust-0.3.5/transcribe/models/handy-computer/SenseVoiceSmall-gguf/SenseVoiceSmall-Q8_0.gguf";


pub(crate) fn app_dir() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    Ok(exe.parent().ok_or("无法定位程序目录")?.join("vair-app"))
}


pub(crate) fn engine_dir() -> Result<PathBuf, String> {
    Ok(app_dir()?.join("engine"))
}


pub(crate) fn model_path(model: &str) -> Result<PathBuf, String> {
    if model != "sensevoice-small" {
        return Err("不支持的模型 ID；目前仅支持 sensevoice-small".into());
    }
    Ok(app_dir()?
        .join("models")
        .join("handy-computer")
        .join("SenseVoiceSmall-gguf")
        .join(SENSEVOICE_FILE))
}


pub(crate) fn cli_name() -> &'static str {
    if cfg!(windows) {
        "transcribe-cli.exe"
    } else {
        "transcribe-cli"
    }
}


// Accept either the executable itself or its containing folder.
pub(crate) fn manual_path(value: &str, name: &str) -> Option<PathBuf> {
    let value = value.trim();
    if value.is_empty() {
        return None;
    }
    let path = PathBuf::from(value);
    Some(if path.is_dir() { path.join(name) } else { path })
}


pub(crate) fn valid_sensevoice(path: &Path) -> bool {
    let Ok(mut file) = fs::File::open(path) else {
        return false;
    };
    if file
        .metadata()
        .map(|m| m.len() < SENSEVOICE_MIN_SIZE)
        .unwrap_or(true)
    {
        return false;
    }
    let mut magic = [0; 4];
    file.read_exact(&mut magic).is_ok() && &magic == b"GGUF"
}


// Prefer the user's manual path, then the app-owned copy, then the existing Hammy model (read-only).
pub(crate) fn sensevoice_model(c: &Settings) -> Option<PathBuf> {
    if let Some(path) = manual_path(&c.transcribe_model_path, SENSEVOICE_FILE) {
        if valid_sensevoice(&path) {
            return Some(path);
        }
    }
    if let Ok(path) = model_path("sensevoice-small") {
        if valid_sensevoice(&path) {
            return Some(path);
        }
    }
    let local = PathBuf::from(SENSEVOICE_LOCAL);
    valid_sensevoice(&local).then_some(local)
}


// Prefer a manual engine path, then VAIR_TRANSCRIBE_CLI, the app folder and PATH.
pub(crate) fn transcribe_cli_path(c: &Settings) -> Option<PathBuf> {
    let name = cli_name();
    if let Some(path) = manual_path(&c.transcribe_engine_path, name) {
        if path.is_file() {
            return Some(path);
        }
    }
    let mut paths = Vec::new();
    if let Some(value) = std::env::var_os("VAIR_TRANSCRIBE_CLI") {
        let value = PathBuf::from(value);
        if value.is_dir() {
            paths.push(value.join(name));
        } else {
            paths.push(value);
        }
    }
    if let Ok(dir) = app_dir() {
        paths.push(dir.join("bin").join(name));
        paths.push(dir.join(name));
        if let Ok(engine) = engine_dir() {
            paths.push(engine.join("bin").join(name));
            paths.push(engine.join(name));
            if let Ok(entries) = fs::read_dir(&engine) {
                for entry in entries.flatten() {
                    paths.push(entry.path().join("bin").join(name));
                }
            }
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            paths.push(dir.join(name));
        }
    }
    paths.push(PathBuf::from("D:/qita/ai/Hammy-rust-0.3.5/transcribe/bin").join(name));
    paths.push(PathBuf::from("D:/qita/ai/Hammy-rust-0.3.5/transcribe").join(name));
    if let Some(value) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&value) {
            paths.push(dir.join(name));
        }
    }
    paths.into_iter().find(|path| path.is_file())
}


pub(crate) fn sensevoice_status(s: &Shared) -> Result<ModelStatus, String> {
    let settings = s.inner.lock().unwrap().settings.clone();
    let path = model_path("sensevoice-small")?;
    let local = Path::new(SENSEVOICE_LOCAL);
    let manual = manual_path(&settings.transcribe_model_path, SENSEVOICE_FILE)
        .filter(|p| valid_sensevoice(p));
    let (ready, source) = if manual.is_some() {
        (true, "manual")
    } else if valid_sensevoice(&path) {
        (true, "app")
    } else if valid_sensevoice(local) {
        (true, "existing-local")
    } else {
        (false, "none")
    };
    let selected = if let Some(p) = &manual {
        p.clone()
    } else if source == "existing-local" {
        local.to_path_buf()
    } else {
        path.clone()
    };
    let engine = transcribe_cli_path(&settings);
    let engine_ready = engine.is_some();
    let engine_string = engine.map(|p| p.to_string_lossy().into_owned());
    let message = match (ready, engine_ready) {
        (true, true) => "模型与 transcribe-cli 均已检测到，可用于 SenseVoice 字幕转写；模型仅校验 GGUF 文件头与最低体积，尚未校验 SHA-256。".into(),
        (true, false) => "模型可用（GGUF 头与体积检测），但未找到 transcribe-cli；点击「下载转写引擎」自动安装到 <exe>/vair-app/engine，或手动填写引擎路径。".into(),
        (false, true) => "已找到 transcribe-cli，但 SenseVoice GGUF 缺失；可下载模型到 <exe>/vair-app/models，或手动填写模型路径。".into(),
        (false, false) => "SenseVoice 模型与转写引擎均缺失；可分别下载，或手动填写引擎与模型路径。".into(),
    };
    Ok(ModelStatus {
        model: "sensevoice-small".into(),
        ready,
        downloading: s
            .model_downloads
            .lock()
            .map_err(|e| e.to_string())?
            .contains("sensevoice-small"),
        path: selected.to_string_lossy().into_owned(),
        source: source.into(),
        engine: engine_string,
        engine_ready,
        message,
    })
}


pub(crate) fn check_transcription_resources(s: &Shared) -> Result<ModelStatus, String> {
    sensevoice_status(&s)
}


pub(crate) async fn download_transcription_model(
    app: Shared,
    model: String) -> Result<ModelStatus, String> {
    let target = model_path(&model)?;
    {
        let mut active = app.model_downloads.lock().map_err(|e| e.to_string())?;
        if !active.insert(model.clone()) {
            return sensevoice_status(&app);
        }
    }
    log(&app, "INFO", "开始下载 SenseVoice 模型", None);
    let result = download_sensevoice(&app, &target, &model).await;
    app.model_downloads
        .lock()
        .map_err(|e| e.to_string())?
        .remove(&model);
    match &result {
        Ok(()) => log(&app, "INFO", "SenseVoice 模型下载完成", None),
        Err(e) => log(&app,
            "ERROR",
            &format!("SenseVoice 模型下载失败：{e}"),
            None,
        ),
    }
    emit_download_finished(&app, &model, result.as_ref().err().cloned());
    result?;
    sensevoice_status(&app)
}


pub(crate) async fn download_transcription_engine(
    app: Shared) -> Result<ModelStatus, String> {
    let settings = app.inner.lock().unwrap().settings.clone();
    let dest = engine_dir()?;
    if transcribe_cli_path(&settings).is_some() {
        return sensevoice_status(&app);
    }
    {
        let mut active = app.model_downloads.lock().map_err(|e| e.to_string())?;
        if !active.insert("transcribe-cli".into()) {
            return sensevoice_status(&app);
        }
    }
    log(&app,
        "INFO",
        "开始下载转写引擎（transcribefile）",
        None,
    );
    let result = async {
        fs::create_dir_all(&dest).map_err(|e| format!("创建引擎目录失败：{e}"))?;
        let target = dest.join(cli_name());
        if target.exists() {
            return Err(format!(
                "{} 已存在但无法运行；请手动删除后重试",
                target.display()
            ));
        }
        let temp = dest.join(format!("engine-{}.part", unique_id()));
        let downloaded = download_engine_file(&app, &temp).await;
        if let Err(e) = downloaded {
            let _ = fs::remove_file(&temp);
            return Err(e);
        }
        if let Err(e) = verify_pe(&temp) {
            let _ = fs::remove_file(&temp);
            return Err(e);
        }
        if let Err(e) = safe_move(&temp, &target) {
            let _ = fs::remove_file(&temp);
            return Err(e);
        }
        let found = transcribe_cli_path(&settings);
        if found.is_none() {
            return Err("引擎已下载，但未找到可用的 transcribe-cli.exe；请手动填写引擎路径".into());
        }
        let _ = app.emit(AppEvent::ModelProgress(ModelProgress {
                model: "transcribe-cli".into(),
                downloaded: 0,
                total: None,
                stage: "complete".into(),
            }));
        Ok::<(), String>(())
    }
    .await;
    app.model_downloads
        .lock()
        .map_err(|e| e.to_string())?
        .remove("transcribe-cli");
    match &result {
        Ok(()) => log(&app, "INFO", "转写引擎下载并安装完成", None),
        Err(e) => log(&app,
            "ERROR",
            &format!("转写引擎下载失败：{e}"),
            None,
        ),
    }
    emit_download_finished(&app, "transcribe-cli", result.as_ref().err().cloned());
    result?;
    sensevoice_status(&app)
}


// A PE executable starts with "MZ"; this rejects an HTML error page saved instead.
pub(crate) fn verify_pe(path: &Path) -> Result<(), String> {
    let mut file = fs::File::open(path).map_err(|e| e.to_string())?;
    let mut magic = [0; 2];
    file.read_exact(&mut magic).map_err(|e| e.to_string())?;
    if &magic != b"MZ" {
        return Err("下载内容不是 Windows 可执行文件，已拒绝安装".into());
    }
    Ok(())
}


// Multi-part ranged download so one slow connection does not stall the whole file.
pub(crate) async fn download_engine_file(app: &Shared, target: &Path) -> Result<u64, String> {
    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(1200))
        .build()
        .map_err(|e| e.to_string())?;
    let official = format!(
        "https://github.com/mozilla-ai/llamafile/releases/download/{ENGINE_TAG}/{ENGINE_FILE}"
    );
    let urls = [
        format!("https://ghfast.top/{official}"),
        format!("https://ghproxy.net/{official}"),
        official.clone(),
    ];

    let mut total: Option<u64> = None;
    let mut chosen: Option<String> = None;
    for url in &urls {
        match client.head(url).send().await {
            Ok(r) if r.status().is_success() => {
                total = r.content_length();
                if total.is_some_and(|s| s >= ENGINE_MIN_SIZE && s <= ENGINE_MAX_SIZE) {
                    chosen = Some(url.clone());
                    break;
                }
            }
            _ => {}
        }
        // Some mirrors reject HEAD; fall back to a one-byte ranged GET for the size.
        if let Ok(r) = client
            .get(url)
            .header(reqwest::header::RANGE, "bytes=0-0")
            .send()
            .await
        {
            let size = r
                .headers()
                .get(reqwest::header::CONTENT_RANGE)
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.rsplit('/').next())
                .and_then(|v| v.trim().parse::<u64>().ok());
            if size.is_some_and(|s| s >= ENGINE_MIN_SIZE && s <= ENGINE_MAX_SIZE) {
                total = size;
                chosen = Some(url.clone());
                break;
            }
        }
    }
    let total = total.filter(|s| *s >= ENGINE_MIN_SIZE && *s <= ENGINE_MAX_SIZE);
    let Some((url, total)) = chosen.zip(total) else {
        return Err(
            "镜像与官方源均未返回有效引擎大小；请检查网络或手动放置 transcribe-cli.exe".into(),
        );
    };

    let file = std::fs::OpenOptions::new()
        .create_new(true)
        .read(true)
        .write(true)
        .open(target)
        .map_err(|e| format!("创建下载文件失败：{e}"))?;
    file.set_len(total).map_err(|e| e.to_string())?;
    let file = Arc::new(std::sync::Mutex::new(file));
    let progress = Arc::new(std::sync::atomic::AtomicU64::new(0));
    let throttle = Arc::new(ProgressThrottle::new());

    let workers = 4u64;
    let mut tasks = Vec::new();
    for index in 0..workers {
        let client = client.clone();
        let url = url.clone();
        let file = file.clone();
        let progress = progress.clone();
        let app = app.clone();
        let throttle = throttle.clone();
        tasks.push(tokio::spawn(async move {
            let chunk = DOWNLOAD_CHUNK;
            let mut start = index * chunk;
            while start < total {
                let end = (start + chunk - 1).min(total - 1);
                let mut response = client
                    .get(&url)
                    .header(reqwest::header::RANGE, format!("bytes={start}-{end}"))
                    .send()
                    .await
                    .map_err(|e| format!("引擎分片下载失败：{e}"))?;
                if !response.status().is_success() {
                    return Err(format!("引擎分片返回 HTTP {}", response.status()));
                }
                let expected = end - start + 1;
                let written = write_range_stream(&app, &mut response, &file, start, &progress, total, "transcribe-cli", &throttle).await?;
                if written != expected {
                    return Err(format!("引擎分片长度不符：期望 {expected}，实际 {written}"));
                }
                start += chunk * workers;
            }
            Ok::<(), String>(())
        }));
    }
    let mut failure = None;
    for task in tasks {
        match task.await {
            Ok(Ok(())) => {}
            Ok(Err(e)) => failure = Some(e),
            Err(e) => failure = Some(format!("引擎下载任务异常：{e}")),
        }
    }
    if let Some(e) = failure {
        return Err(e);
    }
    let guard = file.lock().unwrap();
    guard.sync_all().map_err(|e| e.to_string())?;
    let size = guard.metadata().map_err(|e| e.to_string())?.len();
    drop(guard);
    if size != total {
        return Err(format!("引擎文件大小不符：期望 {total}，实际 {size}"));
    }
    emit_progress(app, "transcribe-cli", total, Some(total), "downloading");
    Ok(size)
}


pub(crate) async fn download_sensevoice(
    app: &Shared,
    target: &Path,
    model: &str,
) -> Result<(), String> {
    if valid_sensevoice(target) {
        return Ok(());
    }
    if target.exists() {
        return Err("目标文件已存在但验证未通过，请手动备份或移走后重试，不会覆盖已有文件".into());
    }
    fs::create_dir_all(target.parent().ok_or("模型目录无效")?)
        .map_err(|e| format!("创建模型目录失败：{e}"))?;
    let temp = target.with_extension(format!("{}.part", unique_id()));
    let result = async {
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .timeout(Duration::from_secs(900))
            .build()
            .map_err(|e| e.to_string())?;
        let mut response = None;
        for host in ["https://hf-mirror.com", "https://huggingface.co"] {
            let url = format!("{host}/{SENSEVOICE_MODEL}");
            if let Ok(r) = client.get(url).send().await {
                if r.status().is_success() {
                    response = Some(r);
                    break;
                }
            }
        }
        let mut response =
            response.ok_or("国内 HF 镜像与官方源均无法连接；请检查网络或手动放置 GGUF 模型")?;
        let total = response.content_length();
        if total.is_some_and(|size| size < SENSEVOICE_MIN_SIZE || size > 1_000_000_000) {
            return Err("模型响应大小异常，拒绝下载".into());
        }
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)
            .map_err(|e| e.to_string())?;
        let mut downloaded = 0u64;
        let throttle = ProgressThrottle::new();
        while let Some(bytes) = response
            .chunk()
            .await
            .map_err(|e| format!("模型下载中断：{e}"))?
        {
            downloaded += bytes.len() as u64;
            if downloaded > 1_000_000_000 {
                return Err("模型超过大小上限".into());
            }
            file.write_all(&bytes)
                .map_err(|e| format!("保存模型失败：{e}"))?;
            if throttle.ready() {
                emit_progress(app, model, downloaded, total, "downloading");
            }
        }
        file.sync_all().map_err(|e| e.to_string())?;
        drop(file);
        if total.is_some_and(|expected| expected != downloaded) || !valid_sensevoice(&temp) {
            return Err("模型不完整或 GGUF 文件头无效，已拒绝安装".into());
        }
        safe_move(&temp, target)?; // no overwrite, atomic on the same filesystem on Windows
        emit_progress(app, model, downloaded, total, "complete");
        Ok(())
    }
    .await;
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

// ==================== Whisper (whisper.cpp 独立引擎) ====================

pub(crate) const WHISPER_ENGINE_TAG: &str = "b5907";
// 默认下载 CUDA 12.4 构建，使 Whisper 默认走 GPU；体积约 701MB。
pub(crate) const WHISPER_ENGINE_FILE: &str = "whisper-bin-win-cuda-12.4.0-x64.zip";
pub(crate) const WHISPER_ENGINE_MIN: u64 = 600_000_000;
pub(crate) const WHISPER_ENGINE_MAX: u64 = 800_000_000;

pub(crate) fn whisper_model_size(model: &str) -> Option<(u64, u64)> {
    match model {
        "tiny" => Some((70_000_000, 90_000_000)),
        "base" => Some((140_000_000, 165_000_000)),
        "small" => Some((470_000_000, 530_000_000)),
        "large-v3" => Some((3_000_000_000, 3_400_000_000)),
        "large-v3-turbo" => Some((1_450_000_000, 1_800_000_000)),
        _ => None,
    }
}

pub(crate) fn whisper_dir() -> Result<PathBuf, String> {
    Ok(app_dir()?.join("engine").join("whisper"))
}

pub(crate) fn whisper_model_path(model: &str) -> Result<PathBuf, String> {
    if whisper_model_size(model).is_none() {
        return Err("不支持的 Whisper 模型；可选 tiny/base/small/large-v3/large-v3-turbo".into());
    }
    Ok(app_dir()?
        .join("models")
        .join("whisper")
        .join(format!("ggml-{model}.bin")))
}

pub(crate) fn valid_whisper_model(path: &Path, model: &str) -> bool {
    let Some((lo, hi)) = whisper_model_size(model) else {
        return false;
    };
    if !path.is_file() {
        return false;
    }
    fs::metadata(path)
        .map(|m| m.len() >= lo && m.len() <= hi)
        .unwrap_or(false)
}

fn find_whisper_cli(dir: &Path) -> Option<PathBuf> {
    fn walk(dir: &Path, depth: usize) -> Option<PathBuf> {
        if depth > 5 {
            return None;
        }
        let rd = fs::read_dir(dir).ok()?;
        for entry in rd.flatten() {
            let p = entry.path();
            if p.is_file() {
                if let Some(n) = p.file_name().and_then(|x| x.to_str()) {
                    if n.eq_ignore_ascii_case("whisper-cli.exe") || n.eq_ignore_ascii_case("whisper-cli") {
                        return Some(p);
                    }
                }
            }
        }
        let rd = fs::read_dir(dir).ok()?;
        for entry in rd.flatten() {
            let p = entry.path();
            if p.is_dir() {
                if let Some(f) = walk(&p, depth + 1) {
                    return Some(f);
                }
            }
        }
        None
    }
    walk(dir, 0)
}

pub(crate) fn whisper_cli_path(c: &Settings) -> Option<PathBuf> {
    let name = if cfg!(windows) { "whisper-cli.exe" } else { "whisper-cli" };
    if let Some(p) = manual_path(&c.whisper_engine_path, name) {
        if p.is_file() {
            return Some(p);
        }
    }
    if let Some(v) = std::env::var_os("VAIR_WHISPER_CLI") {
        let p = PathBuf::from(v);
        if p.is_dir() {
            if let Some(f) = find_whisper_cli(&p) {
                return Some(f);
            }
        } else if p.is_file() {
            return Some(p);
        }
    }
    if let Ok(d) = whisper_dir() {
        if let Some(f) = find_whisper_cli(&d) {
            return Some(f);
        }
    }
    if let Ok(dir) = app_dir() {
        if let Some(f) = find_whisper_cli(&dir) {
            return Some(f);
        }
    }
    None
}

pub(crate) fn whisper_model_detect(c: &Settings) -> Option<PathBuf> {
    let manual = c.whisper_model_path.trim();
    if !manual.is_empty() {
        let p = PathBuf::from(manual);
        if p.is_file() {
            return Some(p);
        }
        if p.is_dir() {
            let cand = p.join(format!("ggml-{}.bin", c.whisper_model));
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    if let Ok(p) = whisper_model_path(&c.whisper_model) {
        if valid_whisper_model(&p, &c.whisper_model) {
            return Some(p);
        }
    }
    for m in ["base", "small", "tiny"] {
        if let Ok(p) = whisper_model_path(m) {
            if valid_whisper_model(&p, m) {
                return Some(p);
            }
        }
    }
    None
}

// ==================== Whisper VAD（Silero 静音跳过） ====================

pub(crate) const WHISPER_VAD_REL: &str =
    "ggml-org/silero-v5.1.2/resolve/main/ggml-silero-v5.1.2.bin";

pub(crate) const WHISPER_VAD_FILE: &str = "ggml-silero-v5.1.2.bin";

// 本地实测 885,098 字节，留出余量。
pub(crate) const WHISPER_VAD_MIN: u64 = 700_000;

pub(crate) const WHISPER_VAD_MAX: u64 = 1_500_000;

pub(crate) fn whisper_vad_dir() -> Result<PathBuf, String> {
    Ok(app_dir()?.join("models").join("whisper"))
}

pub(crate) fn whisper_vad_model_path() -> Result<PathBuf, String> {
    Ok(whisper_vad_dir()?.join(WHISPER_VAD_FILE))
}

pub(crate) fn valid_whisper_vad(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }
    fs::metadata(path)
        .map(|m| m.len() >= WHISPER_VAD_MIN && m.len() <= WHISPER_VAD_MAX)
        .unwrap_or(false)
}

// 优先用户手动指定的 VAD 模型路径，否则用应用目录内默认路径。
pub(crate) fn whisper_vad_path(c: &Settings) -> Option<PathBuf> {
    let manual = c.whisper_vad_path.trim();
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
    if let Ok(p) = whisper_vad_model_path() {
        if valid_whisper_vad(&p) {
            return Some(p);
        }
    }
    None
}

pub(crate) fn whisper_status(s: &Shared) -> Result<ModelStatus, String> {
    let c = s.inner.lock().unwrap().settings.clone();
    let cli = whisper_cli_path(&c);
    let model = whisper_model_detect(&c);
    let ready = cli.is_some() && model.is_some();
    let engine = cli.as_ref().map(|p| p.to_string_lossy().into_owned());
    let path = model
        .as_ref()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();
    let source = if model.is_some() { "app" } else { "none" };
    let message = match (&cli, &model) {
        (Some(_), Some(_)) => "Whisper 引擎与模型均已就绪。".into(),
        (Some(_), None) => format!(
            "已找到 whisper-cli，但缺少 ggml-{} 模型；可下载模型到 <exe>/vair-app/models/whisper。",
            c.whisper_model
        ),
        (None, Some(_)) => "已找到 Whisper 模型，但缺少 whisper-cli 引擎；请下载引擎。".into(),
        (None, None) => "Whisper 引擎与模型均缺失；可分别下载。".into(),
    };
    Ok(ModelStatus {
        model: "whisper".into(),
        ready,
        downloading: s
            .model_downloads
            .lock()
            .map(|g| g.contains("whisper-cli"))
            .unwrap_or(false),
        path,
        source: source.into(),
        engine,
        engine_ready: cli.is_some(),
        message,
    })
}

pub(crate) fn whisper_vad_status(s: &Shared) -> Result<ModelStatus, String> {
    let c = s.inner.lock().unwrap().settings.clone();
    let model = whisper_vad_path(&c);
    let ready = model.is_some();
    let path = model
        .as_ref()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_default();
    let message = match model.as_ref() {
        Some(_) => "Silero VAD 模型已就绪，转写将跳过静音片段。".into(),
        None => "缺少 Silero VAD 模型；可下载到 <exe>/vair-app/models/whisper。未就绪时照常转写，仅不跳过静音。".into(),
    };
    Ok(ModelStatus {
        model: "whisper-vad".into(),
        ready,
        downloading: s
            .model_downloads
            .lock()
            .map(|g| g.contains("whisper-vad"))
            .unwrap_or(false),
        path,
        source: if ready { "app" } else { "none" }.into(),
        engine: None,
        engine_ready: false,
        message,
    })
}

pub(crate) fn check_whisper_vad_resources(s: &Shared) -> Result<ModelStatus, String> {
    whisper_vad_status(&s)
}

pub(crate) async fn download_whisper_vad_model(
    app: Shared) -> Result<ModelStatus, String> {
    let target = whisper_vad_model_path()?;
    let key = "whisper-vad".to_string();
    if valid_whisper_vad(&target) {
        return whisper_vad_status(&app);
    }
    {
        let mut active = app.model_downloads.lock().map_err(|e| e.to_string())?;
        if !active.insert(key.clone()) {
            return whisper_vad_status(&app);
        }
    }
    log(&app, "INFO", "开始下载 Silero VAD 模型", None);
    let result = async {
        fs::create_dir_all(target.parent().ok_or("模型目录无效")?)
            .map_err(|e| format!("创建模型目录失败：{e}"))?;
        let urls = [
            format!("https://hf-mirror.com/{WHISPER_VAD_REL}"),
            format!("https://huggingface.co/{WHISPER_VAD_REL}"),
        ];
        let temp = target.with_extension(format!("{}.part", unique_id()));
        if let Err(e) = ranged_download(&app, &urls, &temp, WHISPER_VAD_MIN, WHISPER_VAD_MAX, &key, None).await {
            let _ = fs::remove_file(&temp);
            return Err(e);
        }
        if !valid_whisper_vad(&temp) {
            let _ = fs::remove_file(&temp);
            return Err("VAD 模型体积异常，已拒绝安装".into());
        }
        if let Err(e) = safe_move(&temp, &target) {
            let _ = fs::remove_file(&temp);
            return Err(e);
        }
        let _ = app.emit(AppEvent::ModelProgress(ModelProgress { model: key.clone(), downloaded: 0, total: None, stage: "complete".into() }));
        Ok::<(), String>(())
    }
    .await;
    app.model_downloads.lock().map_err(|e| e.to_string())?.remove(&key);
    match &result {
        Ok(()) => log(&app, "INFO", "Silero VAD 模型下载完成", None),
        Err(e) => log(&app, "ERROR", &format!("Silero VAD 模型下载失败：{e}"), None),
    }
    emit_download_finished(&app, &key, result.as_ref().err().cloned());
    result?;
    whisper_vad_status(&app)
}

async fn ranged_download(
    app: &Shared,
    urls: &[String],
    target: &Path,
    min: u64,
    max: u64,
    key: &str,
    magic: Option<&[u8]>,
) -> Result<u64, String> {
    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(3600))
        .build()
        .map_err(|e| e.to_string())?;
    let mut errors: Vec<String> = Vec::new();
    for url in urls {
        let host = url.split('/').nth(2).unwrap_or(url.as_str()).to_owned();
        // 探测：跟随重定向，拿到最终直链与总大小，并判断是否支持 Range。
        let probe = match client
            .get(url)
            .header(reqwest::header::RANGE, "bytes=0-0")
            .send()
            .await
        {
            Ok(r) => r,
            Err(e) => {
                errors.push(format!("{host}：{e}"));
                continue;
            }
        };
        let status = probe.status();
        if !status.is_success() {
            errors.push(format!("{host}：HTTP {status}"));
            continue;
        }
        let ranged = status.as_u16() == 206;
        let final_url = probe.url().to_string();
        let total = response_total(&probe).or_else(|| probe.content_length());
        drop(probe);
        let Some(total) = total else {
            errors.push(format!("{host}：无法获取文件大小"));
            continue;
        };
        if total < min || total > max {
            errors.push(format!("{host}：体积 {total} 不在允许范围 {min}..{max}"));
            continue;
        }
        let result = if ranged {
            chunked_download(app, &client, &final_url, total, target, key).await
        } else {
            stream_download(app, &client, &final_url, total, target, key).await
        };
        match result {
            Ok(size) => {
                if let Some(magic) = magic {
                    if !check_magic(target, magic) {
                        let _ = fs::remove_file(target);
                        errors.push(format!("{host}：文件头校验失败"));
                        continue;
                    }
                }
                return Ok(size);
            }
            Err(e) => {
                let _ = fs::remove_file(target);
                errors.push(format!("{host}：{e}"));
            }
        }
    }
    Err(format!("所有下载源均失败：{}", errors.join("；")))
}

fn check_magic(target: &Path, magic: &[u8]) -> bool {
    let Ok(mut f) = fs::File::open(target) else {
        return false;
    };
    let mut buf = vec![0u8; magic.len()];
    f.read_exact(&mut buf).is_ok() && buf == magic
}

// 分片并行下载：16 线程、每片 DOWNLOAD_CHUNK（8MB）。
async fn chunked_download(
    app: &Shared,
    client: &reqwest::Client,
    url: &str,
    total: u64,
    target: &Path,
    key: &str,
) -> Result<u64, String> {
    let file = fs::OpenOptions::new()
        .create_new(true)
        .read(true)
        .write(true)
        .open(target)
        .map_err(|e| format!("创建下载文件失败：{e}"))?;
    file.set_len(total).map_err(|e| e.to_string())?;
    let file = Arc::new(std::sync::Mutex::new(file));
    let progress = Arc::new(std::sync::atomic::AtomicU64::new(0));
    let throttle = Arc::new(ProgressThrottle::new());
    let workers = 16u64;
    let chunk = DOWNLOAD_CHUNK;
    let mut tasks = Vec::new();
    for index in 0..workers {
        let client = client.clone();
        let url = url.to_owned();
        let file = file.clone();
        let progress = progress.clone();
        let app = app.clone();
        let key = key.to_string();
        let throttle = throttle.clone();
        tasks.push(tokio::spawn(async move {
            let mut start = index * chunk;
            while start < total {
                let end = (start + chunk - 1).min(total - 1);
                let mut response = client
                    .get(&url)
                    .header(reqwest::header::RANGE, format!("bytes={start}-{end}"))
                    .send()
                    .await
                    .map_err(|e| format!("分片下载失败：{e}"))?;
                if response.status().as_u16() != 206 && !response.status().is_success() {
                    return Err(format!("分片返回 HTTP {}", response.status()));
                }
                let expected = end - start + 1;
                let written = write_range_stream(&app, &mut response, &file, start, &progress, total, &key, &throttle).await?;
                if written != expected {
                    return Err(format!("分片长度不符：期望 {expected}，实际 {written}"));
                }
                start += chunk * workers;
            }
            Ok::<(), String>(())
        }));
    }
    let mut failure = None;
    for task in tasks {
        match task.await {
            Ok(Ok(())) => {}
            Ok(Err(e)) => failure = Some(e),
            Err(e) => failure = Some(format!("下载任务异常：{e}")),
        }
    }
    if let Some(e) = failure {
        return Err(e);
    }
    let guard = file.lock().unwrap();
    guard.sync_all().map_err(|e| e.to_string())?;
    let size = guard.metadata().map_err(|e| e.to_string())?.len();
    drop(guard);
    if size != total {
        return Err(format!("文件大小不符：期望 {total}，实际 {size}"));
    }
    emit_progress(app, key, total, Some(total), "downloading");
    Ok(size)
}

// 单流下载：服务器不支持 Range（如部分镜像/CDN）时的回退。
async fn stream_download(
    app: &Shared,
    client: &reqwest::Client,
    url: &str,
    total: u64,
    target: &Path,
    key: &str,
) -> Result<u64, String> {
    let mut response = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("打开下载流失败：{e}"))?;
    if !response.status().is_success() {
        return Err(format!("HTTP {}", response.status()));
    }
    let mut file = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(target)
        .map_err(|e| format!("创建下载文件失败：{e}"))?;
    let mut written = 0u64;
    let throttle = ProgressThrottle::new();
    loop {
        match response.chunk().await {
            Ok(Some(chunk)) => {
                file.write_all(&chunk).map_err(|e| format!("写入失败：{e}"))?;
                written += chunk.len() as u64;
                if throttle.ready() {
                    emit_progress(app, key, written, Some(total), "downloading");
                }
            }
            Ok(None) => break,
            Err(e) => return Err(format!("下载中断：{e}")),
        }
    }
    file.sync_all().ok();
    drop(file);
    if written != total {
        return Err(format!("文件大小不符：期望 {total}，实际 {written}"));
    }
    emit_progress(app, key, written, Some(total), "downloading");
    Ok(written)
}

fn extract_zip(zip: &Path, dest: &Path) -> Result<(), String> {
    fs::create_dir_all(dest).map_err(|e| format!("创建目录失败：{e}"))?;
    if let Ok(status) = std::process::Command::new("tar")
        .arg("-xf")
        .arg(zip)
        .arg("-C")
        .arg(dest)
        .status()
    {
        if status.success() {
            return Ok(());
        }
    }
    let ps = std::process::Command::new("powershell")
        .args(["-NoProfile", "-Command"])
        .arg(format!(
            "Expand-Archive -LiteralPath '{}' -DestinationPath '{}' -Force",
            zip.display(),
            dest.display()
        ))
        .status();
    match ps {
        Ok(s) if s.success() => Ok(()),
        _ => Err("解压 Whisper 引擎失败（tar 与 PowerShell 均不可用）".into()),
    }
}

pub(crate) fn check_whisper_resources(s: &Shared) -> Result<ModelStatus, String> {
    whisper_status(&s)
}

pub(crate) async fn download_whisper_engine(
    app: Shared) -> Result<ModelStatus, String> {
    let settings = app.inner.lock().unwrap().settings.clone();
    if whisper_cli_path(&settings).is_some() {
        return whisper_status(&app);
    }
    {
        let mut active = app.model_downloads.lock().map_err(|e| e.to_string())?;
        if !active.insert("whisper-cli".into()) {
            return whisper_status(&app);
        }
    }
    log(&app, "INFO", "开始下载 Whisper 引擎（whisper.cpp）", None);
    let result = async {
        let dir = whisper_dir()?;
        fs::create_dir_all(&dir).map_err(|e| format!("创建引擎目录失败：{e}"))?;
        let official = format!(
            "https://github.com/ggml-org/whisper.cpp/releases/download/{WHISPER_ENGINE_TAG}/{WHISPER_ENGINE_FILE}"
        );
        let urls = vec![
            format!("https://ghfast.top/{official}"),
            format!("https://ghproxy.net/{official}"),
            format!("https://gh-proxy.com/{official}"),
            format!("https://gh.llkk.cc/{official}"),
            official.clone(),
        ];
        let temp = dir.join(format!("engine-{}.part", unique_id()));
        if let Err(e) = ranged_download(&app, &urls, &temp, WHISPER_ENGINE_MIN, WHISPER_ENGINE_MAX, "whisper-cli", Some(b"PK\x03\x04")).await {
            let _ = fs::remove_file(&temp);
            return Err(e);
        }
        if let Err(e) = extract_zip(&temp, &dir) {
            let _ = fs::remove_file(&temp);
            return Err(e);
        }
        let _ = fs::remove_file(&temp);
        if whisper_cli_path(&settings).is_none() {
            return Err("引擎已解压，但未找到 whisper-cli.exe；请检查压缩包结构".into());
        }
        let _ = app.emit(AppEvent::ModelProgress(ModelProgress { model: "whisper-cli".into(), downloaded: 0, total: None, stage: "complete".into() }));
        Ok::<(), String>(())
    }
    .await;
    app.model_downloads.lock().map_err(|e| e.to_string())?.remove("whisper-cli");
    match &result {
        Ok(()) => log(&app, "INFO", "Whisper 引擎下载完成", None),
        Err(e) => log(&app, "ERROR", &format!("Whisper 引擎下载失败：{e}"), None),
    }
    emit_download_finished(&app, "whisper-cli", result.as_ref().err().cloned());
    result?;
    whisper_status(&app)
}

pub(crate) async fn download_whisper_model(
    app: Shared,
    model: String) -> Result<ModelStatus, String> {
    let Some((lo, hi)) = whisper_model_size(&model) else {
        return Err("不支持的 Whisper 模型；可选 tiny/base/small/large-v3/large-v3-turbo".into());
    };
    let target = whisper_model_path(&model)?;
    let key = format!("whisper-{model}");
    if valid_whisper_model(&target, &model) {
        return whisper_status(&app);
    }
    {
        let mut active = app.model_downloads.lock().map_err(|e| e.to_string())?;
        if !active.insert(key.clone()) {
            return whisper_status(&app);
        }
    }
    log(&app, "INFO", &format!("开始下载 Whisper 模型 ggml-{model}.bin"), None);
    let result = async {
        fs::create_dir_all(target.parent().ok_or("模型目录无效")?)
            .map_err(|e| format!("创建模型目录失败：{e}"))?;
        let file = format!("ggml-{model}.bin");
        // ModelScope 社区镜像优先（国内多线程更快），其次 hf-mirror、HuggingFace。
        let urls = vec![
            format!("https://modelscope.cn/api/v1/models/cjc1887415157/whisper.cpp/repo?Revision=master&FilePath={file}"),
            format!("https://hf-mirror.com/ggerganov/whisper.cpp/resolve/main/{file}"),
            format!("https://huggingface.co/ggerganov/whisper.cpp/resolve/main/{file}"),
        ];
        let temp = target.with_extension(format!("{}.part", unique_id()));
        if let Err(e) = ranged_download(&app, &urls, &temp, lo, hi, &key, None).await {
            let _ = fs::remove_file(&temp);
            return Err(e);
        }
        if !valid_whisper_model(&temp, &model) {
            let _ = fs::remove_file(&temp);
            return Err("模型体积异常，已拒绝安装".into());
        }
        if let Err(e) = safe_move(&temp, &target) {
            let _ = fs::remove_file(&temp);
            return Err(e);
        }
        let _ = app.emit(AppEvent::ModelProgress(ModelProgress { model: key.clone(), downloaded: 0, total: None, stage: "complete".into() }));
        Ok::<(), String>(())
    }
    .await;
    app.model_downloads.lock().map_err(|e| e.to_string())?.remove(&key);
    match &result {
        Ok(()) => log(&app, "INFO", &format!("Whisper 模型 ggml-{model} 下载完成"), None),
        Err(e) => log(&app, "ERROR", &format!("Whisper 模型下载失败：{e}"), None),
    }
    emit_download_finished(&app, &key, result.as_ref().err().cloned());
    result?;
    whisper_status(&app)
}

// 从响应头取文件总大小：优先 Content-Range 的总量，其次 Content-Length。
fn response_total(response: &reqwest::Response) -> Option<u64> {
    if let Some(value) = response
        .headers()
        .get(reqwest::header::CONTENT_RANGE)
        .and_then(|v| v.to_str().ok())
    {
        if let Some(total) = value.rsplit('/').next().and_then(|v| v.trim().parse::<u64>().ok()) {
            return Some(total);
        }
    }
    response.content_length()
}

// ==================== 下载进度上报辅助 ====================

/// 下载进度事件的最小间隔（约 200ms），避免每个网络块都触发一次界面重绘。
const PROGRESS_EMIT_INTERVAL: Duration = Duration::from_millis(200);

/// 简单的节流器：首次立即放行，之后间隔不足 `PROGRESS_EMIT_INTERVAL` 时跳过。
struct ProgressThrottle {
    last: Mutex<Option<Instant>>,
}

impl ProgressThrottle {
    fn new() -> Self {
        Self { last: Mutex::new(None) }
    }

    fn ready(&self) -> bool {
        let mut last = self.last.lock().unwrap();
        match *last {
            Some(t) if t.elapsed() < PROGRESS_EMIT_INTERVAL => false,
            _ => {
                *last = Some(Instant::now());
                true
            }
        }
    }
}

fn emit_progress(app: &Shared, key: &str, downloaded: u64, total: Option<u64>, stage: &str) {
    let _ = app.emit(AppEvent::ModelProgress(ModelProgress {
        model: key.to_string(),
        downloaded,
        total,
        stage: stage.to_string(),
    }));
}

/// 把一个 HTTP Range 响应的正文逐块写到文件的 `start` 偏移处，并累计共享进度。
/// 返回本片实际写入的字节数。
async fn write_range_stream(
    app: &Shared,
    response: &mut reqwest::Response,
    file: &Mutex<std::fs::File>,
    start: u64,
    progress: &std::sync::atomic::AtomicU64,
    total: u64,
    key: &str,
    throttle: &ProgressThrottle,
) -> Result<u64, String> {
    use std::io::{Seek, SeekFrom};
    let mut written = 0u64;
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|e| format!("读取分片数据失败：{e}"))?
    {
        {
            let mut guard = file.lock().unwrap();
            guard
                .seek(SeekFrom::Start(start + written))
                .map_err(|e| e.to_string())?;
            guard.write_all(&chunk).map_err(|e| e.to_string())?;
        }
        written += chunk.len() as u64;
        let done = progress.fetch_add(chunk.len() as u64, Ordering::Relaxed) + chunk.len() as u64;
        if throttle.ready() {
            emit_progress(app, key, done, Some(total), "downloading");
        }
    }
    Ok(written)
}

/// 下载结束（成功或失败）时发出通知事件；由界面事件泵决定是否弹出提示。
fn emit_download_finished(app: &Shared, key: &str, error: Option<String>) {
    let _ = app.emit(AppEvent::DownloadFinished { key: key.to_string(), error });
}
