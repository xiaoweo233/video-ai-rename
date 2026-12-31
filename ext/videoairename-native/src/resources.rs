//! Dependency probing and model/engine downloads with progress and validation.

use crate::config::{app_dir, unique_id};
use crate::dto::Settings;
use crate::jobs;
use crate::speech::{tinyasr, whisper};
use crate::tools::{find_ffmpeg, find_ffprobe, find_whisper_cli};
use flate2::read::GzDecoder;
use serde_json::{json, Value};
use std::fs;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

const USER_AGENT: &str = "videoAIrename/1.0 (+https://github.com/dkaraush/tinyasr)";

pub fn dependencies(settings: &Settings) -> Value {
    let ffmpeg = find_ffmpeg(settings);
    let ffprobe = find_ffprobe(settings);
    json!({
        "ffmpeg": ffmpeg.as_ref().map(|p| p.to_string_lossy().into_owned()),
        "ffprobe": ffprobe.as_ref().map(|p| p.to_string_lossy().into_owned()),
        "ready": ffmpeg.is_some() && ffprobe.is_some(),
    })
}

pub fn status(settings: &Settings) -> Value {
    json!({
        "dependencies": dependencies(settings),
        "tinyasr": tinyasr::status(settings),
        "whisper": whisper::status(settings),
        "paths": {
            "appDir": app_dir().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default(),
            "dataRoot": crate::config::data_root().to_string_lossy().into_owned(),
        },
    })
}

fn client() -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(20))
        .timeout(Duration::from_secs(7200))
        .user_agent(USER_AGENT)
        .build()
        .map_err(|e| format!("初始化下载客户端失败：{e}"))
}

fn download_stream(
    job_id: &str,
    urls: &[String],
    part: &Path,
    min_size: u64,
    max_size: u64,
    cancel: &AtomicBool,
) -> Result<u64, String> {
    let client = client()?;
    let mut errors = Vec::new();
    for url in urls {
        if cancel.load(Ordering::Relaxed) {
            return Err("已取消".into());
        }
        let _ = fs::remove_file(part);
        let mut response = match client.get(url).send() {
            Ok(r) if r.status().is_success() => r,
            Ok(r) => {
                errors.push(format!("{url}：HTTP {}", r.status()));
                continue;
            }
            Err(e) => {
                errors.push(format!("{url}：{e}"));
                continue;
            }
        };
        let total = response.content_length();
        if let Some(t) = total
            && t > max_size {
                errors.push(format!("{url}：文件体积 {t} 超出允许范围"));
                continue;
            }
        let mut file = match fs::File::create(part) {
            Ok(f) => f,
            Err(e) => return Err(format!("创建下载临时文件失败：{e}")),
        };
        let mut downloaded: u64 = 0;
        let mut buf = vec![0u8; 128 * 1024];
        let mut failed: Option<String> = None;
        loop {
            if cancel.load(Ordering::Relaxed) {
                drop(file);
                let _ = fs::remove_file(part);
                return Err("已取消".into());
            }
            match response.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    downloaded += n as u64;
                    if downloaded > max_size {
                        failed = Some(format!("下载超过最大允许体积（{max_size} 字节）"));
                        break;
                    }
                    if let Err(e) = file.write_all(&buf[..n]) {
                        failed = Some(format!("写入下载文件失败：{e}"));
                        break;
                    }
                    jobs::set_download(job_id, downloaded, total);
                }
                Err(e) => {
                    failed = Some(format!("下载中断：{e}"));
                    break;
                }
            }
        }
        let synced = file.flush().and_then(|_| file.sync_all());
        drop(file);
        if let Some(e) = failed {
            let _ = fs::remove_file(part);
            errors.push(format!("{url}：{e}"));
            continue;
        }
        if let Err(e) = synced {
            let _ = fs::remove_file(part);
            errors.push(format!("{url}：落盘校验失败：{e}"));
            continue;
        }
        if downloaded < min_size {
            let _ = fs::remove_file(part);
            errors.push(format!("{url}：文件过小（{downloaded} 字节）"));
            continue;
        }
        jobs::set_download(job_id, downloaded, Some(downloaded));
        return Ok(downloaded);
    }
    Err(format!("所有下载源均失败：{}", errors.join("；")))
}

