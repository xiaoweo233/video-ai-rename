//! GPUI Kit desktop shell for the Video AI Rename backend.
//!
//! `run()` is the process entry point: it loads settings, creates the tokio
//! runtime owned by the backend, opens the main window and wires the event pump.

pub mod bridge;
pub mod dialogs;
pub mod format;
pub mod logs;
pub mod notify;
pub mod queue;
pub mod settings;
pub mod theme;

use std::path::PathBuf;

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::sidebar::{
    Sidebar, SidebarCollapsible, SidebarMenu, SidebarMenuItem, SidebarToggleButton,
};
use gpui_kit::component::Side;
use gpui_kit::component::status_bar::StatusBar;
use gpui_kit::component::{IconName, StyledExt};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::core::dependencies::{app_dir, check_dependencies};
use crate::core::config;
use crate::core::state::{AppEvent, Backend, Shared};
use crate::core::types::{Settings, ThemePreference};

use logs::LogsPage;
use queue::QueuePage;
use settings::{SettingsPage, SettingsTab};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Page {
    Queue,
    Settings,
    Logs,
}

pub struct AppView {
    pub backend: Shared,
    pub page: Page,
    pub queue: Entity<QueuePage>,
    pub settings: Entity<SettingsPage>,
    pub logs: Entity<LogsPage>,
    pub ready: bool,
    pub config_path: String,
    sidebar_collapsed: bool,
    _appearance_subscription: Subscription,
}

impl AppView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>, backend: Shared) -> Self {
        let queue = cx.new(|cx| QueuePage::new(window, cx, backend.clone()));
        let settings = cx.new(|cx| SettingsPage::new(window, cx, backend.clone()));
        let logs = cx.new(|cx| LogsPage::new(window, cx, backend.clone()));
        let ready = check_dependencies(backend.clone()).ready;
        let config_path = backend.config.to_string_lossy().into_owned();
        // 系统外观变化时，只有「跟随系统」需要重新解析主题。
        let appearance_subscription = cx.observe_window_appearance(window, |this, window, cx| {
            let preference = config::get_settings(&this.backend).theme_preference;
            if preference == ThemePreference::System {
                theme::apply(preference, window.appearance(), cx);
            }
        });
        Self {
            backend,
            page: Page::Queue,
            queue,
            settings,
            logs,
            ready,
            config_path,
            sidebar_collapsed: false,
            _appearance_subscription: appearance_subscription,
        }
    }

    fn go(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        self.page = page;
        match page {
            Page::Queue => self.queue.update(cx, |p, cx| p.on_activate(window, cx)),
            Page::Settings => self.settings.update(cx, |p, cx| p.on_activate(window, cx)),
            Page::Logs => self.logs.update(cx, |p, cx| p.on_activate(window, cx)),
        }
        cx.notify();
    }

    fn open_settings_tab(&mut self, tab: SettingsTab, window: &mut Window, cx: &mut Context<Self>) {
        self.page = Page::Settings;
        self.settings.update(cx, |page, cx| {
            page.select_tab(tab, cx);
            page.on_activate(window, cx);
        });
        cx.notify();
    }

    fn render_sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let collapsed = self.sidebar_collapsed;
        let count = self.queue.read(cx).items.len();
        let active_tab = self.settings.read(cx).active_tab();
        let tabs: Vec<SidebarMenuItem> = SettingsTab::ALL
            .iter()
            .copied()
            .enumerate()
            .map(|(index, tab)| {
                SidebarMenuItem::new(tab.label())
                    .id(("settings-tab", index))
                    .active(self.page == Page::Settings && active_tab == tab)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.open_settings_tab(tab, window, cx)
                    }))
            })
            .collect();
        let settings_item = SidebarMenuItem::new("设置")
            .id("nav-settings")
            .icon(IconName::Settings)
            .active(self.page == Page::Settings)
            .click_to_open(true)
            .default_open(self.page == Page::Settings)
            .on_click(cx.listener(|this, _, window, cx| this.go(Page::Settings, window, cx)))
            .children(tabs);
        let menu = SidebarMenu::new()
            .child(
                SidebarMenuItem::new("队列")
                    .id("nav-queue")
                    .icon(IconName::Inbox)
                    .active(self.page == Page::Queue)
                    .on_click(cx.listener(|this, _, window, cx| this.go(Page::Queue, window, cx))),
            )
            .child(settings_item)
            .child(
                SidebarMenuItem::new("日志")
                    .id("nav-logs")
                    .icon(IconName::FileText)
                    .active(self.page == Page::Logs)
                    .on_click(cx.listener(|this, _, window, cx| this.go(Page::Logs, window, cx))),
            );

        let header = div()
            .flex()
            .items_center()
            .gap_2()
            .w_full()
            .when(!collapsed, |d| d.justify_between())
            .when(collapsed, |d| d.justify_center())
            .when(!collapsed, |d| {
                d.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .min_w_0()
                        .child(
                            div()
                                .text_base()
                                .font_semibold()
                                .text_color(theme.sidebar_foreground)
                                .child("视频 AI 改名器"),
                        )
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child("关键帧分析 · 智能命名 · 归档"),
                        ),
                )
            })
            .child(
                SidebarToggleButton::new()
                    .side(Side::Left)
                    .collapsed(collapsed)
                    .accessibility_label(if collapsed { "展开侧边栏" } else { "折叠侧边栏" })
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.sidebar_collapsed = !this.sidebar_collapsed;
                        cx.notify();
                    })),
            );
        let footer = div()
            .flex()
            .flex_col()
            .gap_1()
            .px_2()
            .py_1()
            .text_xs()
            .text_color(theme.muted_foreground)
            .when(!collapsed, |d| {
                d.child(format!("队列 {count} 项"))
                    .child(format!("v{}", env!("CARGO_PKG_VERSION")))
            });
        Sidebar::<SidebarMenu>::new("app-sidebar")
            .w(px(232.))
            .collapsible(SidebarCollapsible::Icon)
            .collapsed(collapsed)
            .header(header)
            .footer(footer)
            .child(menu)
    }
    fn render_status_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let items = self.queue.read(cx).items.len();
        let ready = self.ready;
        StatusBar::new()
            .flex_none()
            .px_4()
            .left(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_color(if ready { theme.foreground } else { theme.muted_foreground })
                    .child(if ready { IconName::CircleCheck } else { IconName::CircleAlert })
                    .child(if ready { "ffmpeg 就绪" } else { "未找到 ffmpeg / ffprobe，请在设置页指定路径" }),
            )
            .right(format!("{items} 个条目 · 配置：{}", self.config_path))
    }
}

