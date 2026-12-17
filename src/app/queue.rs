//! 队列页：导入视频、批量/单个分析、审批改名与详情编辑。

use std::path::PathBuf;

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::alert::Alert;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::progress::Progress;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::{Disableable as _, IconName, Sizable as _, StyledExt as _, WindowExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::app::bridge::{self, PickMode};
use crate::app::format;
use crate::core::pipeline;
use crate::core::queue;
use crate::core::rename;
use crate::core::state::{AppEvent, Shared};
use crate::core::types::QueueItem;

#[path = "item_detail.rs"]
mod item_detail;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum NoticeKind {
    Success,
    Error,
}

pub struct QueuePage {
    pub(crate) backend: Shared,
    pub(crate) items: Vec<QueueItem>,
    pub(crate) selected: Option<String>,
    pub(crate) recursive: bool,
    pub(crate) busy: Option<String>,
    pub(crate) notice: Option<(NoticeKind, String)>,
    /// 「编辑标题」输入框；仅在选中了带建议的条目时存在。
    pub(crate) title_input: Option<Entity<InputState>>,
    /// 输入框当前对应的条目 id，用于切换选中时重建输入框。
    pub(crate) title_for: Option<String>,
    /// 输入框上一次同步时对应的建议标题；用于判断用户是否已手动改过标题。
    pub(crate) title_shown: Option<String>,
    /// 标题输入框的变更订阅；随输入框重建而替换。
    pub(crate) title_subs: Vec<Subscription>,
}

impl QueuePage {
    pub fn new(_window: &mut Window, _cx: &mut Context<Self>, backend: Shared) -> Self {
        let items = queue::get_queue(&backend);
        Self {
            backend,
            items,
            selected: None,
            recursive: true,
            busy: None,
            notice: None,
            title_input: None,
            title_for: None,
            title_shown: None,
            title_subs: Vec::new(),
        }
    }

    pub fn on_event(&mut self, event: &AppEvent, cx: &mut Context<Self>) {
        if let AppEvent::QueueUpdated(item) = event {
            self.upsert(item.clone());
            // 选中的条目有了新建议时，在下次渲染（有 window）里回填输入框。
            cx.notify();
        }
    }

    pub fn on_activate(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.reload(cx);
        self.sync_title_input(window, cx);
        cx.notify();
    }

    pub(crate) fn upsert(&mut self, item: QueueItem) {
        if let Some(slot) = self.items.iter_mut().find(|i| i.id == item.id) {
            *slot = item;
        } else {
            self.items.push(item);
        }
    }

    pub(crate) fn reload(&mut self, _cx: &mut Context<Self>) {
        self.items = queue::get_queue(&self.backend);
        if let Some(selected) = &self.selected {
            if !self.items.iter().any(|i| &i.id == selected) {
                self.selected = None;
                self.title_input = None;
                self.title_for = None;
                self.title_shown = None;
                self.title_subs.clear();
            }
        }
    }

    pub(crate) fn selected_item(&self) -> Option<&QueueItem> {
        let id = self.selected.as_deref()?;
        self.items.iter().find(|i| i.id == id)
    }

    pub(crate) fn is_busy(&self) -> bool {
        self.busy.is_some()
    }

    /// 选中条目并为其准备标题输入框。
    pub(crate) fn select(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        self.selected = Some(id);
        self.sync_title_input(window, cx);
        cx.notify();
    }

    /// 若选中条目变化或出现建议，则重建/回填标题输入框。
    pub(crate) fn sync_title_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(item) = self.selected_item() else {
            self.title_input = None;
            self.title_for = None;
            self.title_shown = None;
            self.title_subs.clear();
            return;
        };
        let id = item.id.clone();
        let title = item.suggestion.as_ref().map(|s| s.title.clone());
        let Some(title) = title else {
            self.title_input = None;
            self.title_for = None;
            self.title_shown = None;
            self.title_subs.clear();
            return;
        };
        let same_item = self.title_for.as_deref() == Some(id.as_str());
        match &self.title_input {
            Some(input) if same_item => {
                // 重新分析后建议标题可能变化：只有用户没改过标题时才回填新建议。
                if self.title_shown.as_deref() != Some(title.as_str()) {
                    let current = input.read(cx).value().trim().to_string();
                    let untouched = self.title_shown.as_deref().map(|t| t == current).unwrap_or(true);
                    if untouched {
                        input.update(cx, |state, cx| state.set_value(title.clone(), window, cx));
                    }
                    self.title_shown = Some(title);
                }
            }
            _ => {
                let input = cx.new(|cx| {
                    InputState::new(window, cx)
                        .default_value(title)
                        .placeholder("输入新的标题")
                });
                // 输入变化时刷新详情里的按钮文案（「保存标题并改名」/「通过并改名」）。
                let sub = cx.subscribe(&input, |_this, _input, event: &InputEvent, cx| {
                    if matches!(event, InputEvent::Change) {
                        cx.notify();
                    }
                });
                self.title_input = Some(input);
                self.title_for = Some(id);
                self.title_shown = self.selected_item().and_then(|i| i.suggestion.as_ref()).map(|s| s.title.clone());
                self.title_subs = vec![sub];
            }
        }
    }

    fn set_busy(&mut self, key: &str, cx: &mut Context<Self>) {
        self.busy = Some(key.to_string());
        self.notice = None;
        cx.notify();
    }

    fn clear_busy(&mut self, notice: Option<(NoticeKind, String)>, cx: &mut Context<Self>) {
        self.busy = None;
        if notice.is_some() {
            self.notice = notice;
        }
        self.reload(cx);
        cx.notify();
    }

    fn add_paths(&mut self, selection: Option<Vec<PathBuf>>, cx: &mut Context<Self>) {
        let Some(paths) = selection else {
            return;
        };
        if paths.is_empty() {
            return;
        }
        let paths: Vec<String> = paths.into_iter().map(|p| p.to_string_lossy().into_owned()).collect();
        let count = paths.len();
        let recursive = self.recursive;
        let backend = self.backend.clone();
        let worker = backend.clone();
        self.set_busy("add", cx);
        bridge::run_blocking(cx, &backend, move || queue::add_paths(worker, paths, recursive), move |page, result, cx| {
            let notice = match result {
                Ok(outcome) => {
                    let skipped = outcome.skipped.len();
                    let added = outcome.added.len();
                    let mut msg = format!("已添加 {added} 个视频");
                    if skipped > 0 {
                        msg.push_str(&format!("，跳过 {skipped} 个已处理文件"));
                    }
                    let _ = count;
                    (NoticeKind::Success, msg)
                }
                Err(error) => (NoticeKind::Error, format!("添加失败：{error}")),
            };
            page.clear_busy(Some(notice), cx);
        });
    }

    fn pick_files(&mut self, cx: &mut Context<Self>) {
        if self.is_busy() {
            return;
        }
        let backend = self.backend.clone();
        bridge::pick(cx, &backend, PickMode::Files, "选择视频文件", None, |page, selection, cx| {
            page.add_paths(selection, cx);
        });
    }

    fn pick_folder(&mut self, cx: &mut Context<Self>) {
        if self.is_busy() {
            return;
        }
        let backend = self.backend.clone();
        bridge::pick(cx, &backend, PickMode::Folder, "选择视频文件夹", None, |page, selection, cx| {
            page.add_paths(selection, cx);
        });
    }

    fn start_all(&mut self, cx: &mut Context<Self>) {
        if self.is_busy() {
            return;
        }
        let backend = self.backend.clone();
        let worker = backend.clone();
        self.set_busy("start-all", cx);
        bridge::run_blocking(cx, &backend, move || pipeline::start_batch(worker, false), |page, result, cx| {
            let notice = match result {
                Ok(_run) => (NoticeKind::Success, "已开始分析队列中的待处理条目".to_string()),
                Err(error) => (NoticeKind::Error, format!("无法开始：{error}")),
            };
            page.clear_busy(Some(notice), cx);
        });
    }

    fn cancel_all(&mut self, cx: &mut Context<Self>) {
        if self.is_busy() {
            return;
        }
        let backend = self.backend.clone();
        let worker = backend.clone();
        self.set_busy("cancel-all", cx);
        bridge::run_blocking(cx, &backend, move || pipeline::cancel_all(worker), |page, _result, cx| {
            page.clear_busy(Some((NoticeKind::Success, "已请求停止全部运行中的任务".to_string())), cx);
        });
    }

    fn clear_queue(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_busy() {
            return;
        }
        let backend = self.backend.clone();
        let entity = cx.entity();
        window.open_alert_dialog(cx, move |alert, _, _| {
            let backend = backend.clone();
            let entity = entity.clone();
            alert
                .title("清空队列？")
                .description("将移除队列中的全部条目；已在磁盘上改名的文件不受影响，运行中的任务会被取消。")
                .ok_text("清空队列")
                .cancel_text("取消")
                .show_cancel(true)
                .on_ok(move |_, _window, cx| {
                    let backend = backend.clone();
                    let result = queue::clear_queue(backend.clone());
                    let _ = entity.update(cx, |page: &mut QueuePage, cx| {
                        let notice = match result {
                            Ok(()) => (NoticeKind::Success, "队列已清空".to_string()),
                            Err(error) => (NoticeKind::Error, format!("清空失败：{error}")),
                        };
                        page.selected = None;
                        page.title_input = None;
                        page.title_for = None;
                        page.title_shown = None;
                        page.title_subs.clear();
                        page.notice = Some(notice);
                        page.reload(cx);
                        cx.notify();
                    });
                    true
                })
        });
    }

    /// 发起一个「条目级」阻塞操作：开始/预览/取消/通过/忽略/撤销/移除。
    fn item_action(&mut self, key: &'static str, id: String, cx: &mut Context<Self>) {
        if self.is_busy() {
            return;
        }
        enum Action {
            Start(bool),
            Cancel,
            Approve,
            Ignore,
            Undo,
            Remove,
        }
        let action = match key {
            "start" => Action::Start(false),
            "preview" => Action::Start(true),
            "cancel" => Action::Cancel,
            "approve" => Action::Approve,
            "ignore" => Action::Ignore,
            "undo" => Action::Undo,
            "remove" => Action::Remove,
            _ => return,
        };
        let backend = self.backend.clone();
        let worker = backend.clone();
        let id2 = id.clone();
        let busy_key = format!("{key}:{id}");
        self.set_busy(&busy_key, cx);
        bridge::run_blocking(
            cx,
            &backend,
            move || -> Result<Option<String>, String> {
                match action {
                    Action::Start(preview) => pipeline::start_item(worker, id2.clone(), preview).map(|_| None),
                    Action::Cancel => pipeline::cancel_item(worker, id2.clone()).map(|_| Some("已请求取消该条目".to_string())),
                    Action::Approve => rename::approve_item(worker, id2.clone()).map(|item| {
                        Some(format!("已改名为：{}", item.output_path.clone().unwrap_or_else(|| item.file_name.clone())))
                    }),
                    Action::Ignore => rename::ignore_item(worker, id2.clone()).map(|_| Some("已忽略该条目".to_string())),
                    Action::Undo => rename::undo_item(worker, id2.clone()).map(|item| Some(format!("已撤销改名：{}", item.file_name))),
                    Action::Remove => queue::remove_item(worker, id2.clone()).map(|_| Some("已移除条目".to_string())),
                }
            },
            move |page, result, cx| {
                let notice = match result {
                    Ok(message) => (NoticeKind::Success, message.unwrap_or_else(|| {
                        if key == "preview" { "已开始预览分析（不会自动改名）".to_string() } else { "已开始分析".to_string() }
                    })),
                    Err(error) => (NoticeKind::Error, error),
                };
                page.clear_busy(Some(notice), cx);
            },
        );
    }

    fn render_notice(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (kind, message) = self.notice.as_ref()?;
        let alert = match kind {
            NoticeKind::Success => Alert::success("queue-notice-success", message.clone()),
            NoticeKind::Error => Alert::error("queue-notice-error", message.clone()),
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

    fn render_toolbar(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let busy = self.is_busy();
        let total = self.items.len();
        let any_running = self.items.iter().any(|i| i.status == "running");
        let has_actionable = self.items.iter().any(|i| {
            matches!(i.status.as_str(), "queued" | "failed" | "cancelled" | "ignored")
        });
        div()
            .flex_none()
            .flex()
            .flex_col()
            .gap_3()
            .px_6()
            .pt_5()
            .pb_4()
            .border_b_1()
            .border_color(theme.border)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(div().text_xl().font_semibold().child("队列"))
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(theme.muted_foreground)
                                    .child(format!("共 {total} 个条目 · 分析完成后在右侧确认或修改建议")),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                Button::new("queue-add-files")
                                    .primary()
                                    .small()
                                    .icon(IconName::Plus)
                                    .label("添加文件")
                                    .tooltip("选择一个或多个视频文件")
                                    .disabled(busy)
                                    .on_click(cx.listener(|this, _, _, cx| this.pick_files(cx))),
                            )
                            .child(
                                Button::new("queue-add-folder")
                                    .outline()
                                    .small()
                                    .icon(IconName::FolderOpen)
                                    .label("添加文件夹")
                                    .tooltip("导入文件夹中的视频")
                                    .disabled(busy)
                                    .on_click(cx.listener(|this, _, _, cx| this.pick_folder(cx))),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .text_xs()
                                    .text_color(theme.muted_foreground)
                                    .child(
                                        Switch::new("queue-recursive")
                                            .checked(self.recursive)
                                            .small()
                                            .label("包含子文件夹")
                                            .on_change(cx.listener(|this, checked: &bool, _, cx| {
                                                this.recursive = *checked;
                                                cx.notify();
                                            })),
                                    ),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        Button::new("queue-start-all")
                            .primary()
                            .small()
                            .icon(IconName::Play)
                            .label("开始全部")
                            .tooltip("分析所有待处理、失败、已取消或已忽略的条目")
                            .disabled(busy || !has_actionable)
                            .loading(self.busy.as_deref() == Some("start-all"))
                            .on_click(cx.listener(|this, _, _, cx| this.start_all(cx))),
                    )
                    .child(
                        Button::new("queue-cancel-all")
                            .outline()
                            .small()
                            .icon(IconName::Square)
                            .label("取消全部")
                            .tooltip("请求停止所有运行中的任务")
                            .disabled(busy || !any_running)
                            .loading(self.busy.as_deref() == Some("cancel-all"))
                            .on_click(cx.listener(|this, _, _, cx| this.cancel_all(cx))),
                    )
                    .child(div().flex_1())
                    .child(
                        Button::new("queue-clear")
                            .ghost()
                            .small()
                            .icon(IconName::Delete)
                            .label("清空队列")
                            .tooltip("移除队列中的全部条目")
                            .disabled(busy || total == 0)
                            .on_click(cx.listener(|this, _, window, cx| this.clear_queue(window, cx))),
                    ),
            )
            .into_any_element()
    }

    fn render_row(&self, _index: usize, item: &QueueItem, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        let selected = self.selected.as_deref() == Some(item.id.as_str());
        let busy = self.is_busy();
        let id = item.id.clone();
        let status = item.status.as_str();
        let status_color = format::status_color(status, &theme);
        let running = status == "running";
        let progress = item.progress.min(100);

        let mut row = div()
            .id((ElementId::from("queue-row"), id.clone()))
            .flex()
            .flex_col()
            .gap_2()
            .px_4()
            .py_3()
            .rounded_lg()
            .border_1()
            .border_color(if selected { theme.primary } else { theme.border })
            .bg(if selected { theme.list_active } else { theme.background })
            .hover(|s| s.bg(if selected { theme.list_active } else { theme.list_hover }))
            .cursor_pointer()
            .on_click(cx.listener({
                let id = id.clone();
                move |this, _, window, cx| this.select(id.clone(), window, cx)
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_sm()
                            .font_medium()
                            .text_color(theme.foreground)
                            .child(item.file_name.clone()),
                    )
                    .child(
                        div()
                            .flex_none()
                            .px(px(8.))
                            .py(px(2.))
                            .rounded_full()
                            .text_xs()
                            .font_medium()
                            .text_color(status_color)
                            .border_1()
                            .border_color(status_color)
                            .child(format::status_label(status)),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .child(format::format_bytes(item.size_bytes))
                    .child(format::format_duration(item.duration))
                    .when(item.preview, |d| d.child("预览"))
                    .when(running, |d| d.child(format::stage_label(&item.stage))),
            );

        if running || (progress > 0 && progress < 100) {
            row = row.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(Progress::new((ElementId::from("queue-progress"), id.clone())).value(progress as f32)),
                    )
                    .child(
                        div()
                            .w(px(36.))
                            .flex_none()
                            .text_xs()
                            .text_color(theme.muted_foreground)
                            .child(format!("{progress}%")),
                    ),
            );
        }

        if let Some(error) = &item.error {
            row = row.child(
                div()
                    .flex()
                    .gap_1()
                    .text_xs()
                    .text_color(theme.danger)
                    .child(IconName::CircleAlert)
                    .child(div().flex_1().min_w_0().line_clamp(2).child(error.clone())),
            );
        }

        let mut actions = div().flex().items_center().gap_1().flex_wrap();
        // 行内操作按钮：稳定 id（queue-act-<动作> + 条目 id），样式由 primary 决定。
        let act = |id_key: &'static str,
                   key: &'static str,
                   label: &'static str,
                   icon: IconName,
                   tip: &'static str,
                   primary: bool| {
            let id = id.clone();
            let button = Button::new((ElementId::from(id_key), id.clone()))
                .xsmall()
                .icon(icon)
                .label(label)
                .tooltip(tip)
                .disabled(busy);
            let button = if primary { button.primary() } else { button.outline() };
            button.on_click(cx.listener(move |this, _, _, cx| this.item_action(key, id.clone(), cx)))
        };
        match status {
            "queued" | "failed" | "cancelled" | "ignored" => {
                actions = actions
                    .child(act("queue-act-start", "start", "开始", IconName::Play, "分析该条目并生成命名建议", true))
                    .child(act("queue-act-preview", "preview", "预览", IconName::Eye, "只分析并给出建议，不自动改名", false));
            }
            "running" => {
                actions = actions.child(act("queue-act-cancel", "cancel", "取消", IconName::Square, "请求停止该条目的分析", false));
            }
            "pendingApproval" => {
                actions = actions
                    .child(act("queue-act-approve", "approve", "通过", IconName::Check, "按建议改名并写入 NFO/SRT", true))
                    .child(act("queue-act-ignore", "ignore", "忽略", IconName::Ban, "保留原文件名，不处理该条目", false));
            }
            "renamed" => {
                actions = actions.child(act("queue-act-undo", "undo", "撤销", IconName::Undo2, "撤销本次运行中的改名", false));
            }
            _ => {}
        }
        if !running {
            let id = id.clone();
            actions = actions.child(
                Button::new((ElementId::from("queue-act-remove"), id.clone()))
                    .ghost()
                    .xsmall()
                    .icon(IconName::Close)
                    .tooltip("从队列中移除该条目")
                    .disabled(busy)
                    .on_click(cx.listener(move |this, _, _, cx| this.item_action("remove", id.clone(), cx))),
            );
        }
        row.child(actions).into_any_element()
    }
}

