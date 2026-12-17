//! Small application-level helpers for confirm dialogs and notifications.

use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::component::WindowExt;
use gpui_kit::component::button::ButtonVariant;
use gpui_kit::component::dialog::AlertDialog;
use gpui_kit::{App, Window};

/// Ask the user to confirm a destructive or irreversible action. `on_confirm`
/// runs on the UI thread when the user accepts.
pub fn confirm(
    window: &mut Window,
    cx: &mut App,
    title: &'static str,
    description: &'static str,
    ok_text: &'static str,
    on_confirm: impl Fn(&mut Window, &mut App) + 'static,
) {
    let on_confirm: Rc<RefCell<Option<Box<dyn Fn(&mut Window, &mut App)>>>> =
        Rc::new(RefCell::new(Some(Box::new(on_confirm))));
    window.open_alert_dialog(cx, move |alert: AlertDialog, _, _| {
        let on_confirm = on_confirm.clone();
        alert
            .title(title)
            .description(description)
            .ok_text(ok_text)
            .ok_variant(ButtonVariant::Danger)
            .cancel_text("取消")
            .show_cancel(true)
            .on_ok(move |_, window, cx| {
                if let Some(callback) = on_confirm.borrow_mut().take() {
                    callback(window, cx);
                }
                true
            })
    });
}
