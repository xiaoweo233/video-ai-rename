//! 设置页：AI 接口、提示词、命名与输出、语音转写、依赖与模型。

#[path = "settings_form.rs"]
mod settings_form;

use std::collections::HashMap;
use std::time::Instant;

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::alert::Alert;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputContentType, Textarea};
use gpui_kit::component::progress::Progress;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::radio::Radio;
use gpui_kit::component::searchable_list::SearchableVec;
use gpui_kit::component::select::{Select, SelectEvent, SelectState};
use gpui_kit::component::{Disableable as _, IconName, Selectable as _, Sizable as _, StyledExt as _, Theme};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::app::bridge;
use crate::app::dialogs;
use crate::app::format;
use crate::app::notify::{self, NotifyKind, NotifySpec};
use crate::app::theme;
use crate::core::ai;
use crate::core::config;
use crate::core::types::Settings;
use crate::core::dependencies;
use crate::core::state::{AppEvent, Shared};
use crate::core::transcribe::WHISPER_LANGUAGES;
use crate::core::types::{Dependencies, ModelStatus, ThemePreference};

use settings_form::{language_label, Choice, SettingsForm, WHISPER_MODELS};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum SettingsTab {
    Ai,
    Prompt,
    Naming,
    Transcribe,
    Dependencies,
    Notify,
    Appearance,
}

impl SettingsTab {
    pub(crate) const ALL: [SettingsTab; 7] = [
        SettingsTab::Ai,
        SettingsTab::Prompt,
        SettingsTab::Naming,
        SettingsTab::Transcribe,
        SettingsTab::Dependencies,
        SettingsTab::Notify,
        SettingsTab::Appearance,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Ai => "AI 接口",
            Self::Prompt => "提示词",
            Self::Naming => "命名与输出",
            Self::Transcribe => "语音转写",
            Self::Dependencies => "依赖与模型",
            Self::Notify => "通知",
            Self::Appearance => "外观",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum NoticeKind {
    Success,
    Error,
}

pub struct SettingsPage {
    pub(crate) backend: Shared,
    form: Option<Entity<SettingsForm>>,
    active_tab: SettingsTab,
    loaded: bool,
    notice: Option<(NoticeKind, String)>,
    busy: Option<String>,
    dep: Option<Dependencies>,
    statuses: HashMap<String, ModelStatus>,
    progress: HashMap<String, DownloadProgress>,
    models: Vec<String>,
    models_version: u64,
    selects: Option<Selects>,
    ticker_running: bool,
}

/// 设置页的四个下拉选择器。重建表单时一并重建，订阅随结构释放。
struct Selects {
    model: Entity<SelectState<SearchableVec<Choice>>>,
    engine: Entity<SelectState<SearchableVec<Choice>>>,
    whisper_model: Entity<SelectState<SearchableVec<Choice>>>,
    language: Entity<SelectState<SearchableVec<Choice>>>,
    model_version: u64,
    _subscriptions: Vec<Subscription>,
}

const CUSTOM_MODEL_ID: &str = "__custom_model_id__";

/// 一个正在进行的下载的界面快照：已下载字节、总大小（未知为 None）、阶段与网速采样。
struct DownloadProgress {
    downloaded: u64,
    total: Option<u64>,
    stage: String,
    sampler: format::SpeedSampler,
}

// ───────────────────────── 纯展示辅助 ─────────────────────────

fn section_heading(title: &'static str, desc: &'static str, theme: &Theme) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(div().text_base().font_semibold().text_color(theme.foreground).child(title))
        .child(div().text_xs().text_color(theme.muted_foreground).whitespace_normal().child(desc))
        .into_any_element()
}

fn field(label: &'static str, hint: Option<&'static str>, control: AnyElement, theme: &Theme) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap_1()
        .min_w_0()
        .child(div().text_sm().font_medium().text_color(theme.foreground).child(label))
        .child(control)
        .when_some(hint, |d, hint| {
            d.child(div().text_xs().text_color(theme.muted_foreground).whitespace_normal().child(hint))
        })
        .into_any_element()
}

#[allow(clippy::too_many_arguments)]
fn switch_row(
    id: &'static str,
    label: &'static str,
    hint: &'static str,
    checked: bool,
    disabled: bool,
    theme: &Theme,
    on_change: impl Fn(&bool, &mut Window, &mut App) + 'static,
) -> AnyElement {
    div()
        .flex()
        .items_start()
        .justify_between()
        .gap_4()
        .child(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .flex_1()
                .min_w_0()
                .child(div().text_sm().font_medium().text_color(theme.foreground).child(label))
                .child(div().text_xs().text_color(theme.muted_foreground).whitespace_normal().child(hint)),
        )
        .child(Switch::new(id).checked(checked).small().disabled(disabled).on_change(on_change))
        .into_any_element()
}

fn source_label(source: &str) -> &'static str {
    match source {
        "manual" => "手动指定",
        "app" => "应用目录",
        "existing-local" => "本地已有",
        "none" => "未找到",
        _ => "其他",
    }
}

fn stage_text(stage: &str) -> &'static str {
    match stage {
        "downloading" => "下载中",
        "complete" => "已完成",
        _ => "处理中",
    }
}

pub(crate) fn progress_label(key: &str) -> String {
    match key {
        "sensevoice-small" => "SenseVoice 模型".to_string(),
        "transcribe-cli" => "SenseVoice 转写引擎".to_string(),
        "whisper-cli" => "Whisper 引擎".to_string(),
        "whisper-vad" => "Silero VAD 模型".to_string(),
        other => match other.strip_prefix("whisper-") {
            Some(model) => format!("Whisper 模型 ggml-{model}.bin"),
            None => other.to_string(),
        },
    }
}

fn whisper_model_label(model: &str) -> &'static str {
    match model {
        "tiny" => "tiny · 约 75 MB",
        "base" => "base · 约 142 MB",
        "small" => "small · 约 466 MB",
        "large-v3" => "large-v3 · 约 3 GB",
        "large-v3-turbo" => "large-v3-turbo · 约 1.5 GB",
        _ => "未知模型",
    }
}

fn make_select<T: 'static>(
    window: &mut Window,
    cx: &mut Context<T>,
    items: Vec<Choice>,
    selected: &str,
    searchable: bool,
) -> Entity<SelectState<SearchableVec<Choice>>> {
    let selected = selected.to_string();
    cx.new(|cx| {
        let mut state = SelectState::new(SearchableVec::new(items), None, window, cx).searchable(searchable);
        if selected.is_empty() {
            state.set_selected_index(None, window, cx);
        } else {
            state.set_selected_value(&selected, window, cx);
        }
        state
    })
}

fn model_choices(models: &[String], current: &str) -> Vec<Choice> {
    let mut values: Vec<String> = Vec::new();
    if !current.trim().is_empty() {
        values.push(current.trim().to_string());
    }
    for model in models {
        if !values.iter().any(|value| value == model) {
            values.push(model.clone());
        }
    }
    let mut choices: Vec<Choice> = values
        .into_iter()
        .map(|value| Choice::new(value.clone(), value))
        .collect();
    choices.push(Choice::new(CUSTOM_MODEL_ID, "自定义模型 ID…"));
    choices
}

fn engine_choices() -> Vec<Choice> {
    vec![
        Choice::new("whisper", "Whisper（whisper.cpp）"),
        Choice::new("sensevoice", "SenseVoice（FunASR）"),
    ]
}

fn whisper_model_choices() -> Vec<Choice> {
    WHISPER_MODELS
        .iter()
        .map(|model| Choice::new(*model, whisper_model_label(model)))
        .collect()
}

fn language_choices() -> Vec<Choice> {
    WHISPER_LANGUAGES
        .iter()
        .map(|code| Choice::new(*code, language_label(code)))
        .collect()
}

