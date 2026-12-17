//! 日志页（占位，由子智能体 logs-ui 实现）。

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::button::Button;
use gpui_kit::*;

use crate::core::state::{AppEvent, Shared};
use crate::core::types::LogEntry;

pub struct LogsPage {
    pub(crate) backend: Shared,
    pub(crate) entries: Vec<LogEntry>,
}

impl LogsPage {
    pub fn new(_window: &mut Window, _cx: &mut Context<Self>, backend: Shared) -> Self {
        let entries = crate::core::state::get_logs(&backend);
        Self { backend, entries }
    }

    pub fn on_event(&mut self, event: &AppEvent, cx: &mut Context<Self>) {
        if let AppEvent::LogEntry(entry) = event {
            self.entries.push(entry.clone());
            cx.notify();
        }
    }

    pub fn on_activate(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.entries = crate::core::state::get_logs(&self.backend);
        cx.notify();
    }
}

impl Render for LogsPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full().p_6().bg(cx.theme().background).child(
            Button::new("logs-placeholder").label("日志页待实现").on_click(|_, _, _| {}),
        )
    }
}
