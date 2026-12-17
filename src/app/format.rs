//! Pure formatting helpers shared by the queue, settings and log pages.

use std::time::{Duration, Instant};

use gpui_kit::component::Theme;
use gpui_kit::component::IconName;
use gpui_kit::Hsla;

/// Chinese label for a `QueueItem.status` value.
pub fn status_label(status: &str) -> &'static str {
    match status {
        "queued" => "待处理",
        "running" => "处理中",
        "pendingApproval" => "待确认",
        "renamed" => "已改名",
        "ignored" => "已忽略",
        "failed" => "失败",
        "cancelled" => "已取消",
        _ => "未知",
    }
}

/// 状态图标：灰阶主题下用图标与文字共同表达状态，避免只靠颜色区分。
pub fn status_icon(status: &str) -> IconName {
    match status {
        "queued" => IconName::Ellipsis,
        "running" => IconName::Loader,
        "pendingApproval" => IconName::Eye,
        "renamed" => IconName::CircleCheck,
        "ignored" => IconName::Minus,
        "failed" => IconName::CircleAlert,
        "cancelled" => IconName::Ban,
        _ => IconName::Ellipsis,
    }
}

/// Chinese label for a `QueueItem.stage` value.
pub fn stage_label(stage: &str) -> &'static str {
    match stage {
        "queued" => "排队中",
        "probing" => "读取媒体信息",
        "extracting" => "提取关键帧",
        "transcribing" => "语音转写",
        "merging" => "合并转写",
        "analyzing" => "AI 分析",
        "suggesting" => "生成建议",
        "awaitingApproval" => "等待确认",
        "completed" => "已完成",
        _ => "处理中",
    }
}

/// Semantic color for a status, from theme tokens only.
pub fn status_color(status: &str, theme: &Theme) -> Hsla {
    match status {
        "renamed" => theme.success,
        "failed" => theme.danger,
        "running" => theme.primary,
        "pendingApproval" => theme.warning,
        "cancelled" => theme.muted_foreground,
        "ignored" => theme.muted_foreground,
        "queued" => theme.info,
        _ => theme.muted_foreground,
    }
}

/// Semantic color for a log level.
pub fn level_color(level: &str, theme: &Theme) -> Hsla {
    match level.to_ascii_uppercase().as_str() {
        "ERROR" | "ERR" => theme.danger,
        "WARN" | "WARNING" => theme.warning,
        "INFO" => theme.info,
        _ => theme.muted_foreground,
    }
}

/// Human-readable byte size using binary units.
pub fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0usize;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

/// 下载网速文本，例如 `1.5 MB/s`；没有有效样本时显示 `—`。
pub fn format_speed(bytes_per_sec: f64) -> String {
    if !bytes_per_sec.is_finite() || bytes_per_sec < 0.0 {
        return "—".to_string();
    }
    format!("{}/s", format_bytes(bytes_per_sec as u64))
}

/// 从累计已下载字节采样网速：至少间隔 250ms 才更新一次，避免抖动；
/// 字节数回退（换源/重试）时清空旧速度重新采样。
#[derive(Clone, Debug, Default)]
pub struct SpeedSampler {
    last: Option<(Instant, u64)>,
    speed: Option<f64>,
}

impl SpeedSampler {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn observe(&mut self, downloaded: u64) {
        self.observe_at(downloaded, Instant::now());
    }

    pub fn observe_at(&mut self, downloaded: u64, now: Instant) {
        match self.last {
            None => self.last = Some((now, downloaded)),
            Some((then, was)) => {
                if downloaded < was {
                    // 重新开始下载（换源或重试）：丢弃旧样本。
                    self.last = Some((now, downloaded));
                    self.speed = None;
                } else {
                    let elapsed = now.saturating_duration_since(then).as_secs_f64();
                    if elapsed >= 0.25 {
                        self.speed = Some((downloaded - was) as f64 / elapsed);
                        self.last = Some((now, downloaded));
                    }
                }
            }
        }
    }

    pub fn speed_bps(&self) -> Option<f64> {
        self.speed
    }

    /// 超过 2 秒没有新的字节进度时，网速视为未知；返回是否发生了变化。
    pub fn expire(&mut self, now: Instant) -> bool {
        let stale = self
            .last
            .is_some_and(|(then, _)| now.saturating_duration_since(then) >= Duration::from_secs(2));
        if stale && self.speed.take().is_some() {
            true
        } else {
            false
        }
    }
}

/// Human-readable duration: `12.3 秒` / `3 分 05 秒` / `1 小时 02 分`.
pub fn format_duration(seconds: f64) -> String {
    if !seconds.is_finite() || seconds <= 0.0 {
        return "—".to_string();
    }
    if seconds < 60.0 {
        format!("{seconds:.1} 秒")
    } else if seconds < 3600.0 {
        let m = (seconds / 60.0).floor() as u64;
        let s = (seconds - m as f64 * 60.0).floor() as u64;
        format!("{m} 分 {s:02} 秒")
    } else {
        let h = (seconds / 3600.0).floor() as u64;
        let m = ((seconds - h as f64 * 3600.0) / 60.0).floor() as u64;
        format!("{h} 小时 {m:02} 分")
    }
}

/// Parse a comma / Chinese-comma separated tag list into trimmed non-empty tags.
pub fn parse_tags(input: &str) -> Vec<String> {
    input
        .split([',', '，', '、', '\n', '\r'])
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
        .collect()
}

/// Join tags for editing in a single text field.
pub fn join_tags(tags: &[String]) -> String {
    tags.join("，")
}

