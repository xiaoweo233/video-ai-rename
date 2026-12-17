//! 日志页：实时运行日志、导出与清空。

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::alert::Alert;
use gpui_kit::component::button::{Button, ButtonVariants as _, DropdownButton};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::menu::PopupMenuItem;
use gpui_kit::component::toolbar::Toolbar;
use gpui_kit::component::empty::{Empty, EmptyDescription, EmptyHeader, EmptyMedia, EmptyMediaVariant, EmptyTitle};
use gpui_kit::component::table::{Column, DataTable, TableDelegate, TableState};
use gpui_kit::component::tag::Tag;
use gpui_kit::component::{Disableable as _, IconName, Sizable as _, StyledExt as _, WindowExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::app::bridge::{self, PickMode};
use crate::app::format;
use crate::core::state::{self, AppEvent, Shared};
use crate::core::types::LogEntry;

/// 最多保留并渲染的日志条数，避免长会话拖慢渲染。
const MAX_ENTRIES: usize = 2000;
/// 条目编号列只展示前几个字符，完整编号保存在导出文件里。
const ID_CHARS: usize = 10;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum NoticeKind {
    Success,
    Error,
}

pub struct LogsPage {
    pub(crate) backend: Shared,
    entries: Vec<LogEntry>,
    notice: Option<(NoticeKind, String)>,
    busy: Option<&'static str>,
    /// 一旦有旧记录被 `MAX_ENTRIES` 截掉就保持为真，直到清空或重新载入。
    dropped: bool,
    /// 固定行高日志表格，负责虚拟滚动。
    table: Entity<TableState<LogTableDelegate>>,
    level: String,
    search: String,
    search_input: Entity<InputState>,
    _search_sub: Subscription,
}

/// 日志表格的数据源：只读快照，刷新时整体替换。
pub struct LogTableDelegate {
    entries: Vec<LogEntry>,
}

impl TableDelegate for LogTableDelegate {
    fn columns_count(&self, _: &App) -> usize { 4 }

    fn rows_count(&self, _: &App) -> usize { self.entries.len() }

    fn column(&self, col_ix: usize, _: &App) -> Column {
        match col_ix {
            0 => Column::new("time", "时间"),
            1 => Column::new("level", "级别"),
            2 => Column::new("item", "条目"),
            _ => Column::new("message", "消息"),
        }
    }

    fn render_td(
        &mut self,
        row_ix: usize,
        col_ix: usize,
        _window: &mut Window,
        cx: &mut Context<TableState<Self>>,
    ) -> impl IntoElement {
        let index = self.entries.len().saturating_sub(1).saturating_sub(row_ix);
        let Some(entry) = self.entries.get(index) else {
            return div().into_any_element();
        };
        let theme = cx.theme();
        match col_ix {
            0 => div()
                .text_xs()
                .text_color(theme.muted_foreground)
                .font_family(theme.mono_font_family.clone())
                .child(format::short_time(&entry.timestamp))
                .into_any_element(),
            1 => {
                let level = entry.level.to_ascii_uppercase();
                let tag = match level.as_str() {
                    "ERROR" | "ERR" => Tag::danger(),
                    "WARN" | "WARNING" => Tag::warning(),
                    "INFO" => Tag::info(),
                    _ => Tag::secondary(),
                };
                div().child(tag.xsmall().child(level)).into_any_element()
            }
            2 => {
                let short_id = entry.item_id.as_deref().map(|id| {
                    let mut value: String = id.chars().take(ID_CHARS).collect();
                    if id.chars().count() > ID_CHARS {
                        value.push('…');
                    }
                    value
                });
                div()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .font_family(theme.mono_font_family.clone())
                    .truncate()
                    .child(short_id.unwrap_or_else(|| "—".to_string()))
                    .into_any_element()
            }
            _ => div()
                .text_sm()
                .text_color(theme.foreground)
                .child(entry.message.clone())
                .into_any_element(),
        }
    }
}
impl LogsPage {
    fn visible_entries(&self) -> Vec<LogEntry> {
        let level = self.level.to_ascii_uppercase();
        let query = self.search.trim().to_lowercase();
        self.entries
            .iter()
            .filter(|entry| {
                let level_ok = level == "全部" || level.is_empty() || entry.level.eq_ignore_ascii_case(&level);
                let search_ok = query.is_empty()
                    || entry.message.to_lowercase().contains(&query)
                    || entry.item_id.as_deref().is_some_and(|id| id.to_lowercase().contains(&query));
                level_ok && search_ok
            })
            .cloned()
            .collect()
    }

    fn set_level(&mut self, level: String, cx: &mut Context<Self>) {
        self.level = level;
        self.sync_table(cx);
        cx.notify();
    }

    fn sync_table(&mut self, cx: &mut Context<Self>) {
        let entries = self.visible_entries();
        self.table.update(cx, |state, cx| {
            state.delegate_mut().entries = entries;
            state.refresh(cx);
        });
    }

    pub fn new(window: &mut Window, cx: &mut Context<Self>, backend: Shared) -> Self {
        let mut entries = state::get_logs(&backend);
        let dropped = Self::trim(&mut entries);
        let table = cx.new(|cx| TableState::new(LogTableDelegate { entries: entries.clone() }, window, cx));
        let search_input = cx.new(|cx| InputState::new(window, cx).placeholder("搜索日志内容或条目 ID"));
        let search_sub = cx.subscribe(&search_input, |this, input, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.search = input.read(cx).value().to_string();
                this.sync_table(cx);
                cx.notify();
            }
        });
        Self { backend, entries, notice: None, busy: None, dropped, table, level: "全部".to_string(), search: String::new(), search_input, _search_sub: search_sub }
    }

    /// 只保留最新的 `MAX_ENTRIES` 条；返回是否发生了裁剪。
    fn trim(entries: &mut Vec<LogEntry>) -> bool {
        if entries.len() > MAX_ENTRIES {
            let overflow = entries.len() - MAX_ENTRIES;
            entries.drain(0..overflow);
            true
        } else {
            false
        }
    }

    pub fn on_event(&mut self, event: &AppEvent, cx: &mut Context<Self>) {
        if let AppEvent::LogEntry(entry) = event {
            self.entries.push(entry.clone());
            self.dropped |= Self::trim(&mut self.entries);
            self.sync_table(cx);
            cx.notify();
        }
    }

    pub fn on_activate(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.refresh(cx);
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.entries = state::get_logs(&self.backend);
        self.dropped = Self::trim(&mut self.entries);
        self.sync_table(cx);
        cx.notify();
    }

    fn export(&mut self, cx: &mut Context<Self>) {
        if self.busy.is_some() {
            return;
        }
        self.busy = Some("export");
        cx.notify();
        let backend = self.backend.clone();
        // `pick` 需要 `&'static str` 作为默认文件名；每次导出只泄漏一个很短的名字。
        let default_name: &'static str = Box::leak(format::logs_file_name().into_boxed_str());
        bridge::pick(cx, &backend, PickMode::Save, "导出日志", Some(default_name), move |page, selection, cx| {
            let Some(path) = selection.and_then(|mut paths| paths.pop()) else {
                page.busy = None;
                cx.notify();
                return;
            };
            let path = path.to_string_lossy().into_owned();
            let backend = page.backend.clone();
            let worker = backend.clone();
            bridge::run_blocking(cx, &backend, move || state::export_logs(&worker, path), |page, result, _cx| {
                page.busy = None;
                page.notice = Some(match result {
                    Ok(()) => (NoticeKind::Success, "日志已导出".to_string()),
                    Err(error) => (NoticeKind::Error, format!("导出失败：{error}")),
                });
            });
        });
    }

    fn clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy.is_some() {
            return;
        }
        let backend = self.backend.clone();
        let entity = cx.entity();
        window.open_alert_dialog(cx, move |alert, _, _| {
            let backend = backend.clone();
            let entity = entity.clone();
            alert
                .title("清空全部日志？")
                .description("将删除当前会话中记录的所有日志条目，且无法恢复。需要留档时请先导出日志。")
                .ok_text("清空日志")
                .cancel_text("取消")
                .show_cancel(true)
                .on_ok(move |_, _window, cx| {
                    state::clear_logs(&backend);
                    let _ = entity.update(cx, |page: &mut LogsPage, cx| {
                        page.entries.clear();
                        page.dropped = false;
                        page.sync_table(cx);
                        page.notice = Some((NoticeKind::Success, "日志已清空".to_string()));
                        cx.notify();
                    });
                    true
                })
        });
    }

    fn level_dropdown(&self, cx: &mut Context<Self>) -> DropdownButton {
        let current = self.level.clone();
        let weak = cx.entity().downgrade();
        DropdownButton::new("logs-level")
            .button(
                Button::new("logs-level-button")
                    .ghost()
                    .small()
                    .icon(IconName::Menu)
                    .label(format!("级别：{current}")),
            )
            .menu_accessibility_label("日志级别筛选")
            .dropdown_menu(move |menu, _, _| {
                let mut menu = menu;
                for level in ["全部", "DEBUG", "INFO", "WARN", "ERROR"] {
                    let weak = weak.clone();
                    let value = level.to_string();
                    menu = menu.item(
                        PopupMenuItem::new(level)
                            .icon(IconName::Menu)
                            .checked(current == level)
                            .on_click(move |_, _, cx| {
                                let value = value.clone();
                                let _ = weak.update(cx, |this, cx| this.set_level(value.clone(), cx));
                            }),
                    );
                }
                menu
            })
    }
    fn render_notice(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (kind, message) = self.notice.as_ref()?;
        let id = match kind {
            NoticeKind::Success => "logs-notice-success",
            NoticeKind::Error => "logs-notice-error",
        };
        let alert = match kind {
            NoticeKind::Success => Alert::success(id, message.clone()),
            NoticeKind::Error => Alert::error(id, message.clone()),
        };
        Some(alert.on_close(cx.listener(|this, _, _, cx| { this.notice = None; cx.notify(); })).into_any_element())
    }
}

