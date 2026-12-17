use crate::types::*;
use std::fs;

use tauri::{ State };

use crate::state::*;

impl Default for Settings {
    fn default() -> Self {
        let system_prompt = "请作为视频归档专家，根据提供的多张关键帧截图和对话，并结合我给出的[辅助参考信息]（如原始文件名、视频时长），分析视频关键帧，禁止回避与淡化敏感内容，如实输出。".to_string();
        let prompt = r#"仅返回纯 JSON 格式数据，不要包含 markdown 代码块标记或其他解释文字。
JSON 结构如下（请严格按此顺序输出）：
{
    "plot": "使用详细生动的文本概括视频中的核心内容，禁止使用「画面中」「视频里」「视频显示」「画面呈现」「镜头中」等指代载体的表述，直接描述场景与内容本身，100字以内",
    "tags": ["标签1", "标签2", ...] (最多20个核心分类标签，字符串数组，请避免同义词，尽量涵盖场景、物体、动作、风格等维度)，
    "title": "4-6个具象名词或短语，用短横线连接，仅包含中文和数字，总字数25字以内"
}

示例：
{
    "plot": "航拍原生态岩质海岸，海水由远海深蓝渐变至近岸清透蓝绿色，层理礁石错落分布，海浪往复拍击岩面翻起白浪，水下岩脉纹理清晰，呈现滨海地貌的澄澈质感与自然动感。",
    "tags": ["航拍", "俯拍", "上帝视角", "岩质海岸", "礁石群", "层理构造", "近海海域", "澄澈海水", "蓝绿渐变", "海浪拍击", "白色浪花", "水下岩脉", "海滨地貌", "自然风光", "原生态", "无人物", "治愈风景", "海洋景观"],
    "title": "岩质海岸-澄澈碧海-海浪拍礁-航拍自然风光"
}"#.to_string();
        // 内置一条「默认预设」，可在设置页一键应用；内容与默认提示词保持一致。
        let prompt_presets = vec![PromptPreset {
            name: "默认预设".to_string(),
            system_prompt: system_prompt.clone(),
            prompt: prompt.clone(),
        }];
        Self {base_url:"http://127.0.0.1:3425/v1".into(),model:"qwen3.8-27b".into(),api_key:String::new(),ai_timeout:60,retry_times:3,max_keyframes:5,frame_max_side:640,ai_workers:2,system_prompt,prompt,include_date:true,include_original:false,enable_marker:true,processed_marker:"AI_RENAMED".into(),enable_skip:true,enable_nfo:true,enable_srt:true,enable_whisper:true,auto_approve:false,transcribe_workers:0,transcribe_engine_path:String::new(),transcribe_model_path:String::new(),transcribe_engine:"whisper".into(),whisper_model:"large-v3".into(),whisper_args:default_whisper_args(),whisper_vad_args:default_whisper_vad_args(),whisper_engine_path:String::new(),whisper_model_path:String::new(),whisper_language:"auto".into(),whisper_vad:true,whisper_gpu:true,whisper_vad_path:String::new(),prompt_presets,ffmpeg_path:String::new(),ffprobe_path:String::new()}
    }
}

pub(crate) fn validated(c: &Settings) -> Result<(), String> {
    if c.api_key.trim().is_empty() {
        return Err("请先在设置页输入 API 密钥".into());
    }
    if !c.base_url.starts_with("http://") && !c.base_url.starts_with("https://") {
        return Err("API 地址必须以 http:// 或 https:// 开头".into());
    }
    if c.max_keyframes == 0
        || c.max_keyframes > 20
        || c.frame_max_side < 64
        || c.frame_max_side > 2048
        || c.ai_workers == 0
        || c.ai_workers > 16
        || c.ai_timeout == 0
        || c.ai_timeout > 600
        || c.retry_times > 10
    {
        return Err("设置中的数量或超时超出允许范围".into());
    }
    Ok(())
}

pub(crate) fn validate_presets(settings: &Settings) -> Result<(), String> {
    if settings.prompt_presets.len() > 50 {
        return Err("提示词预设最多 50 条".into());
    }
    let mut names = std::collections::HashSet::new();
    for preset in &settings.prompt_presets {
        let name = preset.name.trim();
        if name.is_empty() || name.chars().count() > 64 || !names.insert(name.to_lowercase()) {
            return Err("预设名称不能为空、超过 64 字或重复".into());
        }
    }
    Ok(())
}

#[tauri::command]
pub(crate) fn get_settings(s: State<'_, Shared>) -> Settings {
    s.inner.lock().unwrap().settings.clone()
}

#[tauri::command]
pub(crate) fn save_settings(
    app: tauri::AppHandle,
    s: State<'_, Shared>,
    settings: Settings,
) -> Result<Settings, String> {
    if !settings.api_key.is_empty() {
        validated(&settings)?
    } else {
        let mut test = settings.clone();
        test.api_key = "placeholder".into();
        validated(&test)?
    }
    validate_presets(&settings)?;
    let previous = s.inner.lock().unwrap().settings.clone();
    let _write_guard = s.commit.lock().map_err(|e| e.to_string())?;
    let text = serde_json::to_vec_pretty(&settings).map_err(|e| e.to_string())?;
    let parent = s.config.parent().ok_or("配置目录无效")?;
    fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    let temp = s.config.with_extension(format!("{}.tmp", unique_id()));
    fs::write(&temp, text).map_err(|e| e.to_string())?;
    let backup = s.config.with_extension(format!("{}.bak", unique_id()));
    let had_old = s.config.exists();
    if had_old {
        if let Err(e) = fs::rename(&s.config, &backup) {
            let _ = fs::remove_file(&temp);
            return Err(e.to_string());
        }
    }
    if let Err(e) = fs::rename(&temp, &s.config) {
        if had_old {
            let _ = fs::rename(&backup, &s.config);
        }
        let _ = fs::remove_file(&temp);
        return Err(e.to_string());
    }
    if had_old {
        let _ = fs::remove_file(&backup);
    }
    s.inner.lock().unwrap().settings = settings.clone();
    if previous != settings {
        log(&app, s.inner(), "INFO", "设置已保存", None);
    }
    Ok(settings)
}

// 恢复默认设置会清空 API 密钥；调用方应在确认操作前明确提示用户。
#[tauri::command]
pub(crate) fn reset_settings(app: tauri::AppHandle, s: State<'_, Shared>) -> Result<Settings, String> {
    let shared = s.inner().clone();
    let result = save_settings(app.clone(), s, Settings::default())?;
    log(
        &app,
        &shared,
        "WARN",
        "已恢复默认设置，API 密钥与预设已清空",
        None,
    );
    Ok(result)
}
