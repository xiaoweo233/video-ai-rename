//! 队列页：导入视频、批量/单个分析、审批改名与详情编辑。

use std::collections::HashSet;
use std::path::PathBuf;

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::alert::Alert;
use gpui_kit::component::button::{Button, ButtonVariants, DropdownButton};
use gpui_kit::component::menu::PopupMenuItem;
use gpui_kit::component::toolbar::Toolbar;
use gpui_kit::component::tag::Tag;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::empty::{Empty, EmptyContent, EmptyDescription, EmptyHeader, EmptyMedia, EmptyMediaVariant, EmptyTitle};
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

fn status_tag(status: &str) -> Tag {
    let tag = match status {
        "renamed" => Tag::success(),
        "failed" => Tag::danger(),
        "running" => Tag::info(),
        "pendingApproval" => Tag::warning(),
        "cancelled" | "ignored" => Tag::secondary(),
        "queued" => Tag::info(),
        _ => Tag::secondary(),
    };
    tag.xsmall().rounded_full().child(format::status_icon(status)).child(format::status_label(status))
}

fn thumbnail_image(source: &str, width: f32, height: f32) -> AnyElement {
    if let Some(encoded) = source.strip_prefix("data:image/jpeg;base64,") {
        use base64::Engine as _;
        if let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(encoded) {
            let image = Image::from_bytes(ImageFormat::Jpeg, bytes);
            return img(std::sync::Arc::new(image))
                .object_fit(ObjectFit::Cover)
                .w(px(width))
                .h(px(height))
                .rounded(px(6.))
                .into_any_element();
        }
    }
    img(source.to_string())
        .object_fit(ObjectFit::Cover)
        .w(px(width))
        .h(px(height))
        .rounded(px(6.))
        .into_any_element()
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum NoticeKind {
    Success,
    Error,
}

const DETAIL_WIDTH: f32 = 340.;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum QueueViewMode {
    LargeIcons,
    SmallIcons,
    Details,
}

impl QueueViewMode {
    fn label(self) -> &'static str {
        match self {
            Self::LargeIcons => "大图标",
            Self::SmallIcons => "小图标",
            Self::Details => "详细信息",
        }
    }

    fn icon(self) -> IconName {
        match self {
            Self::LargeIcons => IconName::GalleryVerticalEnd,
            Self::SmallIcons => IconName::LayoutDashboard,
            Self::Details => IconName::FileText,
        }
    }

    fn thumbnail_size(self) -> (f32, f32) {
        match self {
            Self::LargeIcons => (160., 90.),
            Self::SmallIcons => (72., 40.),
            Self::Details => (96., 54.),
        }
    }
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
    pub(crate) view_mode: QueueViewMode,
    pub(crate) search: String,
    pub(crate) search_input: Entity<InputState>,
    _search_sub: Subscription,
    pub(crate) queue_scroll: gpui::ScrollHandle,
    pub(crate) detail_collapsed: bool,
    thumb_pending: HashSet<String>,
}

