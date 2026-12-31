//! TinyASR (dkaraush/tinyasr) integration: model packs, language selection and transcription.

use crate::config::app_dir;
use crate::dto::Settings;
use crate::jobs;
use crate::speech::subtitle;
use serde_json::{json, Value};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdout, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tinyasr::{Models, Transcription};

/// Pinned upstream revision the vendored crate and model URLs are taken from.
pub const TINYASR_REV: &str = "c2e03f26442ab2e4b9e14c3919a85eede2f86d84";

pub const PACK_IDS: &[&str] = &[
    "zh", "yue", "ja", "ko", "vi", "id-ms", "th-lo", "en-ru-uk", "en-es-it-pt", "en-fa", "en-km",
    "fr-de", "pl-cs-sk", "hu-fi-et", "nl-sv-no-da-is-af", "bg-sr-hr-bs-sl-mk", "gu-bn-pa-si-or-as",
    "ta-te-kn-ml", "hi-mr-ur", "tr-az", "ka-hy", "kk-ky", "lt-lv", "ro-sq", "tt-ba", "am", "ar", "be",
    "bn", "el", "fa", "he", "ku", "mn", "my", "tg", "tk", "uz",
];

pub fn pack_title(id: &str) -> &'static str {
    match id {
        "zh" => "中文（普通话）",
        "yue" => "粤语",
        "ja" => "日语",
        "ko" => "韩语",
        "vi" => "越南语",
        "id-ms" => "印尼语 / 马来语",
        "th-lo" => "泰语 / 老挝语",
        "en-ru-uk" => "英语 / 俄语 / 乌克兰语",
        "en-es-it-pt" => "英语 / 西班牙语 / 意大利语 / 葡萄牙语",
        "en-fa" => "英语 / 波斯语",
        "en-km" => "英语 / 高棉语",
        "fr-de" => "法语 / 德语",
        "pl-cs-sk" => "波兰语 / 捷克语 / 斯洛伐克语",
        "hu-fi-et" => "匈牙利语 / 芬兰语 / 爱沙尼亚语",
        "nl-sv-no-da-is-af" => "荷兰语 / 瑞典语 / 挪威语 / 丹麦语 / 冰岛语 / 南非荷兰语",
        "bg-sr-hr-bs-sl-mk" => "保加利亚语 / 塞尔维亚语 / 克罗地亚语等",
        "gu-bn-pa-si-or-as" => "古吉拉特语 / 孟加拉语 / 旁遮普语等",
        "ta-te-kn-ml" => "泰米尔语 / 泰卢固语 / 卡纳达语 / 马拉雅拉姆语",
        "hi-mr-ur" => "印地语 / 马拉地语 / 乌尔都语",
        "tr-az" => "土耳其语 / 阿塞拜疆语",
        "ka-hy" => "格鲁吉亚语 / 亚美尼亚语",
        "kk-ky" => "哈萨克语 / 吉尔吉斯语",
        "lt-lv" => "立陶宛语 / 拉脱维亚语",
        "ro-sq" => "罗马尼亚语 / 阿尔巴尼亚语",
        "tt-ba" => "鞑靼语 / 巴什基尔语",
        "am" => "阿姆哈拉语",
        "ar" => "阿拉伯语",
        "be" => "白俄罗斯语",
        "bn" => "孟加拉语",
        "el" => "希腊语",
        "fa" => "波斯语",
        "he" => "希伯来语",
        "ku" => "库尔德语",
        "mn" => "蒙古语",
        "my" => "缅甸语",
        "tg" => "塔吉克语",
        "tk" => "土库曼语",
        "uz" => "乌兹别克语",
        _ => "",
    }
}

pub fn catalog() -> Value {
    let packs: Vec<Value> = PACK_IDS
        .iter()
        .map(|id| {
            let title = pack_title(id);
            json!({
                "id": id,
                "title": if title.is_empty() { id.to_string() } else { format!("{title}（{id}）") },
                "singleLanguage": !id.contains('-'),
            })
        })
        .collect();
    json!({
        "revision": TINYASR_REV,
        "packs": packs,
        "sampleRate": 16000,
        "note": "模型文件从 GitHub raw 按固定提交下载；源文件许可为 Apache-2.0（见 ext/vendor/tinyasr/LICENSE）。",
    })
}

pub fn tinyasr_dir() -> Result<PathBuf, String> {
    Ok(app_dir()?.join("models").join("tinyasr"))
}

