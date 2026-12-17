use crate::core::types::*;

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use tokio::sync::mpsc::UnboundedSender;

/// Events pushed from the backend to the UI layer.
#[derive(Clone, Debug)]
pub enum AppEvent {
    QueueUpdated(QueueItem),
    LogEntry(LogEntry),
    ModelProgress(ModelProgress),
    /// 一次导入任务结束（成功含新增与拦截条目，失败含原因）。
    ImportFinished(Result<ImportOutcome, String>),
    /// 单个条目一次运行到达最终状态（待审批/已改名/失败/已取消）。
    ItemFinished(QueueItem),
    /// 一次依赖或模型下载结束；`error` 为 None 表示成功。
    DownloadFinished { key: String, error: Option<String> },
}

#[derive(Clone)]
pub struct Identity {
    pub len: u64,
    pub modified: Option<std::time::SystemTime>,
}

pub fn identity(p: &Path) -> Result<Identity, String> {
    let m = fs::metadata(p).map_err(|e| e.to_string())?;
    Ok(Identity {
        len: m.len(),
        modified: m.modified().ok(),
    })
}

pub struct Inner {
    pub settings: Settings,
    pub items: Vec<QueueItem>,
    pub ids: HashMap<String, Identity>,
    pub logs: Vec<LogEntry>,
    pub cancel: HashMap<String, Arc<std::sync::atomic::AtomicBool>>,
    pub undo: HashMap<
        String,
        (
            String,
            String,
            Identity,
            Option<String>,
            Option<(String, Identity)>,
        ),
    >,
    pub subtitles: HashMap<String, (String, String)>,
}

pub struct Backend {
    pub inner: Mutex<Inner>,
    pub config: PathBuf,
    pub commit: Mutex<()>,
    pub model_downloads: Mutex<std::collections::HashSet<String>>,
    pub runtime: tokio::runtime::Runtime,
    events: Mutex<Option<UnboundedSender<AppEvent>>>,
}

pub type Shared = Arc<Backend>;

impl Backend {
    pub fn new(config: PathBuf, settings: Settings, runtime: tokio::runtime::Runtime) -> Shared {
        Arc::new(Backend {
            inner: Mutex::new(Inner {
                settings,
                items: Vec::new(),
                ids: HashMap::new(),
                logs: Vec::new(),
                cancel: HashMap::new(),
                undo: HashMap::new(),
                subtitles: HashMap::new(),
            }),
            config,
            commit: Mutex::new(()),
            model_downloads: Mutex::new(std::collections::HashSet::new()),
            runtime,
            events: Mutex::new(None),
        })
    }

    /// Install the UI event sink. Events emitted before this call are dropped.
    pub fn set_event_sender(&self, tx: UnboundedSender<AppEvent>) {
        if let Ok(mut g) = self.events.lock() {
            *g = Some(tx);
        }
    }

    pub fn emit(&self, event: AppEvent) {
        if let Ok(g) = self.events.lock() {
            if let Some(tx) = g.as_ref() {
                let _ = tx.send(event);
            }
        }
    }

    /// Spawn a background job on the backend's tokio runtime.
    pub fn spawn<F>(&self, future: F)
    where
        F: std::future::Future<Output = ()> + Send + 'static,
    {
        self.runtime.spawn(future);
    }
}

pub fn stamp() -> String {
    chrono::Utc::now().to_rfc3339()
}

pub fn unique_id() -> String {
    format!(
        "{}-{}",
        chrono::Utc::now().timestamp_nanos_opt().unwrap_or_default(),
        std::sync::atomic::AtomicU64::fetch_add(&NEXT_ID, 1, std::sync::atomic::Ordering::Relaxed)
    )
}

pub static NEXT_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

pub fn log(s: &Shared, level: &str, message: &str, id: Option<&str>) {
    let event = LogEntry {
        timestamp: stamp(),
        level: level.into(),
        message: message.into(),
        item_id: id.map(str::to_owned),
    };
    if let Ok(mut g) = s.inner.lock() {
        g.logs.push(event.clone());
    }
    s.emit(AppEvent::LogEntry(event));
}

pub fn update(s: &Shared, id: &str, f: impl FnOnce(&mut QueueItem)) {
    let item = {
        let mut g = s.inner.lock().unwrap();
        let Some(i) = g.items.iter_mut().find(|i| i.id == id) else {
            return;
        };
        f(i);
        i.clone()
    };
    s.emit(AppEvent::QueueUpdated(item));
}

pub fn get_logs(s: &Shared) -> Vec<LogEntry> {
    s.inner.lock().unwrap().logs.clone()
}

pub fn clear_logs(s: &Shared) {
    s.inner.lock().unwrap().logs.clear()
}

pub fn export_logs(s: &Shared, path: String) -> Result<(), String> {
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