fn build_selects(
    window: &mut Window,
    cx: &mut Context<SettingsPage>,
    settings: &Settings,
    models: &[String],
    version: u64,
) -> Selects {
    let model = make_select(window, cx, model_choices(models, &settings.model), &settings.model, true);
    let engine = make_select(window, cx, engine_choices(), &settings.transcribe_engine, false);
    let whisper_model = make_select(window, cx, whisper_model_choices(), &settings.whisper_model, false);
    let language = make_select(window, cx, language_choices(), &settings.whisper_language, true);
    let subscriptions = vec![
        cx.subscribe(&model, |this, _, event: &SelectEvent<SearchableVec<Choice>>, cx| {
            if let SelectEvent::Confirm(Some(value)) = event {
                if value == CUSTOM_MODEL_ID {
                    this.update_form(cx, |form, _| form.model_manual = true);
                } else {
                    let value = value.clone();
                    this.update_form(cx, |form, _| {
                        form.model = value.clone();
                        form.model_manual = false;
                    });
                }
            }
        }),
        cx.subscribe(&engine, |this, _, event: &SelectEvent<SearchableVec<Choice>>, cx| {
            if let SelectEvent::Confirm(Some(value)) = event {
                let value = value.clone();
                this.update_form(cx, |form, _| form.transcribe_engine = value.clone());
            }
        }),
        cx.subscribe(&whisper_model, |this, _, event: &SelectEvent<SearchableVec<Choice>>, cx| {
            if let SelectEvent::Confirm(Some(value)) = event {
                let value = value.clone();
                this.update_form(cx, |form, _| form.whisper_model = value.clone());
            }
        }),
        cx.subscribe(&language, |this, _, event: &SelectEvent<SearchableVec<Choice>>, cx| {
            if let SelectEvent::Confirm(Some(value)) = event {
                let value = value.clone();
                this.update_form(cx, |form, _| form.whisper_language = value.clone());
            }
        }),
    ];
    Selects {
        model,
        engine,
        whisper_model,
        language,
        model_version: version,
        _subscriptions: subscriptions,
    }
}
impl SettingsPage {
    pub fn new(window: &mut Window, cx: &mut Context<Self>, backend: Shared) -> Self {
        let settings = config::get_settings(&backend);
        let form = cx.new(|cx| SettingsForm::new(window, cx, &settings));
        let selects = Some(build_selects(window, cx, &settings, &[], 0));
        Self {
            backend,
            form: Some(form),
            active_tab: SettingsTab::Ai,
            loaded: true,
            notice: None,
            busy: None,
            dep: None,
            statuses: HashMap::new(),
            progress: HashMap::new(),
            models: Vec::new(),
            models_version: 0,
            selects,
            ticker_running: false,
        }
    }

    pub fn on_activate(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.ensure_form(window, cx);
        cx.notify();
    }

    /// 只在表单不存在（首次进入或保存/重置后）时重建；重建发生在有 window 的渲染阶段。
    fn ensure_form(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.form.is_none() || !self.loaded {
            let settings = config::get_settings(&self.backend);
            self.form = Some(cx.new(|cx| SettingsForm::new(window, cx, &settings)));
            self.selects = Some(build_selects(window, cx, &settings, &self.models, self.models_version));
            self.loaded = true;
        }
    }

    pub fn on_event(&mut self, event: &AppEvent, cx: &mut Context<Self>) {
        match event {
            AppEvent::ModelProgress(progress) => {
                let model = progress.model.clone();
                if progress.stage == "complete" {
                    self.progress.remove(&model);
                    self.refresh_statuses_for(&model, cx);
                } else {
                    let entry = self.progress.entry(model).or_insert_with(|| DownloadProgress {
                        downloaded: 0,
                        total: None,
                        stage: progress.stage.clone(),
                        sampler: format::SpeedSampler::new(),
                    });
                    entry.downloaded = progress.downloaded;
                    entry.total = progress.total;
                    entry.stage = progress.stage.clone();
                    entry.sampler.observe(progress.downloaded);
                    self.ensure_ticker(cx);
                }
                cx.notify();
            }
            AppEvent::DownloadFinished { key, error } => {
                // 完成/失败改由事件泵统一弹窗口通知，这里只清理进度并刷新状态。
                // 合并下载会连续收到多个分项事件，busy 只能由最终完成回调清空。
                self.progress.remove(key);
                if error.is_none() {
                    let status_keys: &[&'static str] = match key.as_str() {
                        "sensevoice-small" | "transcribe-cli" => &["sensevoice"],
                        "whisper-vad" => &["whisper-vad"],
                        _ if key.starts_with("whisper-") => &["whisper"],
                        _ => &[],
                    };
                    for status_key in status_keys {
                        if let Ok(status) = self.fetch_status(status_key) {
                            self.statuses.insert(status_key.to_string(), status);
                        }
                    }
                }
                cx.notify();
            }
            _ => {}
        }
    }

