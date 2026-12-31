// Display formatting helpers shared by the pages.

import type { QueueItem, QueueStatus } from "../types";

export type BadgeTone = "default" | "secondary" | "destructive" | "outline" | "success" | "warning" | "info";

export function formatDuration(seconds: number): string {
  if (!Number.isFinite(seconds) || seconds <= 0) return "—";
  const total = Math.round(seconds);
  const h = Math.floor(total / 3600);
  const m = Math.floor((total % 3600) / 60);
  const s = total % 60;
  const pad = (n: number) => String(n).padStart(2, "0");
  return h > 0 ? `${h}:${pad(m)}:${pad(s)}` : `${pad(m)}:${pad(s)}`;
}

export function formatBytes(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes <= 0) return "—";
  const units = ["B", "KB", "MB", "GB", "TB"];
  let value = bytes;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit++;
  }
  return `${value >= 100 || unit === 0 ? value.toFixed(0) : value.toFixed(1)} ${units[unit]}`;
}

export function formatDateTime(value: string, withSeconds = false): string {
  if (!value) return "—";
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return value;
  const pad = (n: number) => String(n).padStart(2, "0");
  const base = `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())} ${pad(date.getHours())}:${pad(date.getMinutes())}`;
  return withSeconds ? `${base}:${pad(date.getSeconds())}` : base;
}

export function statusInfo(status: QueueStatus): { label: string; tone: BadgeTone } {
  switch (status) {
    case "queued":
      return { label: "等待处理", tone: "secondary" };
    case "processing":
      return { label: "处理中", tone: "info" };
    case "transcribing":
      return { label: "转写中", tone: "info" };
    case "analyzing":
      return { label: "AI 分析中", tone: "info" };
    case "pendingApproval":
      return { label: "等待审批", tone: "warning" };
    case "renamed":
      return { label: "已更名", tone: "success" };
    case "ignored":
      return { label: "已忽略", tone: "secondary" };
    case "failed":
      return { label: "失败", tone: "destructive" };
    case "cancelled":
      return { label: "已取消", tone: "outline" };
  }
}

export function levelTone(level: string): BadgeTone {
  switch (level.toUpperCase()) {
    case "ERROR":
      return "destructive";
    case "WARN":
      return "warning";
    default:
      return "info";
  }
}

export function engineLabel(engine: string): string {
  switch (engine) {
    case "tinyasr":
      return "TinyASR";
    case "whisper-cli":
    case "whisper":
      return "Whisper CLI";
    case "openai-whisper":
      return "openai-whisper";
    case "none":
      return "未转写";
    case "auto":
      return "自动";
    default:
      return engine || "—";
  }
}

export function isBusyStatus(status: QueueStatus): boolean {
  return status === "processing" || status === "transcribing" || status === "analyzing";
}

export function queueSummary(items: QueueItem[]): string {
  const queued = items.filter((item) => item.status === "queued").length;
  const pending = items.filter((item) => item.status === "pendingApproval").length;
  const renamed = items.filter((item) => item.status === "renamed").length;
  const busy = items.filter((item) => isBusyStatus(item.status)).length;
  const failed = items.filter((item) => item.status === "failed").length;
  const parts: string[] = [];
  if (queued) parts.push(`等待 ${queued}`);
  if (busy) parts.push(`处理中 ${busy}`);
  if (pending) parts.push(`待审批 ${pending}`);
  if (renamed) parts.push(`已更名 ${renamed}`);
  if (failed) parts.push(`失败 ${failed}`);
  return parts.length ? parts.join(" · ") : "暂无任务";
}
