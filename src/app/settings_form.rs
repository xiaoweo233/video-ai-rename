//! 设置页表单状态：把 `Settings` 映射为可编辑控件，并负责收集回 `Settings`。
//!
//! 表单本身不保存到磁盘：页面拿到 `Settings` 后用 `SettingsForm::new` 构建，
//! 保存/重置成功后用 `SettingsForm::apply_settings` 回填（归一化后的值）。

use gpui_kit::component::input::{InputState, TextareaState};
use gpui_kit::component::searchable_list::SearchableListItem;
use gpui_kit::*;

use crate::app::format;
use crate::core::types::{PromptPreset, Settings, ThemePreference};

/// Select 的通用选项：显示文案与保存值分离。
#[derive(Clone)]
pub struct Choice {
    pub value: String,
    pub title: SharedString,
}

impl Choice {
    pub fn new(value: impl Into<String>, title: impl Into<SharedString>) -> Self {
        Self { value: value.into(), title: title.into() }
    }
}

impl SearchableListItem for Choice {
    type Value = String;

    fn title(&self) -> SharedString {
        self.title.clone()
    }

    fn value(&self) -> &Self::Value {
        &self.value
    }
}
/// 设置页的全部可编辑字段。
pub struct SettingsForm {
    // ── AI 接口 ──
    pub base_url: Entity<InputState>,
    /// 当前模型 ID（Select 或手动输入的结果，保存时以此为准）。
    pub model: String,
    /// 手动输入模型 ID 的输入框（仅在「自定义模型 ID」模式下显示）。
    pub model_input: Entity<InputState>,
    pub model_manual: bool,
    pub api_key: Entity<InputState>,
    pub ai_timeout: Entity<InputState>,
    pub retry_times: Entity<InputState>,
    pub max_keyframes: Entity<InputState>,
    pub frame_max_side: Entity<InputState>,
    pub ai_workers: Entity<InputState>,
    // ── 提示词 ──
    pub system_prompt: Entity<TextareaState>,
    pub prompt: Entity<TextareaState>,
    pub prompt_presets: Vec<PromptPreset>,
    pub selected_preset: usize,
    /// 「预设名称」输入框：另存/更新时使用。
    pub preset_name: Entity<InputState>,
    // ── 命名与输出 ──
    pub include_date: bool,
    pub include_original: bool,
    pub enable_marker: bool,
    pub processed_marker: Entity<InputState>,
    pub enable_skip: bool,
    pub enable_nfo: bool,
    pub enable_srt: bool,
    pub auto_approve: bool,
    // ── 语音转写 ──
    pub enable_whisper: bool,
    pub transcribe_engine: String,
    pub transcribe_engine_path: Entity<InputState>,
    pub transcribe_model_path: Entity<InputState>,
    pub whisper_model: String,
    pub whisper_language: String,
    pub whisper_vad: bool,
    pub whisper_gpu: bool,
    pub transcribe_workers: Entity<InputState>,
    pub whisper_engine_path: Entity<InputState>,
    pub whisper_model_path: Entity<InputState>,
    pub whisper_vad_path: Entity<InputState>,
    pub whisper_args: Entity<InputState>,
    pub whisper_vad_args: Entity<InputState>,
    // ── 依赖 ──
    pub ffmpeg_path: Entity<InputState>,
    pub ffprobe_path: Entity<InputState>,
    // ── 通知 ──
    pub notifications_enabled: bool,
    pub sound_enabled: bool,
    // ── 外观 ──
    pub theme_preference: ThemePreference,
}

fn text_input(
    window: &mut Window,
    cx: &mut Context<SettingsForm>,
    placeholder: &'static str,
    value: &str,
) -> Entity<InputState> {
    let value = value.to_string();
    cx.new(|cx| InputState::new(window, cx).placeholder(placeholder).default_value(value))
}

fn number_input(
    window: &mut Window,
    cx: &mut Context<SettingsForm>,
    placeholder: &'static str,
    value: String,
) -> Entity<InputState> {
    cx.new(|cx| InputState::new(window, cx).placeholder(placeholder).default_value(value))
}

