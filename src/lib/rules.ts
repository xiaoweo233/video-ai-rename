// Pure approval rules shared by the queue UI, batch approval and the commit path.

import type { QueueItem } from "../types";

/** Why `item` cannot be committed as a rename approval, or null when it can. */
export function commitBlocker(item: QueueItem | undefined | null): string | null {
  if (!item) return "条目不存在";
  if (item.status !== "pendingApproval") return "仅待审批条目可以提交";
  if (item.preview) return "仅预览结果不会写入磁盘；请关闭「仅预览」后重新处理";
  if (!item.suggestion) return "缺少命名建议";
  return null;
}

export function isSubmittable(item: QueueItem | undefined | null): boolean {
  return commitBlocker(item) === null;
}
