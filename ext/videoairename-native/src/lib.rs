//! Native extension for videoAIrename: config, media, TinyASR/Whisper, safe rename and downloads.
//!
//! TSX talks to one route-based entry point, `Native.request(route, bodyJson)`, which returns a JSON
//! string. Heavy work runs on a blocking worker, never on the engine thread.

mod config;
mod dto;
mod jobs;
mod media;
mod naming;
mod rename;
mod resources;
mod speech;
mod tools;

use dto::{RenameRequest, Settings};
use nsh_core::prelude::*;
use serde::de::DeserializeOwned;
use serde_json::{json, Value};

/// Native backend of videoAIrename.
#[module]
pub struct Native;

#[module]
impl Native {
    /// Version of the native extension.
    pub fn version() -> String {
        env!("CARGO_PKG_VERSION").to_string()
    }

    /// Calls a native route with a JSON body and resolves with a JSON result.
    pub async fn request(route: String, body: String) -> Result<String, String> {
        let joined = blocking(move || dispatch(&route, &body)).await;
        joined.map_err(|e| format!("原生任务执行失败：{e}"))?
    }
}

#[native_module("videoairename-native")]
fn native(registry: &mut Registry) {
    registry.module::<Native>();
}

fn body_value(body: &str) -> Value {
    if body.trim().is_empty() {
        Value::Null
    } else {
        serde_json::from_str(body).unwrap_or(Value::Null)
    }
}

fn field<'a>(value: &'a Value, key: &str) -> &'a Value {
    value.get(key).unwrap_or(&Value::Null)
}

fn decode<T: DeserializeOwned>(value: &Value, what: &str) -> Result<T, String> {
    serde_json::from_value(value.clone()).map_err(|e| format!("{what}参数无效：{e}"))
}

fn settings_from(value: &Value) -> Result<Settings, String> {
    let mut settings: Settings = decode(field(value, "settings"), "设置")?;
    settings.normalize();
    Ok(settings)
}

fn string_field(value: &Value, key: &str) -> String {
    value.get(key).and_then(|v| v.as_str()).unwrap_or("").to_string()
}

fn json_string(value: &Value) -> Result<String, String> {
    serde_json::to_string(value).map_err(|e| e.to_string())
}

