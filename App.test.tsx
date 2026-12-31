// App-level headless flows. Native requests run against the linked extension.

import { expect, open, test } from "nsh/test";

test("boots into the task queue and switches pages", async () => {
  const app = await open("./App.tsx");
  await app.setViewport(1280, 820);
  await app.waitFor("任务队列");
  expect(app.texts()).toContain("队列里还没有视频");
  await app.press("设置");
  await app.waitFor("AI 服务连接");
  expect(app.texts()).toContain("保存设置");
  await app.press("日志");
  await app.waitFor("运行日志");
  expect(app.texts()).toContain("清空日志");
});

test("settings edits, applies a preset through Select, saves and resets", async () => {
  const app = await open("./App.tsx");
  await app.setViewport(1280, 820);
  await app.waitFor("任务队列");
  await app.press("设置");
  await app.waitFor("AI 服务连接");

  const originalBase = app.value("label:API 地址");
  expect(typeof originalBase).toBe("string");
  await app.clear("label:API 地址");
  await app.type("label:API 地址", "http://127.0.0.1:9999/v1");
  expect(app.value("label:API 地址")).toBe("http://127.0.0.1:9999/v1");

  // Save the API address; it is persisted to settings.json and reloaded on the next launch.
  await app.press("保存设置");
  await app.waitFor("设置已保存");

  // Inner tabs and prompt preset Select.
  await app.press("命名与提示词");
  await app.waitFor("提示词与预设");
  const promptBefore = app.value("label:System 提示词");
  expect(typeof promptBefore).toBe("string");
  await app.clear("label:System 提示词");
  await app.type("label:System 提示词", "临时修改");
  expect(app.value("label:System 提示词")).toBe("临时修改");
  await app.press("label:应用提示词预设");
  await app.waitFor("默认预设");
  await app.press("默认预设");
  await app.waitFor("已应用预设");
  expect(app.value("label:System 提示词")).not.toBe("临时修改");

  // Reset restores defaults through the confirmation AlertDialog.
  await app.press("恢复默认");
  await app.waitFor("恢复默认设置？");
  await app.press("role:alertdialog >> 恢复默认");
  await app.waitFor("已恢复默认设置");
  await app.press("AI 接口");
  await app.waitFor("AI 服务连接");
  expect(app.value("label:API 地址")).toBe("http://127.0.0.1:3425/v1");
});

test("queue rejects a missing path without adding an item", async () => {
  const app = await open("./App.tsx");
  await app.setViewport(1280, 820);
  await app.waitFor("任务队列");
  await app.type("label:手动输入路径", "Z:\\definitely-missing-video.mp4");
  await app.press("添加路径");
  await app.waitFor("未添加视频");
  expect(app.texts()).toContain("队列里还没有视频");
});

test("logs clear asks for confirmation", async () => {
  const app = await open("./App.tsx");
  await app.setViewport(1280, 820);
  await app.waitFor("任务队列");
  await app.press("日志");
  await app.waitFor("运行日志");
  if (app.enabled("清空日志")) {
    await app.press("清空日志");
    await app.waitFor("清空全部运行日志？");
    await app.press("role:alertdialog >> 清空日志");
    await app.waitFor("暂无运行日志");
  }
});

test("settings marks unsaved edits and shows an inline URL error", async () => {
  const app = await open("./App.tsx");
  await app.setViewport(1280, 820);
  await app.waitFor("任务队列");
  await app.press("设置");
  await app.waitFor("AI 服务连接");
  expect(app.texts()).not.toContain("未保存");
  await app.clear("label:API 地址");
  await app.type("label:API 地址", "ftp://not-http");
  await app.waitFor("请输入合法的 http:// 或 https:// 地址。");
  expect(app.texts()).toContain("未保存");
  await app.clear("label:API 地址");
  await app.type("label:API 地址", "http://127.0.0.1:9999/v1");
  await app.waitFor("请输入合法的 http:// 或 https:// 地址。", { state: "gone" });
  expect(app.texts()).toContain("未保存");
});

test("logs level Select filters the list and can show an empty filter state", async () => {
  const app = await open("./App.tsx");
  await app.setViewport(1280, 820);
  await app.waitFor("任务队列");
  // Produces a WARN log (missing import path) and an INFO log (config loaded) during bootstrap.
  await app.type("label:手动输入路径", "Z:\\definitely-missing-video.mp4");
  await app.press("添加路径");
  await app.waitFor("未添加视频");
  await app.press("日志");
  await app.waitFor("运行日志");
  await app.press("label:日志级别过滤");
  await app.waitFor("警告 WARN");
  await app.press("警告 WARN");
  await app.waitFor("导入：路径不存在或无法访问：Z:\\definitely-missing-video.mp4");
  await app.waitFor("INFO", { state: "gone" });
  await app.press("label:日志级别过滤");
  await app.press("错误 ERROR");
  await app.waitFor("该级别暂无日志");
  await app.press("label:日志级别过滤");
  await app.press("全部级别");
  await app.waitFor("INFO");
});
