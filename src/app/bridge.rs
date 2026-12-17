//! Bridges between a page entity (GPUI foreground thread) and the backend
//! tokio runtime.
//!
//! Every backend command is a plain function on `Shared` (an `Arc<Backend>`).
//! Async commands run on the backend runtime; blocking commands run on a
//! blocking thread. Both deliver their result back on the UI thread through
//! `cx.spawn`, so page state is only ever touched inside the `done` callback.
//!
//! Usage from a page:
//!
//! ```ignore
//! let backend = self.backend.clone();
//! bridge::run_blocking(cx, &backend, move || queue::get_queue(&backend), |page, items, cx| {
//!     page.items = items;
//! });
//! ```

use std::future::Future;
use std::path::PathBuf;

use gpui_kit::{AsyncApp, Context, Entity};

use crate::core::state::Shared;

/// Run an async backend command (e.g. `ai::test_connection`) on the backend
/// runtime and deliver its result on the UI thread.
pub fn run_async<E, T, F, D>(cx: &mut Context<E>, backend: &Shared, future: F, done: D)
where
    E: 'static,
    T: Send + 'static,
    F: Future<Output = T> + Send + 'static,
    D: FnOnce(&mut E, T, &mut Context<E>) + 'static,
{
    let (tx, rx) = tokio::sync::oneshot::channel::<T>();
    backend.spawn(async move {
        let value = future.await;
        let _ = tx.send(value);
    });
    deliver(cx, rx, done);
}

/// Run a blocking backend command on a blocking thread and deliver its result
/// on the UI thread.
pub fn run_blocking<E, T, F, D>(cx: &mut Context<E>, backend: &Shared, work: F, done: D)
where
    E: 'static,
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
    D: FnOnce(&mut E, T, &mut Context<E>) + 'static,
{
    let (tx, rx) = tokio::sync::oneshot::channel::<T>();
    backend.spawn(async move {
        let value = tokio::task::spawn_blocking(work).await;
        let value = value.unwrap_or_else(|join_error| {
            if join_error.is_panic() {
                std::panic::resume_unwind(join_error.into_panic());
            }
            panic!("backend blocking task was cancelled");
        });
        let _ = tx.send(value);
    });
    deliver(cx, rx, done);
}

fn deliver<E, T, D>(cx: &mut Context<E>, rx: tokio::sync::oneshot::Receiver<T>, done: D)
where
    E: 'static,
    T: Send + 'static,
    D: FnOnce(&mut E, T, &mut Context<E>) + 'static,
{
    let entity: Entity<E> = cx.entity();
    cx.spawn(async move |_this, cx: &mut AsyncApp| {
        let Ok(value) = rx.await else { return; };
        let _ = entity.update(cx, |page, cx| {
            done(page, value, cx);
            cx.notify();
        });
    })
    .detach();
}

/// Run an rfd file dialog on a blocking thread and deliver the selection.
pub fn pick<E, D>(cx: &mut Context<E>, backend: &Shared, mode: PickMode, title: &'static str, default_name: Option<&'static str>, done: D)
where
    E: 'static,
    D: FnOnce(&mut E, Option<Vec<PathBuf>>, &mut Context<E>) + 'static,
{
    let work = move || pick_blocking(mode, title, default_name);
    run_blocking(cx, backend, work, done);
}

/// Synchronous rfd dialog wrapper; call from a blocking thread only.
pub fn pick_blocking(mode: PickMode, title: &str, default_name: Option<&str>) -> Option<Vec<PathBuf>> {
    match mode {
        PickMode::Files => rfd::FileDialog::new()
            .set_title(title)
            .add_filter("视频文件", &["mp4", "mov", "avi", "mkv", "m4v", "wmv", "flv", "webm", "ts", "mts", "m2ts"])
            .pick_files(),
        PickMode::Folder => rfd::FileDialog::new()
            .set_title(title)
            .pick_folder()
            .map(|p| vec![p]),
        PickMode::Save => rfd::FileDialog::new()
            .set_title(title)
            .set_file_name(default_name.unwrap_or("video-ai-rename-logs.txt"))
            .add_filter("文本文件", &["txt"])
            .save_file()
            .map(|p| vec![p]),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickMode {
    Files,
    Folder,
    Save,
}

#[cfg(test)]
mod tests {
    use super::PickMode;
    #[test]
    fn pick_mode_is_copy() {
        let m = PickMode::Files;
        let n = m;
        assert_eq!(m, n);
    }
}