fn textarea_input(
    window: &mut Window,
    cx: &mut Context<SettingsForm>,
    value: &str,
) -> Entity<TextareaState> {
    let value = value.to_string();
    cx.new(|cx| TextareaState::new(window, cx).default_value(value))
}

impl SettingsForm {
    /// 用给定设置构建一份新表单（所有 InputState 在此创建）。
    pub fn new(window: &mut Window, cx: &mut Context<Self>, settings: &Settings) -> Self {
        let base_url = text_input(window, cx, "http://127.0.0.1:3425/v1", &settings.base_url);
        let model_value = settings.model.clone();
        let model_input = text_input(window, cx, "例如 qwen3.8-27b", &settings.model);
        let api_key_value = settings.api_key.clone();
        let api_key = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("sk-…")
                .masked(true)
                .default_value(api_key_value)
        });
        let ai_timeout = number_input(window, cx, "60", settings.ai_timeout.to_string());
        let retry_times = number_input(window, cx, "3", settings.retry_times.to_string());
        let max_keyframes = number_input(window, cx, "5", settings.max_keyframes.to_string());
        let frame_max_side = number_input(window, cx, "640", settings.frame_max_side.to_string());
        let ai_workers = number_input(window, cx, "2", settings.ai_workers.to_string());
        let system_prompt = textarea_input(window, cx, &settings.system_prompt);
        let prompt = textarea_input(window, cx, &settings.prompt);
        let processed_marker = text_input(window, cx, "AI_RENAMED", &settings.processed_marker);
        let transcribe_engine_path =
            text_input(window, cx, "留空自动查找 transcribe-cli", &settings.transcribe_engine_path);
        let transcribe_model_path =
            text_input(window, cx, "留空使用应用目录内的模型", &settings.transcribe_model_path);
        let transcribe_workers =
            number_input(window, cx, "0 表示自动", settings.transcribe_workers.to_string());
        let whisper_engine_path =
            text_input(window, cx, "留空自动查找 whisper-cli", &settings.whisper_engine_path);
        let whisper_model_path =
            text_input(window, cx, "留空使用应用目录内的模型", &settings.whisper_model_path);
        let whisper_vad_path =
            text_input(window, cx, "留空使用应用目录内的 VAD 模型", &settings.whisper_vad_path);
        let whisper_args = text_input(window, cx, "-mc 0", &settings.whisper_args);
        let whisper_vad_args = text_input(window, cx, "--vad …", &settings.whisper_vad_args);
        let ffmpeg_path = text_input(window, cx, "留空自动查找 PATH 中的 ffmpeg", &settings.ffmpeg_path);
        let ffprobe_path =
            text_input(window, cx, "留空自动查找 PATH 中的 ffprobe", &settings.ffprobe_path);

        let prompt_presets = settings.prompt_presets.clone();
        let selected_preset = 0;
        let preset_name = text_input(
            window,
            cx,
            "输入预设名称",
            &prompt_presets.first().map(|p| p.name.clone()).unwrap_or_default(),
        );

        Self {
            base_url,
            model: model_value,
            model_input,
            model_manual: false,
            api_key,
            ai_timeout,
            retry_times,
            max_keyframes,
            frame_max_side,
            ai_workers,
            system_prompt,
            prompt,
            prompt_presets,
            selected_preset,
            preset_name,
            include_date: settings.include_date,
            include_original: settings.include_original,
            enable_marker: settings.enable_marker,
            processed_marker,
            enable_skip: settings.enable_skip,
            enable_nfo: settings.enable_nfo,
            enable_srt: settings.enable_srt,
            auto_approve: settings.auto_approve,
            enable_whisper: settings.enable_whisper,
            transcribe_engine: normalize_transcribe_engine(&settings.transcribe_engine),
            transcribe_engine_path,
            transcribe_model_path,
            whisper_model: normalize_whisper_model(&settings.whisper_model),
            whisper_language: normalize_whisper_language(&settings.whisper_language),
            whisper_vad: settings.whisper_vad,
            whisper_gpu: settings.whisper_gpu,
            transcribe_workers,
            whisper_engine_path,
            whisper_model_path,
            whisper_vad_path,
            whisper_args,
            whisper_vad_args,
            ffmpeg_path,
            ffprobe_path,
            notifications_enabled: settings.notifications_enabled,
            sound_enabled: settings.sound_enabled,
            theme_preference: settings.theme_preference,
        }
    }

    /// 用给定设置回填所有控件（保存成功后的归一化值、重置后的默认值）。
    pub fn apply_settings(&mut self, window: &mut Window, cx: &mut Context<Self>, settings: &Settings) {
        let set_input = |entity: &Entity<InputState>, value: &str, window: &mut Window, cx: &mut Context<Self>| {
            let value = value.to_string();
            entity.update(cx, |state, cx| state.set_value(value, window, cx));
        };
        set_input(&self.base_url, &settings.base_url, window, cx);
        self.model = settings.model.clone();
        set_input(&self.model_input, &settings.model, window, cx);
        set_input(&self.api_key, &settings.api_key, window, cx);
        set_input(&self.ai_timeout, &settings.ai_timeout.to_string(), window, cx);
        set_input(&self.retry_times, &settings.retry_times.to_string(), window, cx);
        set_input(&self.max_keyframes, &settings.max_keyframes.to_string(), window, cx);
        set_input(&self.frame_max_side, &settings.frame_max_side.to_string(), window, cx);
        set_input(&self.ai_workers, &settings.ai_workers.to_string(), window, cx);
        set_input(&self.processed_marker, &settings.processed_marker, window, cx);
        set_input(&self.transcribe_engine_path, &settings.transcribe_engine_path, window, cx);
        set_input(&self.transcribe_model_path, &settings.transcribe_model_path, window, cx);
        set_input(&self.transcribe_workers, &settings.transcribe_workers.to_string(), window, cx);
        set_input(&self.whisper_engine_path, &settings.whisper_engine_path, window, cx);
        set_input(&self.whisper_model_path, &settings.whisper_model_path, window, cx);
        set_input(&self.whisper_vad_path, &settings.whisper_vad_path, window, cx);
        set_input(&self.whisper_args, &settings.whisper_args, window, cx);
        set_input(&self.whisper_vad_args, &settings.whisper_vad_args, window, cx);
        set_input(&self.ffmpeg_path, &settings.ffmpeg_path, window, cx);
        set_input(&self.ffprobe_path, &settings.ffprobe_path, window, cx);

        let system_prompt = settings.system_prompt.clone();
        self.system_prompt
            .update(cx, |state, cx| state.set_value(system_prompt, window, cx));
        let prompt = settings.prompt.clone();
        self.prompt
            .update(cx, |state, cx| state.set_value(prompt, window, cx));

        self.include_date = settings.include_date;
        self.include_original = settings.include_original;
        self.enable_marker = settings.enable_marker;
        self.enable_skip = settings.enable_skip;
        self.enable_nfo = settings.enable_nfo;
        self.enable_srt = settings.enable_srt;
        self.auto_approve = settings.auto_approve;
        self.enable_whisper = settings.enable_whisper;
        self.transcribe_engine = normalize_transcribe_engine(&settings.transcribe_engine);
        self.whisper_model = normalize_whisper_model(&settings.whisper_model);
        self.whisper_language = normalize_whisper_language(&settings.whisper_language);
        self.whisper_vad = settings.whisper_vad;
        self.whisper_gpu = settings.whisper_gpu;
        self.notifications_enabled = settings.notifications_enabled;
        self.sound_enabled = settings.sound_enabled;
        self.theme_preference = settings.theme_preference;
        self.prompt_presets = settings.prompt_presets.clone();
        if self.selected_preset >= self.prompt_presets.len() {
            self.selected_preset = 0;
        }
        let name = self
            .prompt_presets
            .get(self.selected_preset)
            .map(|p| p.name.clone())
            .unwrap_or_default();
        self.preset_name
            .update(cx, |state, cx| state.set_value(name, window, cx));
    }

    /// 选中一套预设，并把它的名称回填到「预设名称」输入框。
    pub fn select_preset(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(preset) = self.prompt_presets.get(index).cloned() else {
            return;
        };
        self.selected_preset = index;
        self.preset_name
            .update(cx, |state, cx| state.set_value(preset.name, window, cx));
    }

    /// 读取两个提示词文本域的当前值。
    fn current_prompts(&self, cx: &App) -> (String, String) {
        (
            self.system_prompt.read(cx).value().to_string(),
            self.prompt.read(cx).value().to_string(),
        )
    }

    /// 校验预设名称：非空、≤64 字、忽略大小写不重复（可排除正在更新的自身）。
    fn checked_preset_name(&self, cx: &App, exclude: Option<usize>) -> Result<String, String> {
        let name = self.preset_name.read(cx).value().trim().to_string();
        validate_preset_name(&self.prompt_presets, &name, exclude)
    }

    /// 用当前两个文本域另存为一套新预设，成功后选中它。
    pub fn add_preset(&mut self, cx: &mut Context<Self>) -> Result<String, String> {
        if self.prompt_presets.len() >= MAX_PROMPT_PRESETS {
            return Err(format!("提示词预设最多 {MAX_PROMPT_PRESETS} 套"));
        }
        let name = self.checked_preset_name(cx, None)?;
        let (system_prompt, prompt) = self.current_prompts(cx);
        self.prompt_presets.push(PromptPreset {
            name: name.clone(),
            system_prompt,
            prompt,
        });
        self.selected_preset = self.prompt_presets.len() - 1;
        Ok(name)
    }

    /// 用当前两个文本域与名称覆盖所选预设。
    pub fn update_preset(&mut self, cx: &mut Context<Self>) -> Result<String, String> {
        let index = self.selected_preset;
        if index >= self.prompt_presets.len() {
            return Err("请先选择要更新的预设".into());
        }
        let name = self.checked_preset_name(cx, Some(index))?;
        let (system_prompt, prompt) = self.current_prompts(cx);
        let preset = &mut self.prompt_presets[index];
        preset.name = name.clone();
        preset.system_prompt = system_prompt;
        preset.prompt = prompt;
        Ok(name)
    }

    /// 删除所选预设并修正选中下标；返回被删除的预设名。
    pub fn remove_preset(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Result<String, String> {
        let index = self.selected_preset;
        if index >= self.prompt_presets.len() {
            return Err("请先选择要删除的预设".into());
        }
        let removed = self.prompt_presets.remove(index);
        if self.prompt_presets.is_empty() {
            self.selected_preset = 0;
        } else if self.selected_preset >= self.prompt_presets.len() {
            self.selected_preset = self.prompt_presets.len() - 1;
        }
        let next_name = self
            .prompt_presets
            .get(self.selected_preset)
            .map(|p| p.name.clone())
            .unwrap_or_default();
        self.preset_name
            .update(cx, |state, cx| state.set_value(next_name, window, cx));
        Ok(removed.name)
    }

    /// 把所选预设的 system_prompt / prompt 写入两个多行输入框。
    /// 返回被应用的预设名；没有预设时返回 None。
    pub fn apply_preset(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<String> {
        let preset = self.prompt_presets.get(self.selected_preset)?.clone();
        let system_prompt = preset.system_prompt.clone();
        self.system_prompt
            .update(cx, |state, cx| state.set_value(system_prompt, window, cx));
        let prompt = preset.prompt.clone();
        self.prompt
            .update(cx, |state, cx| state.set_value(prompt, window, cx));
        Some(preset.name)
    }

    /// 读取当前 `base_url` / `api_key`（拉取模型列表用，不要求保存成功）。
    pub fn connection_fields(&self, cx: &App) -> (String, String) {
        let base_url = self.base_url.read(cx).value().to_string();
        let api_key = self.api_key.read(cx).value().to_string();
        (base_url, api_key)
    }

    /// 收集全部字段；数字解析失败时收集全部中文错误并整体拒绝保存（不部分保存）。
    pub fn to_settings(&self, cx: &App) -> Result<Settings, Vec<String>> {
        let mut errors: Vec<String> = Vec::new();
        let ai_timeout = match format::parse_u64_field("AI 请求超时（秒）", &self.ai_timeout.read(cx).value()) {
            Ok(value) => value,
            Err(error) => {
                errors.push(error);
                0
            }
        };
        let retry_times = match format::parse_u32_field("失败重试次数", &self.retry_times.read(cx).value()) {
            Ok(value) => value,
            Err(error) => {
                errors.push(error);
                0
            }
        };
        let max_keyframes = match format::parse_usize_field("最大关键帧数", &self.max_keyframes.read(cx).value()) {
            Ok(value) => value,
            Err(error) => {
                errors.push(error);
                0
            }
        };
        let frame_max_side = match format::parse_u32_field("关键帧最长边（像素）", &self.frame_max_side.read(cx).value()) {
            Ok(value) => value,
            Err(error) => {
                errors.push(error);
                0
            }
        };
        let ai_workers = match format::parse_usize_field("AI 并发数", &self.ai_workers.read(cx).value()) {
            Ok(value) => value,
            Err(error) => {
                errors.push(error);
                0
            }
        };
        let transcribe_workers = match format::parse_usize_field("转写并发数", &self.transcribe_workers.read(cx).value()) {
            Ok(value) => value,
            Err(error) => {
                errors.push(error);
                0
            }
        };
        if !errors.is_empty() {
            return Err(errors);
        }

        Ok(Settings {
            base_url: self.base_url.read(cx).value().to_string(),
            model: self.model.clone(),
            api_key: self.api_key.read(cx).value().to_string(),
            ai_timeout,
            retry_times,
            max_keyframes,
            frame_max_side,
            ai_workers,
            system_prompt: self.system_prompt.read(cx).value().to_string(),
            prompt: self.prompt.read(cx).value().to_string(),
            notifications_enabled: self.notifications_enabled,
            sound_enabled: self.sound_enabled,
            theme_preference: self.theme_preference,
            include_date: self.include_date,
            include_original: self.include_original,
            enable_marker: self.enable_marker,
            processed_marker: self.processed_marker.read(cx).value().to_string(),
            enable_skip: self.enable_skip,
            enable_nfo: self.enable_nfo,
            enable_srt: self.enable_srt,
            enable_whisper: self.enable_whisper,
            auto_approve: self.auto_approve,
            transcribe_workers,
            transcribe_engine_path: self.transcribe_engine_path.read(cx).value().to_string(),
            transcribe_model_path: self.transcribe_model_path.read(cx).value().to_string(),
            transcribe_engine: self.transcribe_engine.clone(),
            whisper_model: self.whisper_model.clone(),
            whisper_engine_path: self.whisper_engine_path.read(cx).value().to_string(),
            whisper_model_path: self.whisper_model_path.read(cx).value().to_string(),
            whisper_language: self.whisper_language.clone(),
            whisper_vad: self.whisper_vad,
            whisper_gpu: self.whisper_gpu,
            whisper_vad_path: self.whisper_vad_path.read(cx).value().to_string(),
            whisper_args: self.whisper_args.read(cx).value().to_string(),
            whisper_vad_args: self.whisper_vad_args.read(cx).value().to_string(),
            prompt_presets: self.prompt_presets.clone(),
            ffmpeg_path: self.ffmpeg_path.read(cx).value().to_string(),
            ffprobe_path: self.ffprobe_path.read(cx).value().to_string(),
        })
    }
}

/// 把未知的转写引擎归一为 `whisper`（界面只提供 whisper / sensevoice 两个选项）。
/// 提示词预设上限，与 `core::config::validate_presets` 保持一致。
pub const MAX_PROMPT_PRESETS: usize = 50;

/// 校验预设名称：非空、不超过 64 个字符、忽略大小写不与其他预设重名。
/// `exclude` 用于「更新所选预设」时排除自身。
pub fn validate_preset_name(
    presets: &[PromptPreset],
    name: &str,
    exclude: Option<usize>,
) -> Result<String, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("请输入预设名称".into());
    }
    if name.chars().count() > 64 {
        return Err("预设名称不能超过 64 个字符".into());
    }
    let lower = name.to_lowercase();
    let duplicated = presets
        .iter()
        .enumerate()
        .any(|(index, preset)| Some(index) != exclude && preset.name.trim().to_lowercase() == lower);
    if duplicated {
        return Err(format!("已存在名为「{name}」的预设，请换一个名称"));
    }
    Ok(name.to_string())
}

