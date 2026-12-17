use crate::types::*;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use tauri::{ Emitter, State };
use tokio::process::Command;

use crate::state::*;

pub(crate) fn is_video(p: &Path) -> bool {
    p.extension()
        .and_then(|e| e.to_str())
        .map(|e| {
            matches!(
                e.to_ascii_lowercase().as_str(),
                "mp4"
                    | "mov"
                    | "avi"
                    | "mkv"
                    | "m4v"
                    | "wmv"
                    | "flv"
                    | "webm"
                    | "ts"
                    | "mts"
                    | "m2ts"
            )
        })
        .unwrap_or(false)
}

pub(crate) fn collect(p: &Path, recursive: bool, out: &mut Vec<PathBuf>) -> Result<(), String> {
    if p.is_file() {
        if is_video(p) {
            out.push(fs::canonicalize(p).map_err(|e| e.to_string())?)
        }
        return Ok(());
    }
    if !p.is_dir() {
        return Err(format!("路径不存在：{}", p.display()));
    }
    for entry in fs::read_dir(p).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let q = entry.path();
        if q.is_dir() && recursive && q.file_name().and_then(|x| x.to_str()) != Some("_failed") {
            collect(&q, true, out)?
        } else if q.is_file() && is_video(&q) {
            out.push(fs::canonicalize(q).map_err(|e| e.to_string())?)
        }
    }
    Ok(())
}

#[tauri::command]
pub(crate) fn add_paths(
    app: tauri::AppHandle,
    s: State<'_, Shared>,
    paths: Vec<String>,
    recursive: bool,
) -> Result<ImportOutcome, String> {
    let mut found = Vec::new();
    for p in paths {
        collect(Path::new(&p), recursive, &mut found)?
    }
    let mut added = Vec::new();
    let mut skipped = Vec::new();
    {
        let mut g = s.inner.lock().unwrap();
        for p in found {
            let path = p.to_string_lossy().into_owned();
            if g.items.iter().any(|i| i.path.eq_ignore_ascii_case(&path)) {
                continue;
            }
            let name = p
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            // 启用「跳过已处理文件」时，命中处理标记的素材直接拦截、不导入。
            // 按「_ 边界 + 忽略大小写」匹配，兼容标记自身含下划线（默认 AI_RENAMED）。
            let processed = g.settings.enable_skip
                && crate::ai::has_marker(
                    &p.file_stem().unwrap_or_default().to_string_lossy(),
                    &g.settings.processed_marker,
                );
            if processed {
                skipped.push(name);
                continue;
            }
            let meta = identity(&p)?;
            let item = QueueItem {
                id: unique_id(),
                path,
                file_name: name,
                size_bytes: meta.len,
                duration: 0.0,
                creation_time: String::new(),
                status: "queued".into(),
                stage: "queued".into(),
                progress: 0,
                run_id: None,
                preview: false,
                suggestion: None,
                error: None,
                output_path: None,
                thumbnail: None,
                media: None,
                timings: Vec::new(),
            };
            g.ids.insert(item.id.clone(), meta);
            g.items.push(item.clone());
            added.push(item)
        }
    }
    for i in &added {
        let _ = app.emit("queue-updated", i);
    }
    if !skipped.is_empty() {
        log(
            &app,
            s.inner(),
            "INFO",
            &format!("导入时跳过 {} 个已处理文件：{}", skipped.len(), skipped.join("、")),
            None,
        );
    }
    log(
        &app,
        s.inner(),
        "INFO",
        &format!("导入素材 {} 个", added.len()),
        None,
    );
    Ok(ImportOutcome { added, skipped })
}

#[tauri::command]
pub(crate) fn get_queue(s: State<'_, Shared>) -> Vec<QueueItem> {
    s.inner.lock().unwrap().items.clone()
}

#[tauri::command]
pub(crate) fn remove_item(app: tauri::AppHandle, s: State<'_, Shared>, id: String) -> Result<(), String> {
    let name = {
        let mut g = s.inner.lock().unwrap();
        let i = g
            .items
            .iter()
            .position(|i| i.id == id)
            .ok_or("条目不存在")?;
        if g.items[i].status == "running" {
            return Err("请先取消运行".into());
        }
        let name = g.items[i].file_name.clone();
        g.items.remove(i);
        g.ids.remove(&id);
        g.undo.remove(&id);
        g.subtitles.remove(&id);
        name
    };
    log(
        &app,
        s.inner(),
        "INFO",
        &format!("从队列移除：{name}"),
        None,
    );
    Ok(())
}

#[tauri::command]
pub(crate) fn clear_queue(app: tauri::AppHandle, s: State<'_, Shared>) -> Result<(), String> {
    let count = {
        let mut g = s.inner.lock().unwrap();
        if g.items.iter().any(|i| i.status == "running") {
            return Err("请先取消所有运行".into());
        }
        let count = g.items.len();
        g.items.clear();
        g.ids.clear();
        g.undo.clear();
        g.subtitles.clear();
        count
    };
    log(
        &app,
        s.inner(),
        "INFO",
        &format!("清空队列：{count} 个素材"),
        None,
    );
    Ok(())
}

pub(crate) async fn external(
    bin: &str,
    args: &[String],
    cancel: &std::sync::atomic::AtomicBool,
    timeout: u64,
) -> Result<Vec<u8>, String> {
    let mut command = Command::new(bin);
    command
        .args(args)
        .kill_on_drop(true)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null());
    #[cfg(windows)]
    command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    let child = command.spawn().map_err(|e| e.to_string())?;
    let output = tokio::select! {o=child.wait_with_output()=>o.map_err(|e|e.to_string())?,_=async{loop{if cancel.load(std::sync::atomic::Ordering::Relaxed){break}tokio::time::sleep(Duration::from_millis(100)).await}}=>return Err("已取消".into()),_=tokio::time::sleep(Duration::from_secs(timeout))=>return Err("外部程序超时".into())};
    if !output.status.success() {
        return Err("外部程序处理失败，请检查视频文件".into());
    }
    Ok(output.stdout)
}

pub(crate) fn same(a: &Identity, b: &Identity) -> bool {
    a.len == b.len && a.modified == b.modified
}
