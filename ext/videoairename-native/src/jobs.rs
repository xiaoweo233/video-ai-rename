//! In-process progress and cancellation registry for downloads and transcription.

use serde_json::{json, Value};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

#[derive(Clone)]
pub struct Job {
    pub kind: String,
    pub stage: String,
    pub downloaded: u64,
    pub total: Option<u64>,
    pub progress: f32,
    pub done: bool,
    pub error: Option<String>,
}

fn jobs() -> &'static Mutex<HashMap<String, Job>> {
    static JOBS: OnceLock<Mutex<HashMap<String, Job>>> = OnceLock::new();
    JOBS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn cancels() -> &'static Mutex<HashMap<String, Arc<AtomicBool>>> {
    static CANCELS: OnceLock<Mutex<HashMap<String, Arc<AtomicBool>>>> = OnceLock::new();
    CANCELS.get_or_init(|| Mutex::new(HashMap::new()))
}

pub fn create(kind: &str) -> (String, Arc<AtomicBool>) {
    let id = crate::config::unique_id();
    let flag = create_with_id(&id, kind);
    (id, flag)
}

/// Creates a job under an id chosen by TSX (used for transcription, where TSX polls while its call is pending).
pub fn create_with_id(id: &str, kind: &str) -> Arc<AtomicBool> {
    let flag = Arc::new(AtomicBool::new(false));
    if let Ok(mut map) = jobs().lock() {
        map.insert(
            id.to_string(),
            Job {
                kind: kind.to_string(),
                stage: "准备中".into(),
                downloaded: 0,
                total: None,
                progress: 0.0,
                done: false,
                error: None,
            },
        );
    }
    if let Ok(mut map) = cancels().lock() {
        // Keep the cancellation table bounded: old finished jobs are rarely polled.
        if map.len() > 128 {
            map.clear();
        }
        map.insert(id.to_string(), flag.clone());
    }
    flag
}

pub fn flag(job_id: &str) -> Option<Arc<AtomicBool>> {
    cancels().lock().ok()?.get(job_id).cloned()
}

pub fn cancel(job_id: &str) -> bool {
    if let Some(f) = flag(job_id) {
        f.store(true, Ordering::Relaxed);
        update(job_id, |j| {
            if !j.done {
                j.stage = "正在取消".into();
            }
        });
        true
    } else {
        false
    }
}

pub fn update(job_id: &str, f: impl FnOnce(&mut Job)) {
    if let Ok(mut map) = jobs().lock()
        && let Some(job) = map.get_mut(job_id) {
            f(job);
        }
}

pub fn set_stage(job_id: &str, stage: &str, progress: f32) {
    update(job_id, |j| {
        j.stage = stage.to_string();
        j.progress = progress.clamp(0.0, 100.0);
    });
}

pub fn set_progress(job_id: &str, progress: f32) {
    update(job_id, |j| {
        j.progress = progress.clamp(0.0, 100.0);
    });
}

pub fn set_download(job_id: &str, downloaded: u64, total: Option<u64>) {
    update(job_id, |j| {
        j.downloaded = downloaded;
        j.total = total;
        if let Some(t) = total.filter(|t| *t > 0) {
            j.progress = ((downloaded as f64 / t as f64) * 100.0).clamp(0.0, 99.0) as f32;
        }
    });
}

pub fn finish(job_id: &str, error: Option<String>) {
    update(job_id, |j| {
        j.done = true;
        match error {
            Some(e) => {
                j.error = Some(e);
                j.stage = "失败".into();
            }
            None => {
                j.progress = 100.0;
                j.stage = "完成".into();
            }
        }
    });
}

pub fn snapshot(job_id: &str) -> Option<Value> {
    let job = jobs().lock().ok()?.get(job_id).cloned()?;
    Some(json!({
        "jobId": job_id,
        "kind": job.kind,
        "stage": job.stage,
        "downloaded": job.downloaded,
        "total": job.total,
        "progress": job.progress,
        "done": job.done,
        "error": job.error,
    }))
}