#[allow(clippy::too_many_arguments)] // The explicit size bounds and validator are clearer at each call site.
fn download_gz_validate(
    job_id: &str,
    urls: &[String],
    dest: &Path,
    min_gz: u64,
    max_gz: u64,
    max_out: u64,
    validate: fn(&Path) -> bool,
    cancel: &AtomicBool,
) -> Result<(), String> {
    if validate(dest) {
        return Ok(());
    }
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("创建模型目录失败：{e}"))?;
    }
    let name = dest.file_name().and_then(|n| n.to_str()).unwrap_or("model");
    let gz_part = dest.with_file_name(format!(".{name}.{}.part", unique_id()));
    let out_part = dest.with_file_name(format!(".{name}.{}.out", unique_id()));
    let mut errors = Vec::new();
    for url in urls {
        jobs::set_stage(job_id, "下载模型文件", 0.0);
        match download_stream(job_id, std::slice::from_ref(url), &gz_part, min_gz, max_gz, cancel) {
            Ok(_) => {}
            Err(e) if e.contains("已取消") => {
                let _ = fs::remove_file(&gz_part);
                return Err(e);
            }
            Err(e) => {
                let _ = fs::remove_file(&gz_part);
                errors.push(e);
                continue;
            }
        }
        jobs::set_stage(job_id, "解压并校验模型", 96.0);
        let decompress = (|| -> Result<(), String> {
            let _ = fs::remove_file(&out_part);
            let file = fs::File::open(&gz_part).map_err(|e| format!("读取下载文件失败：{e}"))?;
            let decoder = GzDecoder::new(file);
            let mut limited = decoder.take(max_out + 1);
            let mut out = fs::File::create(&out_part).map_err(|e| format!("创建解压文件失败：{e}"))?;
            let written = std::io::copy(&mut limited, &mut out).map_err(|e| format!("解压失败：{e}"))?;
            out.sync_all().ok();
            if written > max_out {
                return Err("解压后的模型超过允许大小".into());
            }
            if !validate(&out_part) {
                return Err("模型文件校验失败（格式或体积不符）".into());
            }
            Ok(())
        })();
        let _ = fs::remove_file(&gz_part);
        if let Err(e) = decompress {
            let _ = fs::remove_file(&out_part);
            errors.push(format!("{url}：{e}"));
            continue;
        }
        if dest.exists() {
            let _ = fs::remove_file(dest);
        }
        if let Err(e) = fs::rename(&out_part, dest) {
            let _ = fs::remove_file(&out_part);
            return Err(format!("安装模型文件失败：{e}"));
        }
        jobs::set_stage(job_id, "模型已就绪", 100.0);
        return Ok(());
    }
    Err(format!("模型下载失败：{}", errors.join("；")))
}

fn download_plain(
    job_id: &str,
    urls: &[String],
    dest: &Path,
    min_size: u64,
    max_size: u64,
    validate: fn(&Path) -> bool,
    cancel: &AtomicBool,
) -> Result<(), String> {
    if validate(dest) {
        return Ok(());
    }
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("创建模型目录失败：{e}"))?;
    }
    let name = dest.file_name().and_then(|n| n.to_str()).unwrap_or("model");
    let part = dest.with_file_name(format!(".{name}.{}.part", unique_id()));
    jobs::set_stage(job_id, "下载模型文件", 0.0);
    download_stream(job_id, urls, &part, min_size, max_size, cancel)?;
    let len = fs::metadata(&part).map(|m| m.len()).unwrap_or(0);
    if len < min_size || len > max_size {
        let _ = fs::remove_file(&part);
        return Err(format!("模型体积异常（{len} 字节），已拒绝安装"));
    }
    jobs::set_stage(job_id, "校验模型文件", 96.0);
    if !validate(&part) {
        let _ = fs::remove_file(&part);
        return Err("模型文件校验失败，请重试或检查网络".into());
    }
    if dest.exists() {
        let _ = fs::remove_file(dest);
    }
    fs::rename(&part, dest).map_err(|e| {
        let _ = fs::remove_file(&part);
        format!("安装模型文件失败：{e}")
    })?;
    jobs::set_stage(job_id, "模型已就绪", 100.0);
    Ok(())
}

fn extract_zip_checked(zip_path: &Path, dest: &Path) -> Result<(), String> {
    fs::create_dir_all(dest).map_err(|e| format!("创建解压目录失败：{e}"))?;
    let file = fs::File::open(zip_path).map_err(|e| format!("打开压缩包失败：{e}"))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|e| format!("压缩包格式无效：{e}"))?;
    if archive.len() > 20_000 {
        return Err("压缩包条目过多".into());
    }
    let mut total: u64 = 0;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| format!("读取压缩包失败：{e}"))?;
        let Some(rel) = entry.enclosed_name() else {
            return Err("压缩包包含不安全的路径".into());
        };
        let out_path = dest.join(rel);
        if entry.is_dir() {
            fs::create_dir_all(&out_path).map_err(|e| format!("创建解压目录失败：{e}"))?;
            continue;
        }
        total = total.saturating_add(entry.size());
        if total > 3_000_000_000 {
            return Err("压缩包解压后体积过大".into());
        }
        if let Some(parent) = out_path.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("创建解压目录失败：{e}"))?;
        }
        let mut out = fs::File::create(&out_path).map_err(|e| format!("写入解压文件失败：{e}"))?;
        std::io::copy(&mut entry, &mut out).map_err(|e| format!("解压失败：{e}"))?;
    }
    Ok(())
}

