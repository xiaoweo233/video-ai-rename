//! 日志页：实时运行日志、导出与清空。

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::alert::Alert;
use gpui_kit::component::button::Button;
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
}

impl LogsPage {
    pub fn new(_window: &mut Window, _cx: &mut Context<Self>, backend: Shared) -> Self {
        let mut entries = state::get_logs(&backend);
        let dropped = Self::trim(&mut entries);
        Self { backend, entries, notice: None, busy: None, dropped }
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
            cx.notify();
        }
    }

    pub fn on_activate(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.refresh(cx);
    }

    fn refresh(&mut self, cx: &mut Context<Self>) {
        self.entries = state::get_logs(&self.backend);
        self.dropped = Self::trim(&mut self.entries);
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
                        page.notice = Some((NoticeKind::Success, "日志已清空".to_string()));
                        cx.notify();
                    });
                    true
                })
        });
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

    fn render_row(&self, index: usize, entry: &LogEntry, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let level = entry.level.to_ascii_uppercase();
        let level_color = format::level_color(&entry.level, cx.theme());
        let hover_bg = theme.list_hover;
        let short_id = entry.item_id.as_deref().map(|id| {
            let mut s: String = id.chars().take(ID_CHARS).collect();
            if id.chars().count() > ID_CHARS { s.push('…'); }
            s
        });
        div()
            .id(("log-row", index))
            .flex()
            .items_start()
            .gap_3()
            .px_4()
            .py_2()
            .border_b_1()
            .border_color(theme.border)
            .when(index % 2 == 1, |d| d.bg(theme.list_even))
            .hover(move |style| style.bg(hover_bg))
            .child(
                div()
                    .w(px(64.))
                    .flex_none()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .font_family(theme.mono_font_family.clone())
                    .child(format::short_time(&entry.timestamp)),
            )
            .child(
                div()
                    .w(px(56.))
                    .flex_none()
                    .flex()
                    .justify_center()
                    .child(
                        div()
                            .px(px(6.))
                            .py(px(1.))
                            .rounded(px(4.))
                            .text_xs()
                            .font_semibold()
                            .text_color(level_color)
                            .bg(level_color.opacity(0.12))
                            .border_1()
                            .border_color(level_color.opacity(0.35))
                            .child(level),
                    ),
            )
            .child(
                div()
                    .w(px(88.))
                    .flex_none()
                    .text_xs()
                    .text_color(theme.muted_foreground)
                    .font_family(theme.mono_font_family.clone())
                    .truncate()
                    .child(short_id.unwrap_or_else(|| "—".to_string())),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_sm()
                    .text_color(theme.foreground)
                    .whitespace_normal()
                    .child(entry.message.clone()),
            )
    }
}

impl Render for LogsPage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let count = self.entries.len();
        let busy = self.busy.is_some();
        let busy_export = self.busy == Some("export");
        let notice = self.render_notice(cx);
        let rows: Vec<AnyElement> = self
            .entries
            .iter()
            .rev()
            .enumerate()
            .map(|(i, entry)| self.render_row(i, entry, cx).into_any_element())
            .collect();
        let has_rows = !rows.is_empty();
        let dropped = self.dropped;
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
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(theme.muted_foreground)
                                    .child("运行记录实时更新；可导出为文本文件便于排查问题。"),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(theme.muted_foreground)
                                    .child(format!("{count} 条")),
                            )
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
            .when_some(notice, |d, notice| d.child(notice));

        let body = if has_rows {
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .flex_none()
                        .flex()
                        .items_center()
                        .gap_3()
                        .px_4()
                        .py_2()
                        .text_xs()
                        .text_color(theme.muted_foreground)
                        .bg(theme.muted)
                        .border_b_1()
                        .border_color(theme.border)
                        .child(div().w(px(64.)).flex_none().child("时间"))
                        .child(div().w(px(56.)).flex_none().flex().justify_center().child("级别"))
                        .child(div().w(px(88.)).flex_none().child("条目"))
                        .child(div().flex_1().min_w_0().child("消息"))
                        .child(
                            div()
                                .flex_none()
                                .child(if dropped {
                                    format!("最新在上 · 仅显示最近 {MAX_ENTRIES} 条")
                                } else {
                                    "最新在上".to_string()
                                }),
                        ),
                )
                .child(
                    div()
                        .id("logs-scroll")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .children(rows),
                )
                .into_any_element()
        } else {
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
                        .gap_2()
                        .p_8()
                        .text_center()
                        .child(
                            div()
                                .size(px(48.))
                                .rounded_full()
                                .bg(theme.muted)
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_color(theme.muted_foreground)
                                .child(IconName::FileText),
                        )
                        .child(div().text_lg().font_medium().child("暂无日志"))
                        .child(
                            div()
                                .text_sm()
                                .text_color(theme.muted_foreground)
                                .child("导入素材、开始分析或保存设置后，运行记录会出现在这里。"),
                        ),
                )
                .into_any_element()
        };

        div().size_full().flex().flex_col().child(header).child(body)
    }
}
