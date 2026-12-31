import { expect, test } from "nsh/test";
import { commitBlocker, isSubmittable } from "./rules";
import type { QueueItem } from "../types";

function item(patch: Partial<QueueItem> = {}): QueueItem {
  return {
    id: "item-1",
    path: "E:\\videos\\sample.mp4",
    fileName: "sample.mp4",
    sizeBytes: 1,
    duration: 1,
    creationTime: "",
    status: "pendingApproval",
    stage: "等待审批",
    progress: 100,
    preview: false,
    suggestion: { title: "测试", plot: "", tags: [], proposedName: "测试_AI_RENAMED.mp4" },
    timings: [],
    ...patch,
  };
}

test("only non-preview pending items with a suggestion are submittable", () => {
  expect(isSubmittable(item())).toBe(true);
  expect(isSubmittable(null)).toBe(false);
  expect(isSubmittable(item({ status: "failed" }))).toBe(false);
  expect(isSubmittable(item({ status: "queued" }))).toBe(false);
  expect(commitBlocker(item({ preview: true }))).toContain("仅预览");
  expect(isSubmittable(item({ preview: true }))).toBe(false);
  expect(commitBlocker(item({ suggestion: null }))).toBe("缺少命名建议");
});
