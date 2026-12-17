//! 应用级通知与提示音：统一用 gpui-kit 的 `Notification` 浮层组件。
//!
//! 事件在 `core` 里产生，这里把事件映射为通知文案；窗口与提示音由
//! `AppView` 的事件泵按已保存的设置开关决定是否展示。

use gpui_kit::component::WindowExt as _;
use gpui_kit::component::notification::Notification;
use gpui_kit::{App, Window};

use crate::app::settings::progress_label;
use crate::core::state::AppEvent;
use crate::core::types::{ImportOutcome, QueueItem};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NotifyKind {
    Info,
    Success,
    Warning,
    Error,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotifySpec {
    pub kind: NotifyKind,
    pub title: String,
    pub message: String,
    /// 同类通知的稳定标识：再次弹出会替换旧的那条，而不是无限堆叠。
    pub key: String,
}

impl NotifySpec {
    fn new(kind: NotifyKind, title: &str, message: impl Into<String>, key: impl Into<String>) -> Self {
        Self { kind, title: title.to_string(), message: message.into(), key: key.into() }
    }
}

/// 用于 `Notification::id1` 的私有标签类型，避免与其他组件的通知 id 冲突。
struct AppNotifyTag;

/// 把一条通知挂到窗口的 `Root` 浮层上（默认 5 秒后自动隐藏，可点关闭）。
pub fn show(window: &mut Window, cx: &mut App, spec: NotifySpec) {
    let note = match spec.kind {
        NotifyKind::Info => Notification::info(spec.message),
        NotifyKind::Success => Notification::success(spec.message),
        NotifyKind::Warning => Notification::warning(spec.message),
        NotifyKind::Error => Notification::error(spec.message),
    }
    .title(spec.title)
    .id1::<AppNotifyTag>(spec.key)
    .autohide(true);
    window.push_notification(note, cx);
}

/// 播放系统提示音：失败/警告用警告音，其余用信息音。受系统音量与静音影响。
pub fn play_sound(kind: NotifyKind) {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Diagnostics::Debug::MessageBeep;
        use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONASTERISK, MB_ICONEXCLAMATION};
        let sound = match kind {
            NotifyKind::Error | NotifyKind::Warning => MB_ICONEXCLAMATION,
            _ => MB_ICONASTERISK,
        };
        // MessageBeep 非阻塞；即使系统静音或无声卡也不会阻塞界面。
        unsafe {
            let _ = MessageBeep(sound);
        }
    }
    #[cfg(not(windows))]
    {
        let _ = kind;
    }
}

fn truncate(text: &str, max_chars: usize) -> String {
    let trimmed = text.trim();
    if trimmed.chars().count() <= max_chars {
        return trimmed.to_string();
    }
    let mut out: String = trimmed.chars().take(max_chars).collect();
    out.push('…');
    out
}

/// 导入结果通知：分别说明新增数与拦截（按标记跳过）的已处理视频数。
pub(crate) fn import_spec(result: &Result<ImportOutcome, String>) -> NotifySpec {
    match result {
        Ok(outcome) => {
            let added = outcome.added.len();
            let skipped = outcome.skipped.len();
            if added > 0 {
                let message = if skipped > 0 {
                    format!("已添加 {added} 个视频，拦截 {skipped} 个已处理视频")
                } else {
                    format!("已添加 {added} 个视频")
                };
                NotifySpec::new(NotifyKind::Success, "导入完成", message, "import")
            } else if skipped > 0 {
                NotifySpec::new(
                    NotifyKind::Warning,
                    "未添加新视频",
                    format!("拦截 {skipped} 个已处理视频（已按设置跳过）"),
                    "import",
                )
            } else {
                NotifySpec::new(
                    NotifyKind::Info,
                    "导入完成",
                    "没有新增视频（可能已在队列中或没有可导入的视频）",
                    "import",
                )
            }
        }
        Err(error) => NotifySpec::new(
            NotifyKind::Error,
            "导入失败",
            truncate(error, 240),
            "import",
        ),
    }
}

/// 单个视频处理结束的通知；非最终状态返回 None。
pub(crate) fn item_finished_spec(item: &QueueItem) -> Option<NotifySpec> {
    let name = &item.file_name;
    let key = format!("item:{}", item.id);
    match item.status.as_str() {
        "pendingApproval" => Some(NotifySpec::new(
            NotifyKind::Success,
            "处理完成",
            format!("「{name}」已生成命名建议，等待确认"),
            key,
        )),
        "renamed" => {
            let output = item
                .output_path
                .as_deref()
                .and_then(|p| std::path::Path::new(p).file_name())
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| name.clone());
            Some(NotifySpec::new(
                NotifyKind::Success,
                "改名完成",
                format!("「{name}」→ {output}"),
                key,
            ))
        }
        "failed" => Some(NotifySpec::new(
            NotifyKind::Error,
            "处理失败",
            format!("「{name}」：{}", truncate(item.error.as_deref().unwrap_or("未知错误"), 200)),
            key,
        )),
        "cancelled" => Some(NotifySpec::new(
            NotifyKind::Info,
            "已取消",
            format!("「{name}」的处理已取消"),
            key,
        )),
        _ => None,
    }
}

