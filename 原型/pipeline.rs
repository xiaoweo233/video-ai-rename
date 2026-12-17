use crate::types::*;
use std::collections::VecDeque;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use base64::Engine;
use tauri::{ Emitter, State };

use crate::state::*;
use crate::dependencies::*;
use crate::config::*;
use crate::queue::*;
use crate::transcribe::*;
use crate::ai::*;
use crate::rename::*;

fn push_timing(v: &mut Vec<StepTiming>, step: &str, dur: std::time::Duration) {
    v.push(StepTiming {
        step: step.into(),
        ms: dur.as_millis() as u64,
    });
}

fn secs(ms: u64) -> String {
    format!("{:.2}s", ms as f64 / 1000.0)
}

fn ms_of(t: &[StepTiming], step: &str) -> u64 {
    t.iter().find(|x| x.step == step).map(|x| x.ms).unwrap_or(0)
}

pub(crate) async fn frame(
    bin: &str,
    path: &str,
    ts: f64,
    side: u32,
    cancel: &std::sync::atomic::AtomicBool,
) -> Result<String, String> {
    let args = vec![
        "-nostdin".into(),
        "-ss".into(),
        format!("{ts:.3}"),
        "-i".into(),
        path.into(),
        "-frames:v".into(),
        "1".into(),
        "-vf".into(),
        format!("scale={side}:{side}:force_original_aspect_ratio=decrease"),
        "-q:v".into(),
        "5".into(),
        "-f".into(),
        "image2".into(),
        "-vcodec".into(),
        "mjpeg".into(),
        "pipe:1".into(),
    ];
    let bytes = external(bin, &args, cancel, 30).await?;
    if bytes.is_empty() {
        return Err("无法提取 JPEG 帧".into());
    }
    Ok(format!(
        "data:image/jpeg;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(bytes)
    ))
}

pub(crate) async fn process(
    app: tauri::AppHandle,
    s: Shared,
    id: String,
    run: String,
    preview: bool,
    c: Settings,
    flag: Arc<std::sync::atomic::AtomicBool>,
) {
    let result = process_inner(&app, &s, &id, &run, preview, &c, &flag).await;
    match result {
        Ok(()) => {
            if c.auto_approve && !preview {
                match approve(&app, &s, &id) {
                    Ok(_) => log(&app, &s, "INFO", "已按设置自动通过审批并更名", Some(&id)),
                    Err(e) => log(
                        &app,
                        &s,
                        "WARN",
                        &format!("自动通过审批失败，保留待审批状态：{e}"),
                        Some(&id),
                    ),
                }
            } else {
                log(&app, &s, "INFO", "分析完成，等待审批", Some(&id))
            }
        }
        Err(e) => {
            let is_cancel = e == "已取消";
            update(&app, &s, &id, |i| {
                i.status = if is_cancel { "cancelled" } else { "failed" }.into();
                i.error = Some(e.clone());
            });
            log(
                &app,
                &s,
                if is_cancel { "INFO" } else { "ERROR" },
                &e,
                Some(&id),
            );
        }
    }
    s.inner.lock().unwrap().cancel.remove(&id);
}