impl Render for AppView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        div()
            .size_full()
            .flex()
            .bg(theme.background)
            .text_color(theme.foreground)
            .child(self.render_sidebar(cx))
            .child(
                div()
                    .flex_1()
                    .h_full()
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .child(div().flex_1().overflow_hidden().child(match self.page {
                        Page::Queue => self.queue.clone().into_any_element(),
                        Page::Settings => self.settings.clone().into_any_element(),
                        Page::Logs => self.logs.clone().into_any_element(),
                    }))
                    .child(self.render_status_bar(cx)),
            )
    }
}

/// Load settings from `<exe dir>/vair-app/settings.json` without ever
/// overwriting an unreadable file, mirroring the prototype behaviour.
fn load_settings(config: &PathBuf) -> Result<Settings, String> {
    match std::fs::read(config) {
        Ok(bytes) => serde_json::from_slice::<Settings>(&bytes).map_err(|error| {
            format!(
                "设置文件 {} 无法解析，请先备份并修复，应用不会覆盖原文件：{error}",
                config.display()
            )
        }),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Settings::default()),
        Err(error) => Err(format!("读取设置失败：{error}")),
    }
}

/// Process entry point.
pub fn run() {
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(|cx| {
            gpui_kit::init(cx);

            let dir = match app_dir() {
                Ok(dir) => dir,
                Err(error) => {
                    eprintln!("无法定位程序目录：{error}");
                    return;
                }
            };
            if let Err(error) = std::fs::create_dir_all(&dir) {
                eprintln!("无法创建设置目录 {}：{error}", dir.display());
                return;
            }
            let config = dir.join("settings.json");
            let settings = match load_settings(&config) {
                Ok(settings) => settings,
                Err(error) => {
                    eprintln!("{error}");
                    return;
                }
            };
            theme::install(cx);
            theme::apply(settings.theme_preference, cx.window_appearance(), cx);
            let runtime = match tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
            {
                Ok(runtime) => runtime,
                Err(error) => {
                    eprintln!("无法启动后台运行时：{error}");
                    return;
                }
            };
            let backend = Backend::new(config, settings, runtime);
            let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<AppEvent>();
            backend.set_event_sender(tx);

            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(1280.), px(820.)),
                    cx,
                ))),
                window_min_size: Some(size(px(960.), px(640.))),
                titlebar: Some(TitlebarOptions {
                    title: Some("视频 AI 改名器".into()),
                    ..Default::default()
                }),
                ..Default::default()
            };

            let backend_for_view = backend.clone();
            let opened = gpui_kit::open_window(options, cx, move |window, cx| {
                cx.new(|cx| AppView::new(window, cx, backend_for_view))
            });

            cx.spawn(async move |cx: &mut AsyncApp| {
                let Ok((handle, view)) = opened.await else { return; };
                while let Some(event) = rx.recv().await {
                    let _ = view.update(cx, |app, cx| {
                        match &event {
                            AppEvent::QueueUpdated(_) => {
                                app.queue.update(cx, |page, cx| page.on_event(&event, cx));
                                let ready = check_dependencies(app.backend.clone()).ready;
                                if ready != app.ready {
                                    app.ready = ready;
                                }
                            }
                            AppEvent::LogEntry(_) => {
                                app.logs.update(cx, |page, cx| page.on_event(&event, cx));
                            }
                            AppEvent::ModelProgress(_) => {
                                app.settings.update(cx, |page, cx| page.on_event(&event, cx));
                            }
                            AppEvent::DownloadFinished { .. } => {
                                app.settings.update(cx, |page, cx| page.on_event(&event, cx));
                            }
                            AppEvent::ImportFinished(_) | AppEvent::ItemFinished(_) => {}
                        }
                        // 结果类事件统一用窗口通知（gpui-kit Notification）提示；
                        // 开关来自已保存设置，关闭时事件仍照常更新页面。
                        if let Some(spec) = notify::spec_for_event(&event) {
                            let settings = config::get_settings(&app.backend);
                            if settings.notifications_enabled {
                                let spec_for_window = spec.clone();
                                let _ = handle.update(cx, |_, window, cx| {
                                    notify::show(window, cx, spec_for_window);
                                });
                                if settings.sound_enabled {
                                    notify::play_sound(spec.kind);
                                }
                            }
                        }
                        cx.notify();
                    });
                }
            })
            .detach();

        });
}