pub fn pack_path(pack: &str) -> Result<PathBuf, String> {
    let pack = pack.trim();
    if !PACK_IDS.contains(&pack) {
        return Err("不支持的 TinyASR 语言包".into());
    }
    Ok(tinyasr_dir()?.join(format!("{pack}.tzf")))
}

pub fn vad_path() -> Result<PathBuf, String> {
    Ok(tinyasr_dir()?.join("silero_vad.onnx"))
}

pub fn lid_path() -> Result<PathBuf, String> {
    Ok(tinyasr_dir()?.join("tinylid.bin"))
}

pub fn pack_url(pack: &str) -> String {
    format!(
        "https://raw.githubusercontent.com/dkaraush/tinyasr/{TINYASR_REV}/models/{pack}.tzf.gz"
    )
}

pub fn vad_url() -> String {
    format!("https://raw.githubusercontent.com/dkaraush/tinyasr/{TINYASR_REV}/models/silero_vad.onnx.gz")
}

pub fn lid_url() -> String {
    format!("https://raw.githubusercontent.com/dkaraush/tinyasr/{TINYASR_REV}/models/tinylid.bin.gz")
}

pub fn valid_pack_file(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }
    let Ok(meta) = fs::metadata(path) else { return false };
    if meta.len() < 8_000_000 || meta.len() > 300_000_000 {
        return false;
    }
    let mut magic = [0u8; 4];
    fs::File::open(path)
        .and_then(|mut f| f.read_exact(&mut magic))
        .map(|_| &magic[..3] == b"TZF")
        .unwrap_or(false)
}

pub fn valid_vad_file(path: &Path) -> bool {
    fs::metadata(path)
        .map(|m| m.is_file() && (1_000_000..8_000_000).contains(&m.len()))
        .unwrap_or(false)
}

pub fn valid_lid_file(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }
    let mut magic = [0u8; 4];
    fs::File::open(path)
        .and_then(|mut f| f.read_exact(&mut magic))
        .map(|_| &magic == b"TLID")
        .unwrap_or(false)
}

fn pack_single_language(pack: &str) -> bool {
    !pack.contains('-')
}

pub fn status(settings: &Settings) -> Value {
    let pack = settings.tinyasr_pack.trim().to_string();
    let pack_ok = pack_path(&pack).map(|p| valid_pack_file(&p)).unwrap_or(false);
    let vad_ok = vad_path().map(|p| valid_vad_file(&p)).unwrap_or(false);
    let lid_ok = lid_path().map(|p| valid_lid_file(&p)).unwrap_or(false);
    let language = settings.tinyasr_language.trim().to_string();
    let auto = language.is_empty() || language.eq_ignore_ascii_case("auto");
    let need_lid = auto && !pack_single_language(&pack);
    let ready = pack_ok && vad_ok && (!need_lid || lid_ok);
    let message = if ready {
        "TinyASR 模型已就绪。".to_string()
    } else if !pack_ok {
        format!("缺少 TinyASR 语言包 {pack}.tzf，请在设置页下载。")
    } else if !vad_ok {
        "缺少 TinyASR 必需的 Silero VAD 模型 silero_vad.onnx。".into()
    } else {
        "自动识别语言需要 tinylid.bin；也可直接指定单一语言。".into()
    };
    json!({
        "pack": pack,
        "language": language,
        "packReady": pack_ok,
        "vadReady": vad_ok,
        "lidReady": lid_ok,
        "lidRequired": need_lid,
        "ready": ready,
        "message": message,
        "dir": tinyasr_dir().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default(),
        "packPath": pack_path(&pack).map(|p| p.to_string_lossy().into_owned()).unwrap_or_default(),
        "vadPath": vad_path().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default(),
        "lidPath": lid_path().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default(),
    })
}

struct Decoder {
    child: Child,
    stdout: ChildStdout,
    stderr: std::thread::JoinHandle<Vec<u8>>,
}

impl Decoder {
    fn kill(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }

    fn finish(mut self) -> Result<(), String> {
        let status = self.child.wait().map_err(|e| format!("等待 ffmpeg 失败：{e}"))?;
        let stderr = self.stderr.join().unwrap_or_default();
        if status.success() {
            Ok(())
        } else {
            Err(format!("ffmpeg 解码音频失败：{}", crate::tools::stderr_tail(&stderr, 300)))
        }
    }
}