/// 把未知的转写引擎归一为 `whisper`（界面只提供 whisper / sensevoice 两个选项）。
pub fn normalize_transcribe_engine(value: &str) -> String {
    match value.trim() {
        "sensevoice" => "sensevoice".to_string(),
        _ => "whisper".to_string(),
    }
}

/// 把未知的 Whisper 模型归一为 `large-v3`。
pub fn normalize_whisper_model(value: &str) -> String {
    const MODELS: [&str; 5] = ["tiny", "base", "small", "large-v3", "large-v3-turbo"];
    let value = value.trim();
    if MODELS.contains(&value) {
        value.to_string()
    } else {
        "large-v3".to_string()
    }
}

/// 语言白名单来自 core；未知语言回退 auto。
pub fn normalize_whisper_language(value: &str) -> String {
    let value = value.trim();
    if crate::core::transcribe::whisper_language_supported(value) {
        value.to_string()
    } else {
        "auto".to_string()
    }
}

/// Whisper 模型选项（与 core 的 whisper_model_size 一致）。
pub const WHISPER_MODELS: [&str; 5] = ["tiny", "base", "small", "large-v3", "large-v3-turbo"];

/// 语言码的中文显示名；未列出的语言直接显示语言码。
pub fn language_label(code: &str) -> &'static str {
    match code {
        "auto" => "自动识别",
        "zh" => "中文",
        "en" => "英语",
        "ja" => "日语",
        "ko" => "韩语",
        "fr" => "法语",
        "de" => "德语",
        "es" => "西班牙语",
        "ru" => "俄语",
        "pt" => "葡萄牙语",
        "it" => "意大利语",
        "pl" => "波兰语",
        "tr" => "土耳其语",
        "ar" => "阿拉伯语",
        "hi" => "印地语",
        "th" => "泰语",
        "vi" => "越南语",
        "id" => "印尼语",
        "uk" => "乌克兰语",
        "nl" => "荷兰语",
        _ => "其他",
    }
}

