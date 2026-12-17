//! 统一的分片下载器：并发探测镜像、按吞吐排序、分片并行、失败重试与换源。
//!
//! 只依赖 `Shared` 上报进度事件，不涉及界面；各下载入口（Whisper 引擎/模型、
//! Silero VAD、SenseVoice 模型/引擎）只保留各自的源列表与安装校验。

use std::io::{Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use reqwest::header::{CONTENT_RANGE, RANGE};
use tokio::sync::mpsc;

use super::dependencies::{ProgressThrottle, emit_progress};
use crate::state::Shared;

/// 分片大小：4 MiB 足够小，慢连接不会长期占住一个分片，也足够大以摊薄请求开销。
pub(crate) const DEFAULT_CHUNK: u64 = 4 * 1024 * 1024;
/// 并行分片数上限。
pub(crate) const DEFAULT_WORKERS: usize = 16;
/// 探测时每个源最多读取的样本字节数。
const PROBE_BYTES: u64 = 256 * 1024;
/// 单个源探测的总时限。
const PROBE_TIMEOUT: Duration = Duration::from_secs(12);
/// 第一个健康源出现后再等多久，让其他源也有机会参与排序。
const PROBE_GRACE: Duration = Duration::from_millis(1500);
/// 连接建立超时。
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
/// 读取数据时允许的最长无数据间隔，超时即重连。
const IDLE_TIMEOUT: Duration = Duration::from_secs(20);
/// 单个分片的最大尝试次数（含首次）。
const MAX_ATTEMPTS: usize = 4;
/// 首次重试前的退避，之后按 2 倍递增。
const RETRY_BACKOFF: Duration = Duration::from_millis(250);

#[derive(Clone)]
pub(crate) struct Tuning {
    pub chunk: u64,
    pub workers: usize,
    pub probe_bytes: u64,
    pub probe_timeout: Duration,
    pub probe_grace: Duration,
    pub idle_timeout: Duration,
    pub max_attempts: usize,
    pub retry_backoff: Duration,
}

impl Default for Tuning {
    fn default() -> Self {
        Self {
            chunk: DEFAULT_CHUNK,
            workers: DEFAULT_WORKERS,
            probe_bytes: PROBE_BYTES,
            probe_timeout: PROBE_TIMEOUT,
            probe_grace: PROBE_GRACE,
            idle_timeout: IDLE_TIMEOUT,
            max_attempts: MAX_ATTEMPTS,
            retry_backoff: RETRY_BACKOFF,
        }
    }
}

/// 通过一个候选源探测得到的信息。
#[derive(Clone, Debug)]
struct Probe {
    url: String,
    final_url: String,
    total: u64,
    ranged: bool,
    speed_bps: f64,
}

/// 解析 `Content-Range: bytes start-end/total`；格式不合法时返回 None。
pub(crate) fn parse_content_range(value: &str) -> Option<(u64, u64, u64)> {
    let rest = value.trim().strip_prefix("bytes ")?;
    let (range, total) = rest.split_once('/')?;
    let total: u64 = total.trim().parse().ok()?;
    let (start, end) = range.split_once('-')?;
    let start: u64 = start.trim().parse().ok()?;
    let end: u64 = end.trim().parse().ok()?;
    (start <= end && end < total && total > 0).then_some((start, end, total))
}

fn response_total(response: &reqwest::Response) -> Option<u64> {
    if let Some(value) = response.headers().get(CONTENT_RANGE).and_then(|v| v.to_str().ok()) {
        if let Some((_, _, total)) = parse_content_range(value) {
            return Some(total);
        }
    }
    response.content_length()
}

fn build_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .connect_timeout(CONNECT_TIMEOUT)
        .user_agent(concat!("video-ai-rename/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| format!("创建下载客户端失败：{e}"))
}

/// 探测一个源：必须在时限内返回 206（或可读的 200）、给出合法总大小并实际读到样本。
async fn probe_source(
    client: reqwest::Client,
    url: String,
    tuning: Tuning,
    min: u64,
    max: u64,
) -> Result<Probe, String> {
    let host = url.split('/').nth(2).unwrap_or(url.as_str()).to_owned();
    let started = Instant::now();
    let work = async {
        let mut response = client
            .get(&url)
            .header(RANGE, format!("bytes=0-{}", tuning.probe_bytes.saturating_sub(1)))
            .send()
            .await
            .map_err(|e| format!("{host}：{e}"))?;
        let status = response.status();
        let ranged = status.as_u16() == 206;
        if !ranged && !status.is_success() {
            return Err(format!("{host}：HTTP {status}"));
        }
        let total = response_total(&response).ok_or_else(|| format!("{host}：无法获取文件大小"))?;
        if total < min || total > max {
            return Err(format!("{host}：体积 {total} 不在允许范围 {min}..{max}"));
        }
        if ranged {
            let header = response
                .headers()
                .get(CONTENT_RANGE)
                .and_then(|v| v.to_str().ok())
                .ok_or_else(|| format!("{host}：缺少 Content-Range"))?;
            let Some((start, _, range_total)) = parse_content_range(header) else {
                return Err(format!("{host}：Content-Range 不合法"));
            };
            if start != 0 || range_total != total {
                return Err(format!("{host}：分片范围与总大小不一致"));
            }
        }
        let want = tuning.probe_bytes.min(total);
        let mut read = 0u64;
        while read < want {
            match tokio::time::timeout(tuning.idle_timeout, response.chunk()).await {
                Err(_) => return Err(format!("{host}：读取探测数据超时")),
                Ok(Err(e)) => return Err(format!("{host}：{e}")),
                Ok(Ok(Some(bytes))) => read += bytes.len() as u64,
                Ok(Ok(None)) => break,
            }
        }
        if read < want {
            return Err(format!("{host}：探测数据不完整（{read}/{want}）"));
        }
        let elapsed = started.elapsed().as_secs_f64().max(0.001);
        let final_url = response.url().to_string();
        Ok(Probe { url: url.clone(), final_url, total, ranged, speed_bps: read as f64 / elapsed })
    };
    match tokio::time::timeout(tuning.probe_timeout, work).await {
        Ok(result) => result,
        Err(_) => Err(format!("{host}：探测超时")),
    }
}

/// 并发探测全部候选源；拿到第一个健康源后再给其余源一个短暂的宽限期。
async fn rank_sources(
    client: &reqwest::Client,
    urls: &[String],
    tuning: &Tuning,
    min: u64,
    max: u64,
) -> Result<Vec<Probe>, String> {
    let (tx, mut rx) = mpsc::unbounded_channel::<Result<Probe, String>>();
    let mut handles = Vec::new();
    for url in urls {
        let client = client.clone();
        let url = url.clone();
        let tuning = tuning.clone();
        let tx = tx.clone();
        handles.push(tokio::spawn(async move {
            let _ = tx.send(probe_source(client, url, tuning, min, max).await);
        }));
    }
    drop(tx);
    let mut probes = Vec::new();
    let mut errors = Vec::new();
    let mut pending = urls.len();
    let grace = tokio::time::sleep(tuning.probe_grace);
    tokio::pin!(grace);
    let mut grace_started = false;
    while pending > 0 {
        let next = if grace_started {
            tokio::select! {
                biased;
                msg = rx.recv() => msg,
                _ = &mut grace => break,
            }
        } else {
            rx.recv().await
        };
        match next {
            Some(Ok(probe)) => {
                probes.push(probe);
                if !grace_started {
                    grace_started = true;
                    grace.as_mut().reset(tokio::time::Instant::now() + tuning.probe_grace);
                }
            }
            Some(Err(error)) => errors.push(error),
            None => break,
        }
        pending -= 1;
    }
    for handle in &handles {
        handle.abort();
    }
    for handle in handles {
        let _ = handle.await;
    }
    if probes.is_empty() {
        return Err(format!("所有下载源均不可用：{}", errors.join("；")));
    }
    probes.sort_by(|a, b| b.speed_bps.total_cmp(&a.speed_bps));
    Ok(probes)
}

/// 下载到 `target`（调用方保证是全新的临时文件），成功返回最终字节数。
/// 结束时校验大小；给了 `magic` 时还校验文件头。失败时由调用方删除临时文件。
pub(crate) async fn download_file(
    app: &Shared,
    urls: &[String],
    target: &Path,
    min: u64,
    max: u64,
    key: &str,
    magic: Option<&[u8]>,
) -> Result<u64, String> {
    download_file_with(app, urls, target, min, max, key, magic, Tuning::default()).await
}

#[allow(clippy::too_many_arguments)]
pub(crate) async fn download_file_with(
    app: &Shared,
    urls: &[String],
    target: &Path,
    min: u64,
    max: u64,
    key: &str,
    magic: Option<&[u8]>,
    tuning: Tuning,
) -> Result<u64, String> {
    if urls.is_empty() {
        return Err("没有可用的下载源".into());
    }
    let client = build_client()?;
    let probes = rank_sources(&client, urls, &tuning, min, max).await?;
    let ranged: Vec<Probe> = probes.iter().filter(|p| p.ranged).cloned().collect();
    let total = probes[0].total;
    let size = if ranged.is_empty() {
        stream_download(app, &client, &probes[0], target, total, key, &tuning).await?
    } else {
        chunked_download(app, &client, &ranged, target, total, key, &tuning).await?
    };
    if size != total {
        return Err(format!("文件大小不符：期望 {total}，实际 {size}"));
    }
    if let Some(magic) = magic {
        if !check_magic(target, magic) {
            return Err("下载内容文件头校验失败，已拒绝安装".into());
        }
    }
    Ok(size)
}

fn check_magic(target: &Path, magic: &[u8]) -> bool {
    use std::io::Read as _;
    let Ok(mut file) = std::fs::File::open(target) else {
        return false;
    };
    let mut buf = vec![0u8; magic.len()];
    file.read_exact(&mut buf).is_ok() && buf == magic
}

/// 分片并行下载：所有 worker 从共享的原子取号队列里领取下一个分片，
/// 慢分片不再拖住其他 worker；连续失败的分片会换到下一个候选源重试。
async fn chunked_download(
    app: &Shared,
    client: &reqwest::Client,
    sources: &[Probe],
    target: &Path,
    total: u64,
    key: &str,
    tuning: &Tuning,
) -> Result<u64, String> {
    let chunk = tuning.chunk.max(1);
    let file = std::fs::OpenOptions::new()
        .create_new(true)
        .read(true)
        .write(true)
        .open(target)
        .map_err(|e| format!("创建下载文件失败：{e}"))?;
    file.set_len(total).map_err(|e| e.to_string())?;
    drop(file);
    let n_chunks = total.div_ceil(chunk);
    let workers = (tuning.workers.max(1) as u64).min(n_chunks) as usize;
    let next = Arc::new(AtomicU64::new(0));
    let progress = Arc::new(AtomicU64::new(0));
    let source_idx = Arc::new(AtomicUsize::new(0));
    let throttle = Arc::new(ProgressThrottle::new());
    let last_error: Arc<std::sync::Mutex<String>> =
        Arc::new(std::sync::Mutex::new(String::new()));
    let mut tasks = Vec::new();
    for _ in 0..workers {
        let client = client.clone();
        let sources = sources.to_vec();
        let target = target.to_path_buf();
        let next = next.clone();
        let progress = progress.clone();
        let source_idx = source_idx.clone();
        let throttle = throttle.clone();
        let last_error = last_error.clone();
        let app = app.clone();
        let key = key.to_string();
        let tuning = tuning.clone();
        tasks.push(tokio::spawn(async move {
            let mut file = std::fs::OpenOptions::new()
                .read(true)
                .write(true)
                .open(&target)
                .map_err(|e| format!("打开下载文件失败：{e}"))?;
            loop {
                let index = next.fetch_add(1, Ordering::Relaxed);
                if index >= n_chunks {
                    return Ok::<(), String>(());
                }
                let start = index * chunk;
                let end = (start + chunk - 1).min(total - 1);
                let mut attempt = 0usize;
                loop {
                    let si = source_idx.load(Ordering::Relaxed);
                    let Some(source) = sources.get(si) else {
                        let reason = last_error.lock().map(|g| g.clone()).unwrap_or_default();
                        return Err(if reason.is_empty() {
                            "所有下载源均已失败".to_string()
                        } else {
                            format!("所有下载源均已失败：{reason}")
                        });
                    };
                    match fetch_chunk(
                        &app, &client, &source.final_url, start, end, total, &mut file, &progress,
                        &key, &throttle, tuning.idle_timeout,
                    )
                    .await
                    {
                        Ok(()) => break,
                        Err(error) => {
                            attempt += 1;
                            if let Ok(mut slot) = last_error.lock() {
                                *slot = format!("{}：{error}", source.url.split('/').nth(2).unwrap_or("源"));
                            }
                            if attempt >= tuning.max_attempts {
                                return Err(format!(
                                    "分片 {index} 重试 {} 次后仍失败：{error}",
                                    tuning.max_attempts
                                ));
                            }
                            // 第二次失败起换下一个候选源，避免在一个坏源上耗尽重试。
                            if attempt >= 2 {
                                let _ = source_idx.compare_exchange(
                                    si, si + 1, Ordering::Relaxed, Ordering::Relaxed,
                                );
                            }
                            let delay = tuning.retry_backoff * 2u32.saturating_pow((attempt - 1) as u32);
                            tokio::time::sleep(delay).await;
                        }
                    }
                }
            }
        }));
    }
    let mut failure: Option<String> = None;
    for task in tasks {
        match task.await {
            Ok(Ok(())) => {}
            Ok(Err(error)) => {
                if failure.is_none() {
                    failure = Some(error);
                }
            }
            Err(error) => {
                if failure.is_none() {
                    failure = Some(format!("下载任务异常：{error}"));
                }
            }
        }
    }
    if let Some(error) = failure {
        return Err(error);
    }
    let done = progress.load(Ordering::Relaxed);
    let file = std::fs::OpenOptions::new()
        .write(true)
        .open(target)
        .map_err(|e| e.to_string())?;
    file.sync_all().map_err(|e| e.to_string())?;
    let size = file.metadata().map_err(|e| e.to_string())?.len();
    drop(file);
    if size != total || done != total {
        return Err(format!("文件大小不符：期望 {total}，实际 {size}（已写入 {done}）"));
    }
    emit_progress(app, key, total, Some(total), "downloading");
    Ok(size)
}

/// 下载一个闭区间分片并写入文件的对应偏移。失败时回滚本次已计入的进度。
#[allow(clippy::too_many_arguments)]
async fn fetch_chunk(
    app: &Shared,
    client: &reqwest::Client,
    url: &str,
    start: u64,
    end: u64,
    total: u64,
    file: &mut std::fs::File,
    progress: &AtomicU64,
    key: &str,
    throttle: &ProgressThrottle,
    idle: Duration,
) -> Result<(), String> {
    let expected = end - start + 1;
    let mut response = client
        .get(url)
        .header(RANGE, format!("bytes={start}-{end}"))
        .send()
        .await
        .map_err(|e| format!("分片请求失败：{e}"))?;
    let status = response.status();
    if status.as_u16() != 206 {
        return Err(format!("分片返回 HTTP {status}"));
    }
    let header = response
        .headers()
        .get(CONTENT_RANGE)
        .and_then(|v| v.to_str().ok())
        .ok_or_else(|| "分片缺少 Content-Range".to_string())?;
    let Some((got_start, got_end, got_total)) = parse_content_range(header) else {
        return Err(format!("Content-Range 不合法：{header}"));
    };
    if got_start != start || got_end != end || got_total != total {
        return Err(format!(
            "分片范围不符：期望 {start}-{end}/{total}，实际 {header}"
        ));
    }
    let mut written = 0u64;
    let outcome = loop {
        match tokio::time::timeout(idle, response.chunk()).await {
            Err(_) => break Err("读取分片超时".to_string()),
            Ok(Err(error)) => break Err(format!("读取分片失败：{error}")),
            Ok(Ok(None)) => break Ok(()),
            Ok(Ok(Some(bytes))) => {
                if written + bytes.len() as u64 > expected {
                    break Err(format!("分片返回了超出范围的 {expected} 字节数据"));
                }
                if let Err(error) = file
                    .seek(SeekFrom::Start(start + written))
                    .and_then(|_| file.write_all(&bytes))
                {
                    break Err(format!("写入分片失败：{error}"));
                }
                written += bytes.len() as u64;
                progress.fetch_add(bytes.len() as u64, Ordering::Relaxed);
                if throttle.ready() {
                    emit_progress(app, key, progress.load(Ordering::Relaxed), Some(total), "downloading");
                }
            }
        }
    };
    let result = match outcome {
        Ok(()) if written == expected => Ok(()),
        Ok(()) => Err(format!("分片长度不符：期望 {expected}，实际 {written}")),
        Err(error) => Err(error),
    };
    if result.is_err() {
        progress.fetch_sub(written, Ordering::Relaxed);
    }
    result
}

/// 源不支持 Range 时的单流回退：选探测最快的健康源顺序读取。
async fn stream_download(
    app: &Shared,
    client: &reqwest::Client,
    source: &Probe,
    target: &Path,
    total: u64,
    key: &str,
    tuning: &Tuning,
) -> Result<u64, String> {
    let mut response = client
        .get(&source.url)
        .send()
        .await
        .map_err(|e| format!("打开下载流失败：{e}"))?;
    if !response.status().is_success() {
        return Err(format!("HTTP {}", response.status()));
    }
    let mut file = std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(target)
        .map_err(|e| format!("创建下载文件失败：{e}"))?;
    let mut written = 0u64;
    let throttle = ProgressThrottle::new();
    loop {
        match tokio::time::timeout(tuning.idle_timeout, response.chunk()).await {
            Err(_) => return Err("下载中断：长时间没有收到数据".into()),
            Ok(Err(error)) => return Err(format!("下载中断：{error}")),
            Ok(Ok(None)) => break,
            Ok(Ok(Some(bytes))) => {
                written += bytes.len() as u64;
                if written > total || written > 1_000_000_000_000 {
                    return Err("下载内容超过预期大小".into());
                }
                file.write_all(&bytes).map_err(|e| format!("写入失败：{e}"))?;
                if throttle.ready() {
                    emit_progress(app, key, written, Some(total), "downloading");
                }
            }
        }
    }
    file.sync_all().map_err(|e| e.to_string())?;
    drop(file);
    if written != total {
        return Err(format!("文件大小不符：期望 {total}，实际 {written}"));
    }
    emit_progress(app, key, written, Some(total), "downloading");
    Ok(written)
}

// ───────────────────────── 本地回环测试 ─────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read};
    use std::net::{SocketAddr, TcpListener, TcpStream};
    use std::sync::atomic::AtomicBool;
    use std::sync::Mutex;

    type Behavior = dyn Fn(&Range) -> Reply + Send + Sync;

    #[derive(Clone, Copy, Debug)]
    struct Range {
        start: u64,
        end: u64,
    }

    #[derive(Clone)]
    enum Reply {
        /// 正常返回 206 与所请求的范围（越界时截断）。
        Range,
        /// 忽略 Range，返回完整 200。
        Full,
        /// 返回指定状态码与空正文。
        Status(u16),
        /// 声明完整长度，但只发送前 N 字节后断开。
        Truncated(usize),
        /// 返回 206 但 Content-Range 的起点故意偏移。
        BadRange,
    }

    struct TestServer {
        addr: SocketAddr,
        stop: Arc<AtomicBool>,
        thread: Option<std::thread::JoinHandle<()>>,
    }

    impl TestServer {
        fn url(&self, path: &str) -> String {
            format!("http://{}{path}", self.addr)
        }

        fn start(data: Vec<u8>, behavior: impl Fn(&Range) -> Reply + Send + Sync + 'static) -> Self {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            listener.set_nonblocking(true).unwrap();
            let addr = listener.local_addr().unwrap();
            let stop = Arc::new(AtomicBool::new(false));
            let data = Arc::new(data);
            let behavior: Arc<Behavior> = Arc::new(behavior);
            let stop_flag = stop.clone();
            let thread = std::thread::spawn(move || {
                while !stop_flag.load(Ordering::Relaxed) {
                    match listener.accept() {
                        Ok((stream, _)) => {
                            let data = data.clone();
                            let behavior = behavior.clone();
                            std::thread::spawn(move || serve(stream, &data, &*behavior));
                        }
                        Err(_) => std::thread::sleep(Duration::from_millis(2)),
                    }
                }
            });
            Self { addr, stop, thread: Some(thread) }
        }
    }

    impl Drop for TestServer {
        fn drop(&mut self) {
            self.stop.store(true, Ordering::Relaxed);
            if let Some(thread) = self.thread.take() {
                let _ = thread.join();
            }
        }
    }

    fn serve(mut stream: TcpStream, data: &[u8], behavior: &Behavior) {
        stream.set_read_timeout(Some(Duration::from_secs(5))).ok();
        let mut reader = BufReader::new(stream.try_clone().unwrap());
        let mut first = String::new();
        if reader.read_line(&mut first).unwrap_or(0) == 0 {
            return;
        }
        let mut range: Option<Range> = None;
        loop {
            let mut line = String::new();
            if reader.read_line(&mut line).unwrap_or(0) == 0 {
                break;
            }
            if line == "\r\n" || line == "\n" {
                break;
            }
            if let Some(rest) = line.to_ascii_lowercase().strip_prefix("range:") {
                let rest = rest.trim().trim_start_matches("bytes=");
                if let Some((s, e)) = rest.split_once('-') {
                    if let (Ok(s), Ok(e)) = (s.trim().parse::<u64>(), e.trim().parse::<u64>()) {
                        range = Some(Range { start: s, end: e });
                    }
                }
            }
        }
        let asked = range.unwrap_or(Range { start: 0, end: data.len() as u64 - 1 });
        let reply = behavior(&asked);
        let total = data.len() as u64;
        match reply {
            Reply::Status(code) => {
                let head = format!(
                    "HTTP/1.1 {code} ERR\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                );
                let _ = stream.write_all(head.as_bytes());
            }
            Reply::Full => {
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {total}\r\nAccept-Ranges: none\r\nConnection: close\r\n\r\n"
                );
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(data);
            }
            Reply::Truncated(n) => {
                let start = asked.start.min(total - 1);
                let end = asked.end.min(total - 1);
                let head = format!(
                    "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {start}-{end}/{total}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    end - start + 1
                );
                let _ = stream.write_all(head.as_bytes());
                let take = n.min((end - start + 1) as usize);
                let _ = stream.write_all(&data[start as usize..start as usize + take]);
            }
            Reply::BadRange => {
                let start = asked.start.min(total - 1);
                let end = asked.end.min(total - 1);
                let head = format!(
                    "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {}-{}/{total}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    start + 1,
                    end + 1,
                    end - start + 1
                );
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(&data[start as usize..=end as usize]);
            }
            Reply::Range => {
                let start = asked.start.min(total - 1);
                let end = asked.end.min(total - 1);
                let head = format!(
                    "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {start}-{end}/{total}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    end - start + 1
                );
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(&data[start as usize..=end as usize]);
            }
        }
        let _ = stream.flush();
    }

    fn fake_backend() -> Shared {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap();
        let dir = std::env::temp_dir().join(format!("vair-download-test-{}", std::process::id()));
        crate::state::Backend::new(dir.join("settings.json"), crate::types::Settings::default(), runtime)
    }

    fn temp_target(tag: &str) -> std::path::PathBuf {
        let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join("vair-download-test")
            .join(format!("{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("out.part")
    }

    fn fast_tuning() -> Tuning {
        Tuning {
            chunk: 64 * 1024,
            workers: 4,
            probe_bytes: 8 * 1024,
            probe_timeout: Duration::from_secs(3),
            probe_grace: Duration::from_millis(80),
            idle_timeout: Duration::from_millis(500),
            max_attempts: 4,
            retry_backoff: Duration::from_millis(20),
        }
    }

    fn pattern(len: usize) -> Vec<u8> {
        (0..len).map(|i| (i % 251) as u8).collect()
    }

    #[test]
    fn parses_content_range_strictly() {
        assert_eq!(parse_content_range("bytes 0-99/1000"), Some((0, 99, 1000)));
        assert_eq!(parse_content_range("bytes 10-9/100"), None);
        assert_eq!(parse_content_range("bytes 0-100/100"), None);
        assert_eq!(parse_content_range("items 0-1/2"), None);
        assert_eq!(parse_content_range("bytes */100"), None);
    }

    #[test]
    fn multipart_download_matches_source_bytes() {
        let app = fake_backend();
        // 故意不是分片大小（64 KiB）的整数倍，且分片数多于 worker 数。
        let data = pattern(64 * 1024 * 10 + 1234);
        let server = TestServer::start(data.clone(), |_| Reply::Range);
        let target = temp_target("multipart");
        let urls = vec![server.url("/model.bin")];
        let size = app
            .runtime
            .block_on(download_file_with(&app, &urls, &target, 1, u64::MAX, "whisper-small", None, fast_tuning()))
            .unwrap();
        assert_eq!(size as usize, data.len());
        assert_eq!(std::fs::read(&target).unwrap(), data);
    }

    #[test]
    fn retries_a_chunk_that_fails_once() {
        let app = fake_backend();
        let data = pattern(64 * 1024 * 6 + 99);
        let seen: Mutex<std::collections::HashSet<u64>> = Mutex::new(std::collections::HashSet::new());
        let seen = Arc::new(seen);
        let seen_in_server = seen.clone();
        let server = TestServer::start(data.clone(), move |range| {
            // 探测请求（起点 0，8 KiB）放行；分片 2 第一次请求返回 500。
            if range.start == 64 * 1024 * 2 && range.end == 64 * 1024 * 3 - 1 {
                if seen_in_server.lock().unwrap().insert(range.start) {
                    return Reply::Status(500);
                }
            }
            Reply::Range
        });
        let target = temp_target("retry");
        let urls = vec![server.url("/model.bin")];
        let size = app
            .runtime
            .block_on(download_file_with(&app, &urls, &target, 1, u64::MAX, "whisper-small", None, fast_tuning()))
            .unwrap();
        assert_eq!(size as usize, data.len());
        assert_eq!(std::fs::read(&target).unwrap(), data);
    }

    #[test]
    fn fails_over_to_second_source() {
        let app = fake_backend();
        let data = pattern(64 * 1024 * 7 + 5);
        // 第一个源只有探测与第一个分片可用，之后全部 500。
        let bad = TestServer::start(data.clone(), |range| {
            if range.end < 64 * 1024 || range.end == 8 * 1024 - 1 {
                Reply::Range
            } else {
                Reply::Status(500)
            }
        });
        let good = TestServer::start(data.clone(), |_| Reply::Range);
        let target = temp_target("failover");
        let urls = vec![bad.url("/model.bin"), good.url("/model.bin")];
        let size = app
            .runtime
            .block_on(download_file_with(&app, &urls, &target, 1, u64::MAX, "whisper-small", None, fast_tuning()))
            .unwrap();
        assert_eq!(size as usize, data.len());
        assert_eq!(std::fs::read(&target).unwrap(), data);
    }

    #[test]
    fn falls_back_to_single_stream_when_range_is_ignored() {
        let app = fake_backend();
        let data = pattern(300 * 1024 + 17);
        let server = TestServer::start(data.clone(), |_| Reply::Full);
        let target = temp_target("single-stream");
        let urls = vec![server.url("/model.bin")];
        let size = app
            .runtime
            .block_on(download_file_with(&app, &urls, &target, 1, u64::MAX, "whisper-small", None, fast_tuning()))
            .unwrap();
        assert_eq!(size as usize, data.len());
        assert_eq!(std::fs::read(&target).unwrap(), data);
    }

    #[test]
    fn rejects_bad_magic_and_short_stream() {
        let app = fake_backend();
        let data = pattern(64 * 1024 * 3);
        let server = TestServer::start(data.clone(), |_| Reply::Range);
        let target = temp_target("magic");
        let urls = vec![server.url("/model.bin")];
        let error = app
            .runtime
            .block_on(download_file_with(&app, &urls, &target, 1, u64::MAX, "whisper-small", Some(b"GGUF"), fast_tuning()))
            .unwrap_err();
        assert!(error.contains("文件头"), "{error}");

        let truncated = TestServer::start(data.clone(), |range| {
            if range.end == 8 * 1024 - 1 { Reply::Range } else { Reply::Truncated(1024) }
        });
        let target2 = temp_target("truncated");
        let urls2 = vec![truncated.url("/model.bin")];
        let error = app
            .runtime
            .block_on(download_file_with(&app, &urls2, &target2, 1, u64::MAX, "whisper-small", None, fast_tuning()))
            .unwrap_err();
        assert!(error.contains("失败") || error.contains("长度"), "{error}");
        assert_eq!(std::fs::metadata(&target2).map(|m| m.len()).unwrap_or(0), 64 * 1024 * 3);
    }

    #[test]
    fn rejects_out_of_range_total() {
        let app = fake_backend();
        let data = pattern(64 * 1024 * 3);
        let server = TestServer::start(data, |_| Reply::Range);
        let target = temp_target("size");
        let urls = vec![server.url("/model.bin")];
        let error = app
            .runtime
            .block_on(download_file_with(&app, &urls, &target, 1, 1024, "whisper-small", None, fast_tuning()))
            .unwrap_err();
        assert!(error.contains("不可用") || error.contains("体积"), "{error}");
        assert!(!target.exists());
    }

}
