// Pure TSX-side logic tests: tolerant JSON parsing, payloads, cancellation and formatting.

import { expect, test } from "nsh/test";
import {
  buildUserText,
  messageParts,
  parseLooseJson,
  repairTrailingCommas,
  suggestionCoreFromValue,
  validBaseUrl,
  validateSettingsForRun,
} from "./ai";
import { createCancelToken, cancelToken, isCancelled, raceToken, delay, CancelledError } from "./cancel";
import { formatBytes, formatDuration, formatDateTime, statusInfo, levelTone, queueSummary } from "./format";
import { fallbackSettings } from "../store";
import type { QueueItem } from "../types";

test("loose JSON tolerates fences, prose and trailing commas", () => {
  const raw = "说明文字\n```json\n{\n  \"title\": \"雪地-狐狸\",\n  \"plot\": \"雪地里的狐狸\",\n  \"tags\": [\"动物\", \"雪\",],\n}\n```\n结束";
  const value = parseLooseJson(raw);
  expect(value).not.toBeNull();
  const core = suggestionCoreFromValue(value!);
  expect(core.title).toBe("雪地-狐狸");
  expect(core.plot).toBe("雪地里的狐狸");
  expect(core.tags).toEqual(["动物", "雪"]);
});

test("loose JSON skips an earlier broken object and finds a later valid one", () => {
  const value = parseLooseJson('prefix {broken} then {"title":"ok","tags":[]} suffix');
  expect(value?.title).toBe("ok");
});

test("suggestion core rejects empty titles and caps tags at 20", () => {
  expect(() => suggestionCoreFromValue({ title: "   " })).toThrow("title");
  const tags = Array.from({ length: 25 }, (_, i) => `tag-${i}`);
  const core = suggestionCoreFromValue({ title: "x", tags: [...tags, 123] });
  expect(core.tags.length).toBe(20);
  expect(core.tags[0]).toBe("tag-0");
});

test("message parts support string and typed-array content plus reasoning fallback", () => {
  const data = {
    choices: [{
      message: {
        content: [{ type: "text", text: "{\"title\":\"A\"}" }],
        reasoning_content: "thinking",
      },
      finish_reason: "stop",
    }],
  };
  const parts = messageParts(data);
  expect(parts.content).toBe('{"title":"A"}');
  expect(parts.reasoning).toBe("thinking");
  expect(parts.finish).toBe("stop");
  expect(messageParts({ choices: [{ message: { content: "", reasoning_content: "{\"title\":\"B\"}" } }] }).content).toBe("");
});

test("trailing comma repair does not touch commas inside strings", () => {
  const text = '{"a":"x, }","b":[1,2,],}';
  expect(repairTrailingCommas(text)).toBe('{"a":"x, }","b":[1,2]}');
});

test("URL validation mirrors the native side", () => {
  expect(validBaseUrl("http://127.0.0.1:3425/v1")).toBe(true);
  expect(validBaseUrl("https://api.example.com/v1/")).toBe(true);
  expect(validBaseUrl("ftp://example.com")).toBe(false);
  expect(validBaseUrl("http://user:pass@example.com/v1")).toBe(false);
  expect(validBaseUrl("http://example.com/v1?x=1")).toBe(false);
  expect(validBaseUrl("http://example.com/v1#frag")).toBe(false);
});

test("run validation requires key and bounds", () => {
  const settings = fallbackSettings();
  expect(() => validateSettingsForRun(settings)).toThrow("API 密钥");
  settings.apiKey = "sk-test";
  expect(() => validateSettingsForRun(settings)).not.toThrow();
  settings.maxKeyframes = 0;
  expect(() => validateSettingsForRun(settings)).toThrow("范围");
});

test("user text appends auxiliary reference and speech transcript", () => {
  const text = buildUserText("PROMPT", "[辅助参考信息] a", "  你好世界  ");
  expect(text).toBe("PROMPT\n[辅助参考信息] a\n[语音转写参考] 你好世界");
  expect(buildUserText("PROMPT", "aux", "")).toBe("PROMPT\naux");
});

test("cancellation rejects pending waits and signals listeners once", async () => {
  const token = createCancelToken();
  let calls = 0;
  token.listeners.add(() => {
    calls++;
  });
  const waiting = delay(5000, token);
  cancelToken(token);
  expect(isCancelled(token)).toBe(true);
  expect(calls).toBe(1);
  let caught: unknown = null;
  try {
    await waiting;
  } catch (error) {
    caught = error;
  }
  expect(caught instanceof CancelledError).toBe(true);
  cancelToken(token);
  expect(calls).toBe(1);
  let raceError: unknown = null;
  try {
    await raceToken(Promise.resolve(1), token);
  } catch (error) {
    raceError = error;
  }
  expect(raceError instanceof CancelledError).toBe(true);
});

test("raceToken returns resolved values and times out", async () => {
  const token = createCancelToken();
  expect(await raceToken(Promise.resolve("ok"), token, 1000)).toBe("ok");
  await expect(raceToken(new Promise((resolve) => setTimeout(() => resolve("late"), 200)), token, 20, "太慢")).rejects.toThrow("太慢");
});

test("format helpers produce readable output", () => {
  expect(formatDuration(0)).toBe("—");
  expect(formatDuration(65)).toBe("01:05");
  expect(formatDuration(3725)).toBe("1:02:05");
  expect(formatBytes(1536)).toBe("1.5 KB");
  expect(formatBytes(0)).toBe("—");
  expect(formatDateTime("2026-12-31T20:00:00")).toBe("2026-12-31 20:00");
  expect(statusInfo("pendingApproval").tone).toBe("warning");
  expect(statusInfo("renamed").tone).toBe("success");
  expect(levelTone("ERROR")).toBe("destructive");
  const base: QueueItem = {
    id: "1", path: "D:/a.mp4", fileName: "a.mp4", sizeBytes: 1, duration: 1, creationTime: "",
    status: "queued", stage: "等待处理", progress: 0, preview: false, timings: [],
  };
  expect(queueSummary([])).toBe("暂无任务");
  expect(queueSummary([base, { ...base, id: "2", status: "failed" }])).toBe("等待 1 · 失败 1");
});