/// Shorten a timestamp for display: keeps the time part of an RFC 3339 stamp.
pub fn short_time(stamp: &str) -> String {
    let stamp = stamp.trim();
    if let Some((_, rest)) = stamp.split_once('T') {
        let t = rest.split(['+', 'Z']).next().unwrap_or(rest);
        return t.chars().take(8).collect();
    }
    stamp.chars().take(19).collect()
}

/// Parse a numeric settings field with a friendly Chinese error.
pub fn parse_u64_field(label: &str, value: &str) -> Result<u64, String> {
    value
        .trim()
        .parse::<u64>()
        .map_err(|_| format!("「{label}」必须是整数"))
}

/// Parse a numeric settings field as usize.
pub fn parse_usize_field(label: &str, value: &str) -> Result<usize, String> {
    parse_u64_field(label, value).map(|v| v as usize)
}

/// Parse a numeric settings field as u32.
pub fn parse_u32_field(label: &str, value: &str) -> Result<u32, String> {
    parse_u64_field(label, value).map(|v| u32::try_from(v).unwrap_or(u32::MAX))
}

/// Log export default file name with a local timestamp.
pub fn logs_file_name() -> String {
    format!("video-ai-rename-logs-{}.txt", chrono::Local::now().format("%Y%m%d-%H%M%S"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_and_stage_labels_cover_backend_values() {
        for s in ["queued", "running", "pendingApproval", "renamed", "ignored", "failed", "cancelled"] {
            assert_ne!(status_label(s), "未知", "status {s}");
        }
        assert_eq!(status_label("queued"), "待处理");
        assert_eq!(stage_label("analyzing"), "AI 分析");
        assert_eq!(stage_label("completed"), "已完成");
        assert_eq!(status_label("whatever"), "未知");
    }

    #[test]
    fn byte_sizes() {
        assert_eq!(format_bytes(0), "0 B");
        assert_eq!(format_bytes(1023), "1023 B");
        assert_eq!(format_bytes(1024), "1.0 KB");
        assert_eq!(format_bytes(1536), "1.5 KB");
        assert_eq!(format_bytes(5 * 1024 * 1024 * 1024), "5.0 GB");
    }

    #[test]
    fn speeds() {
        assert_eq!(format_speed(0.0), "0 B/s");
        assert_eq!(format_speed(1536.0), "1.5 KB/s");
        assert_eq!(format_speed(2.5 * 1024.0 * 1024.0), "2.5 MB/s");
        assert_eq!(format_speed(f64::NAN), "—");
        assert_eq!(format_speed(-1.0), "—");
    }

    #[test]
    fn speed_sampler_needs_interval_and_resets_on_rollback() {
        use std::time::{Duration, Instant};
        let t0 = Instant::now();
        let mut s = SpeedSampler::new();
        s.observe_at(0, t0);
        assert_eq!(s.speed_bps(), None);
        // 间隔太短，不更新速度。
        s.observe_at(100, t0 + Duration::from_millis(100));
        assert_eq!(s.speed_bps(), None);
        s.observe_at(1000, t0 + Duration::from_secs(1));
        // 以上一次被采纳的样本（0 字节 @ t0）为基准：1000 字节 / 1 秒。
        let speed = s.speed_bps().unwrap();
        assert!((speed - 1000.0).abs() < 1e-6, "{speed}");
        // 字节数回退（重试/换源）清空速度并重新起算。
        s.observe_at(100, t0 + Duration::from_secs(2));
        assert_eq!(s.speed_bps(), None);
        s.observe_at(1100, t0 + Duration::from_secs(3));
        let speed = s.speed_bps().unwrap();
        assert!((speed - 1000.0).abs() < 1e-6, "{speed}");
        // 2 秒没有新进度后网速过期。
        assert!(!s.expire(t0 + Duration::from_millis(4500)));
        assert!(s.expire(t0 + Duration::from_secs(6)));
        assert_eq!(s.speed_bps(), None);
    }

    #[test]
    fn durations() {
        assert_eq!(format_duration(0.0), "—");
        assert_eq!(format_duration(f64::NAN), "—");
        assert_eq!(format_duration(12.34), "12.3 秒");
        assert_eq!(format_duration(185.0), "3 分 05 秒");
        assert_eq!(format_duration(3725.0), "1 小时 02 分");
    }

    #[test]
    fn tags_round_trip() {
        let tags = parse_tags(" 航拍, 海岸，日落、 , ");
        assert_eq!(tags, vec!["航拍", "海岸", "日落"]);
        assert_eq!(join_tags(&tags), "航拍，海岸，日落");
        assert_eq!(join_tags(&parse_tags(&join_tags(&tags))), join_tags(&tags));
        assert!(parse_tags("  ").is_empty());
    }

    #[test]
    fn timestamps() {
        assert_eq!(short_time("2026-01-02T03:04:05+08:00"), "03:04:05");
        assert_eq!(short_time("2026-01-02T03:04:05Z"), "03:04:05");
        assert_eq!(short_time("plain"), "plain");
    }

    #[test]
    fn numeric_fields() {
        assert_eq!(parse_u64_field("超时", " 60 "), Ok(60));
        assert_eq!(parse_usize_field("并发", "2"), Ok(2));
        assert_eq!(parse_u32_field("边长", "640"), Ok(640));
        let err = parse_u64_field("超时", "abc").unwrap_err();
        assert!(err.contains("超时") && err.contains("整数"), "{err}");
        assert!(parse_u64_field("超时", "").is_err());
    }

    #[test]
    fn export_name_shape() {
        let name = logs_file_name();
        assert!(name.starts_with("video-ai-rename-logs-"));
        assert!(name.ends_with(".txt"));
    }
}
