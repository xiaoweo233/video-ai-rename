//! Data shapes shared with the TSX side. Every struct is serialized as camelCase JSON.

use serde::{Deserialize, Serialize};

fn default_true() -> bool {
    true
}

pub fn default_whisper_args() -> String {
    "-mc 0".to_string()
}

pub const MAX_CUSTOM_THEME_BYTES: usize = 64 * 1024;

fn default_appearance_mode() -> String {
    "system".into()
}

fn default_theme_id() -> String {
    "default".into()
}

fn valid_theme_id(id: &str) -> bool {
    matches!(
        id,
        "default" | "custom" | "b1NFH" | "b16C9" | "b2CI" | "b1fS4" | "b4sb" | "bdXi" | "bqDF"
    )
}

pub fn default_whisper_vad_args() -> String {
    "--vad --vad-model \"%VAD_MODEL%\" --vad-min-speech-duration-ms 250 --vad-min-silence-duration-ms 500 --vad-max-speech-duration-s 30 --vad-speech-pad-ms 200 --vad-threshold 0.1".to_string()
}

#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub base_url: String,
    pub model: String,
    pub api_key: String,
    pub ai_timeout: u64,
    pub retry_times: u32,
    pub max_keyframes: usize,
    pub frame_max_side: u32,
    pub ai_workers: usize,
    pub system_prompt: String,
    pub prompt: String,
    pub include_date: bool,
    pub include_original: bool,
    pub enable_marker: bool,
    pub processed_marker: String,
    #[serde(default = "default_true")]
    pub enable_skip: bool,
    pub enable_nfo: bool,
    pub enable_srt: bool,
    pub enable_whisper: bool,
    pub auto_approve: bool,
    #[serde(default = "default_appearance_mode")]
    pub appearance_mode: String,
    #[serde(default = "default_theme_id")]
    pub theme_id: String,
    #[serde(default)]
    pub custom_theme_json: String,
    #[serde(default)]
    pub transcribe_workers: usize,
    pub transcribe_engine_path: String,
    pub transcribe_model_path: String,
    pub transcribe_engine: String,
    pub whisper_model: String,
    pub whisper_engine_path: String,
    pub whisper_model_path: String,
    pub whisper_language: String,
    pub whisper_vad: bool,
    pub whisper_gpu: bool,
    pub whisper_vad_path: String,
    #[serde(default = "default_whisper_args")]
    pub whisper_args: String,
    #[serde(default = "default_whisper_vad_args")]
    pub whisper_vad_args: String,
    pub prompt_presets: Vec<PromptPreset>,
    pub ffmpeg_path: String,
    pub ffprobe_path: String,
    // TinyASR: model pack id (e.g. "zh"), language code or "auto", 0 = auto threads.
    #[serde(default = "default_tinyasr_pack")]
    pub tinyasr_pack: String,
    #[serde(default = "default_tinyasr_language")]
    pub tinyasr_language: String,
    #[serde(default)]
    pub tinyasr_threads: usize,
}

fn default_tinyasr_pack() -> String {
    "zh".into()
}

fn default_tinyasr_language() -> String {
    "auto".into()
}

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
        let prompt_presets = vec![PromptPreset {
            name: "默认预设".to_string(),
            system_prompt: system_prompt.clone(),
            prompt: prompt.clone(),
        }];
        Self {
            base_url: "http://127.0.0.1:3425/v1".into(),
            model: "qwen3.8-27b".into(),
            api_key: String::new(),
            ai_timeout: 60,
            retry_times: 3,
            max_keyframes: 5,
            frame_max_side: 640,
            ai_workers: 2,
            system_prompt,
            prompt,
            include_date: true,
            include_original: false,
            enable_marker: true,
            processed_marker: "AI_RENAMED".into(),
            enable_skip: true,
            enable_nfo: true,
            enable_srt: true,
            enable_whisper: true,
            auto_approve: false,
            appearance_mode: default_appearance_mode(),
            theme_id: default_theme_id(),
            custom_theme_json: String::new(),
            transcribe_workers: 0,
            transcribe_engine_path: String::new(),
            transcribe_model_path: String::new(),
            transcribe_engine: "auto".into(),
            whisper_model: "large-v3".into(),
            whisper_args: default_whisper_args(),
            whisper_vad_args: default_whisper_vad_args(),
            whisper_engine_path: String::new(),
            whisper_model_path: String::new(),
            whisper_language: "auto".into(),
            whisper_vad: true,
            whisper_gpu: true,
            whisper_vad_path: String::new(),
            prompt_presets,
            ffmpeg_path: String::new(),
            ffprobe_path: String::new(),
            tinyasr_pack: default_tinyasr_pack(),
            tinyasr_language: default_tinyasr_language(),
            tinyasr_threads: 0,
        }
    }
}

