mod ai;
mod config;
mod dependencies;
mod pipeline;
mod queue;
mod rename;
mod state;
mod transcribe;
mod types;

use std::collections::HashMap;
use std::fs;
use std::sync::Arc;
use std::sync::Mutex;
use tauri::Manager;

use crate::types::*;
use crate::state::*;
use crate::config::*;
use crate::dependencies::*;
use crate::ai::*;
use crate::pipeline::*;
use crate::queue::*;
use crate::rename::*;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // Keep the WebView2 user-data folder beside the EXE instead of %LOCALAPPDATA%.
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let data = dir.join("vair-app").join("EBWebView");
            let _ = fs::create_dir_all(&data);
            // SAFETY: set before any thread starts or the webview is created.
            unsafe {
                std::env::set_var("WEBVIEW2_USER_DATA_FOLDER", &data);
            }
        }
    }
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .setup(|app| {
            let legacy_config = app.path().app_config_dir()?.join("settings.json");
            let config = std::env::current_exe()?
                .parent()
                .ok_or_else(|| std::io::Error::other("无法定位程序目录"))?
                .join("vair-app")
                .join("settings.json");
            fs::create_dir_all(config.parent().ok_or("配置目录无效")?)?;
            if !config.exists() && legacy_config.is_file() {
                fs::create_dir_all(config.parent().unwrap())?;
                // create_new prevents an existing destination from being overwritten.
                match fs::OpenOptions::new()
                    .write(true)
                    .create_new(true)
                    .open(&config)
                {
                    Ok(mut target) => {
                        use std::io::Write;
                        if let Err(error) =
                            fs::read(&legacy_config).and_then(|bytes| target.write_all(&bytes))
                        {
                            let _ = fs::remove_file(&config);
                            return Err(error.into());
                        }
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                    Err(error) => return Err(error.into()),
                }
            }
            let settings = match fs::read(&config) {
                Ok(bytes) => serde_json::from_slice(&bytes).map_err(|error| {
                    std::io::Error::new(
                        std::io::ErrorKind::InvalidData,
                        format!(
                            "设置文件 {} 无法解析，请先备份并修复，应用不会覆盖原文件：{error}",
                            config.display()
                        ),
                    )
                })?,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => Settings::default(),
                Err(error) => return Err(error.into()),
            };
            app.manage(Arc::new(Backend {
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
            }));
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_settings,
            save_settings,
            reset_settings,
            check_dependencies,
            check_transcription_resources,
            download_transcription_model,
            download_transcription_engine,
            test_connection,
            list_models,
            add_paths,
            get_queue,
            remove_item,
            clear_queue,
            start_item,
            start_batch,
            cancel_item,
            cancel_all,
            edit_suggestion,
            approve_item,
            approve_batch,
            ignore_item,
            undo_item,
            get_thumbnail,
            get_logs,
            clear_logs,
            export_logs,
            check_whisper_resources,
            download_whisper_engine,
            download_whisper_model,
            check_whisper_vad_resources,
            download_whisper_vad_model,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application")
}

#[cfg(test)]
mod tests {
    use crate::ai::{aux_reference, clean, has_marker, parse_loose_json, text_of};
use crate::queue::is_video;
use crate::transcribe::{render_args, split_args, split_subtitle_entries, subtitle_text, timestamps, transcribe_worker_count, whisper_language_supported, whisper_srt, wrap_subtitle_lines, SUB_MAX_ENTRY, SUB_MAX_LINE};
use std::path::Path;
use crate::rename::{safe_move, staging_tmp_path};
    #[test]
    fn sanitize() {
        assert_eq!(clean("CON", 50), "CON_");
        assert_eq!(clean("a/b:*", 50), "a_b");
    }
    #[test]
    fn short_video() {
        assert_eq!(timestamps(3.0, 5), vec![0.0, 1.5, 2.9]);
    }
    #[test]
    fn srt_from_whisper_json() {
        let json = br#"{"segments":[{"start":1.2,"end":3.5,"text":" hello "}]}"#;
        assert_eq!(
            whisper_srt(json).unwrap(),
            "1\n00:00:01,200 --> 00:00:03,500\nhello\n\n"
        );
        assert!(whisper_srt(br#"{"segments":[]}"#).is_err());
        assert!(whisper_srt(br#"{"segments":[{"start":5,"end":1,"text":"x"}]}"#).is_err());
    }
    #[test]
    fn split_subtitle_entries_shortens_long_sentences() {
        let long = "这是一个非常长的句子需要被拆成多条字幕条目以便在播放器中正常显示";
        let entries = split_subtitle_entries(long);
        assert!(entries.len() > 1);
        assert!(entries.iter().all(|e| e.chars().count() <= SUB_MAX_ENTRY));
        let short = split_subtitle_entries("今天天气不错。");
        assert_eq!(short, vec!["今天天气不错。"]);
    }
    #[test]
    fn wrap_subtitle_lines_limits_line_width() {
        assert_eq!(wrap_subtitle_lines("短句"), "短句");
        let wrapped = wrap_subtitle_lines("一二三四五六七八九十一二三四五六七八九十一二三四五六");
        assert!(wrapped.lines().all(|line| line.chars().count() <= SUB_MAX_LINE));
        assert!(wrapped.lines().count() >= 2);
    }
    #[test]
    fn transcribe_worker_count_bounds() {
        assert_eq!(transcribe_worker_count(0), {
            let cpus = std::thread::available_parallelism().unwrap().get();
            cpus.clamp(2, 8)
        });
        assert_eq!(transcribe_worker_count(1), 1);
        assert_eq!(transcribe_worker_count(99), 16);
    }
    #[test]
    fn whisper_language_whitelist() {
        assert!(whisper_language_supported("auto"));
        assert!(whisper_language_supported("zh"));
        assert!(whisper_language_supported("en"));
        // 空值、超长、含非法字符、不在白名单的码一律拒绝（调用方回退 auto）。
        assert!(!whisper_language_supported(""));
        assert!(!whisper_language_supported("中文"));
        assert!(!whisper_language_supported("english"));
        assert!(!whisper_language_supported("xx"));
        assert!(!whisper_language_supported(&"a".repeat(20)));
    }
    #[test]
    fn extensions() {
        assert!(is_video(Path::new("a.MP4")));
        assert!(!is_video(Path::new("a.txt")));
    }
    #[test]
    fn sensevoice_text_cleanup() {
        assert_eq!(subtitle_text(" 你好 \r\n 世界\0 "), "你好 世界");
        assert_eq!(subtitle_text("\r\n\t"), "");
    }
    #[test]
    fn loose_json_variants() {
        let fenced = "```json\n{\"title\":\"蓝色画面\",\"tags\":[\"a\",\"b\"],}\n```";
        let value = parse_loose_json(fenced).expect("fenced json");
        assert_eq!(value["title"], "蓝色画面");
        // A JSON object embedded in prose plus a stray later braces pair.
        let prose = "好的：{\"title\":\"海岸\",\"plot\":\"描述\"} 完毕 {备注}";
        assert_eq!(parse_loose_json(prose).unwrap()["title"], "海岸");
        // Braces inside strings must not break the balanced scan.
        let tricky = "{\"title\":\"a{b}c\",\"plot\":\"x\"}";
        assert_eq!(parse_loose_json(tricky).unwrap()["title"], "a{b}c");
        assert!(parse_loose_json("no json here").is_none());
        assert_eq!(
            text_of(&serde_json::json!([{"text":"甲"},{"text":"乙"}])),
            "甲乙"
        );
    }
    #[test]
    fn staging_tmp_path_is_under_temp_and_unique() {
        let a = staging_tmp_path();
        let b = staging_tmp_path();
        let base = crate::dependencies::app_dir().expect("app_dir");
        assert!(a.starts_with(&base), "暂存应放在 vair-app 目录下：{}", a.display());
        assert_ne!(a, b, "两次暂存路径不应相同");
        assert_eq!(a.extension().and_then(|e| e.to_str()), Some("tmp"));
    }
    fn scratch_dir(tag: &str) -> std::path::PathBuf {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join(format!("vair_test_{}_{}", tag, std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }
    #[test]
    fn safe_move_renames_file() {
        let dir = scratch_dir("sm");
        let from = dir.join("a.mp4");
        std::fs::write(&from, b"hello").unwrap();
        let to = dir.join("b.mp4");
        safe_move(&from, &to).unwrap();
        assert!(!from.exists());
        assert_eq!(std::fs::read(&to).unwrap(), b"hello");
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[cfg(windows)]
    #[test]
    fn copy_then_delete_reports_missing_target_dir() {
        use crate::rename::copy_then_delete;
        let dir = scratch_dir("cd");
        let from = dir.join("a.tmp");
        std::fs::write(&from, b"x").unwrap();
        // 目标父目录不存在 → 创建目标文件失败，错误需带上目标路径，便于定位
        let to = dir.join("missing_sub").join("a.srt");
        let err = copy_then_delete(&from, &to).unwrap_err();
        assert!(err.contains("创建目标文件失败"), "err={err}");
        assert!(err.contains("a.srt"), "err={err}");
        assert!(from.exists(), "失败时源文件不应被删除");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn processed_marker_matches_with_underscore() {
        // 默认标记含下划线，需按 _ 边界匹配（历史 bug：按 _ 拆段比对导致永远不命中）
        assert!(has_marker("20261214-2127_海边_AI_RENAMED", "AI_RENAMED"));
        assert!(has_marker("20261214-2127_海边_ai_renamed", "AI_RENAMED"));
        assert!(has_marker("AI_RENAMED", "AI_RENAMED"));
        assert!(has_marker("海边_AI_RENAMED_原片名", "AI_RENAMED"));
        // 无 _ 边界或空标记不应命中
        assert!(!has_marker("20261214-2127_海边", "AI_RENAMED"));
        assert!(!has_marker("xAI_RENAMEDx", "AI_RENAMED"));
        assert!(!has_marker("任意文件名", ""));
    }

    #[test]
    fn split_args_handles_quotes_and_carets() {
        // 续行符 ^ 视为分隔、双引号保留含空格路径、忽略多余空白
        let args = split_args("-mc 0 --vad ^\n --vad-model \"%VAD_MODEL%\" --vad-threshold 0.1");
        assert_eq!(args, vec!["-mc", "0", "--vad", "--vad-model", "%VAD_MODEL%", "--vad-threshold", "0.1"]);
        assert!(split_args("").is_empty());
        assert!(split_args("   ").is_empty());
    }

    #[test]
    fn render_args_substitutes_vad_model() {
        let got = render_args("--vad --vad-model \"%VAD_MODEL%\"", Some("C:/m/vad bin.bin"));
        assert_eq!(got, vec!["--vad", "--vad-model", "C:/m/vad bin.bin"]);
        // 无 VAD 模型时丢弃引用占位符的 token
        assert_eq!(render_args("--vad --vad-model \"%VAD_MODEL%\"", None), vec!["--vad"]);
    }

    #[test]
    fn aux_reference_contains_name_and_duration() {
        let s = aux_reference("a.mp4", 12.34, "\n[语音转写参考] 你好");
        assert!(s.contains("原始文件名: a.mp4"), "s={s}");
        assert!(s.contains("时长: 12.3 秒"), "s={s}");
        assert!(s.contains("[语音转写参考] 你好"), "s={s}");
    }
}