#[cfg(test)]
mod tests {
    // 不要 `use super::*`：gpui_kit::* 里的 `test` 宏会遮蔽内置 `#[test]`。
    use super::validate_preset_name;
    use crate::core::types::PromptPreset;

    fn preset(name: &str) -> PromptPreset {
        PromptPreset { name: name.into(), system_prompt: String::new(), prompt: String::new() }
    }

    #[test]
    fn preset_name_must_be_non_empty_and_bounded() {
        let presets = vec![preset("默认预设")];
        assert_eq!(validate_preset_name(&presets, "  旅行  ", None).unwrap(), "旅行");
        assert!(validate_preset_name(&presets, "   ", None).is_err());
        let long = "名".repeat(65);
        assert!(validate_preset_name(&presets, &long, None).is_err());
        let just_fit = "名".repeat(64);
        assert!(validate_preset_name(&presets, &just_fit, None).is_ok());
    }

    #[test]
    fn preset_names_are_unique_ignoring_case_and_trim() {
        let presets = vec![preset("Travel"), preset("美食")];
        let err = validate_preset_name(&presets, " travel ", None).unwrap_err();
        assert!(err.contains("已存在"), "{err}");
        // 更新自身时允许沿用原名（忽略大小写与首尾空白）。
        assert_eq!(validate_preset_name(&presets, "TRAVEL", Some(0)).unwrap(), "TRAVEL");
        // 但不能改成其他预设的名字。
        assert!(validate_preset_name(&presets, "美食", Some(0)).is_err());
        assert!(validate_preset_name(&presets, "新的名字", Some(0)).is_ok());
    }
}