impl QueuePage {
    pub fn new(window: &mut Window, cx: &mut Context<Self>, backend: Shared) -> Self {
        let items = queue::get_queue(&backend);
        let search_input = cx.new(|cx| InputState::new(window, cx).placeholder("搜索文件名或建议标题"));
        let search_sub = cx.subscribe(&search_input, |this, input, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.search = input.read(cx).value().to_string();
                cx.notify();
            }
        });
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
            view_mode: QueueViewMode::LargeIcons,
            search: String::new(),
            search_input,
            _search_sub: search_sub,
            queue_scroll: gpui::ScrollHandle::new(),
            detail_collapsed: false,
            thumb_pending: HashSet::new(),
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

    pub(crate) fn reload(&mut self, cx: &mut Context<Self>) {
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
        self.ensure_thumbnails(cx);
    }

    fn visible_items(&self) -> Vec<&QueueItem> {
        let query = self.search.trim().to_lowercase();
        self.items
            .iter()
            .filter(|item| {
                if query.is_empty() {
                    return true;
                }
                let mut haystack = item.file_name.to_lowercase();
                if let Some(suggestion) = &item.suggestion {
                    haystack.push(' ');
                    haystack.push_str(&suggestion.title.to_lowercase());
                    haystack.push(' ');
                    haystack.push_str(&suggestion.proposed_name.to_lowercase());
                }
                haystack.contains(&query)
            })
            .collect()
    }

    fn ensure_thumbnails(&mut self, cx: &mut Context<Self>) {
        let ids: Vec<String> = self
            .items
            .iter()
            .filter(|item| item.thumbnail.is_none() && !self.thumb_pending.contains(&item.id))
            .take(50)
            .map(|item| item.id.clone())
            .collect();
        if ids.is_empty() {
            return;
        }
        for id in &ids {
            self.thumb_pending.insert(id.clone());
        }
        for id in ids {
            let backend = self.backend.clone();
            let future = rename::get_thumbnail(backend.clone(), id.clone());
            bridge::run_async(cx, &backend, future, move |page, _result, cx| {
                page.thumb_pending.remove(&id);
                cx.notify();
            });
        }
    }

    fn undo_last(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self
            .items
            .iter()
            .rev()
            .find(|item| item.status == "renamed")
            .map(|item| item.id.clone())
        {
            self.item_action("undo", id, cx);
        }
    }

    fn approve_all(&mut self, cx: &mut Context<Self>) {
        let ids: Vec<String> = self
            .items
            .iter()
            .filter(|item| item.status == "pendingApproval")
            .map(|item| item.id.clone())
            .collect();
        if ids.is_empty() || self.is_busy() {
            return;
        }
        let count = ids.len();
        let backend = self.backend.clone();
        let worker = backend.clone();
        self.set_busy("approve-all", cx);
        bridge::run_blocking(
            cx,
            &backend,
            move || rename::approve_batch(worker, ids),
            move |page, result, cx| {
                let notice = match result {
                    Ok(items) => (NoticeKind::Success, format!("已通过 {count} 个条目（{} 个成功）", items.len())),
                    Err(error) => (NoticeKind::Error, format!("全部通过失败：{error}")),
                };
                page.clear_busy(Some(notice), cx);
            },
        );
    }

    fn toggle_detail(&mut self, cx: &mut Context<Self>) {
        self.detail_collapsed = !self.detail_collapsed;
        cx.notify();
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
        let recursive = self.recursive;
        let backend = self.backend.clone();
        let worker = backend.clone();
        self.set_busy("add", cx);
        bridge::run_blocking(
            cx,
            &backend,
            move || {
                let result = queue::add_paths(worker.clone(), paths, recursive);
                // 导入结果由事件泵统一弹窗口通知；页面只负责刷新队列与忙碌状态。
                let _ = worker.emit(AppEvent::ImportFinished(result.clone()));
                result
            },
            move |page, _result, cx| {
                // 成功与失败都只由事件泵弹窗口通知，避免与内联 Alert 重复。
                page.clear_busy(None, cx);
            },
        );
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
        let has_pending = self.items.iter().any(|i| i.status == "pendingApproval");
        let can_undo = self.items.iter().any(|i| i.status == "renamed");
        let weak = cx.entity().downgrade();
        let view_mode = self.view_mode;
        let view_menu_move = weak.clone();
        let view_menu_small = weak.clone();
        let view_menu_details = weak.clone();
                let view_dropdown = DropdownButton::new("queue-view")
            .button(
                Button::new("queue-view-button")
                    .ghost()
                    .small()
                    .icon(view_mode.icon())
                    .label("查看")
                    .tooltip(format!("切换队列查看模式（当前：{}）", view_mode.label()))
            )
            .menu_accessibility_label("队列查看模式")
            .dropdown_menu(move |menu, _, _| {
                let move_weak = view_menu_move.clone();
                let small_weak = view_menu_small.clone();
                let details_weak = view_menu_details.clone();
                menu.item(
                    PopupMenuItem::new("大图标")
                        .icon(IconName::GalleryVerticalEnd)
                        .checked(view_mode == QueueViewMode::LargeIcons)
                        .on_click(move |_, _, cx| {
                            let _ = move_weak.update(cx, |this, cx| {
                                this.view_mode = QueueViewMode::LargeIcons;
                                cx.notify();
                            });
                        }),
                )
                .item(
                    PopupMenuItem::new("小图标")
                        .icon(IconName::LayoutDashboard)
                        .checked(view_mode == QueueViewMode::SmallIcons)
                        .on_click(move |_, _, cx| {
                            let _ = small_weak.update(cx, |this, cx| {
                                this.view_mode = QueueViewMode::SmallIcons;
                                cx.notify();
                            });
                        }),
                )
                .item(
                    PopupMenuItem::new("详细信息")
                        .icon(IconName::FileText)
                        .checked(view_mode == QueueViewMode::Details)
                        .on_click(move |_, _, cx| {
                            let _ = details_weak.update(cx, |this, cx| {
                                this.view_mode = QueueViewMode::Details;
                                cx.notify();
                            });
                        }),
                )
            });
        div()
            .flex_none()
            .flex()
            .flex_col()
            .gap_2()
            .px_6()
            .pt_5()
            .pb_3()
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
                Toolbar::new("queue-toolbar")
                    .content(div().w(px(220.)).child(Input::new(&self.search_input).w_full()))
                    .child(view_dropdown)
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
                    .content(div().flex_1())
                    .child(
                        Button::new("queue-undo-last")
                            .ghost()
                            .small()
                            .icon(IconName::Undo2)
                            .label("撤销")
                            .tooltip("撤销最近一次已完成的改名")
                            .disabled(busy || !can_undo)
                            .on_click(cx.listener(|this, _, _, cx| this.undo_last(cx))),
                    )
                    .child(
                        Button::new("queue-approve-all")
                            .primary()
                            .small()
                            .icon(IconName::Check)
                            .label("全部通过")
                            .tooltip("按 AI 建议通过全部待确认条目")
                            .disabled(busy || !has_pending)
                            .loading(self.busy.as_deref() == Some("approve-all"))
                            .on_click(cx.listener(|this, _, _, cx| this.approve_all(cx))),
                    )
                    .child(
                        Button::new("queue-back-top")
                            .ghost()
                            .small()
                            .icon(IconName::ArrowUp)
                            .label("回到顶部")
                            .tooltip("滚动到队列顶部")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.queue_scroll.scroll_to_item(0);
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("queue-toggle-detail")
                            .ghost()
                            .small()
                            .icon(if self.detail_collapsed { IconName::PanelRightOpen } else { IconName::PanelRightClose })
                            .tooltip(if self.detail_collapsed { "展开右侧详情" } else { "折叠右侧详情" })
                            .disabled(total == 0)
                            .on_click(cx.listener(|this, _, _, cx| this.toggle_detail(cx))),
                    )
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
        let running = status == "running";
        let progress = item.progress.min(100);
        let mode = self.view_mode;
        let (thumb_w, thumb_h) = mode.thumbnail_size();
        let thumbnail = if let Some(source) = &item.thumbnail {
            thumbnail_image(source, thumb_w, thumb_h)
        } else {
            div()
                .w(px(thumb_w))
                .h(px(thumb_h))
                .flex_none()
                .rounded(px(6.))
                .bg(theme.muted)
                .flex()
                .items_center()
                .justify_center()
                .text_color(theme.muted_foreground)
                .child(IconName::Frame)
                .into_any_element()
        };

        let mut info = div().flex_1().min_w_0().flex().flex_col().gap_1();
        info = info.child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .min_w_0()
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
                .child(status_tag(status)),
        );
        if let Some(suggestion) = &item.suggestion {
            let ai_name = if suggestion.proposed_name.trim().is_empty() {
                suggestion.title.clone()
            } else {
                suggestion.proposed_name.clone()
            };
            info = info.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .min_w_0()
                    .child(Tag::secondary().xsmall().child("AI 建议"))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_sm()
                            .text_color(theme.primary)
                            .child(ai_name),
                    ),
            );
            if mode == QueueViewMode::Details && !suggestion.plot.trim().is_empty() {
                info = info.child(
                    div()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .line_clamp(2)
                        .child(suggestion.plot.clone()),
                );
            }
            if mode == QueueViewMode::Details && !suggestion.tags.is_empty() {
                let mut chips = div().flex().flex_wrap().gap_1();
                for tag in suggestion.tags.iter().take(6) {
                    chips = chips.child(Tag::secondary().xsmall().child(tag.clone()));
                }
                info = info.child(chips);
            }
        }
        info = info.child(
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
            info = info.child(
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
            info = info.child(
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
        info = info.child(actions);

        div()
            .id((ElementId::from("queue-row"), id.clone()))
            .flex()
            .items_start()
            .gap_3()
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
            .child(thumbnail)
            .child(info)
            .into_any_element()
    }
}

impl Render for QueuePage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {


        let notice = self.render_notice(cx);
        let all_empty = self.items.is_empty();
        let visible = self.visible_items();
        let empty = visible.is_empty();

        let rows: Vec<AnyElement> = if empty {
            Vec::new()
        } else {
            visible.iter().map(|item| self.render_row(0, item, cx)).collect()
        };
        let toolbar = self.render_toolbar(cx);
        let detail = if all_empty || self.detail_collapsed { None } else { Some(self.render_detail(window, cx)) };

        let mut body = div().flex_1().min_h_0().flex();
        if empty {
            let (icon, title, description) = if all_empty {
                (IconName::Inbox, "队列还是空的", "添加视频文件或文件夹，AI 会根据关键帧给出命名建议")
            } else {
                (IconName::Search, "没有匹配条目", "换个关键词试试，或清空搜索查看全部条目")
            };
            let mut content = EmptyContent::new();
            if all_empty {
                content = content.child(
                    Button::new("queue-empty-add")
                        .primary()
                        .icon(IconName::Plus)
                        .label("添加文件")
                        .disabled(self.is_busy())
                        .on_click(cx.listener(|this, _, _, cx| this.pick_files(cx))),
                );
            } else {
                content = content.child(
                    Button::new("queue-clear-search")
                        .outline()
                        .icon(IconName::Search)
                        .label("清空搜索")
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.search.clear();
                            this.search_input.update(cx, |state, cx| state.set_value("", window, cx));
                            cx.notify();
                        })),
                );
            }
            body = body.child(
                Empty::new()
                    .child(
                        EmptyHeader::new()
                            .media(
                                EmptyMedia::new()
                                    .with_variant(EmptyMediaVariant::Icon)
                                    .child(icon),
                            )
                            .title(EmptyTitle::new().child(title))
                            .description(EmptyDescription::new().child(description)),
                    )
                    .child(content),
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
                        .track_scroll(&self.queue_scroll)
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