fn spawn_decoder(ffmpeg: &Path, path: &str) -> Result<Decoder, String> {
    let mut cmd = crate::tools::hidden_command(ffmpeg);
    cmd.args(["-v", "error", "-nostdin", "-i", path, "-vn", "-ac", "1", "-ar", "16000", "-f", "f32le", "pipe:1"]);
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| format!("启动 ffmpeg 失败：{e}"))?;
    let stdout = child.stdout.take().ok_or("无法读取 ffmpeg 输出")?;
    let mut stderr = child.stderr.take().ok_or("无法读取 ffmpeg 错误输出")?;
    let stderr = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = stderr.read_to_end(&mut bytes);
        bytes
    });
    Ok(Decoder { child, stdout, stderr })
}

fn read_pcm(decoder: &mut Decoder, pending: &mut Vec<u8>, buf: &mut [u8]) -> Result<Option<Vec<f32>>, String> {
    loop {
        let take = pending.len() / 4 * 4;
        if take > 0 {
            let mut pcm = Vec::with_capacity(take / 4);
            for chunk in pending[..take].as_chunks::<4>().0 {
                pcm.push(f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]));
            }
            pending.drain(..take);
            return Ok(Some(pcm));
        }
        let n = decoder.stdout.read(buf).map_err(|e| format!("读取 ffmpeg 音频流失败：{e}"))?;
        if n == 0 {
            return Ok(None);
        }
        pending.extend_from_slice(&buf[..n]);
    }
}