    /// 下载进行中时每 500ms 重绘一次，让网速数字在没有新事件时也能刷新/过期。
    fn ensure_ticker(&mut self, cx: &mut Context<Self>) {
        if self.ticker_running {
            return;
        }
        self.ticker_running = true;
        cx.spawn(async move |this, cx: &mut AsyncApp| {
            loop {
                cx.background_executor().timer(std::time::Duration::from_millis(500)).await;
                let keep = this.update(cx, |page, cx| {
                    if page.progress.is_empty() {
                        page.ticker_running = false;
                        return false;
                    }
                    let now = Instant::now();
                    for entry in page.progress.values_mut() {
                        entry.sampler.expire(now);
                    }
                    cx.notify();
                    true
                });
                if !matches!(keep, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }

    /// 下载完成后按 model key 重新检查对应的资源状态（同步文件检查，很快）。
    fn refresh_statuses_for(&mut self, model_key: &str, cx: &mut Context<Self>) {
        let keys: &[&'static str] = match model_key {
            "sensevoice-small" | "transcribe-cli" => &["sensevoice"],
            "whisper-vad" => &["whisper-vad"],
            "whisper" | "whisper-cli" => &["whisper"],
            other if other.starts_with("whisper-") => &["whisper"],
            _ => &[],
        };
        for key in keys {
            match self.fetch_status(key) {
                Ok(status) => {
                    self.statuses.insert(key.to_string(), status);
                }
                Err(error) => {
                    self.notice = Some((NoticeKind::Error, format!("刷新模型状态失败：{error}")));
                }
            }
        }
        cx.notify();
    }

    fn fetch_status(&self, key: &str) -> Result<ModelStatus, String> {
        match key {
            "sensevoice" => dependencies::check_transcription_resources(&self.backend),
            "whisper" => dependencies::check_whisper_resources(&self.backend),
            "whisper-vad" => dependencies::check_whisper_vad_resources(&self.backend),
            _ => Err("未知的检查项".to_string()),
        }
    }

    fn refresh_all_statuses(&mut self, cx: &mut Context<Self>) {
        for key in ["sensevoice", "whisper", "whisper-vad"] {
            if let Ok(status) = self.fetch_status(key) {
                self.statuses.insert(key.to_string(), status);
            }
        }
        cx.notify();
    }

    fn update_form(&mut self, cx: &mut Context<Self>, update: impl FnOnce(&mut SettingsForm, &mut Context<SettingsForm>)) {
        if let Some(form) = self.form.clone() {
            form.update(cx, |form, cx| {
                update(form, cx);
                cx.notify();
            });
        }
        cx.notify();
    }

    /// 外观选择：立即预览并持久化到 settings.json，失败时回滚。
    fn set_theme_preference(
        &mut self,
        preference: ThemePreference,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy.is_some() {
            return;
        }
        let previous = config::get_settings(&self.backend).theme_preference;
        if previous == preference {
            return;
        }
        theme::apply(preference, window.appearance(), cx);
        let backend = self.backend.clone();
        let mut next = config::get_settings(&backend);
        next.theme_preference = preference;
        match config::save_settings(backend, next) {
            Ok(saved) => {
                self.update_form(cx, |form, _| form.theme_preference = saved.theme_preference);
                self.notice = Some((
                    NoticeKind::Success,
                    format!("外观已切换为{}", theme::preference_label(saved.theme_preference)),
                ));
            }
            Err(error) => {
                theme::apply(previous, window.appearance(), cx);
                self.notice = Some((NoticeKind::Error, format!("外观设置保存失败：{error}")));
            }
        }
        cx.notify();
    }

    pub(crate) fn select_tab(&mut self, tab: SettingsTab, cx: &mut Context<Self>) {
        self.active_tab = tab;
        if tab == SettingsTab::Dependencies && self.statuses.is_empty() && self.busy.is_none() {
            self.refresh_all_statuses(cx);
        }
        cx.notify();
    }

    pub(crate) fn active_tab(&self) -> SettingsTab {
        self.active_tab
    }

    fn set_busy(&mut self, key: &str, cx: &mut Context<Self>) {
        self.busy = Some(key.to_string());
        self.notice = None;
        cx.notify();
    }

    // ───────────────────────── 保存 / 测试 / 重置 ─────────────────────────

    fn save(&mut self, then_test: bool, cx: &mut Context<Self>) {
        if self.busy.is_some() {
            return;
        }
        let Some(form) = self.form.clone() else {
            return;
        };
        let settings = match form.read(cx).to_settings(cx) {
            Ok(settings) => settings,
            Err(errors) => {
                self.notice = Some((NoticeKind::Error, format!("请检查以下字段：{}", errors.join("；"))));
                cx.notify();
                return;
            }
        };
        let backend = self.backend.clone();
        let worker = backend.clone();
        self.set_busy(if then_test { "test" } else { "save" }, cx);
        bridge::run_blocking(
            cx,
            &backend,
            move || config::save_settings(worker, settings),
            move |page, result, cx| match result {
                Ok(saved) => {
                    // 保存成功后的外观以持久化值为准（例如表单里改了外观）。
                    theme::apply(saved.theme_preference, cx.window_appearance(), cx);
                    // 用返回的归一化设置重建表单：置空后在下一次 render 懒重建。
                    page.form = None;
                    page.loaded = false;
                    page.models.clear();
                    page.models_version = page.models_version.wrapping_add(1);
                    if then_test {
                        page.busy = Some("test".to_string());
                        page.notice = Some((NoticeKind::Success, "设置已保存，正在测试连接…".to_string()));
                        let b = page.backend.clone();
                        let b2 = b.clone();
                        bridge::run_async(
                            cx,
                            &b,
                            async move { ai::test_connection(&b2).await },
                            |page, result, cx| {
                                page.busy = None;
                                page.notice = Some(match result {
                                    Ok(message) => (NoticeKind::Success, format!("设置已保存；{message}")),
                                    Err(error) => (NoticeKind::Error, format!("设置已保存，但连接测试失败：{error}")),
                                });
                                cx.notify();
                            },
                        );
                    } else {
                        page.busy = None;
                        page.notice = Some((NoticeKind::Success, "设置已保存".to_string()));
                    }
                    cx.notify();
                }
                Err(error) => {
                    page.busy = None;
                    page.notice = Some((NoticeKind::Error, error));
                    cx.notify();
                }
            },
        );
    }

    fn fetch_models(&mut self, cx: &mut Context<Self>) {
        if self.busy.is_some() {
            return;
        }
        let Some(form) = self.form.clone() else {
            return;
        };
        let (base_url, api_key) = {
            let f = form.read(cx);
            f.connection_fields(cx)
        };
        self.set_busy("models", cx);
        self.models.clear();
        let backend = self.backend.clone();
        bridge::run_async(
            cx,
            &backend,
            async move { ai::list_models(base_url, api_key).await },
            |page, result, cx| {
                page.busy = None;
                match result {
                    Ok(models) => {
                        page.models = models;
                        page.models_version = page.models_version.wrapping_add(1);
                        if page.models.is_empty() {
                            page.notice = Some((NoticeKind::Error, "接口返回了空的模型列表".to_string()));
                        }
                    }
                    Err(error) => {
                        page.notice = Some((NoticeKind::Error, format!("拉取模型列表失败：{error}")));
                    }
                }
                cx.notify();
            },
        );
    }

    fn confirm_reset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy.is_some() {
            return;
        }
        let entity = cx.entity();
        dialogs::confirm(
            window,
            cx,
            "恢复默认设置？",
            "将清空 API 密钥、提示词预设与所有自定义项，且无法撤销。",
            "恢复默认",
            move |_window, cx| {
                let _ = entity.update(cx, |page: &mut SettingsPage, cx| {
                    page.do_reset(cx);
                });
            },
        );
    }

    fn do_reset(&mut self, cx: &mut Context<Self>) {
        if self.busy.is_some() {
            return;
        }
        let backend = self.backend.clone();
        let worker = backend.clone();
        self.set_busy("reset", cx);
        bridge::run_blocking(
            cx,
            &backend,
            move || config::reset_settings(worker),
            |page, result, cx| {
                page.busy = None;
                match result {
                    Ok(saved) => {
                        theme::apply(saved.theme_preference, cx.window_appearance(), cx);
                        page.form = None;
                        page.loaded = false;
                        page.models.clear();
                        page.models_version = page.models_version.wrapping_add(1);
                        page.statuses.clear();
                        page.progress.clear();
                        page.notice = Some((NoticeKind::Success, "已恢复默认设置（API 密钥与预设已清空）".to_string()));
                    }
                    Err(error) => {
                        page.notice = Some((NoticeKind::Error, format!("恢复默认设置失败：{error}")));
                    }
                }
                cx.notify();
            },
        );
    }

    // ───────────────────────── 依赖与模型 ─────────────────────────

    fn check_dependencies(&mut self, cx: &mut Context<Self>) {
        if self.busy.is_some() {
            return;
        }
        let backend = self.backend.clone();
        let worker = backend.clone();
        self.set_busy("deps", cx);
        bridge::run_blocking(
            cx,
            &backend,
            move || dependencies::check_dependencies(worker),
            |page, dep, cx| {
                page.busy = None;
                page.dep = Some(dep);
                cx.notify();
            },
        );
    }

    fn check_status(&mut self, key: &'static str, cx: &mut Context<Self>) {
        if self.busy.is_some() {
            return;
        }
        let backend = self.backend.clone();
        let worker = backend.clone();
        self.set_busy(&format!("check:{key}"), cx);
        bridge::run_blocking(
            cx,
            &backend,
            move || match key {
                "sensevoice" => dependencies::check_transcription_resources(&worker),
                "whisper" => dependencies::check_whisper_resources(&worker),
                "whisper-vad" => dependencies::check_whisper_vad_resources(&worker),
                _ => Err("未知的检查项".to_string()),
            },
            move |page, result, cx| {
                page.busy = None;
                match result {
                    Ok(status) => {
                        page.statuses.insert(key.to_string(), status);
                    }
                    Err(error) => {
                        page.notice = Some((NoticeKind::Error, format!("检查失败：{error}")));
                    }
                }
                cx.notify();
            },
        );
    }

    fn start_download(&mut self, key: &'static str, cx: &mut Context<Self>) {
        if self.busy.is_some() {
            return;
        }
        let backend = self.backend.clone();
        let worker = backend.clone();
        let busy_key = format!("download:{key}");
        self.set_busy(&busy_key, cx);
        self.progress.clear();
        match key {
            "sensevoice-bundle" => {
                bridge::run_async(
                    cx,
                    &backend,
                    async move { dependencies::download_sensevoice_bundle(worker).await },
                    |page, result, cx| page.finish_download("sensevoice", result, cx),
                );
            }
            "whisper-bundle" => {
                let model = config::get_settings(&self.backend).whisper_model.clone();
                bridge::run_async(
                    cx,
                    &backend,
                    async move { dependencies::download_whisper_bundle(worker, model).await },
                    |page, result, cx| page.finish_download("whisper", result, cx),
                );
            }
            "whisper-vad" => {
                bridge::run_async(
                    cx,
                    &backend,
                    async move { dependencies::download_whisper_vad_model(worker).await },
                    |page, result, cx| page.finish_download("whisper-vad", result, cx),
                );
            }
            _ => {
                self.busy = None;
                cx.notify();
            }
        }
    }
    fn finish_download(&mut self, status_key: &'static str, result: Result<ModelStatus, String>, cx: &mut Context<Self>) {
        self.busy = None;
        self.progress.clear();
        // 完成/失败提示由事件泵以窗口通知呈现；这里只更新状态，避免双重提示。
        // 合并下载即使有一项失败，也要把已成功安装的部分反映到卡片上。
        let _ = result;
        if let Ok(status) = self.fetch_status(status_key) {
            self.statuses.insert(status_key.to_string(), status);
        }
        cx.notify();
    }

    // ───────────────────────── 渲染：外壳 ─────────────────────────

    fn render_notice(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (kind, message) = self.notice.as_ref()?;
        let alert = match kind {
            NoticeKind::Success => Alert::success("settings-notice-success", message.clone()),
            NoticeKind::Error => Alert::error("settings-notice-error", message.clone()),
        };
        Some(
            alert
                .on_close(cx.listener(|this, _, _, cx| {
                    this.notice = None;
                    cx.notify();
                }))
                .into_any_element(),
        )
    }

    fn render_footer(&self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let busy = self.busy.clone();
        let any_busy = busy.is_some();
        div()
            .flex_none()
            .flex()
            .items_center()
            .gap_2()
            .px_6()
            .py_3()
            .border_t_1()
            .border_color(theme.border)
            .child(
                Button::new("settings-save")
                    .primary()
                    .small()
                    .icon(IconName::Check)
                    .label("保存设置")
                    .tooltip("校验并保存全部设置（不会部分保存）")
                    .loading(busy.as_deref() == Some("save"))
                    .disabled(any_busy)
                    .on_click(cx.listener(|this, _, _, cx| this.save(false, cx))),
            )
            .child(
                Button::new("settings-reset")
                    .outline()
                    .small()
                    .icon(IconName::Undo2)
                    .label("恢复默认设置")
                    .tooltip("清空 API 密钥与预设并恢复全部默认值")
                    .loading(busy.as_deref() == Some("reset"))
                    .disabled(any_busy)
                    .on_click(cx.listener(|this, _, window, cx| this.confirm_reset(window, cx))),
            )
            .child(div().flex_1())
            .child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child("修改后点击「保存设置」生效；未保存的修改不会影响正在运行的任务"),
            )
            .into_any_element()
    }

    fn tab_card(&self, theme: &Theme) -> Div {
        div()
            .flex()
            .flex_col()
            .gap_4()
            .p_6()
            .rounded_lg()
            .border_1()
            .border_color(theme.border)
            .bg(theme.background)
    }

    // ───────────────────────── 渲染：AI 接口 ─────────────────────────

    fn render_ai_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let Some(form) = self.form.clone() else {
            return div().into_any_element();
        };
        let busy = self.busy.clone();
        let any_busy = busy.is_some();
        let (base_url_input, model_input, api_key_input, ai_timeout_input, retry_times_input, max_keyframes_input, frame_max_side_input, ai_workers_input, current_model, model_manual) = {
            let f = form.read(cx);
            (
                f.base_url.clone(),
                f.model_input.clone(),
                f.api_key.clone(),
                f.ai_timeout.clone(),
                f.retry_times.clone(),
                f.max_keyframes.clone(),
                f.frame_max_side.clone(),
                f.ai_workers.clone(),
                f.model.clone(),
                f.model_manual,
            )
        };
        if let Some(selects) = &mut self.selects {
            if selects.model_version != self.models_version {
                let items = model_choices(&self.models, &current_model);
                let entity = selects.model.clone();
                let current = current_model.clone();
                entity.update(cx, |state, cx| {
                    state.set_items(SearchableVec::new(items), window, cx);
                    if current.is_empty() {
                        state.set_selected_index(None, window, cx);
                    } else {
                        state.set_selected_value(&current, window, cx);
                    }
                });
                selects.model_version = self.models_version;
            }
        }
        let model_select = self.selects.as_ref().map(|selects| selects.model.clone());

        let mut card = self
            .tab_card(&theme)
            .child(section_heading("接口与模型", "OpenAI 兼容接口：/chat/completions 用于分析，/models 用于测试连接与拉取模型列表。", &theme))
            .child(field("API 地址", Some("例如 http://127.0.0.1:3425/v1 或 https://api.example.com/v1"), Input::new(&base_url_input).w_full().into_any_element(), &theme))
            .child(field("API 密钥", Some("仅保存在本机设置文件中；留空表示接口不需要密钥"), Input::new(&api_key_input).w_full().content_type(InputContentType::Password).mask_toggle().into_any_element(), &theme))
            .child(field(
                "模型",
                Some("从已拉取的模型列表选择；需要任意模型 ID 时选择「自定义模型 ID…」"),
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .when_some(model_select, |d, select| {
                        d.child(Select::new(&select).w_full().placeholder("先拉取模型列表，或选择自定义模型 ID"))
                    })
                    .when(model_manual, |d| {
                        d.child(Input::new(&model_input).w_full().into_any_element()).child(
                            Button::new("settings-model-use-list")
                                .ghost()
                                .small()
                                .label("从列表选择")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    let value = this
                                        .form
                                        .as_ref()
                                        .map(|form| form.read(cx).model_input.read(cx).value().trim().to_string())
                                        .unwrap_or_default();
                                    this.update_form(cx, move |form, _| {
                                        form.model = value.clone();
                                        form.model_manual = false;
                                    });
                                    this.models_version = this.models_version.wrapping_add(1);
                                    cx.notify();
                                })),
                        )
                    })
                    .into_any_element(),
                &theme,
            ))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(
                        Button::new("settings-test-connection")
                            .outline()
                            .small()
                            .icon(IconName::Check)
                            .label("保存并测试连接")
                            .tooltip("先校验并保存全部设置，再请求 /models 测试连接")
                            .loading(busy.as_deref() == Some("test"))
                            .disabled(any_busy)
                            .on_click(cx.listener(|this, _, _, cx| this.save(true, cx))),
                    )
                    .child(
                        Button::new("settings-fetch-models")
                            .outline()
                            .small()
                            .icon(IconName::RefreshCw)
                            .label("拉取模型列表")
                            .tooltip("用当前填写的地址与密钥请求 /models，不会自动保存")
                            .loading(busy.as_deref() == Some("models"))
                            .disabled(any_busy)
                            .on_click(cx.listener(|this, _, _, cx| this.fetch_models(cx))),
                    ),
            );

        let card2 = self
            .tab_card(&theme)
            .child(section_heading("请求与并发", "控制单次 AI 请求的等待时间、重试次数、关键帧数量与并发分析数。", &theme))
            .child(
                div()
                    .flex()
                    .gap_4()
                    .child(div().flex_1().min_w_0().child(field("AI 请求超时（秒）", Some("1–600，单次请求的等待上限"), Input::new(&ai_timeout_input).w_full().into_any_element(), &theme)))
                    .child(div().flex_1().min_w_0().child(field("失败重试次数", Some("0–10，网络或解析失败时重试"), Input::new(&retry_times_input).w_full().into_any_element(), &theme))),
            )
            .child(
                div()
                    .flex()
                    .gap_4()
                    .child(div().flex_1().min_w_0().child(field("最大关键帧数", Some("1–20，每段视频最多送给 AI 的帧数"), Input::new(&max_keyframes_input).w_full().into_any_element(), &theme)))
                    .child(div().flex_1().min_w_0().child(field("关键帧最长边（像素）", Some("64–2048，帧图片缩放后的最长边"), Input::new(&frame_max_side_input).w_full().into_any_element(), &theme))),
            )
            .child(field("AI 并发数", Some("1–16，同时分析的条目数；越大越快，但更占接口额度"), Input::new(&ai_workers_input).w_full().into_any_element(), &theme));

        div().flex().flex_col().gap_4().child(card).child(card2).into_any_element()
    }

    // ───────────────────────── 渲染：提示词 ─────────────────────────

    fn render_prompt_tab(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let Some(form) = self.form.clone() else {
            return div().into_any_element();
        };
        let busy = self.busy.is_some();
        let (system_prompt, prompt, presets, selected_preset) = {
            let f = form.read(cx);
            (
                f.system_prompt.clone(),
                f.prompt.clone(),
                f.prompt_presets.clone(),
                f.selected_preset,
            )
        };

        let card1 = self
            .tab_card(&theme)
            .child(section_heading("系统提示词", "定义 AI 的角色、输出格式与约束；修改后点击底部「保存设置」生效。", &theme))
            .child(Textarea::new(&system_prompt).h(px(180.)).w_full());
        let card2 = self
            .tab_card(&theme)
            .child(section_heading("用户提示词", "说明如何根据关键帧、语音转写与元数据生成标题、简介与标签。", &theme))
            .child(Textarea::new(&prompt).h(px(180.)).w_full());

        let preset_name = form.read(cx).preset_name.clone();
        let mut preset_card = self.tab_card(&theme).child(section_heading(
            "提示词预设",
            "可保存多套命名提示词：调整上方两个输入框与预设名称后，另存为新预设或更新所选预设；修改后点击底部「保存设置」生效。",
            &theme,
        ));
        if presets.is_empty() {
            preset_card = preset_card.child(
                div()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child("还没有提示词预设。填写名称后点击「另存为新预设」，即可保存当前两段提示词。"),
            );
        } else {
            let mut chips = div().flex().flex_wrap().gap_2();
            for (index, preset) in presets.iter().enumerate() {
                let selected = index == selected_preset;
                chips = chips.child(
                    Button::new(("settings-preset", index))
                        .label(preset.name.clone())
                        .outline()
                        .small()
                        .selected(selected)
                        .when(selected, |b| b.text_color(theme.primary))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            if let Some(form) = this.form.clone() {
                                form.update(cx, |f, cx| f.select_preset(index, window, cx));
                            }
                            cx.notify();
                        })),
                );
            }
            preset_card = preset_card.child(chips);
        }
        let has_selected = !presets.is_empty() && selected_preset < presets.len();
        let current_name = presets.get(selected_preset).map(|p| p.name.clone()).unwrap_or_default();
        preset_card = preset_card
            .child(field(
                "预设名称",
                Some("最多 64 个字符；不能与已有预设重名（忽略大小写）"),
                Input::new(&preset_name).w_full().into_any_element(),
                &theme,
            ))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(
                        Button::new("settings-apply-preset")
                            .outline()
                            .small()
                            .icon(IconName::ArrowDown)
                            .label("应用预设")
                            .tooltip("把所选预设的提示词写入上方两个输入框")
                            .disabled(busy || !has_selected)
                            .on_click(cx.listener(|this, _, window, cx| {
                                let mut applied: Option<String> = None;
                                this.update_form(cx, |f, cx| {
                                    applied = f.apply_preset(window, cx);
                                });
                                if let Some(name) = applied {
                                    this.notice = Some((NoticeKind::Success, format!("已应用预设「{name}」，保存后生效")));
                                }
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("settings-preset-add")
                            .outline()
                            .small()
                            .icon(IconName::Plus)
                            .label("另存为新预设")
                            .tooltip("用当前两段提示词与预设名称创建一套新预设")
                            .disabled(busy)
                            .on_click(cx.listener(|this, _, _, cx| {
                                let Some(form) = this.form.clone() else { return; };
                                let result = form.update(cx, |f, cx| f.add_preset(cx));
                                this.notice = Some(match result {
                                    Ok(name) => (NoticeKind::Success, format!("已另存为预设「{name}」，保存设置后生效")),
                                    Err(error) => (NoticeKind::Error, error),
                                });
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("settings-preset-update")
                            .outline()
                            .small()
                            .icon(IconName::Check)
                            .label("更新所选预设")
                            .tooltip("用当前提示词与名称覆盖所选预设")
                            .disabled(busy || !has_selected)
                            .on_click(cx.listener(|this, _, _, cx| {
                                let Some(form) = this.form.clone() else { return; };
                                let result = form.update(cx, |f, cx| f.update_preset(cx));
                                this.notice = Some(match result {
                                    Ok(name) => (NoticeKind::Success, format!("已更新预设「{name}」，保存设置后生效")),
                                    Err(error) => (NoticeKind::Error, error),
                                });
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("settings-preset-remove")
                            .ghost()
                            .small()
                            .icon(IconName::Delete)
                            .label("删除预设")
                            .tooltip("从列表中删除所选预设；保存设置后生效")
                            .disabled(busy || !has_selected)
                            .on_click(cx.listener(|this, _, window, cx| {
                                let Some(form) = this.form.clone() else { return; };
                                let result = form.update(cx, |f, cx| f.remove_preset(window, cx));
                                this.notice = Some(match result {
                                    Ok(name) => (NoticeKind::Success, format!("已删除预设「{name}」，保存设置后生效")),
                                    Err(error) => (NoticeKind::Error, error),
                                });
                                cx.notify();
                            })),
                    ),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .when(!has_selected, |d| d.child("当前没有选中预设。"))
                    .when(has_selected, |d| d.child(format!("当前选中：{current_name} · 共 {} 套", presets.len()))),
            );

        div().flex().flex_col().gap_4().child(card1).child(card2).child(preset_card).into_any_element()
    }

    // ───────────────────────── 渲染：命名与输出 ─────────────────────────

    fn render_naming_tab(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let Some(form) = self.form.clone() else {
            return div().into_any_element();
        };
        let busy = self.busy.is_some();
        let (include_date, include_original, enable_marker, processed_marker_input, enable_skip, enable_nfo, enable_srt, auto_approve) = {
            let f = form.read(cx);
            (
                f.include_date,
                f.include_original,
                f.enable_marker,
                f.processed_marker.clone(),
                f.enable_skip,
                f.enable_nfo,
                f.enable_srt,
                f.auto_approve,
            )
        };
        let card = self
            .tab_card(&theme)
            .child(section_heading("命名与输出", "控制建议文件名的组成、已处理文件的跳过规则，以及随视频生成的附加文件。", &theme))
            .child(switch_row(
                "settings-include-date",
                "文件名包含日期",
                "在标题前加上视频创建日期（YYYYMMDD-HHMM）",
                include_date,
                busy,
                &theme,
                cx.listener(|this, checked: &bool, _, cx| {
                    let value = *checked;
                    this.update_form(cx, |f, _| f.include_date = value);
                }),
            ))
            .child(switch_row(
                "settings-include-original",
                "文件名保留原名",
                "在标题末尾附加原文件名，便于对照",
                include_original,
                busy,
                &theme,
                cx.listener(|this, checked: &bool, _, cx| {
                    let value = *checked;
                    this.update_form(cx, |f, _| f.include_original = value);
                }),
            ))
            .child(switch_row(
                "settings-enable-marker",
                "添加已处理标记",
                "在文件名末尾追加处理标记，便于识别已处理过的文件",
                enable_marker,
                busy,
                &theme,
                cx.listener(|this, checked: &bool, _, cx| {
                    let value = *checked;
                    this.update_form(cx, |f, _| f.enable_marker = value);
                }),
            ))
            .child(field(
                "处理标记",
                Some("例如 AI_RENAMED；仅在开启「添加已处理标记」时生效"),
                Input::new(&processed_marker_input).w_full().into_any_element(),
                &theme,
            ))
            .child(switch_row(
                "settings-enable-skip",
                "导入时跳过已处理文件",
                "文件名中已包含处理标记的视频不会进入队列",
                enable_skip,
                busy,
                &theme,
                cx.listener(|this, checked: &bool, _, cx| {
                    let value = *checked;
                    this.update_form(cx, |f, _| f.enable_skip = value);
                }),
            ))
            .child(switch_row(
                "settings-enable-nfo",
                "生成 NFO 元数据文件",
                "改名成功后写入同名 .nfo，包含标题、简介与标签",
                enable_nfo,
                busy,
                &theme,
                cx.listener(|this, checked: &bool, _, cx| {
                    let value = *checked;
                    this.update_form(cx, |f, _| f.enable_nfo = value);
                }),
            ))
            .child(switch_row(
                "settings-enable-srt",
                "生成 SRT 字幕文件",
                "启用语音转写时，将转写结果写入同名 .srt",
                enable_srt,
                busy,
                &theme,
                cx.listener(|this, checked: &bool, _, cx| {
                    let value = *checked;
                    this.update_form(cx, |f, _| f.enable_srt = value);
                }),
            ))
            .child(switch_row(
                "settings-auto-approve",
                "自动通过并直接改名",
                "跳过人工确认；请确认提示词与模型可靠后再开启",
                auto_approve,
                busy,
                &theme,
                cx.listener(|this, checked: &bool, _, cx| {
                    let value = *checked;
                    this.update_form(cx, |f, _| f.auto_approve = value);
                }),
            ));

        div().flex().flex_col().gap_4().child(card).into_any_element()
    }

    // ───────────────────────── 渲染：语音转写 ─────────────────────────

    fn render_transcribe_tab(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let Some(form) = self.form.clone() else {
            return div().into_any_element();
        };
        let busy = self.busy.is_some();
        let (
            enable_whisper,
            whisper_vad,
            whisper_gpu,
            transcribe_workers_input,
            whisper_args_input,
            whisper_vad_args_input,
            whisper_engine_path_input,
            whisper_model_path_input,
            whisper_vad_path_input,
            transcribe_engine_path_input,
            transcribe_model_path_input,
        ) = {
            let f = form.read(cx);
            (
                f.enable_whisper,
                f.whisper_vad,
                f.whisper_gpu,
                f.transcribe_workers.clone(),
                f.whisper_args.clone(),
                f.whisper_vad_args.clone(),
                f.whisper_engine_path.clone(),
                f.whisper_model_path.clone(),
                f.whisper_vad_path.clone(),
                f.transcribe_engine_path.clone(),
                f.transcribe_model_path.clone(),
            )
        };

        let Some(selects) = self.selects.as_ref() else {
            return div().into_any_element();
        };
        let engine_select = selects.engine.clone();
        let whisper_model_select = selects.whisper_model.clone();
        let language_select = selects.language.clone();
        let card1 = self
            .tab_card(&theme)
            .child(section_heading("语音转写", "用语音识别补充 AI 命名依据；未启用时仅分析关键帧与元数据。", &theme))
            .child(switch_row(
                "settings-enable-whisper",
                "启用语音转写",
                "分析时先转写音频，再把转写文本与关键帧一起交给 AI",
                enable_whisper,
                busy,
                &theme,
                cx.listener(|this, checked: &bool, _, cx| {
                    let value = *checked;
                    this.update_form(cx, |f, _| f.enable_whisper = value);
                }),
            ))
            .child(field("转写引擎", Some("Whisper 通过 whisper.cpp 运行；SenseVoice 通过 transcribe-cli 运行"), Select::new(&engine_select).w_full().into_any_element(), &theme))
            .child(field("转写并发数", Some("0 表示自动；数值越大越占内存与显存"), Input::new(&transcribe_workers_input).w_full().into_any_element(), &theme));

        let card2 = self
            .tab_card(&theme)
            .child(section_heading("Whisper（whisper.cpp）", "选择 Whisper 引擎时使用；模型与引擎可在「依赖与模型」页下载。", &theme))
            .child(field("Whisper 模型", Some("模型越大越准确，也越占内存与显存"), Select::new(&whisper_model_select).w_full().into_any_element(), &theme))
            .child(field("识别语言", Some("自动识别适合多语言视频；指定语言通常更准确"), Select::new(&language_select).w_full().into_any_element(), &theme))
            .child(switch_row(
                "settings-whisper-gpu",
                "使用 GPU（CUDA）",
                "需要 NVIDIA 显卡与 CUDA 运行库；失败时关闭改用 CPU",
                whisper_gpu,
                busy,
                &theme,
                cx.listener(|this, checked: &bool, _, cx| {
                    let value = *checked;
                    this.update_form(cx, |f, _| f.whisper_gpu = value);
                }),
            ))
            .child(switch_row(
                "settings-whisper-vad",
                "跳过静音片段（Silero VAD）",
                "需要 VAD 模型；未就绪时照常转写，仅不跳过静音",
                whisper_vad,
                busy,
                &theme,
                cx.listener(|this, checked: &bool, _, cx| {
                    let value = *checked;
                    this.update_form(cx, |f, _| f.whisper_vad = value);
                }),
            ))
            .child(field("Whisper 附加参数", Some("例如 -mc 0；留空使用默认值"), Input::new(&whisper_args_input).w_full().into_any_element(), &theme))
            .child(field("VAD 附加参数", Some("例如 --vad …；留空使用默认值"), Input::new(&whisper_vad_args_input).w_full().into_any_element(), &theme))
            .child(field("Whisper 引擎路径（whisper-cli）", Some("留空自动查找应用目录与 PATH"), Input::new(&whisper_engine_path_input).w_full().into_any_element(), &theme))
            .child(field("Whisper 模型路径", Some("留空使用应用目录内的模型"), Input::new(&whisper_model_path_input).w_full().into_any_element(), &theme))
            .child(field("Silero VAD 模型路径", Some("留空使用应用目录内的 VAD 模型"), Input::new(&whisper_vad_path_input).w_full().into_any_element(), &theme));

        let card3 = self
            .tab_card(&theme)
            .child(section_heading("SenseVoice（FunASR）", "选择 SenseVoice 引擎时使用；模型与引擎可在「依赖与模型」页下载。", &theme))
            .child(field("转写引擎路径（transcribe-cli）", Some("留空自动查找应用目录与 PATH"), Input::new(&transcribe_engine_path_input).w_full().into_any_element(), &theme))
            .child(field("SenseVoice 模型路径", Some("留空使用应用目录内的 GGUF 模型"), Input::new(&transcribe_model_path_input).w_full().into_any_element(), &theme));

        div().flex().flex_col().gap_4().child(card1).child(card2).child(card3).into_any_element()
    }

    // ───────────────────────── 渲染：依赖与模型 ─────────────────────────

    fn render_status_block(
        &self,
        key: &'static str,
        title: &'static str,
        theme: &Theme,
        buttons: Vec<AnyElement>,
        progress_keys: &[String],
    ) -> AnyElement {
        let status = self.statuses.get(key);
        let (badge, badge_color) = match status {
            Some(s) if s.ready => ("已就绪", theme.success),
            Some(s) if s.downloading => ("下载中", theme.info),
            Some(_) => ("未就绪", theme.warning),
            None => ("未检查", theme.muted_foreground),
        };
        let mut block = div()
            .flex()
            .flex_col()
            .gap_3()
            .p_6()
            .rounded_lg()
            .border_1()
            .border_color(theme.border)
            .bg(theme.background)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().text_base().font_semibold().text_color(theme.foreground).child(title))
                    .child(
                        div()
                            .px(px(6.))
                            .py(px(1.))
                            .rounded(px(4.))
                            .text_xs()
                            .font_medium()
                            .text_color(badge_color)
                            .bg(badge_color.opacity(0.12))
                            .border_1()
                            .border_color(badge_color.opacity(0.35))
                            .child(badge),
                    ),
            );
        if let Some(s) = status {
            block = block.child(
                div()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .whitespace_normal()
                    .child(s.message.clone()),
            );
            let mut meta = div().flex().flex_col().gap_1();
            if !s.path.is_empty() {
                meta = meta.child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .font_family(theme.mono_font_family.clone())
                        .whitespace_normal()
                        .child(format!("模型路径：{}", s.path)),
                );
            }
            if let Some(engine) = &s.engine {
                meta = meta.child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .font_family(theme.mono_font_family.clone())
                        .whitespace_normal()
                        .child(format!("引擎路径：{engine}")),
                );
            }
            meta = meta.child(
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(format!("来源：{}", source_label(&s.source))),
            );
            block = block.child(meta);
        }
        for key in progress_keys {
            if let Some(entry) = self.progress.get(key) {
                let downloaded = entry.downloaded;
                let total = entry.total.filter(|t| *t > 0);
                let pct = total.map(|t| ((downloaded as f64 / t as f64) * 100.0).clamp(0.0, 100.0) as f32);
                let detail = match total {
                    Some(t) => format!("{} / {}", format::format_bytes(downloaded), format::format_bytes(t)),
                    None => format!("已下载 {} / 未知大小", format::format_bytes(downloaded)),
                };
                let percent_text = match pct {
                    Some(p) => format!("{p:.1}%"),
                    None => "大小未知".to_string(),
                };
                let speed_text = format!("网速 {}", format::format_speed(entry.sampler.speed_bps().unwrap_or(f64::NAN)));
                block = block.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(format!("{} · {}", progress_label(key), stage_text(&entry.stage)))
                                .child(percent_text),
                        )
                        .child(
                            Progress::new((ElementId::from("settings-progress"), key.clone()))
                                .value(pct.unwrap_or(0.))
                                .loading(pct.is_none())
                                .w_full(),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(detail)
                                .child(speed_text),
                        ),
                );
            }
        }
        block
            .child(div().flex().flex_wrap().items_center().gap_2().children(buttons))
            .into_any_element()
    }

    fn render_deps_tab(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let Some(form) = self.form.clone() else {
            return div().into_any_element();
        };
        let busy = self.busy.clone();
        let any_busy = busy.is_some();
        let (ffmpeg_input, ffprobe_input) = {
            let f = form.read(cx);
            (f.ffmpeg_path.clone(), f.ffprobe_path.clone())
        };
        let saved_whisper_model = config::get_settings(&self.backend).whisper_model.clone();
        let (sensevoice_engine_missing, sensevoice_model_missing) =
            dependencies::sensevoice_parts(&self.backend);
        let (whisper_engine_missing, whisper_model_missing) =
            dependencies::whisper_parts(&self.backend, &saved_whisper_model);
        let vad_ready = self.statuses.get("whisper-vad").map(|s| s.ready).unwrap_or(false);
        let sensevoice_busy = busy.as_deref() == Some("download:sensevoice-bundle");
        let whisper_busy = busy.as_deref() == Some("download:whisper-bundle");
        let vad_busy = busy.as_deref() == Some("download:whisper-vad");

        let mut tools_card = self
            .tab_card(&theme)
            .child(section_heading("外部工具", "ffmpeg / ffprobe 用于读取媒体信息、提取关键帧与转写音频；路径修改后请先保存设置再检查。", &theme))
            .child(field("ffmpeg 路径", Some("留空自动查找 PATH 中的 ffmpeg"), Input::new(&ffmpeg_input).w_full().into_any_element(), &theme))
            .child(field("ffprobe 路径", Some("留空自动查找 PATH 中的 ffprobe"), Input::new(&ffprobe_input).w_full().into_any_element(), &theme))
            .child(
                Button::new("settings-check-deps")
                    .outline()
                    .small()
                    .icon(IconName::RefreshCw)
                    .label("检查依赖")
                    .loading(busy.as_deref() == Some("deps"))
                    .disabled(any_busy)
                    .on_click(cx.listener(|this, _, _, cx| this.check_dependencies(cx))),
            );
        if let Some(dep) = &self.dep {
            let color = if dep.ready { theme.success } else { theme.danger };
            tools_card = tools_card.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_sm()
                            .font_medium()
                            .text_color(color)
                            .child(if dep.ready { "ffmpeg 与 ffprobe 已就绪" } else { "缺少 ffmpeg 或 ffprobe" }),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .font_family(theme.mono_font_family.clone())
                            .whitespace_normal()
                            .child(format!("ffmpeg：{}", dep.ffmpeg.clone().unwrap_or_else(|| "未找到".to_string()))),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .font_family(theme.mono_font_family.clone())
                            .whitespace_normal()
                            .child(format!("ffprobe：{}", dep.ffprobe.clone().unwrap_or_else(|| "未找到".to_string()))),
                    ),
            );
        }

        let mut sensevoice_buttons = vec![
            Button::new("settings-check-sensevoice")
                .outline()
                .small()
                .icon(IconName::RefreshCw)
                .label("检查状态")
                .loading(busy.as_deref() == Some("check:sensevoice"))
                .disabled(any_busy)
                .on_click(cx.listener(|this, _, _, cx| this.check_status("sensevoice", cx)))
                .into_any_element(),
        ];
        if sensevoice_engine_missing || sensevoice_model_missing {
            let label = if sensevoice_engine_missing && sensevoice_model_missing {
                "下载模型与引擎"
            } else if sensevoice_model_missing {
                "下载 SenseVoice 模型"
            } else {
                "下载转写引擎"
            };
            sensevoice_buttons.push(
                Button::new("settings-download-sensevoice")
                    .outline()
                    .small()
                    .icon(IconName::ArrowDown)
                    .label(label)
                    .tooltip("一次补齐缺失的模型与引擎；已就绪的部分自动跳过")
                    .loading(sensevoice_busy)
                    .disabled(any_busy)
                    .on_click(cx.listener(|this, _, _, cx| this.start_download("sensevoice-bundle", cx)))
                    .into_any_element(),
            );
        }
        let sensevoice_keys = vec!["sensevoice-small".to_string(), "transcribe-cli".to_string()];
        let sensevoice_card = self.render_status_block("sensevoice", "SenseVoice 模型", &theme, sensevoice_buttons, &sensevoice_keys);

        let mut whisper_buttons = vec![
            Button::new("settings-check-whisper")
                .outline()
                .small()
                .icon(IconName::RefreshCw)
                .label("检查状态")
                .loading(busy.as_deref() == Some("check:whisper"))
                .disabled(any_busy)
                .on_click(cx.listener(|this, _, _, cx| this.check_status("whisper", cx)))
                .into_any_element(),
        ];
        if whisper_engine_missing || whisper_model_missing {
            let label = if whisper_engine_missing && whisper_model_missing {
                "下载引擎与模型".to_string()
            } else if whisper_model_missing {
                format!("下载模型 ggml-{saved_whisper_model}.bin")
            } else {
                "下载 Whisper 引擎".to_string()
            };
            whisper_buttons.push(
                Button::new("settings-download-whisper")
                    .outline()
                    .small()
                    .icon(IconName::ArrowDown)
                    .label(label)
                    .tooltip("一次补齐缺失的引擎与模型；已就绪的部分自动跳过")
                    .loading(whisper_busy)
                    .disabled(any_busy)
                    .on_click(cx.listener(|this, _, _, cx| this.start_download("whisper-bundle", cx)))
                    .into_any_element(),
            );
        }
        let whisper_keys = vec!["whisper-cli".to_string(), format!("whisper-{saved_whisper_model}")];
        let whisper_card = self.render_status_block("whisper", "Whisper 引擎与模型", &theme, whisper_buttons, &whisper_keys);
        let whisper_hint = div()
            .text_xs()
            .text_color(theme.muted_foreground)
            .child(format!("下载模型使用已保存的 Whisper 模型选择：{saved_whisper_model}。切换模型后请先保存设置。"));

        let mut vad_buttons = vec![
            Button::new("settings-check-whisper-vad")
                .outline()
                .small()
                .icon(IconName::RefreshCw)
                .label("检查状态")
                .loading(busy.as_deref() == Some("check:whisper-vad"))
                .disabled(any_busy)
                .on_click(cx.listener(|this, _, _, cx| this.check_status("whisper-vad", cx)))
                .into_any_element(),
        ];
        if !vad_ready {
            vad_buttons.push(
                Button::new("settings-download-whisper-vad")
                    .outline()
                    .small()
                    .icon(IconName::ArrowDown)
                    .label("下载 Silero VAD 模型")
                    .loading(vad_busy)
                    .disabled(any_busy)
                    .on_click(cx.listener(|this, _, _, cx| this.start_download("whisper-vad", cx)))
                    .into_any_element(),
            );
        }
        let vad_keys = vec!["whisper-vad".to_string()];
        let vad_card = self.render_status_block("whisper-vad", "Silero VAD（跳过静音）", &theme, vad_buttons, &vad_keys);

        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(tools_card)
            .child(sensevoice_card)
            .child(whisper_card)
            .child(whisper_hint)
            .child(vad_card)
            .into_any_element()
    }

    // ───────────────────────── 渲染：外观 ─────────────────────────

    fn render_appearance_tab(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let Some(form) = self.form.clone() else {
            return div().into_any_element();
        };
        let current = form.read(cx).theme_preference;
        let options = [
            (
                ThemePreference::System,
                "跟随系统",
                "界面随 Windows 的浅色 / 深色设置自动切换，系统外观变化时立即生效。",
                IconName::Palette,
            ),
            (
                ThemePreference::Light,
                "浅色",
                "始终使用浅色外观，适合明亮环境。",
                IconName::Sun,
            ),
            (
                ThemePreference::Dark,
                "深色",
                "始终使用深色外观，适合夜间或低光环境。",
                IconName::Moon,
            ),
        ];

        let mut card = self.tab_card(&theme).child(section_heading(
            "外观",
            "应用整体使用黑白灰配色。选择后立即应用并写入设置，无需再点「保存设置」。",
            &theme,
        ));
        for (preference, title, description, icon) in options {
            let checked = current == preference;
            let row = div()
                .flex()
                .items_start()
                .gap_3()
                .p_3()
                .rounded_lg()
                .border_1()
                .border_color(if checked { theme.primary } else { theme.border })
                .bg(if checked { theme.muted } else { theme.background })
                .child(
                    div()
                        .flex_none()
                        .pt(px(2.))
                        .text_color(if checked { theme.foreground } else { theme.muted_foreground })
                        .child(icon),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            Radio::new(match preference {
                                ThemePreference::System => "appearance-system",
                                ThemePreference::Light => "appearance-light",
                                ThemePreference::Dark => "appearance-dark",
                            })
                            .label(title)
                            .checked(checked)
                            .on_click(cx.listener(move |this, checked: &bool, window, cx| {
                                if *checked {
                                    this.set_theme_preference(preference, window, cx);
                                }
                            })),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child(description),
                        ),
                );
            card = card.child(row);
        }
        div().flex().flex_col().gap_4().child(card).into_any_element()
    }

    // ───────────────────────── 渲染：通知 ─────────────────────────

    fn render_notify_tab(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let Some(form) = self.form.clone() else {
            return div().into_any_element();
        };
        let (notifications_enabled, sound_enabled) = {
            let f = form.read(cx);
            (f.notifications_enabled, f.sound_enabled)
        };
        let card = self
            .tab_card(&theme)
            .child(section_heading(
                "处理通知",
                "导入、拦截已处理视频、单个视频处理结束，以及模型/引擎下载完成或失败时，在窗口右上角弹出通知；修改后需点击「保存设置」生效。",
                &theme,
            ))
            .child(switch_row(
                "settings-notifications-enabled",
                "启用通知",
                "在窗口右上角显示导入、处理与下载的结果通知",
                notifications_enabled,
                false,
                &theme,
                cx.listener(|this, checked: &bool, _, cx| {
                    let value = *checked;
                    this.update_form(cx, |f, _| f.notifications_enabled = value);
                }),
            ))
            .child(switch_row(
                "settings-sound-enabled",
                "启用提示音",
                "弹出通知时播放系统提示音；受系统音量与声音方案影响，关闭通知时不播放",
                sound_enabled,
                false,
                &theme,
                cx.listener(|this, checked: &bool, _, cx| {
                    let value = *checked;
                    this.update_form(cx, |f, _| f.sound_enabled = value);
                }),
            ))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(
                        Button::new("settings-notify-test")
                            .outline()
                            .small()
                            .icon(IconName::Bell)
                            .label("发送测试通知")
                            .tooltip("按已保存的开关设置立即弹出一条测试通知；不保存未提交的修改")
                            .on_click(cx.listener(|this, _, window, cx| {
                                let settings = config::get_settings(&this.backend);
                                if !settings.notifications_enabled {
                                    this.notice = Some((NoticeKind::Error, "通知已在已保存的设置中关闭，请先开启并保存设置".to_string()));
                                    cx.notify();
                                    return;
                                }
                                notify::show(
                                    window,
                                    cx,
                                    NotifySpec {
                                        kind: NotifyKind::Info,
                                        title: "测试通知".to_string(),
                                        message: "通知与提示音工作正常。".to_string(),
                                        key: "settings-test".to_string(),
                                    },
                                );
                                if settings.sound_enabled {
                                    notify::play_sound(NotifyKind::Info);
                                }
                                this.notice = None;
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child("测试按钮使用已保存的设置；开关改动后请先保存。"),
                    ),
            );
        div().flex().flex_col().gap_4().child(card).into_any_element()
    }
}

impl Render for SettingsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.ensure_form(window, cx);
        let theme = cx.theme().clone();
        let notice = self.render_notice(cx);
        let content = match self.active_tab {
            SettingsTab::Ai => self.render_ai_tab(window, cx),
            SettingsTab::Prompt => self.render_prompt_tab(cx),
            SettingsTab::Naming => self.render_naming_tab(cx),
            SettingsTab::Transcribe => self.render_transcribe_tab(cx),
            SettingsTab::Dependencies => self.render_deps_tab(cx),
            SettingsTab::Notify => self.render_notify_tab(cx),
            SettingsTab::Appearance => self.render_appearance_tab(cx),
        };
        let footer = self.render_footer(cx);
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.background)
            .text_color(theme.foreground)
            .child(
                div()
                    .flex_none()
                    .px_6()
                    .pt_5()
                    .pb_3()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(div().text_xl().font_semibold().child("设置"))
                    .child(
                        div()
                            .text_sm()
                            .text_color(theme.muted_foreground)
                            .child("配置 AI 接口、提示词、命名规则与语音转写；外观选择即时生效，其余修改后点击底部「保存设置」生效"),
                    ),
            )
            .when_some(notice, |d, notice| d.child(div().px_6().pt_3().child(notice)))
            .child(
                div()
                    .id("settings-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(
                        div()
                            .max_w(px(820.))
                            .flex()
                            .flex_col()
                            .gap_4()
                            .p_6()
                            .child(content),
                    ),
            )
            .child(footer)
    }
}

