//! 队列页右侧的条目详情面板：元数据、建议与标题编辑。

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::Input;
use gpui_kit::component::{Disableable as _, IconName, Sizable as _, StyledExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{NoticeKind, QueuePage};
use crate::app::bridge;
use crate::app::format;
use crate::core::pipeline;
use crate::core::rename;
use crate::core::types::QueueItem;

fn field(label: &str, value: impl Into<SharedString>, theme: &gpui_kit::component::theme::Theme) -> impl IntoElement {
    let value: SharedString = value.into();
    div()
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(div().text_xs().text_color(theme.muted_foreground).child(label.to_string()))
        .child(div().text_sm().child(value))
}

impl QueuePage {
    /// 详情栏（右侧）：无选中时给出引导文案。
    pub(crate) fn render_detail(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let theme = cx.theme().clone();
        // 选中条目拿到/刷新建议后，在这里补建或回填标题输入框。
        if self.selected_item().and_then(|i| i.suggestion.as_ref()).is_some() {
            self.sync_title_input(window, cx);
        }
        let Some(item) = self.selected_item().cloned() else {
            return div()
                .w(px(340.))
                .flex_none()
                .h_full()
                .border_l_1()
                .border_color(theme.border)
                .bg(theme.sidebar)
                .flex()
                .items_center()
                .justify_center()
                .p_6()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap_2()
                        .text_center()
                        .child(div().text_color(theme.muted_foreground).child(IconName::FileText))
                        .child(div().text_sm().font_medium().child("选择一个条目查看详情"))
                        .child(
                            div()
                                .text_xs()
                                .text_color(theme.muted_foreground)
                                .child("点击左侧列表中的任意条目，可查看元数据、AI 建议并修改标题。"),
                        ),
                )
                .into_any_element();
        };

        let id = item.id.clone();
        let status = item.status.as_str();
        let status_color = format::status_color(status, &theme);
        let busy = self.is_busy();
        let can_start = matches!(status, "queued" | "failed" | "cancelled" | "ignored");
        let can_approve = status == "pendingApproval";
        let can_undo = status == "renamed";

        let mut panel = div()
            .id("queue-detail-scroll")
            .w(px(340.))
            .flex_none()
            .h_full()
            .border_l_1()
            .border_color(theme.border)
            .bg(theme.sidebar)
            .overflow_y_scroll()
            .p_5()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .text_sm()
                            .font_semibold()
                            .text_color(theme.foreground)
                            .line_clamp(2)
                            .child(item.file_name.clone()),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .px(px(8.))
                                    .py(px(2.))
                                    .rounded_full()
                                    .text_xs()
                                    .font_medium()
                                    .text_color(status_color)
                                    .border_1()
                                    .border_color(status_color)
                                    .child(format::status_icon(status))
                                    .child(format::status_label(status)),
                            )
                            .when(status == "running" || status == "pendingApproval", |d| {
                                d.child(
                                    div()
                                        .text_xs()
                                        .text_color(theme.muted_foreground)
                                        .child(format::stage_label(&item.stage)),
                                )
                            }),
                    )
                    .when_some(item.error.clone(), |d, error| {
                        d.child(
                            div()
                                .p_2()
                                .rounded_md()
                                .bg(theme.danger)
                                .text_xs()
                                .text_color(theme.danger_foreground)
                                .child(error),
                        )
                    }),
            )
            // 基础信息
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(field("文件路径", item.path.clone(), &theme))
                    .child(
                        div()
                            .flex()
                            .gap_4()
                            .child(field("大小", format::format_bytes(item.size_bytes), &theme))
                            .child(field("时长", format::format_duration(item.duration), &theme)),
                    )
                    .child(field(
                        "创建时间",
                        if item.creation_time.trim().is_empty() { "—".to_string() } else { item.creation_time.clone() },
                        &theme,
                    ))
                    .when_some(item.output_path.clone(), |d, output| {
                        d.child(field("输出路径", output, &theme))
                    }),
            );

        // 媒体信息（先构建，排在 AI 建议之后显示）
        let mut media_block: Option<AnyElement> = None;
        if let Some(media) = &item.media {
            let mut rows: Vec<(&str, String)> = Vec::new();
            if media.width > 0 || media.height > 0 {
                rows.push(("分辨率", format!("{} × {}", media.width, media.height)));
            }
            if !media.video_codec.is_empty() {
                rows.push(("视频编码", media.video_codec.clone()));
            }
            if !media.framerate.is_empty() {
                rows.push(("帧率", media.framerate.clone()));
            }
            if !media.video_bitrate.is_empty() {
                rows.push(("视频码率", media.video_bitrate.clone()));
            }
            if !media.audio_codec.is_empty() {
                rows.push(("音频编码", media.audio_codec.clone()));
            }
            if !media.sample_rate.is_empty() {
                rows.push(("采样率", media.sample_rate.clone()));
            }
            if !media.aspect.is_empty() {
                rows.push(("宽高比", media.aspect.clone()));
            }
            if !media.pix_fmt.is_empty() {
                rows.push(("像素格式", media.pix_fmt.clone()));
            }
            if !rows.is_empty() {
                let mut grid = div().flex().flex_col().gap_2();
                for (label, value) in rows {
                    grid = grid.child(field(label, value, &theme));
                }
                media_block = Some(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .pt_3()
                        .border_t_1()
                        .border_color(theme.border)
                        .child(div().text_xs().font_semibold().text_color(theme.muted_foreground).child("媒体信息"))
                        .child(grid)
                        .into_any_element(),
                );
            }
        }

        // AI 建议
        if let Some(suggestion) = &item.suggestion {
            let proposed = suggestion.proposed_name.clone();
            let plot = suggestion.plot.clone();
            let tags = suggestion.tags.clone();
            let mut suggestion_block = div()
                .flex()
                .flex_col()
                .gap_2()
                .pt_3()
                .border_t_1()
                .border_color(theme.border)
                .child(div().text_xs().font_semibold().text_color(theme.muted_foreground).child("AI 建议"))
                .child(
                    div()
                        .p_3()
                        .rounded_md()
                        .bg(theme.muted)
                        .border_1()
                        .border_color(theme.border)
                        .text_sm()
                        .font_medium()
                        .text_color(theme.foreground)
                        .child(proposed),
                );
            if !plot.is_empty() {
                suggestion_block = suggestion_block.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(div().text_xs().text_color(theme.muted_foreground).child("简介"))
                        .child(div().text_sm().text_color(theme.foreground).whitespace_normal().child(plot)),
                );
            }
            if !tags.is_empty() {
                let mut chips = div().flex().flex_wrap().gap_1();
                for tag in tags.iter().take(30) {
                    chips = chips.child(
                        div()
                            .px(px(6.))
                            .py(px(2.))
                            .rounded_md()
                            .bg(theme.accent)
                            .text_xs()
                            .text_color(theme.accent_foreground)
                            .child(tag.clone()),
                    );
                }
                suggestion_block = suggestion_block.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(div().text_xs().text_color(theme.muted_foreground).child("标签"))
                        .child(chips),
                );
            }
            // 标题编辑
            if let Some(input) = &self.title_input {
                suggestion_block = suggestion_block.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(div().text_xs().text_color(theme.muted_foreground).child("编辑标题"))
                        .child(Input::new(input).w_full()),
                );
            }
            let title_now = self
                .title_input
                .as_ref()
                .map(|i| i.read(cx).value().trim().to_string())
                .unwrap_or_else(|| suggestion.title.clone());
            let title_empty = title_now.is_empty();
            let title_changed = title_now != suggestion.title;
            let mut buttons = div().flex().items_center().gap_2().flex_wrap();
            if can_approve {
                buttons = buttons.child(
                    Button::new((ElementId::from("queue-detail-approve"), id.clone()))
                        .primary()
                        .small()
                        .icon(IconName::Check)
                        .label(if title_changed { "保存标题并改名" } else { "通过并改名" })
                        .tooltip("按当前标题生成新文件名并执行改名")
                        .disabled(busy || title_empty)
                        .on_click(cx.listener({
                            let id = id.clone();
                            move |this, _, _, cx| this.approve_with_title(id.clone(), cx)
                        })),
                );
            }
            if can_undo {
                buttons = buttons.child(
                    Button::new((ElementId::from("queue-detail-undo"), id.clone()))
                        .outline()
                        .small()
                        .icon(IconName::Undo2)
                        .label("撤销改名")
                        .disabled(busy)
                        .on_click(cx.listener({
                            let id = id.clone();
                            move |this, _, _, cx| this.item_action("undo", id.clone(), cx)
                        })),
                );
            }
            if can_start {
                buttons = buttons.child(
                    Button::new((ElementId::from("queue-detail-start"), id.clone()))
                        .outline()
                        .small()
                        .icon(IconName::Play)
                        .label("重新分析")
                        .disabled(busy)
                        .on_click(cx.listener({
                            let id = id.clone();
                            move |this, _, _, cx| this.item_action("start", id.clone(), cx)
                        })),
                );
            }
            buttons = buttons.child(
                Button::new((ElementId::from("queue-detail-save-title"), id.clone()))
                    .outline()
                    .small()
                    .icon(IconName::FileText)
                    .label("仅保存标题")
                    .tooltip("只保存标题与建议，不改名")
                    .disabled(busy || title_empty || !title_changed)
                    .on_click(cx.listener({
                        let id = id.clone();
                        move |this, _, _, cx| this.save_title(id.clone(), cx)
                    })),
            );
            suggestion_block = suggestion_block.child(buttons);
            panel = panel.child(suggestion_block);
        } else if status == "pendingApproval" {
            panel = panel.child(
                div()
                    .text_sm()
                    .text_color(theme.muted_foreground)
                    .child("该条目等待确认，但尚未生成命名建议。"),
            );
        }

        if let Some(media_block) = media_block {
            panel = panel.child(media_block);
        }

        panel.into_any_element()
    }

    /// 读取当前标题输入值。
    fn current_title(&self, cx: &App) -> Option<String> {
        self.title_input.as_ref().map(|i| i.read(cx).value().trim().to_string())
    }

    fn save_title(&mut self, id: String, cx: &mut Context<Self>) {
        if self.is_busy() {
            return;
        }
        let Some(title) = self.current_title(cx) else {
            return;
        };
        if title.is_empty() {
            self.notice = Some((NoticeKind::Error, "标题不能为空".to_string()));
            cx.notify();
            return;
        }
        let backend = self.backend.clone();
        let worker = backend.clone();
        let id2 = id.clone();
        self.set_busy("save-title", cx);
        bridge::run_blocking(cx, &backend, move || pipeline::edit_suggestion(worker, id2, title), move |page, result, cx| {
            match result {
                Ok(item) => {
                    page.upsert(item);
                    page.title_for = None;
                    page.title_input = None;
                    page.title_shown = None;
                    page.title_subs.clear();
                    page.notice = Some((NoticeKind::Success, "标题已保存".to_string()));
                }
                Err(error) => {
                    page.notice = Some((NoticeKind::Error, format!("保存标题失败：{error}")));
                }
            }
            page.busy = None;
            page.reload(cx);
            cx.notify();
        });
    }

    fn approve_with_title(&mut self, id: String, cx: &mut Context<Self>) {
        if self.is_busy() {
            return;
        }
        let Some(title) = self.current_title(cx) else {
            return;
        };
        if title.is_empty() {
            self.notice = Some((NoticeKind::Error, "标题不能为空".to_string()));
            cx.notify();
            return;
        }
        let current = self.selected_item().and_then(|i| i.suggestion.as_ref()).map(|s| s.title.clone());
        let backend = self.backend.clone();
        let worker = backend.clone();
        let id2 = id.clone();
        self.set_busy("approve", cx);
        bridge::run_blocking(
            cx,
            &backend,
            move || -> Result<QueueItem, String> {
                if current.as_deref() != Some(title.as_str()) {
                    pipeline::edit_suggestion(worker.clone(), id2.clone(), title)?;
                }
                rename::approve_item(worker, id2)
            },
            move |page, result, cx| {
                match result {
                    Ok(item) => {
                        let name = item.output_path.clone().unwrap_or_else(|| item.file_name.clone());
                        page.upsert(item);
                        page.title_for = None;
                        page.title_input = None;
                        page.title_shown = None;
                        page.title_subs.clear();
                        page.notice = Some((NoticeKind::Success, format!("已改名为：{name}")));
                    }
                    Err(error) => {
                        page.notice = Some((NoticeKind::Error, format!("改名失败：{error}")));
                    }
                }
                page.busy = None;
                page.reload(cx);
                cx.notify();
            },
        );
    }
}