pub(crate) async fn process_inner(
    app: &tauri::AppHandle,
    s: &Shared,
    id: &str,
    run: &str,
    preview: bool,
    c: &Settings,
    flag: &Arc<std::sync::atomic::AtomicBool>,
) -> Result<(), String> {
    let total_start = Instant::now();
    let mut timings: Vec<StepTiming> = Vec::new();
    let (path, identity_before) = {
        let g = s.inner.lock().unwrap();
        (
            g.items
                .iter()
                .find(|i| i.id == id)
                .ok_or("条目不存在")?
                .path
                .clone(),
            g.ids.get(id).ok_or("文件身份不存在")?.clone(),
        )
    };
    if !same(&identity_before, &identity(Path::new(&path))?) {
        return Err("源文件已被外部修改，请重新导入".into());
    }
    cancelled(flag)?;
    let deps = dependencies(app, c);
    let ffprobe = deps.ffprobe.ok_or("找不到 ffprobe，请在设置页指定路径")?;
    let ffmpeg = deps.ffmpeg.ok_or("找不到 ffmpeg，请在设置页指定路径")?;
    update(app, s, id, |i| {
        i.stage = "probing".into();
        i.progress = 10
    });
    let probe_start = Instant::now();
    let args = vec![
        "-v".into(),
        "quiet".into(),
        "-print_format".into(),
        "json".into(),
        "-show_format".into(),
        "-show_streams".into(),
        path.clone(),
    ];
    let bytes = external(&ffprobe, &args, flag, 20).await?;
    let data: serde_json::Value =
        serde_json::from_slice(&bytes).map_err(|_| "ffprobe 返回无效 JSON")?;
    let duration = data
        .pointer("/format/duration")
        .and_then(|v| v.as_str())
        .and_then(|v| v.parse().ok())
        .unwrap_or(0.0);
    let creation = data
        .pointer("/format/tags/creation_time")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_owned();
    let media = probe_media(&data, duration);
    push_timing(&mut timings, "probe", probe_start.elapsed());
    let probe_ms = ms_of(&timings, "probe");
    update(app, s, id, |i| {
        i.duration = duration;
        i.creation_time = creation.clone();
        i.media = Some(media.clone());
        i.stage = "extracting".into();
        i.progress = 25;
        i.timings = timings.clone();
    });
    log(
        app,
        s,
        "INFO",
        &format!(
            "探测完成：时长 {duration:.1} 秒（耗时 {}），开始抽帧",
            secs(probe_ms)
        ),
        Some(id),
    );
    let frame_start = Instant::now();
    let mut frames = Vec::new();
    let positions = timestamps(duration, c.max_keyframes);
    let frame_count = positions.len();
    for (index, ts) in positions.into_iter().enumerate() {
        cancelled(flag)?;
        if let Ok(f) = frame(&ffmpeg, &path, ts, c.frame_max_side, flag).await {
            frames.push(f)
        }
        update(app, s, id, |i| {
            i.progress = 25 + ((index + 1) * 25 / frame_count) as u8;
        });
    }
    push_timing(&mut timings, "frame", frame_start.elapsed());
    let frame_ms = ms_of(&timings, "frame");
    cancelled(flag)?;
    if frames.is_empty() {
        return Err("抽帧失败：没有有效 JPEG 图片".into());
    }
    log(
        app,
        s,
        "INFO",
        &format!(
            "已抽取 {} 帧（耗时 {}），准备转写与 AI 分析",
            frames.len(),
            secs(frame_ms)
        ),
        Some(id),
    );
    update(app, s, id, |i| {
        i.thumbnail = frames.first().cloned();
        i.stage = if c.enable_whisper {
            "transcribing"
        } else {
            "transcriptionDisabled"
        }
        .into();
        i.progress = 50
    });
    if c.enable_whisper {
        let engine = c.transcribe_engine.trim();
        let whisper_ready = whisper_cli_path(c).is_some() && whisper_model_detect(c).is_some();
        if engine == "whisper" || (engine != "sensevoice" && whisper_ready) {
            if let Some(model) = whisper_model_detect(c) {
                let gpu = if c.whisper_gpu { "GPU(CUDA)" } else { "CPU" };
                let vad = if c.whisper_vad && whisper_vad_path(c).is_some() {
                    "开"
                } else {
                    "关"
                };
                log(
                    app,
                    s,
                    "INFO",
                    &format!(
                        "使用 whisper.cpp 转写：{}（{}，语言 {}，静音跳过 {}）",
                        model.display(),
                        gpu,
                        c.whisper_language.trim(),
                        vad
                    ),
                    Some(id),
                );
            }
        } else if let Some(model) = sensevoice_model(c) {
            if transcribe_cli_path(c).is_some() {
                log(
                    app,
                    s,
                    "INFO",
                    &format!("使用 transcribe.cpp SenseVoice 转写：{}", model.display()),
                    Some(id),
                );
            } else {
                log(
                    app,
                    s,
                    "WARN",
                    "已找到 SenseVoice 模型，但未找到 transcribe-cli；将回退 openai-whisper。可在设置页下载转写引擎或手动填写引擎路径",
                    Some(id),
                );
            }
        }
        let transcribe_start = Instant::now();
        let outcome = transcribe(&path, &ffmpeg, &s.config, c, flag, duration).await;
        push_timing(&mut timings, "transcribe", transcribe_start.elapsed());
        let transcribe_ms = ms_of(&timings, "transcribe");
        match outcome {
            Ok(subtitle) => {
                s.inner
                    .lock()
                    .unwrap()
                    .subtitles
                    .insert(id.into(), (run.into(), subtitle));
                log(
                    app,
                    s,
                    "INFO",
                    &format!("语音转写完成，已生成字幕（耗时 {}）", secs(transcribe_ms)),
                    Some(id),
                );
            }
            Err(e) if e == "已取消" => return Err(e),
            Err(e) => log(
                app,
                s,
                "WARN",
                &format!(
                    "转写不可用，继续仅视觉分析（耗时 {}）：{e}；不会生成字幕",
                    secs(transcribe_ms)
                ),
                Some(id),
            ),
        }
        update(app, s, id, |i| {
            i.timings = timings.clone();
        });
    }
    let merge_start = Instant::now();
    update(app, s, id, |i| {
        i.stage = "merging".into();
        i.progress = 55
    });
    let transcript = s
        .inner
        .lock()
        .unwrap()
        .subtitles
        .get(id)
        .map(|(_, text)| text.clone());
    push_timing(&mut timings, "merge", merge_start.elapsed());
    let merge_ms = ms_of(&timings, "merge");
    update(app, s, id, |i| {
        i.stage = "analyzing".into();
        i.progress = 60;
        i.timings = timings.clone();
    });
    let analyze_start = Instant::now();
    let (title, plot, tags) =
        analyze(c, &path, duration, transcript.as_deref(), &frames, flag).await?;
    push_timing(&mut timings, "analyze", analyze_start.elapsed());
    let analyze_ms = ms_of(&timings, "analyze");
    update(app, s, id, |i| {
        i.timings = timings.clone();
    });
    cancelled(flag)?;
    let suggest_start = Instant::now();
    update(app, s, id, |i| {
        i.stage = "suggesting".into();
        i.progress = 95
    });
    let name = proposed(c, &path, &creation, &title);
    push_timing(&mut timings, "suggest", suggest_start.elapsed());
    let suggest_ms = ms_of(&timings, "suggest");
    log(
        app,
        s,
        "INFO",
        &format!("AI 分析完成（耗时 {}），建议名：{name}", secs(analyze_ms)),
        Some(id),
    );
    let total_ms = total_start.elapsed().as_millis() as u64;
    push_timing(&mut timings, "total", total_start.elapsed());
    update(app, s, id, |i| {
        if i.run_id.as_deref() == Some(run) {
            i.suggestion = Some(Suggestion {
                title,
                plot,
                tags,
                proposed_name: name,
            });
            i.status = "pendingApproval".into();
            i.stage = "awaitingApproval".into();
            i.progress = 100;
            i.preview = preview;
            i.timings = timings.clone();
        }
    });
    log(
        app,
        s,
        "INFO",
        &format!(
            "处理完成，总耗时 {}：探测 {} · 抽帧 {} · 转写 {} · 合并 {} · AI 分析 {} · 生成建议 {}",
            secs(total_ms),
            secs(probe_ms),
            secs(frame_ms),
            secs(ms_of(&timings, "transcribe")),
            secs(merge_ms),
            secs(analyze_ms),
            secs(suggest_ms),
        ),
        Some(id),
    );
    Ok(())
}

