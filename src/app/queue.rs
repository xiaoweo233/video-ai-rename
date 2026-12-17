//! 队列页（占位，由子智能体 queue-ui 实现）。

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::button::Button;
use gpui_kit::*;

use crate::core::state::{AppEvent, Shared};
use crate::core::types::QueueItem;

pub struct QueuePage {
    pub(crate) backend: Shared,
    pub(crate) items: Vec<QueueItem>,
    pub(crate) selected: Option<String>,
}

impl QueuePage {
    pub fn new(_window: &mut Window, _cx: &mut Context<Self>, backend: Shared) -> Self {
        let items = crate::core::queue::get_queue(&backend);
        Self { backend, items, selected: None }
    }

    pub fn on_event(&mut self, event: &AppEvent, cx: &mut Context<Self>) {
        if let AppEvent::QueueUpdated(item) = event {
            self.upsert(item.clone());
            cx.notify();
        }
    }

    pub fn on_activate(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.items = crate::core::queue::get_queue(&self.backend);
        cx.notify();
    }

    pub fn upsert(&mut self, item: QueueItem) {
        if let Some(slot) = self.items.iter_mut().find(|i| i.id == item.id) {
            *slot = item;
        } else {
            self.items.push(item);
        }
    }
}

impl Render for QueuePage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full().p_6().bg(cx.theme().background).child(
            Button::new("queue-placeholder").label("队列页待实现").on_click(|_, _, _| {}),
        )
    }
}