/// Runs TinyASR on `path`, updating `job_id` progress. An explicit language never calls tinylid.
pub fn transcribe(
    job_id: &str,
    path: &str,
    settings: &Settings,
    ffmpeg: &Path,
    cancel: Arc<AtomicBool>,
) -> Result<Value, String> {
    let pack = settings.tinyasr_pack.trim();
    let asr_file = pack_path(pack)?;
    let vad_file = vad_path()?;
    if !valid_pack_file(&asr_file) {
        return Err(format!("TinyASR 语言包 {pack}.tzf 未就绪，请先在设置页下载"));
    }
    if !valid_vad_file(&vad_file) {
        return Err("TinyASR 必需的 Silero VAD 模型 silero_vad.onnx 未就绪，请先在设置页下载".into());
    }
    jobs::set_stage(job_id, "加载 TinyASR 模型", 3.0);
    if cancel.load(Ordering::Relaxed) {
        return Err("已取消".into());
    }
    let mut models = Models::load_file(&asr_file, &vad_file).map_err(|e| format!("加载 TinyASR 模型失败：{e}"))?;
    let threads = if settings.tinyasr_threads > 0 {
        settings.tinyasr_threads.min(64)
    } else {
        std::thread::available_parallelism().map(|n| n.get().min(8)).unwrap_or(4)
    };
    models.set_threads(threads.max(1));
    let candidates: Vec<String> = models.langs().into_iter().map(str::to_string).collect();
    if candidates.is_empty() {
        return Err("TinyASR 模型未声明任何语言".into());
    }
    let requested = settings.tinyasr_language.trim();
    let auto_requested = requested.is_empty() || requested.eq_ignore_ascii_case("auto");
    let need_lid = auto_requested && candidates.len() > 1;

    let total_duration = crate::media::probe(path, settings)
        .ok()
        .and_then(|v| v.get("duration").and_then(|d| d.as_f64()))
        .unwrap_or(0.0);
    jobs::set_stage(job_id, "解码音频", 6.0);
    let mut decoder = spawn_decoder(ffmpeg, path)?;
    let mut pending: Vec<u8> = Vec::new();
    let mut buf = vec![0u8; 64 * 1024];
    let mut buffered: Vec<f32> = Vec::new();
    let mut transcriber: Option<Transcription> = None;
    let mut pieces: Vec<Vec<tinyasr::Word>> = Vec::new();
    let mut language = String::new();
    let mut saw_audio = false;
    let mut last_progress = Instant::now();

    let drain = |t: &mut Transcription, pieces: &mut Vec<Vec<tinyasr::Word>>| {
        for piece in t.by_ref() {
            if !piece.is_empty() {
                pieces.push(piece);
            }
        }
    };

    loop {
        if cancel.load(Ordering::Relaxed) {
            decoder.kill();
            return Err("已取消".into());
        }
        let next = read_pcm(&mut decoder, &mut pending, &mut buf);
        let chunk = match next {
            Ok(Some(c)) => Some(c),
            Ok(None) => None,
            Err(e) => {
                decoder.kill();
                return Err(e);
            }
        };
        if let Some(chunk) = chunk {
            if chunk.is_empty() {
                continue;
            }
            saw_audio = true;
            if transcriber.is_none() {
                if need_lid {
                    buffered.extend_from_slice(&chunk);
                    let buffered_secs = buffered.len() as f32 / 16_000.0;
                    jobs::set_stage(job_id, "识别语种", 8.0 + (buffered_secs / 30.0).min(1.0) * 4.0);
                    if buffered.len() < 30 * 16_000 {
                        continue;
                    }
                    language = detect_language(&buffered, &candidates, &vad_file)?;
                } else {
                    language = if auto_requested {
                        candidates[0].clone()
                    } else {
                        requested.to_string()
                    };
                }
                jobs::set_stage(job_id, "加载 TinyASR 模型", 12.0);
                let mut t = Transcription::new(&models, &language, tinyasr::DEFAULT_BEAM)
                    .map_err(|e| format!("TinyASR 创建转写会话失败：{e}"))?;
                language = t.lang().to_string();
                let initial: Vec<f32> = std::mem::take(&mut buffered);
                for part in initial.chunks(32_000) {
                    t.push(part);
                    drain(&mut t, &mut pieces);
                }
                transcriber = Some(t);
                continue;
            }
            let t = transcriber.as_mut().unwrap();
            t.push(&chunk);
            drain(t, &mut pieces);
            if last_progress.elapsed() > Duration::from_millis(250) {
                let pos = Transcription::position(t) as f64;
                let pct = if total_duration > 0.0 {
                    15.0 + (pos / total_duration).clamp(0.0, 1.0) * 80.0
                } else {
                    30.0
                };
                jobs::set_progress(job_id, pct as f32);
                last_progress = Instant::now();
            }
        } else {
            break;
        }
    }

    if !saw_audio {
        decoder.kill();
        return Err("未检测到可转写的音频轨道".into());
    }
    if transcriber.is_none() {
        if need_lid {
            if buffered.is_empty() {
                decoder.kill();
                return Err("音频过短，无法识别语言".into());
            }
            language = detect_language(&buffered, &candidates, &vad_file)?;
        } else {
            language = if auto_requested { candidates[0].clone() } else { requested.to_string() };
        }
        let mut t = Transcription::new(&models, &language, tinyasr::DEFAULT_BEAM)
            .map_err(|e| format!("TinyASR 创建转写会话失败：{e}"))?;
        language = t.lang().to_string();
        t.push(&buffered);
        drain(&mut t, &mut pieces);
        transcriber = Some(t);
    }
    decoder.finish()?;
    if cancel.load(Ordering::Relaxed) {
        return Err("已取消".into());
    }
    jobs::set_stage(job_id, "生成字幕", 95.0);
    let t = transcriber.as_mut().ok_or("TinyASR 会话未初始化")?;
    t.finish();
    drain(t, &mut pieces);
    let transcript = subtitle::transcript_from_words(&pieces);
    let srt = subtitle::srt_from_words(&pieces);
    if srt.trim().is_empty() {
        return Err("TinyASR 未识别到语音内容".into());
    }
    Ok(json!({
        "engine": "tinyasr",
        "requestedEngine": settings.transcribe_engine,
        "language": language,
        "model": format!("TinyASR {pack}"),
        "transcript": transcript,
        "srtText": srt,
    }))
}

fn detect_language(first30s: &[f32], candidates: &[String], vad_file: &Path) -> Result<String, String> {
    let lid_file = lid_path()?;
    if !valid_lid_file(&lid_file) {
        return Err("自动识别语言需要 tinylid.bin，请在设置页下载，或把 TinyASR 语言设为单一语种".into());
    }
    let vad_bytes = fs::read(vad_file).map_err(|e| format!("读取 Silero VAD 失败：{e}"))?;
    let mut lid = tinyasr::lid::Model::from_file(&lid_file).map_err(|e| format!("加载 tinylid 失败：{e}"))?;
    lid.set_vad(&vad_bytes).map_err(|e| format!("加载 tinylid VAD 失败：{e}"))?;
    let refs: Vec<&str> = candidates.iter().map(String::as_str).collect();
    match lid.detect(first30s, &refs) {
        Some((lang, _score)) => Ok(lang),
        None => Err("tinylid 未能在前 30 秒音频中识别出语言，请在设置页手动指定语言".into()),
    }
}