impl Render for QueuePage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let notice = self.render_notice(cx);
        let empty = self.items.is_empty();

        // 先收集所有行（只读借用 self），再构建工具栏与详情（需要 &mut self / &mut Context）。
        let rows: Vec<AnyElement> = if empty {
            Vec::new()
        } else {
            let mut rows = Vec::with_capacity(self.items.len());
            for (i, item) in self.items.iter().enumerate() {
                rows.push(self.render_row(i, item, cx));
            }
            rows
        };
        let toolbar = self.render_toolbar(cx);
        let detail = if empty { None } else { Some(self.render_detail(window, cx)) };

        let mut body = div().flex_1().min_h_0().flex();
        if empty {
            body = body.child(
                div()
                    .flex_1()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap_3()
                            .max_w(px(420.))
                            .p_8()
                            .text_center()
                            .child(
                                div()
                                    .size(px(56.))
                                    .rounded_full()
                                    .bg(theme.muted)
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .child(IconName::Inbox),
                            )
                            .child(div().text_lg().font_semibold().child("队列还是空的"))
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(theme.muted_foreground)
                                    .child("添加视频文件或文件夹，AI 会根据关键帧给出命名建议"),
                            )
                            .child(
                                Button::new("queue-empty-add")
                                    .primary()
                                    .icon(IconName::Plus)
                                    .label("添加文件")
                                    .disabled(self.is_busy())
                                    .on_click(cx.listener(|this, _, _, cx| this.pick_files(cx))),
                            ),
                    ),
            );
        } else {
            body = body
                .child(
                    div()
                        .id("queue-list")
                        .flex_1()
                        .min_w(px(360.))
                        .h_full()
                        .overflow_y_scroll()
                        .p_4()
                        .child(div().flex().flex_col().gap_2().children(rows)),
                )
                .when_some(detail, |d, detail| d.child(detail));
        }

        div()
            .size_full()
            .flex()
            .flex_col()
            .child(toolbar)
            .when_some(notice, |d, notice| d.child(div().px_6().pt_3().child(notice)))
            .child(body)
    }
}
