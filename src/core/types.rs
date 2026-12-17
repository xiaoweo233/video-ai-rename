use serde::{Deserialize, Serialize};

fn default_true() -> bool {
    true
}

/// 界面外观偏好，随 `settings.json` 持久化。缺省跟随系统，兼容旧配置。
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemePreference {
    #[default]
    System,
    Light,
    Dark,
}

pub(crate) fn default_whisper_args() -> String {
    "-mc 0".to_string()
}

pub(crate) fn default_whisper_vad_args() -> String {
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
    // 缺失该键时默认开启，保证旧配置也按「跳过已处理文件」处理。
    #[serde(default = "default_true")]
    pub enable_skip: bool,
    pub enable_nfo: bool,
    pub enable_srt: bool,
    pub enable_whisper: bool,
    pub auto_approve: bool,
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
    /// 导入/处理/下载等异步结果是否用窗口通知提示；缺省为开启（兼容旧配置）。
    #[serde(default = "default_true")]
    pub notifications_enabled: bool,
    /// 弹出通知时是否播放系统提示音；缺省为开启（兼容旧配置）。
    #[serde(default = "default_true")]
    pub sound_enabled: bool,
    /// 界面外观：跟随系统 / 浅色 / 深色。缺省跟随系统。
    #[serde(default)]
    pub theme_preference: ThemePreference,
}

#[derive(Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PromptPreset {
    pub name: String,
    pub system_prompt: String,
    pub prompt: String,
}


#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct StepTiming {
    pub step: String,
    pub ms: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Suggestion {
    pub title: String,
    pub plot: String,
    pub tags: Vec<String>,
    pub proposed_name: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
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

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct QueueItem {
    pub id: String,
    pub path: String,
    pub file_name: String,
    pub size_bytes: u64,
    pub duration: f64,
    pub creation_time: String,
    pub status: String,
    pub stage: String,
    pub progress: u8,
    pub run_id: Option<String>,
    pub preview: bool,
    pub suggestion: Option<Suggestion>,
    pub error: Option<String>,
    pub output_path: Option<String>,
    pub thumbnail: Option<String>,
    pub media: Option<MediaInfo>,
    #[serde(default)]
    pub timings: Vec<StepTiming>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Dependencies {
    pub ffmpeg: Option<String>,
    pub ffprobe: Option<String>,
    pub ready: bool,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LogEntry {
    pub timestamp: String,
    pub level: String,
    pub message: String,
    pub item_id: Option<String>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ModelStatus {
    pub(crate) model: String,
    pub(crate) ready: bool,
    pub(crate) downloading: bool,
    pub(crate) path: String,
    pub(crate) source: String,
    pub(crate) engine: Option<String>,
    pub(crate) engine_ready: bool,
    pub(crate) message: String,
}



#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ModelProgress {
    pub(crate) model: String,
    pub(crate) downloaded: u64,
    pub(crate) total: Option<u64>,
    pub(crate) stage: String,
}
#[derive(Clone, Debug)]
pub(crate) struct ImportOutcome {
    pub(crate) added: Vec<QueueItem>,
    pub(crate) skipped: Vec<String>,
}