#[cfg(test)]
mod tests {
    use super::settings_form::{normalize_transcribe_engine, normalize_whisper_language, normalize_whisper_model, WHISPER_MODELS};
    use super::{progress_label, stage_text, whisper_model_label};

    #[test]
    fn unknown_engine_falls_back_to_whisper() {
        assert_eq!(normalize_transcribe_engine("sensevoice"), "sensevoice");
        assert_eq!(normalize_transcribe_engine("whisper"), "whisper");
        assert_eq!(normalize_transcribe_engine("funasr"), "whisper");
    }

    #[test]
    fn unknown_whisper_model_and_language_fall_back() {
        assert_eq!(normalize_whisper_model("tiny"), "tiny");
        assert_eq!(normalize_whisper_model("large-v3-turbo"), "large-v3-turbo");
        assert_eq!(normalize_whisper_model("gigantic"), "large-v3");
        assert_eq!(normalize_whisper_language("zh"), "zh");
        assert_eq!(normalize_whisper_language("klingon"), "auto");
    }

    #[test]
    fn progress_labels_cover_download_keys() {
        assert_eq!(progress_label("sensevoice-small"), "SenseVoice 模型");
        assert_eq!(progress_label("transcribe-cli"), "SenseVoice 转写引擎");
        assert_eq!(progress_label("whisper-cli"), "Whisper 引擎");
        assert_eq!(progress_label("whisper-vad"), "Silero VAD 模型");
        assert_eq!(progress_label("whisper-small"), "Whisper 模型 ggml-small.bin");
        assert_eq!(stage_text("downloading"), "下载中");
        assert_eq!(stage_text("complete"), "已完成");
    }

    #[test]
    fn whisper_model_choices_have_labels() {
        for model in WHISPER_MODELS {
            assert_ne!(whisper_model_label(model), "未知模型", "{model}");
        }
        assert_eq!(whisper_model_label("other"), "未知模型");
    }
}