fn download_whisper_engine(job_id: &str, cancel: &AtomicBool) -> Result<(), String> {
    if !cfg!(windows) {
        return Err("Whisper 引擎自动下载目前仅支持 Windows；其他系统请手动安装 whisper-cli 并在设置中指定路径".into());
    }
    let dir = whisper::whisper_dir()?;
    if find_whisper_cli(&dir).is_some() {
        return Ok(());
    }
    let official = format!(
        "https://github.com/ggml-org/whisper.cpp/releases/download/{}/{}",
        whisper::WHISPER_ENGINE_TAG,
        whisper::WHISPER_ENGINE_FILE
    );
    let urls = vec![
        format!("https://ghfast.top/{official}"),
        format!("https://ghproxy.net/{official}"),
        format!("https://gh-proxy.com/{official}"),
        format!("https://gh.llkk.cc/{official}"),
        official,
    ];
    if let Some(parent) = dir.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("创建引擎目录失败：{e}"))?;
    }
    let part = app_dir()?.join(format!(".whisper-engine-{}.zip.part", unique_id()));
    jobs::set_stage(job_id, "下载 Whisper 引擎（约 700 MB）", 0.0);
    if let Err(e) = download_stream(job_id, &urls, &part, whisper::WHISPER_ENGINE_MIN, whisper::WHISPER_ENGINE_MAX, cancel) {
        let _ = fs::remove_file(&part);
        return Err(e);
    }
    jobs::set_stage(job_id, "解压 Whisper 引擎", 90.0);
    let temp_dir = app_dir()?.join("engine").join(format!("whisper-extract-{}", unique_id()));
    if let Err(e) = extract_zip_checked(&part, &temp_dir) {
        let _ = fs::remove_file(&part);
        let _ = fs::remove_dir_all(&temp_dir);
        return Err(e);
    }
    let _ = fs::remove_file(&part);
    if find_whisper_cli(&temp_dir).is_none() {
        let _ = fs::remove_dir_all(&temp_dir);
        return Err("压缩包中未找到 whisper-cli 可执行文件".into());
    }
    let backup = dir.with_file_name(format!("whisper-old-{}", unique_id()));
    let had_old = dir.exists();
    if had_old {
        fs::rename(&dir, &backup).map_err(|e| format!("替换旧 Whisper 引擎失败：{e}"))?;
    }
    if let Err(e) = fs::rename(&temp_dir, &dir) {
        if had_old {
            let _ = fs::rename(&backup, &dir);
        }
        let _ = fs::remove_dir_all(&temp_dir);
        return Err(format!("安装 Whisper 引擎失败：{e}"));
    }
    if had_old {
        let _ = fs::remove_dir_all(&backup);
    }
    jobs::set_stage(job_id, "Whisper 引擎已就绪", 100.0);
    Ok(())
}

fn whisper_model_validator(path: &Path) -> bool {
    // Used only with the standard name; size checked separately by caller ranges.
    path.is_file() && fs::metadata(path).map(|m| m.len() > 60_000_000).unwrap_or(false)
}

fn download_whisper_model(job_id: &str, model: &str, cancel: &AtomicBool) -> Result<(), String> {
    let (lo, hi) = whisper::whisper_model_size(model)
        .ok_or("不支持的 Whisper 模型；可选 tiny/base/small/large-v3/large-v3-turbo")?;
    let dest = whisper::whisper_model_path(model)?;
    if whisper::valid_whisper_model(&dest, model) {
        return Ok(());
    }
    let file = format!("ggml-{model}.bin");
    let urls = vec![
        format!("https://modelscope.cn/api/v1/models/cjc1887415157/whisper.cpp/repo?Revision=master&FilePath={file}"),
        format!("https://hf-mirror.com/ggerganov/whisper.cpp/resolve/main/{file}"),
        format!("https://huggingface.co/ggerganov/whisper.cpp/resolve/main/{file}"),
    ];
    download_plain(job_id, &urls, &dest, lo, hi, whisper_model_validator, cancel)
}

