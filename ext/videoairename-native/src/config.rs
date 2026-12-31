//! Data directory resolution and settings persistence (atomic write, no silent overwrite of a corrupt file).

use crate::dto::{validate_settings, Settings};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static COUNTER: AtomicU64 = AtomicU64::new(0);

pub fn unique_id() -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{nanos:x}-{}-{}", std::process::id(), COUNTER.fetch_add(1, Ordering::Relaxed))
}

fn exe_dir() -> Option<PathBuf> {
    std::env::current_exe().ok()?.parent().map(Path::to_path_buf)
}

fn usable_dir(dir: &Path) -> bool {
    if fs::create_dir_all(dir).is_err() {
        return false;
    }
    let probe = dir.join(format!(".vair-probe-{}", unique_id()));
    match fs::write(&probe, b"ok") {
        Ok(()) => {
            let _ = fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

/// `<exe>/vair-app` when writable, else NSH's per-app data dir, else the system temp dir.
/// `VAIR_DATA_DIR` overrides everything (used by tests and portable runs).
pub fn data_root() -> PathBuf {
    if let Some(v) = std::env::var_os("VAIR_DATA_DIR")
        && !v.is_empty() {
            return PathBuf::from(v);
        }
    if let Some(dir) = exe_dir() {
        let candidate = dir.join("vair-app");
        if usable_dir(&candidate) {
            return candidate;
        }
    }
    if let Some(dir) = nsh_core::data_dir() {
        let candidate = dir.join("vair-app");
        if usable_dir(&candidate) {
            return candidate;
        }
    }
    std::env::temp_dir().join("vair-app")
}

pub fn app_dir() -> Result<PathBuf, String> {
    let dir = data_root();
    fs::create_dir_all(&dir).map_err(|e| format!("创建数据目录失败：{e}"))?;
    Ok(dir)
}

pub fn config_path() -> Result<PathBuf, String> {
    Ok(app_dir()?.join("settings.json"))
}

pub fn temp_dir() -> PathBuf {
    app_dir().map(|d| d.join("temp")).unwrap_or_else(|_| std::env::temp_dir())
}

pub fn cache_dir() -> PathBuf {
    app_dir().map(|d| d.join("cache")).unwrap_or_else(|_| std::env::temp_dir().join("vair-cache"))
}

fn legacy_candidates() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if cfg!(windows)
        && let Some(appdata) = std::env::var_os("APPDATA") {
            let base = PathBuf::from(appdata);
            for id in ["com.videoairename.app", "com.example.videoairename", "com.videoairename.desktop"] {
                out.push(base.join(id).join("settings.json"));
            }
        }
    out
}

fn migrate_legacy_if_needed(target: &Path) -> Result<Option<Vec<u8>>, String> {
    if target.exists() {
        return Ok(None);
    }
    for candidate in legacy_candidates() {
        if candidate.is_file() {
            let bytes = fs::read(&candidate).map_err(|e| format!("读取旧配置失败：{e}"))?;
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            // create_new: never overwrite anything that appeared in the meantime.
            if let Ok(mut file) = fs::OpenOptions::new().write(true).create_new(true).open(target) {
                use std::io::Write;
                let _ = file.write_all(&bytes);
            }
            return Ok(Some(bytes));
        }
    }
    Ok(None)
}

pub fn load_settings() -> Result<(Settings, String), String> {
    let path = config_path()?;
    let bytes = match migrate_legacy_if_needed(&path)? {
        Some(b) => b,
        None => {
            if !path.exists() {
                return Ok((Settings::default(), path.to_string_lossy().into_owned()));
            }
            fs::read(&path).map_err(|e| format!("读取配置失败：{e}"))?
        }
    };
    let mut settings: Settings = serde_json::from_slice(&bytes)
        .map_err(|e| format!("配置文件格式无效（{}）：{e}。原文件未被覆盖，可在设置页恢复默认。", path.display()))?;
    settings.normalize();
    Ok((settings, path.to_string_lossy().into_owned()))
}

pub fn save_settings(mut settings: Settings) -> Result<(Settings, String), String> {
    settings.normalize();
    validate_settings(&settings)?;
    let path = config_path()?;
    let parent = path.parent().ok_or("配置目录无效")?;
    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let text = serde_json::to_vec_pretty(&settings).map_err(|e| e.to_string())?;
    let temp = path.with_extension(format!("{}.tmp", unique_id()));
    {
        use std::io::Write;
        let mut file = fs::File::create(&temp).map_err(|e| format!("写入临时配置失败：{e}"))?;
        if let Err(e) = file.write_all(&text).and_then(|_| file.sync_all()) {
            let _ = fs::remove_file(&temp);
            return Err(format!("写入临时配置失败：{e}"));
        }
    }
    let backup = path.with_extension(format!("{}.bak", unique_id()));
    let had_old = path.exists();
    if had_old
        && let Err(e) = fs::rename(&path, &backup) {
            let _ = fs::remove_file(&temp);
            return Err(format!("备份旧配置失败：{e}"));
        }
    if let Err(e) = fs::rename(&temp, &path) {
        if had_old {
            let _ = fs::rename(&backup, &path);
        }
        let _ = fs::remove_file(&temp);
        return Err(format!("保存配置失败：{e}"));
    }
    if had_old {
        let _ = fs::remove_file(&backup);
    }
    Ok((settings, path.to_string_lossy().into_owned()))
}

pub fn reset_settings() -> Result<(Settings, String), String> {
    save_settings(Settings::default())
}