impl Settings {
    /// Normalize legacy values read from an older settings file.
    pub fn normalize(&mut self) {
        if self.transcribe_engine.trim().is_empty() {
            self.transcribe_engine = "auto".into();
        }
        let engine = self.transcribe_engine.trim().to_ascii_lowercase();
        if !matches!(engine.as_str(), "auto" | "tinyasr" | "whisper" | "openai-whisper") {
            self.transcribe_engine = "auto".into();
        } else {
            self.transcribe_engine = engine;
        }
        if self.tinyasr_pack.trim().is_empty() {
            self.tinyasr_pack = "zh".into();
        }
        if self.tinyasr_language.trim().is_empty() {
            self.tinyasr_language = "auto".into();
        }
        let appearance = self.appearance_mode.trim().to_ascii_lowercase();
        self.appearance_mode = match appearance.as_str() {
            "system" | "light" | "dark" => appearance,
            _ => default_appearance_mode(),
        };
        let theme = self.theme_id.trim();
        self.theme_id = if valid_theme_id(theme) {
            theme.to_string()
        } else {
            default_theme_id()
        };
        if self.theme_id == "custom" && self.custom_theme_json.trim().is_empty() {
            self.theme_id = default_theme_id();
        }
        if self.custom_theme_json.trim().is_empty() {
            self.custom_theme_json.clear();
        }
    }
}

#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PromptPreset {
    pub name: String,
    pub system_prompt: String,
    pub prompt: String,
}

#[derive(Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MediaInfo {
    pub video_codec: String,
    pub width: u32,
    pub height: u32,
    pub framerate: String,
    pub video_bitrate: String,
    pub pix_fmt: String,
    pub profile: String,
    pub video_duration: f64,
    pub aspect: String,
    pub color_space: String,
    pub color_range: String,
    pub color_transfer: String,
    pub color_primaries: String,
    pub level: String,
    pub scan_type: String,
    pub audio_codec: String,
    pub audio_channels: u32,
    pub sample_rate: String,
    pub channel_layout: String,
    pub audio_language: String,
    pub audio_bitrate: String,
}

#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Suggestion {
    pub title: String,
    pub plot: String,
    pub tags: Vec<String>,
    pub proposed_name: String,
}

/// The item fields the rename stage needs from TSX.
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RenameRequest {
    pub id: String,
    pub path: String,
    pub file_name: String,
    pub duration: f64,
    pub media: Option<MediaInfo>,
    pub suggestion: Suggestion,
    pub subtitle: Option<String>,
    pub enable_nfo: bool,
    pub enable_srt: bool,
}

/// Settings validation that does not depend on an API key (used when saving).
pub fn validate_settings(settings: &Settings) -> Result<(), String> {
    let base = settings.base_url.trim();
    if !base.starts_with("http://") && !base.starts_with("https://") {
        return Err("API 地址必须以 http:// 或 https:// 开头".into());
    }
    if base.parse::<reqwest::Url>().is_err() {
        return Err("请输入有效的 API 地址".into());
    }
    if settings.max_keyframes == 0
        || settings.max_keyframes > 20
        || settings.frame_max_side < 64
        || settings.frame_max_side > 2048
        || settings.ai_workers == 0
        || settings.ai_workers > 16
        || settings.ai_timeout == 0
        || settings.ai_timeout > 600
        || settings.retry_times > 10
        || settings.transcribe_workers > 16
        || settings.tinyasr_threads > 64
    {
        return Err("设置中的数量或超时超出允许范围".into());
    }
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
    if settings.processed_marker.chars().count() > 64 {
        return Err("处理标记不能超过 64 字".into());
    }
    if !matches!(settings.appearance_mode.trim(), "system" | "light" | "dark") {
        return Err("外观模式无效".into());
    }
    if !valid_theme_id(settings.theme_id.trim()) {
        return Err("主题预设无效".into());
    }
    if settings.custom_theme_json.len() > MAX_CUSTOM_THEME_BYTES {
        return Err("自定义主题不能超过 64 KB".into());
    }
    if settings.theme_id == "custom" {
        let parsed: serde_json::Value = serde_json::from_str(&settings.custom_theme_json)
            .map_err(|_| "自定义主题不是有效的 JSON".to_string())?;
        if !parsed.get("cssVars").is_some_and(|value| value.is_object()) {
            return Err("自定义主题必须包含 cssVars 对象".into());
        }
    }
    Ok(())
}