pub(crate) fn start(
    app: tauri::AppHandle,
    s: Shared,
    ids: Vec<String>,
    preview: bool,
) -> Result<String, String> {
    let (c, run) = {
        let mut g = s.inner.lock().unwrap();
        let c = g.settings.clone();
        validated(&c)?;
        if !dependencies(&app, &c).ready {
            return Err("找不到 ffmpeg 或 ffprobe，请在设置页指定路径".into());
        }
        for id in &ids {
            let item = g.items.iter().find(|i| &i.id == id).ok_or("条目不存在")?;
            if item.status == "running" {
                return Err("条目正在运行".into());
            }
            if item.status == "renamed" {
                return Err("已改名的条目不能重新分析".into());
            }
        }
        let run = unique_id();
        for id in &ids {
            let flag = Arc::new(std::sync::atomic::AtomicBool::new(false));
            g.cancel.insert(id.clone(), flag);
            g.subtitles.remove(id);
            let item = g.items.iter_mut().find(|i| &i.id == id).unwrap();
            item.status = "running".into();
            item.stage = "queued".into();
            item.progress = 0;
            item.run_id = Some(run.clone());
            item.preview = preview;
            item.suggestion = None;
            item.error = None;
        }
        (c, run)
    };
    for id in &ids {
        let item = s
            .inner
            .lock()
            .unwrap()
            .items
            .iter()
            .find(|i| &i.id == id)
            .unwrap()
            .clone();
        let _ = app.emit("queue-updated", item);
    }
    // Keep pending IDs in a small shared queue rather than spawning a task per video.
    let worker_count = c.ai_workers.min(ids.len());
    let total = ids.len();
    log(
        &app,
        &s,
        "INFO",
        &format!(
            "开始处理 {total} 个素材（并发 {worker_count}，{}）",
            if preview { "仅预览" } else { "正常模式" }
        ),
        None,
    );
    let pending = Arc::new(Mutex::new(VecDeque::from(ids)));
    for _ in 0..worker_count {
        let (app, s, c, run, pending) = (
            app.clone(),
            s.clone(),
            c.clone(),
            run.clone(),
            pending.clone(),
        );
        tauri::async_runtime::spawn(async move {
            loop {
                let Some(id) = pending.lock().unwrap().pop_front() else {
                    break;
                };
                let flag = s.inner.lock().unwrap().cancel.get(&id).unwrap().clone();
                if flag.load(std::sync::atomic::Ordering::Relaxed) {
                    update(&app, &s, &id, |i| {
                        i.status = "cancelled".into();
                        i.error = Some("已取消".into())
                    });
                    s.inner.lock().unwrap().cancel.remove(&id);
                    continue;
                }
                process(
                    app.clone(),
                    s.clone(),
                    id,
                    run.clone(),
                    preview,
                    c.clone(),
                    flag,
                )
                .await;
            }
        });
    }
    Ok(run)
}