fn download_whisper_vad(job_id: &str, cancel: &AtomicBool) -> Result<(), String> {
    let dest = whisper::whisper_vad_model_path()?;
    if whisper::valid_whisper_vad(&dest) {
        return Ok(());
    }
    let urls = vec![
        format!("https://hf-mirror.com/{}", whisper::WHISPER_VAD_REL),
        format!("https://huggingface.co/{}", whisper::WHISPER_VAD_REL),
    ];
    download_plain(
        job_id,
        &urls,
        &dest,
        whisper::WHISPER_VAD_MIN,
        whisper::WHISPER_VAD_MAX,
        whisper::valid_whisper_vad,
        cancel,
    )
}

fn run_download(job_id: &str, kind: &str, pack: &str, model: &str, cancel: &AtomicBool) -> Result<(), String> {
    match kind {
        "tinyasr-pack" => {
            let pack = pack.trim();
            let dest = tinyasr::pack_path(pack)?;
            let url = tinyasr::pack_url(pack);
            download_gz_validate(job_id, &[url], &dest, 25_000_000, 60_000_000, 260_000_000, tinyasr::valid_pack_file, cancel)
        }
        "tinyasr-vad" => {
            let dest = tinyasr::vad_path()?;
            download_gz_validate(job_id, &[tinyasr::vad_url()], &dest, 1_500_000, 3_000_000, 8_000_000, tinyasr::valid_vad_file, cancel)
        }
        "tinyasr-lid" => {
            let dest = tinyasr::lid_path()?;
            download_gz_validate(job_id, &[tinyasr::lid_url()], &dest, 3_000_000, 5_000_000, 12_000_000, tinyasr::valid_lid_file, cancel)
        }
        "whisper-engine" => download_whisper_engine(job_id, cancel),
        "whisper-model" => download_whisper_model(job_id, model, cancel),
        "whisper-vad" => download_whisper_vad(job_id, cancel),
        _ => Err("未知的下载类型".into()),
    }
}

/// Starts a background download and returns its job id immediately.
pub fn start_download(kind: &str, pack: &str, model: &str) -> Result<Value, String> {
    let (job_id, flag) = jobs::create(&format!("download:{kind}"));
    let kind = kind.to_string();
    let pack = pack.to_string();
    let model = model.to_string();
    let id = job_id.clone();
    std::thread::spawn(move || {
        let result = run_download(&id, &kind, &pack, &model, &flag);
        jobs::finish(&id, result.err());
    });
    Ok(json!({ "jobId": job_id }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    fn serve_once(status: &'static str, body: Vec<u8>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buf = [0u8; 4096];
                let _ = stream.read(&mut buf);
                let header = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(header.as_bytes());
                let _ = stream.write_all(&body);
                let _ = stream.flush();
            }
        });
        format!("http://{addr}/file.bin")
    }

    #[test]
    fn download_stream_writes_and_syncs_on_this_platform() {
        let payload = vec![b'x'; 200_000];
        let url = serve_once("200 OK", payload.clone());
        let dir = tempfile::tempdir().unwrap();
        let part = dir.path().join("test.part");
        let (job, flag) = crate::jobs::create("test-download");
        assert!(!flag.load(Ordering::Relaxed));
        let written = download_stream(&job, &[url], &part, 100_000, 300_000, &flag).unwrap();
        assert_eq!(written, payload.len() as u64);
        assert_eq!(fs::read(&part).unwrap(), payload);
        assert!(jobs::snapshot(&job).unwrap()["done"] == false);
    }

    #[test]
    fn download_gz_validate_installs_only_valid_files() {
        let plain = b"TZF7-test-model-payload-0123456789".repeat(100);
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        encoder.write_all(&plain).unwrap();
        let gz = encoder.finish().unwrap();
        let url = serve_once("200 OK", gz);
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("model.tzf");
        let (job, flag) = crate::jobs::create("test-gz");
        download_gz_validate(
            &job,
            &[url],
            &dest,
            10,
            10_000,
            10_000,
            |path| fs::read(path).map(|b| b.starts_with(b"TZF") && b.len() > 1000).unwrap_or(false),
            &flag,
        )
        .unwrap();
        assert_eq!(fs::read(&dest).unwrap(), plain);
        let leftovers: Vec<_> = fs::read_dir(dir.path()).unwrap().flatten().map(|e| e.file_name()).collect();
        assert_eq!(leftovers.len(), 1, "only the installed file should remain: {leftovers:?}");
    }

    #[test]
    fn download_stream_reports_http_errors() {
        let url = serve_once("404 Not Found", b"missing".to_vec());
        let dir = tempfile::tempdir().unwrap();
        let part = dir.path().join("missing.part");
        let (job, flag) = crate::jobs::create("test-404");
        let err = download_stream(&job, &[url], &part, 1, 1000, &flag).unwrap_err();
        assert!(err.contains("HTTP 404"));
        assert!(!part.exists());
    }
}