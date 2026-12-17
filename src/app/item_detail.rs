//! 队列页右侧的条目详情面板：元数据、建议与标题编辑。

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::Input;
use gpui_kit::component::tag::Tag;
use gpui_kit::component::group_box::{GroupBox, GroupBoxVariants as _};
use gpui_kit::component::description_list::{DescriptionItem, DescriptionList};
use gpui_kit::component::{Disableable as _, IconName, Sizable as _, StyledExt as _};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::{NoticeKind, QueuePage};
use crate::app::bridge;
use crate::app::format;
use crate::core::pipeline;
use crate::core::rename;
use crate::core::types::QueueItem;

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
                                match status {
                                    "renamed" => Tag::success(),
                                    "failed" => Tag::danger(),
                                    "running" => Tag::info(),
                                    "pendingApproval" => Tag::warning(),
                                    "cancelled" | "ignored" => Tag::secondary(),
                                    "queued" => Tag::info(),
                                    _ => Tag::secondary(),
                                }
                                .xsmall()
                                .rounded_full()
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
            .child({
                let mut info = DescriptionList::vertical()
                    .bordered(true)
                    .columns(1)
                    .child(DescriptionItem::new("文件路径").value(item.path.clone()))
                    .child(DescriptionItem::new("大小").value(format::format_bytes(item.size_bytes)))
                    .child(DescriptionItem::new("时长").value(format::format_duration(item.duration)))
                    .child(DescriptionItem::new("创建时间").value(
                        if item.creation_time.trim().is_empty() { "—".to_string() } else { item.creation_time.clone() },
                    ));
                if let Some(output) = item.output_path.clone() {
                    info = info.child(DescriptionItem::new("输出路径").value(output));
                }
                GroupBox::new().outline().title("基础信息").child(info)
            });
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
                let mut grid = DescriptionList::vertical()
                    .bordered(true)
                    .columns(1);
                for (label, value) in rows {
                    grid = grid.child(DescriptionItem::new(label).value(value));
                }
                media_block = Some(
                    GroupBox::new()
                        .outline()
                        .title("媒体信息")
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
                    chips = chips.child(Tag::secondary().xsmall().child(tag.clone()));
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