#[cfg(test)]
mod tests {
    // 注意：不要 `use super::*`，否则 `gpui_kit::*` 里的 `test` 宏会遮蔽内置 `#[test]`。
    use super::{load_settings, Settings};
    use std::path::PathBuf;

    /// 本机 `%TEMP%` 可能无写权限，测试目录放在 target 下（随 target 清理）。
    fn temp_dir(tag: &str) -> PathBuf {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("target")
            .join("vair-test-tmp")
            .join(format!("{tag}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn missing_config_loads_defaults() {
        let dir = temp_dir("missing");
        let path = dir.join("settings.json");
        let settings = load_settings(&path).unwrap_or_else(|error| panic!("missing file defaults: {error}"));
        assert!(settings.base_url.starts_with("http"));
        assert!(!path.exists(), "loading must not create the file");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn invalid_config_is_reported_not_overwritten() {
        let dir = temp_dir("bad");
        let path = dir.join("settings.json");
        std::fs::write(&path, b"{not json").unwrap();
        let err = match load_settings(&path) {
            Ok(_) => panic!("invalid config must be rejected"),
            Err(error) => error,
        };
        assert!(err.contains("无法解析"), "{err}");
        assert_eq!(std::fs::read(&path).unwrap(), b"{not json");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn old_config_without_notification_fields_defaults_to_enabled() {
        let dir = temp_dir("old-notify");
        let path = dir.join("settings.json");
        let mut value = serde_json::to_value(Settings::default()).unwrap();
        let obj = value.as_object_mut().unwrap();
        obj.remove("notificationsEnabled");
        obj.remove("soundEnabled");
        std::fs::write(&path, serde_json::to_vec(&value).unwrap()).unwrap();
        let loaded = load_settings(&path).unwrap();
        assert!(loaded.notifications_enabled, "旧配置缺字段应默认开启通知");
        assert!(loaded.sound_enabled, "旧配置缺字段应默认开启提示音");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn notification_switches_round_trip_through_config() {
        let dir = temp_dir("notify-roundtrip");
        let path = dir.join("settings.json");
        let mut settings = Settings::default();
        settings.notifications_enabled = false;
        settings.sound_enabled = false;
        std::fs::write(&path, serde_json::to_vec(&settings).unwrap()).unwrap();
        let loaded = load_settings(&path).unwrap();
        assert!(!loaded.notifications_enabled);
        assert!(!loaded.sound_enabled);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn valid_config_round_trips() {
        let dir = temp_dir("ok");
        let path = dir.join("settings.json");
        let mut settings = Settings::default();
        settings.model = "round-trip-model".into();
        std::fs::write(&path, serde_json::to_vec(&settings).unwrap()).unwrap();
        let loaded = load_settings(&path).unwrap();
        assert_eq!(loaded.model, "round-trip-model");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