#[tauri::command]
pub(crate) fn start_item(
    app: tauri::AppHandle,
    s: State<'_, Shared>,
    id: String,
    preview: bool,
) -> Result<String, String> {
    start(app, s.inner().clone(), vec![id], preview)
}

#[tauri::command]
pub(crate) fn start_batch(
    app: tauri::AppHandle,
    s: State<'_, Shared>,
    preview: bool,
) -> Result<String, String> {
    let ids = s
        .inner
        .lock()
        .unwrap()
        .items
        .iter()
        .filter(|i| {
            matches!(
                i.status.as_str(),
                "queued" | "failed" | "cancelled" | "ignored"
            )
        })
        .map(|i| i.id.clone())
        .collect::<Vec<_>>();
    if ids.is_empty() {
        return Err("没有可运行的条目".into());
    }
    start(app, s.inner().clone(), ids, preview)
}

#[tauri::command]
pub(crate) fn cancel_item(app: tauri::AppHandle, s: State<'_, Shared>, id: String) -> Result<(), String> {
    {
        let g = s.inner.lock().unwrap();
        let f = g.cancel.get(&id).ok_or("条目未运行")?;
        f.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    log(&app, s.inner(), "INFO", "请求停止单个任务", Some(&id));
    Ok(())
}

#[tauri::command]
pub(crate) fn cancel_all(app: tauri::AppHandle, s: State<'_, Shared>) {
    let count = {
        let g = s.inner.lock().unwrap();
        for f in g.cancel.values() {
            f.store(true, std::sync::atomic::Ordering::Relaxed)
        }
        g.cancel.len()
    };
    log(
        &app,
        s.inner(),
        "INFO",
        &format!("请求停止全部任务：{count} 个运行中"),
        None,
    );
}

#[tauri::command]
pub(crate) fn edit_suggestion(
    app: tauri::AppHandle,
    s: State<'_, Shared>,
    id: String,
    title: String,
) -> Result<QueueItem, String> {
    let title = clean(&title, 50);
    if title.is_empty() {
        return Err("标题不能为空".into());
    }
    let mut g = s.inner.lock().unwrap();
    let c = g.settings.clone();
    let item = g
        .items
        .iter_mut()
        .find(|i| i.id == id)
        .ok_or("条目不存在")?;
    if item.status != "pendingApproval" {
        return Err("条目不在待审批状态".into());
    }
    let name = proposed(&c, &item.path, &item.creation_time, &title);
    let suggestion = item.suggestion.as_mut().ok_or("建议不存在")?;
    suggestion.title = title;
    suggestion.proposed_name = name;
    let out = item.clone();
    drop(g);
    let _ = app.emit("queue-updated", &out);
    Ok(out)
}
