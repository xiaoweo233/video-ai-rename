//! 设置页（占位，由子智能体 settings-ui 实现）。

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::component::button::Button;
use gpui_kit::*;

use crate::core::state::{AppEvent, Shared};

pub struct SettingsPage {
    pub(crate) backend: Shared,
}

impl SettingsPage {
    pub fn new(_window: &mut Window, _cx: &mut Context<Self>, backend: Shared) -> Self {
        Self { backend }
    }

    pub fn on_event(&mut self, _event: &AppEvent, _cx: &mut Context<Self>) {}

    pub fn on_activate(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
    }
}

impl Render for SettingsPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full().p_6().bg(cx.theme().background).child(
            Button::new("settings-placeholder").label("设置页待实现").on_click(|_, _, _| {}),
        )
    }
}