fn dispatch(route: &str, body: &str) -> Result<String, String> {
    let value = body_value(body);
    let result = match route {
        "config.load" => {
            let (settings, path) = config::load_settings()?;
            json!({ "settings": settings, "path": path })
        }
        "config.save" => {
            let mut settings: Settings = decode(field(&value, "settings"), "设置")?;
            settings.normalize();
            let (saved, path) = config::save_settings(settings)?;
            json!({ "settings": saved, "path": path })
        }
        "config.reset" => {
            let (settings, path) = config::reset_settings()?;
            json!({ "settings": settings, "path": path })
        }
        "config.paths" => {
            let app = config::app_dir()?;
            json!({
                "appDir": app.to_string_lossy(),
                "dataRoot": config::data_root().to_string_lossy(),
                "configPath": config::config_path()?.to_string_lossy(),
                "tempDir": config::temp_dir().to_string_lossy(),
                "cacheDir": config::cache_dir().to_string_lossy(),
            })
        }
        "deps.check" => {
            let settings = settings_from(&value)?;
            resources::dependencies(&settings)
        }
        "resources.status" => {
            let settings = settings_from(&value)?;
            resources::status(&settings)
        }
        "resources.download" => {
            let kind = string_field(&value, "kind");
            let pack = string_field(&value, "pack");
            let model = string_field(&value, "model");
            resources::start_download(&kind, &pack, &model)?
        }
        "resources.progress" => {
            let job_id = string_field(&value, "jobId");
            jobs::snapshot(&job_id).unwrap_or_else(|| json!({ "jobId": job_id, "done": true, "error": "任务不存在" }))
        }
        "resources.cancel" => {
            let job_id = string_field(&value, "jobId");
            json!({ "cancelled": jobs::cancel(&job_id) })
        }
        "speech.catalog" => {
            let mut catalog = speech::tinyasr::catalog();
            if let Some(obj) = catalog.as_object_mut() {
                obj.insert("whisperLanguages".into(), json!(speech::whisper::WHISPER_LANGUAGES));
                obj.insert(
                    "whisperModels".into(),
                    json!(["tiny", "base", "small", "large-v3", "large-v3-turbo"]),
                );
            }
            catalog
        }
        "media.probe" => {
            let settings = settings_from(&value)?;
            let path = string_field(&value, "path");
            media::probe(&path, &settings)?
        }
        "media.frames" => {
            let settings = settings_from(&value)?;
            let path = string_field(&value, "path");
            let count = value.get("count").and_then(|v| v.as_u64()).unwrap_or(settings.max_keyframes as u64) as usize;
            let max_side = value.get("maxSide").and_then(|v| v.as_u64()).unwrap_or(settings.frame_max_side as u64) as u32;
            media::frames(&path, count, max_side, &settings)?
        }
        "speech.transcribe" => {
            let settings = settings_from(&value)?;
            let path = string_field(&value, "path");
            let job_id = string_field(&value, "jobId");
            if job_id.trim().is_empty() {
                return Err("缺少转写任务 ID".into());
            }
            if !std::path::Path::new(&path).is_file() {
                return Err("视频文件不存在".into());
            }
            let flag = jobs::create_with_id(&job_id, "transcribe");
            speech::transcribe(&job_id, &path, &settings, flag)?
        }
        "speech.progress" => {
            let job_id = string_field(&value, "jobId");
            jobs::snapshot(&job_id).unwrap_or_else(|| json!({ "jobId": job_id, "done": true, "error": "任务不存在" }))
        }
        "speech.cancel" => {
            let job_id = string_field(&value, "jobId");
            json!({ "cancelled": jobs::cancel(&job_id) })
        }
        "naming.clean" => {
            let input = string_field(&value, "input");
            let max = value.get("max").and_then(|v| v.as_u64()).unwrap_or(50) as usize;
            json!({ "value": naming::clean(&input, max) })
        }
        "naming.proposed" => {
            let settings = settings_from(&value)?;
            let path = string_field(&value, "path");
            let creation = string_field(&value, "creationTime");
            let title = string_field(&value, "title");
            json!({ "value": naming::proposed(&settings, &path, &creation, &title) })
        }
        "naming.hasMarker" => {
            let stem = string_field(&value, "stem");
            let marker = string_field(&value, "marker");
            json!({ "value": naming::has_marker(&stem, &marker) })
        }
        "naming.aux" => {
            let file_name = string_field(&value, "fileName");
            let duration = value.get("duration").and_then(|v| v.as_f64()).unwrap_or(0.0);
            let speech = string_field(&value, "speech");
            json!({ "value": naming::aux_reference(&file_name, duration, &speech) })
        }
        "rename.approve" => {
            let req: RenameRequest = decode(&value, "审批")?;
            rename::approve(&req)?
        }
        "rename.undo" => {
            let id = string_field(&value, "id");
            rename::undo(&id)?
        }
        "logs.export" => {
            let path = string_field(&value, "path");
            if path.trim().is_empty() {
                return Err("请选择导出文件路径".into());
            }
            let target = std::path::Path::new(&path);
            if target.exists() {
                return Err("目标日志文件已存在，拒绝覆盖".into());
            }
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent).map_err(|e| format!("创建日志目录失败：{e}"))?;
            }
            let entries = value.get("entries").and_then(|v| v.as_array()).cloned().unwrap_or_default();
            let mut text = String::new();
            for entry in &entries {
                let time = string_field(entry, "timestamp");
                let level = string_field(entry, "level");
                let message = string_field(entry, "message");
                text.push_str(&format!("[{time}] [{level}] {message}\n"));
            }
            use std::io::Write;
            let mut file = std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(target)
                .map_err(|e| format!("创建日志文件失败：{e}"))?;
            file.write_all(text.as_bytes()).map_err(|e| format!("写入日志失败：{e}"))?;
            json!({ "path": path, "count": entries.len() })
        }
        other => return Err(format!("未知的原生路由：{other}")),
    };
    json_string(&result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_lists_language_packs() {
        let raw = dispatch("speech.catalog", "").unwrap();
        let v: Value = serde_json::from_str(&raw).unwrap();
        let packs = v["packs"].as_array().unwrap();
        assert!(packs.iter().any(|p| p["id"] == "zh"));
        assert!(packs.iter().any(|p| p["id"] == "yue"));
        assert!(v["revision"].as_str().unwrap().starts_with("c2e03f"));
    }

    #[test]
    fn naming_routes_delegate_to_rules() {
        let raw = dispatch("naming.clean", r#"{"input":"a/b:c","max":50}"#).unwrap();
        let v: Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(v["value"], "a_b_c");
        let raw = dispatch("naming.hasMarker", r#"{"stem":"x_AI_RENAMED","marker":"AI_RENAMED"}"#).unwrap();
        let v: Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(v["value"], true);
    }

    #[test]
    fn unknown_route_is_an_error() {
        let err = dispatch("sensevoice.transcribe", "{}").unwrap_err();
        assert!(err.contains("未知的原生路由"));
    }

    #[test]
    fn exported_settings_round_trip_defaults() {
        let settings = Settings::default();
        let raw = serde_json::to_value(&settings).unwrap();
        assert_eq!(raw["transcribeEngine"], "auto");
        assert_eq!(raw["tinyasrPack"], "zh");
        assert_eq!(raw["tinyasrLanguage"], "auto");
        assert!(raw["promptPresets"].as_array().unwrap().len() == 1);
        let decoded: Settings = serde_json::from_value(json!({ "transcribeEngine": "sensevoice" })).unwrap();
        let mut decoded = decoded;
        decoded.normalize();
        assert_eq!(decoded.transcribe_engine, "auto");
    }
}
