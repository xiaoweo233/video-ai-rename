use crate::types::*;

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use tauri::{Emitter, State};

#[derive(Clone)]
pub(crate) struct Identity {
    pub(crate) len: u64,
    pub(crate) modified: Option<std::time::SystemTime>,
}

pub(crate) fn identity(p: &Path) -> Result<Identity, String> {
    let m = fs::metadata(p).map_err(|e| e.to_string())?;
    Ok(Identity {
        len: m.len(),
        modified: m.modified().ok(),
    })
}

pub(crate) struct Inner {
    pub(crate) settings: Settings,
    pub(crate) items: Vec<QueueItem>,
    pub(crate) ids: HashMap<String, Identity>,
    pub(crate) logs: Vec<LogEntry>,
    pub(crate) cancel: HashMap<String, Arc<std::sync::atomic::AtomicBool>>,
    pub(crate) undo: HashMap<
        String,
        (
            String,
            String,
            Identity,
            Option<String>,
            Option<(String, Identity)>,
        ),
    >,
    pub(crate) subtitles: HashMap<String, (String, String)>,
}

pub(crate) struct Backend {
    pub(crate) inner: Mutex<Inner>,
    pub(crate) config: PathBuf,
    pub(crate) commit: Mutex<()>,
    pub(crate) model_downloads: Mutex<std::collections::HashSet<String>>,
}

pub(crate) type Shared = Arc<Backend>;

pub(crate) fn stamp() -> String {
    chrono::Utc::now().to_rfc3339()
}

pub(crate) fn unique_id() -> String {
    format!(
        "{}-{}",
        chrono::Utc::now().timestamp_nanos_opt().unwrap_or_default(),
        std::sync::atomic::AtomicU64::fetch_add(&NEXT_ID, 1, std::sync::atomic::Ordering::Relaxed)
    )
}

pub(crate) static NEXT_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

pub(crate) fn log(app: &tauri::AppHandle, s: &Shared, level: &str, message: &str, id: Option<&str>) {
    let event = LogEntry {
        timestamp: stamp(),
        level: level.into(),
        message: message.into(),
        item_id: id.map(str::to_owned),
    };
    if let Ok(mut g) = s.inner.lock() {
        g.logs.push(event.clone());
    }
    let _ = app.emit("log-entry", event);
}

pub(crate) fn update(app: &tauri::AppHandle, s: &Shared, id: &str, f: impl FnOnce(&mut QueueItem)) {
    let item = {
        let mut g = s.inner.lock().unwrap();
        let Some(i) = g.items.iter_mut().find(|i| i.id == id) else {
            return;
        };
        f(i);
        i.clone()
    };
    let _ = app.emit("queue-updated", item);
}

#[tauri::command]
pub(crate) fn get_logs(s: State<'_, Shared>) -> Vec<LogEntry> {
    s.inner.lock().unwrap().logs.clone()
}

#[tauri::command]
pub(crate) fn clear_logs(s: State<'_, Shared>) {
    s.inner.lock().unwrap().logs.clear()
}

#[tauri::command]
pub(crate) fn export_logs(s: State<'_, Shared>, path: String) -> Result<(), String> {
    let entries = s.inner.lock().unwrap().logs.clone();
    let p = Path::new(&path);
    if p.exists() {
        return Err("导出目标已存在，拒绝覆盖".into());
    }
    let data = entries
        .iter()
        .map(|e| {
            format!(
                "{} [{}] {} {}",
                e.timestamp,
                e.level,
                e.item_id.as_deref().unwrap_or(""),
                e.message
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    use std::io::Write;
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(p)
        .map_err(|e| e.to_string())?;
    file.write_all(data.as_bytes()).map_err(|e| e.to_string())
}