/// 依赖/模型下载结束通知。
pub(crate) fn download_spec(key: &str, error: Option<&str>) -> NotifySpec {
    let label = progress_label(key);
    match error {
        None => NotifySpec::new(
            NotifyKind::Success,
            "下载完成",
            format!("{label} 已就绪"),
            format!("download:{key}"),
        ),
        Some(error) => NotifySpec::new(
            NotifyKind::Error,
            "下载失败",
            format!("{label}：{}", truncate(error, 240)),
            format!("download:{key}"),
        ),
    }
}

/// 事件 → 通知映射；不需要提示的事件返回 None。
pub(crate) fn spec_for_event(event: &AppEvent) -> Option<NotifySpec> {
    match event {
        AppEvent::ImportFinished(result) => Some(import_spec(result)),
        AppEvent::ItemFinished(item) => item_finished_spec(item),
        AppEvent::DownloadFinished { key, error } => Some(download_spec(key, error.as_deref())),
        AppEvent::QueueUpdated(_) | AppEvent::LogEntry(_) | AppEvent::ModelProgress(_) => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::core::types::Suggestion;

    fn item(status: &str) -> QueueItem {
        QueueItem {
            id: "id-1".into(),
            path: "C:/v/a.mp4".into(),
            file_name: "a.mp4".into(),
            size_bytes: 1,
            duration: 0.0,
            creation_time: String::new(),
            status: status.into(),
            stage: String::new(),
            progress: 100,
            run_id: None,
            preview: false,
            suggestion: Some(Suggestion { title: "t".into(), plot: String::new(), tags: vec![], proposed_name: "t.mp4".into() }),
            error: None,
            output_path: None,
            thumbnail: None,
            media: None,
            timings: vec![],
        }
    }

    fn outcome(added: usize, skipped: usize) -> ImportOutcome {
        ImportOutcome { added: vec![item("queued"); added], skipped: (0..skipped).map(|i| format!("s{i}.mp4")).collect() }
    }

    #[test]
    fn import_notifications_report_added_and_blocked() {
        let spec = import_spec(&Ok(outcome(3, 2)));
        assert_eq!(spec.kind, NotifyKind::Success);
        assert_eq!(spec.title, "导入完成");
        assert_eq!(spec.message, "已添加 3 个视频，拦截 2 个已处理视频");
        let spec = import_spec(&Ok(outcome(1, 0)));
        assert_eq!(spec.message, "已添加 1 个视频");
        let spec = import_spec(&Ok(outcome(0, 4)));
        assert_eq!(spec.kind, NotifyKind::Warning);
        assert!(spec.message.contains("拦截 4 个"), "{}", spec.message);
        let spec = import_spec(&Ok(outcome(0, 0)));
        assert_eq!(spec.kind, NotifyKind::Info);
        let spec = import_spec(&Err("权限不足".into()));
        assert_eq!(spec.kind, NotifyKind::Error);
        assert!(spec.message.contains("权限不足"));
    }

    #[test]
    fn item_finished_notifications_cover_final_states() {
        assert_eq!(item_finished_spec(&item("pendingApproval")).unwrap().kind, NotifyKind::Success);
        let mut renamed = item("renamed");
        renamed.output_path = Some("C:/v/新名字.mp4".into());
        let spec = item_finished_spec(&renamed).unwrap();
        assert_eq!(spec.title, "改名完成");
        assert!(spec.message.contains("新名字.mp4"), "{}", spec.message);
        let mut failed = item("failed");
        failed.error = Some("接口超时".into());
        let spec = item_finished_spec(&failed).unwrap();
        assert_eq!(spec.kind, NotifyKind::Error);
        assert!(spec.message.contains("接口超时"));
        let spec = item_finished_spec(&item("cancelled")).unwrap();
        assert_eq!(spec.kind, NotifyKind::Info);
        assert!(item_finished_spec(&item("running")).is_none());
    }

    #[test]
    fn download_notifications_name_the_resource() {
        let spec = download_spec("whisper-small", None);
        assert_eq!(spec.kind, NotifyKind::Success);
        assert!(spec.message.contains("Whisper 模型 ggml-small.bin"), "{}", spec.message);
        let spec = download_spec("whisper-vad", Some("连接超时"));
        assert_eq!(spec.kind, NotifyKind::Error);
        assert!(spec.message.contains("Silero VAD 模型"));
        assert!(spec.message.contains("连接超时"));
    }

    #[test]
    fn only_result_events_produce_notifications() {
        assert!(spec_for_event(&AppEvent::DownloadFinished { key: "whisper-cli".into(), error: None }).is_some());
        assert!(spec_for_event(&AppEvent::ItemFinished(item("failed"))).is_some());
    }
}