impl Render for LogsPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let count = self.visible_entries().len();
        let total = self.entries.len();
        let busy = self.busy.is_some();
        let busy_export = self.busy == Some("export");
        let notice = self.render_notice(cx);
        let dropped = self.dropped;
        let subtitle = if dropped {
            format!("运行记录实时更新 · 仅显示最近 {MAX_ENTRIES} 条")
        } else {
            "运行记录实时更新；可导出为文本文件便于排查问题。".to_string()
        };
        let header = div()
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
                            .child(div().text_xl().font_semibold().child("日志"))
                            .child(div().text_sm().text_color(theme.muted_foreground).child(subtitle)),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(div().text_sm().text_color(theme.muted_foreground).child(format!("{count}/{total} 条")))
                            .child(
                                Button::new("logs-refresh")
                                    .outline()
                                    .small()
                                    .icon(IconName::RefreshCw)
                                    .label("刷新")
                                    .tooltip("重新读取全部日志")
                                    .disabled(busy)
                                    .on_click(cx.listener(|this, _, _, cx| this.refresh(cx))),
                            )
                            .child(
                                Button::new("logs-export")
                                    .outline()
                                    .small()
                                    .icon(IconName::ArrowDown)
                                    .label("导出日志")
                                    .tooltip("将当前日志导出为文本文件")
                                    .loading(busy_export)
                                    .disabled(busy || count == 0)
                                    .on_click(cx.listener(|this, _, _, cx| this.export(cx))),
                            )
                            .child(
                                Button::new("logs-clear")
                                    .outline()
                                    .small()
                                    .icon(IconName::Delete)
                                    .label("清空日志")
                                    .tooltip("删除当前会话的全部日志")
                                    .disabled(busy || count == 0)
                                    .on_click(cx.listener(|this, _, window, cx| this.clear(window, cx))),
                            ),
                    ),
            )
            .child(
                Toolbar::new("logs-toolbar")
                    .child(self.level_dropdown(cx))
                    .content(div().w(px(240.)).child(Input::new(&self.search_input).w_full())),
            )
            .when_some(notice, |d, notice| d.child(notice));

        let body = if count > 0 {
            div()
                .flex_1()
                .min_h_0()
                .p_4()
                .child(
                    DataTable::new(&self.table)
                        .stripe(true)
                        .bordered(false)
                        .accessibility_label("运行日志"),
                )
                .into_any_element()
        } else {
            let (title, description) = if total > 0 {
                ("没有匹配日志", "调整级别或搜索关键词后再试")
            } else {
                ("暂无日志", "导入素材、开始分析或保存设置后，运行记录会出现在这里。")
            };
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    Empty::new().child(
                        EmptyHeader::new()
                            .media(
                                EmptyMedia::new()
                                    .with_variant(EmptyMediaVariant::Icon)
                                    .child(IconName::FileText),
                            )
                            .title(EmptyTitle::new().child(title))
                            .description(EmptyDescription::new().child(description)),
                    ),
                )
                .into_any_element()
        };

        div().size_full().flex().flex_col().child(header).child(body)
    }
}
