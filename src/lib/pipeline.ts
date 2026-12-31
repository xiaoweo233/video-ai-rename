// Queue execution, transcription/analysis stages, approval, downloads and other user actions.

import { FileDialog } from "nsh/desktop";
import { toast } from "nsh-ui";
import { basename } from "path";
import * as fs from "fs/promises";
import {
  addLog,
  addQueueItems,
  applyConfig,
  clearLogStore,
  clearQueue as clearQueueStore,
  getBatchRunning,
  getDownloads,
  getItem,
  getLogs,
  getPreviewOnly,
  getQueue,
  getSettings,
  refreshResources,
  removeQueueItem,
  setBatchRunning,
  setDownloadState,
  setQueue,
  updateDownload,
  updateItem,
} from "../store";
import type { ConfigEnvelope, QueueItem, RenameOutcome, Settings, SpeechOutcome, Suggestion } from "../types";
import { analyze, buildUserText, listModels, testConnection, validateSettingsForRun } from "./ai";
import { CancelledError, cancelToken, checkCancelled, createCancelToken, raceToken, type CancelToken } from "./cancel";
import { collectVideoFiles, fileStem, keyOfPath, VIDEO_EXTENSIONS } from "./import";
import * as native from "./native";
import { commitBlocker, isSubmittable } from "./rules";

interface ActiveJob {
  token: CancelToken;
}

const activeJobs = new Map<string, ActiveJob>();
let batchStopRequested = false;
let itemSeq = 1;

class Semaphore {
  private active = 0;
  private waiters: Array<() => void> = [];
  constructor(private limit: number) {}

  setLimit(limit: number): void {
    this.limit = Math.max(1, Math.floor(limit));
    this.drain();
  }

  private drain(): void {
    while (this.active < this.limit && this.waiters.length > 0) {
      this.active++;
      const wake = this.waiters.shift()!;
      wake();
    }
  }

  acquire(): Promise<void> {
    if (this.active < this.limit) {
      this.active++;
      return Promise.resolve();
    }
    return new Promise<void>((resolve) => this.waiters.push(resolve));
  }

  release(): void {
    this.active = Math.max(0, this.active - 1);
    this.drain();
  }

  async use<T>(task: () => Promise<T>): Promise<T> {
    await this.acquire();
    try {
      return await task();
    } finally {
      this.release();
    }
  }
}

const aiSemaphore = new Semaphore(2);
const transcribeSemaphore = new Semaphore(2);

function transcribeConcurrency(settings: Settings): number {
  if (settings.transcribeWorkers > 0) return Math.min(16, Math.max(1, settings.transcribeWorkers));
  return 2;
}

function applyLimits(settings: Settings): void {
  aiSemaphore.setLimit(settings.aiWorkers > 0 ? settings.aiWorkers : 1);
  transcribeSemaphore.setLimit(transcribeConcurrency(settings));
}

function errorText(error: unknown): string {
  if (error instanceof Error) return error.message;
  return String(error);
}

export function isItemActive(id: string): boolean {
  return activeJobs.has(id);
}

export function hasActiveJobs(): boolean {
  return activeJobs.size > 0;
}

export function newQueueItem(path: string): QueueItem {
  return {
    id: `item-${Date.now()}-${itemSeq++}`,
    path,
    fileName: basename(path),
    sizeBytes: 0,
    duration: 0,
    creationTime: "",
    status: "queued",
    stage: "等待处理",
    progress: 0,
    preview: false,
    timings: [],
    srtText: null,
    transcribeEngine: null,
    transcribeLanguage: null,
  };
}

export async function addPaths(inputs: string[]): Promise<void> {
  const cleaned = inputs.map((p) => p.trim()).filter(Boolean);
  if (!cleaned.length) return;
  const scan = await collectVideoFiles(cleaned);
  const settings = getSettings();
  const existing = new Set(getQueue().map((item) => keyOfPath(item.path)));
  const items: QueueItem[] = [];
  let skippedExisting = 0;
  let skippedMarker = 0;
  const marker = settings.processedMarker.trim();
  for (const file of scan.files) {
    const key = keyOfPath(file);
    if (existing.has(key)) {
      skippedExisting++;
      continue;
    }
    if (settings.enableSkip && settings.enableMarker && marker) {
      try {
        if (await native.namingHasMarker(fileStem(file), marker)) {
          skippedMarker++;
          continue;
        }
      } catch {
        // If the check fails, let the pipeline decide later rather than dropping the file.
      }
    }
    existing.add(key);
    items.push(newQueueItem(file));
  }
  addQueueItems(items);
  for (const error of scan.errors.slice(0, 5)) addLog("WARN", `导入：${error}`);
  if (scan.errors.length > 5) addLog("WARN", `导入：另有 ${scan.errors.length - 5} 条路径错误未逐条列出`);
  for (const skipped of scan.skipped.slice(0, 5)) addLog("WARN", `导入：${skipped}`);
  if (scan.truncated) addLog("WARN", `导入：单次最多扫描 ${1000} 个视频，其余已忽略，请分批导入`);
  const summary = `新增 ${items.length} 个，跳过已存在 ${skippedExisting} 个，跳过已处理 ${skippedMarker} 个`;
  addLog("INFO", `导入完成：${summary}`);
  if (items.length > 0) {
    toast("已添加到队列", { description: summary, kind: "success" });
  } else {
    const description = scan.errors[0] ?? (skippedMarker > 0 ? "文件带有处理标记，已跳过" : "没有新的视频文件");
    toast("未添加视频", { description, kind: scan.errors.length ? "warning" : "info" });
  }
}

export async function addFilesFromDialog(): Promise<void> {
  try {
    const files = await FileDialog.openFiles({
      title: "选择视频文件",
      buttonLabel: "导入",
      filters: [{ name: "视频文件", extensions: VIDEO_EXTENSIONS }],
    });
    if (files.length) await addPaths(files);
  } catch (error) {
    const message = errorText(error);
    addLog("ERROR", `打开文件选择器失败：${message}`);
    toast("无法选择文件", { description: message, kind: "error" });
  }
}

export async function addFolderFromDialog(): Promise<void> {
  try {
    const dir = await FileDialog.openFolder({ title: "选择视频所在文件夹", buttonLabel: "扫描此文件夹" });
    if (dir) await addPaths([dir]);
  } catch (error) {
    const message = errorText(error);
    addLog("ERROR", `打开文件夹选择器失败：${message}`);
    toast("无法选择文件夹", { description: message, kind: "error" });
  }
}

export async function transcribeStage(
  id: string,
  path: string,
  settings: Settings,
  token: CancelToken,
): Promise<{ outcome: SpeechOutcome; elapsed: number }> {
  const started = Date.now();
  const jobId = `tr-${id}-${Date.now()}`;
  let stopped = false;
  let timer: number | null = null;
  const stopCancelHook = () => {
    void native.speechCancel(jobId).catch(() => {});
  };
  const offCancel = (() => {
    if (token.cancelled) {
      stopCancelHook();
      return () => {};
    }
    token.listeners.add(stopCancelHook);
    return () => token.listeners.delete(stopCancelHook);
  })();
  const poll = async () => {
    if (stopped) return;
    try {
      const progress = await native.speechProgress(jobId);
      if (stopped) return;
      if (!progress.done) {
        const mapped = 8 + Math.min(99, Math.max(0, progress.progress)) * 0.3;
        updateItem(id, (item) => ({
          ...item,
          stage: `语音转写：${progress.stage || item.stage}`,
          progress: Math.max(item.progress, Math.round(mapped)),
        }));
      }
    } catch {
      // Progress polling is best-effort; the transcription call itself reports failures.
    } finally {
      if (!stopped) timer = setTimeout(poll, 400);
    }
  };
  timer = setTimeout(poll, 300);
  try {
    const outcome = await raceToken(native.speechTranscribe(jobId, path, settings), token);
    return { outcome, elapsed: Date.now() - started };
  } finally {
    stopped = true;
    if (timer !== null) clearTimeout(timer);
    offCancel();
  }
}

async function commitApproval(itemId: string, settings: Settings): Promise<RenameOutcome> {
  const item = getItem(itemId);
  const blocker = commitBlocker(item);
  if (blocker || !item || !item.suggestion) throw new Error(blocker ?? "缺少命名建议");
  const suggestion = item.suggestion;
  const result = await native.renameApprove({
    id: item.id,
    path: item.path,
    fileName: item.fileName,
    duration: item.duration,
    media: item.media ?? null,
    suggestion: {
      title: suggestion.title,
      plot: suggestion.plot,
      tags: suggestion.tags,
      proposedName: suggestion.proposedName,
    },
    subtitle: settings.enableSrt ? item.srtText ?? null : null,
    enableNfo: settings.enableNfo,
    enableSrt: settings.enableSrt,
  });
  updateItem(itemId, (current) => ({
    ...current,
    status: "renamed",
    stage: "已完成",
    progress: 100,
    outputPath: result.outputPath,
    preview: false,
    error: null,
  }));
  addLog("INFO", `审批通过并更名：${item.fileName} → ${result.outputPath}`, itemId);
  return result;
}

async function runItemInternal(id: string): Promise<void> {
  if (activeJobs.has(id)) return;
  const initial = getItem(id);
  if (!initial) return;
  if (!["queued", "failed", "cancelled"].includes(initial.status)) return;
  const settings = getSettings();
  try {
    validateSettingsForRun(settings);
  } catch (error) {
    const message = errorText(error);
    addLog("ERROR", `无法开始处理 ${initial.fileName}：${message}`, id);
    toast("无法开始处理", { description: message, kind: "error" });
    return;
  }
  applyLimits(settings);
  const token = createCancelToken();
  activeJobs.set(id, { token });
  const preview = getPreviewOnly();
  const timings: Array<{ step: string; ms: number }> = [];
  const mark = (step: string, from: number) => timings.push({ step, ms: Math.max(0, Date.now() - from) });
  const filePath = initial.path;
  const fileName = initial.fileName;
  updateItem(id, (item) => ({
    ...item,
    status: "processing",
    stage: "读取视频信息",
    progress: 2,
    preview,
    error: null,
    warning: null,
    suggestion: null,
    outputPath: null,
    thumbnail: null,
    media: null,
    duration: 0,
    creationTime: "",
    sizeBytes: 0,
    runId: `run-${Date.now()}`,
    timings: [],
    srtText: null,
    transcribeEngine: null,
    transcribeLanguage: null,
  }));
  try {
    let info: any;
    try {
      info = await fs.stat(filePath);
    } catch {
      throw new Error("源文件不存在或无法访问");
    }
    if (!info.isFile()) throw new Error("源路径不是文件");
    if (settings.enableSkip && settings.enableMarker && settings.processedMarker.trim()) {
      if (await native.namingHasMarker(fileStem(filePath), settings.processedMarker)) {
        updateItem(id, { status: "ignored", stage: "已跳过（已处理）", progress: 0 });
        addLog("INFO", `跳过已处理文件：${fileName}`, id);
        return;
      }
    }
    checkCancelled(token);
    const probeStart = Date.now();
    const probe = await raceToken(native.mediaProbe(filePath, settings), token, 65000, "读取视频信息超时");
    mark("读取视频信息", probeStart);
    updateItem(id, {
      duration: probe.duration,
      creationTime: probe.creationTime,
      sizeBytes: probe.sizeBytes,
      media: probe.media,
      progress: 6,
    });
    checkCancelled(token);

    let transcript = "";
    let srtText: string | null = null;
    let transcribeEngine: string | null = null;
    let transcribeLanguage: string | null = null;
    let warning: string | null = null;
    if (settings.enableWhisper) {
      updateItem(id, { status: "transcribing", stage: "准备语音转写", progress: 8 });
      const transcribeStart = Date.now();
      try {
        const result = await transcribeSemaphore.use(async () => {
          const out = await transcribeStage(id, filePath, settings, token);
          return { outcome: out.outcome, elapsed: Date.now() - transcribeStart };
        });
        transcript = result.outcome.transcript ?? "";
        srtText = result.outcome.srtText ?? null;
        transcribeEngine = result.outcome.engine;
        transcribeLanguage = result.outcome.language;
        timings.push({ step: "语音转写", ms: result.elapsed });
        updateItem(id, (item) => ({
          ...item,
          srtText,
          transcribeEngine,
          transcribeLanguage,
          progress: Math.max(item.progress, 40),
          stage: `转写完成（${result.outcome.engine}${transcribeLanguage ? " / " + transcribeLanguage : ""}）`,
        }));
        addLog(
          "INFO",
          `转写完成（${result.outcome.engine}${transcribeLanguage ? " / " + transcribeLanguage : ""}）：${fileName}`,
          id,
        );
        if (result.outcome.fallbackReason) addLog("WARN", `转写回退：${result.outcome.fallbackReason}`, id);
      } catch (error) {
        if (error instanceof CancelledError || token.cancelled) throw error;
        // A failed transcription never discards the visual analysis: record a warning and continue without subtitles.
        const message = errorText(error);
        warning = `转写不可用，继续仅视觉分析：${message}；不会生成字幕`;
        timings.push({ step: "语音转写（不可用）", ms: Date.now() - transcribeStart });
        updateItem(id, { warning, progress: Math.max(getItem(id)?.progress ?? 0, 40), stage: "转写不可用，继续仅视觉分析" });
        addLog("WARN", `${warning}（${fileName}）`, id);
      }
    }
    checkCancelled(token);

    updateItem(id, { status: "analyzing", stage: "抽取关键帧", progress: 42 });
    const frameStart = Date.now();
    const frames = await raceToken(
      native.mediaFrames(filePath, settings.maxKeyframes, settings.frameMaxSide, settings),
      token,
      180000,
      "抽取关键帧超时",
    );
    mark("抽取关键帧", frameStart);
    updateItem(id, (item) => ({ ...item, thumbnail: frames.thumbnail ?? item.thumbnail, progress: 54 }));
    checkCancelled(token);

    const aux = await native.namingAux(fileName, probe.duration, "");
    const userText = buildUserText(settings.prompt, aux, transcript);
    updateItem(id, { stage: "AI 分析", progress: 58 });
    const aiStart = Date.now();
    const core = await aiSemaphore.use(() => analyze(settings, userText, frames.frames, token));
    mark("AI 分析", aiStart);
    checkCancelled(token);
    const proposedName = await native.namingProposed(settings, filePath, probe.creationTime, core.title);
    checkCancelled(token);
    const suggestion: Suggestion = {
      title: core.title,
      plot: core.plot,
      tags: core.tags,
      proposedName,
    };
    updateItem(id, (item) => ({ ...item, suggestion, preview, warning, progress: 96, stage: "生成命名建议", timings }));
    if (settings.autoApprove && !preview) {
      updateItem(id, { stage: "自动通过并更名" });
      const result = await commitApproval(id, settings);
      toast("已自动更名", { description: `${fileName} → ${basename(result.outputPath)}`, kind: "success" });
    } else {
      updateItem(id, (item) => ({ ...item, status: "pendingApproval", stage: "等待审批", progress: 100, timings }));
      addLog("INFO", `AI 分析完成，等待审批：${fileName} → ${proposedName}`, id);
      toast("等待审批", { description: `${fileName} → ${proposedName}`, kind: "info" });
    }
  } catch (error) {
    const cancelled = error instanceof CancelledError || token.cancelled;
    if (cancelled) {
      updateItem(id, (item) => ({ ...item, status: "cancelled", stage: "已取消", error: null }));
      addLog("WARN", `已取消处理：${fileName}`, id);
    } else {
      const message = errorText(error);
      updateItem(id, (item) => ({ ...item, status: "failed", stage: "处理失败", error: message, timings }));
      addLog("ERROR", `处理失败：${fileName}：${message}`, id);
      toast("处理失败", { description: `${fileName}：${message}`, kind: "error" });
    }
  } finally {
    activeJobs.delete(id);
  }
}

export async function runItem(id: string): Promise<void> {
  return runItemInternal(id);
}

export async function startBatch(): Promise<void> {
  if (getBatchRunning()) {
    toast("批量处理正在运行", { description: "请等待当前批次结束，或先取消全部任务。", kind: "info" });
    return;
  }
  if (activeJobs.size > 0) {
    toast("仍有任务在处理", { description: "请先等待或取消正在处理的任务。", kind: "info" });
    return;
  }
  const settings = getSettings();
  try {
    validateSettingsForRun(settings);
  } catch (error) {
    const message = errorText(error);
    addLog("ERROR", `无法开始批量处理：${message}`);
    toast("无法开始批量处理", { description: message, kind: "error" });
    return;
  }
  const ids = getQueue()
    .filter((item) => item.status === "queued")
    .map((item) => item.id);
  if (!ids.length) {
    toast("没有等待处理的视频", { description: "请先添加视频，或把失败/取消的条目重新排队。", kind: "info" });
    return;
  }
  applyLimits(settings);
  batchStopRequested = false;
  setBatchRunning(true);
  addLog("INFO", `开始批量处理：${ids.length} 个视频`);
  const workerCount = Math.min(
    ids.length,
    Math.max(1, settings.aiWorkers, settings.enableWhisper ? transcribeConcurrency(settings) : 1),
  );
  let next = 0;
  try {
    const workers = Array.from({ length: workerCount }, async () => {
      while (true) {
        if (batchStopRequested) break;
        const index = next++;
        if (index >= ids.length) break;
        const id = ids[index];
        if (getItem(id)?.status !== "queued") continue;
        await runItemInternal(id);
      }
    });
    await Promise.all(workers);
  } finally {
    setBatchRunning(false);
  }
  const latest = getQueue().filter((item) => ids.includes(item.id));
  const pending = latest.filter((item) => item.status === "pendingApproval").length;
  const renamed = latest.filter((item) => item.status === "renamed").length;
  const failed = latest.filter((item) => item.status === "failed").length;
  const cancelled = latest.filter((item) => item.status === "cancelled").length;
  const summary = `等待审批 ${pending}，已更名 ${renamed}，失败 ${failed}，取消 ${cancelled}`;
  addLog(batchStopRequested ? "WARN" : "INFO", `批量处理结束：${summary}`);
  toast(batchStopRequested ? "批量处理已取消" : "批量处理结束", { description: summary, kind: failed ? "warning" : "success" });
}

export async function cancelItem(id: string): Promise<void> {
  const item = getItem(id);
  if (!item) return;
  const active = activeJobs.get(id);
  if (active) {
    cancelToken(active.token, "用户取消");
    addLog("INFO", `正在取消：${item.fileName}`, id);
    return;
  }
  if (item.status === "queued") {
    updateItem(id, { status: "cancelled", stage: "已取消", progress: 0 });
    addLog("WARN", `已取消排队：${item.fileName}`, id);
  } else {
    toast("无法取消", { description: "该条目当前不在处理或排队中。", kind: "info" });
  }
}

export async function cancelAll(): Promise<void> {
  batchStopRequested = true;
  const tokens: CancelToken[] = [];
  for (const active of activeJobs.values()) tokens.push(active.token);
  for (const token of tokens) cancelToken(token, "用户取消全部");
  const queued = getQueue().filter((item) => item.status === "queued");
  for (const item of queued) {
    updateItem(item.id, { status: "cancelled", stage: "已取消", progress: 0 });
  }
  addLog("WARN", `已请求取消全部任务：取消运行中 ${tokens.length} 个，取消排队 ${queued.length} 个`);
  toast("已请求取消全部任务", {
    description: tokens.length ? "正在停止转写、AI 请求与后续步骤。" : "已取消排队中的任务。",
    kind: "info",
  });
}

export async function approveItem(id: string): Promise<boolean> {
  const item = getItem(id);
  if (!isSubmittable(item)) {
    toast("无法提交", {
      description: commitBlocker(item) ?? "仅等待审批且已有命名建议的条目可以提交。",
      kind: "warning",
    });
    return false;
  }
  try {
    const result = await commitApproval(id, getSettings());
    toast("已通过并更名", { description: `${item!.fileName} → ${basename(result.outputPath)}`, kind: "success" });
    return true;
  } catch (error) {
    const message = errorText(error);
    addLog("ERROR", `提交更名失败：${item?.fileName ?? id}：${message}`, id);
    toast("提交更名失败", { description: message, kind: "error" });
    return false;
  }
}

export async function approveBatch(): Promise<void> {
  const pending = getQueue().filter(isSubmittable);
  if (!pending.length) {
    const hasPreview = getQueue().some((item) => item.status === "pendingApproval" && item.preview);
    toast("没有等待审批的条目", {
      description: hasPreview ? "仅预览结果不会落盘；请关闭「仅预览」后重新处理。" : "请先完成 AI 分析。",
      kind: "info",
    });
    return;
  }
  let ok = 0;
  let failed = 0;
  for (const item of pending) {
    if (getItem(item.id)?.status !== "pendingApproval") continue;
    const success = await approveItem(item.id);
    if (success) ok++;
    else failed++;
  }
  addLog("INFO", `批量审批完成：成功 ${ok} 个，失败 ${failed} 个`);
  toast("批量审批完成", { description: `成功 ${ok} 个，失败 ${failed} 个`, kind: failed ? "warning" : "success" });
}

export async function editSuggestion(id: string, title: string, plot: string, tagsText: string): Promise<boolean> {
  const item = getItem(id);
  if (!item || item.status !== "pendingApproval" || !item.suggestion) {
    toast("无法修改", { description: "仅等待审批的条目可以修改建议。", kind: "warning" });
    return false;
  }
  if (item.preview) {
    toast("仅预览结果", { description: "仅预览不会落盘；请关闭「仅预览」后重新处理，再编辑并提交。", kind: "info" });
    return false;
  }
  try {
    const cleanedTitle = (await native.namingClean(title, 50)).trim();
    if (!cleanedTitle) throw new Error("标题不能为空");
    const proposedName = await native.namingProposed(
      getSettings(),
      item.path,
      item.creationTime,
      cleanedTitle,
    );
    const tags: string[] = [];
    const seen = new Set<string>();
    for (const raw of tagsText.split(/[,，\n]/)) {
      const tag = raw.trim();
      if (!tag || seen.has(tag.toLowerCase())) continue;
      seen.add(tag.toLowerCase());
      tags.push(tag);
      if (tags.length >= 20) break;
    }
    updateItem(id, (current) => ({
      ...current,
      suggestion: {
        title: cleanedTitle,
        plot: plot.trim(),
        tags,
        proposedName,
      },
    }));
    addLog("INFO", `已修改命名建议：${item.fileName} → ${proposedName}`, id);
    toast("建议已保存", { description: proposedName, kind: "success" });
    return true;
  } catch (error) {
    const message = errorText(error);
    addLog("ERROR", `保存命名建议失败：${item.fileName}：${message}`, id);
    toast("保存建议失败", { description: message, kind: "error" });
    return false;
  }
}

export function ignoreItem(id: string): void {
  const item = getItem(id);
  if (!item || item.status !== "pendingApproval") {
    toast("无法忽略", { description: "仅等待审批的条目可以忽略。", kind: "info" });
    return;
  }
  updateItem(id, { status: "ignored", stage: "已忽略" });
  addLog("INFO", `忽略建议：${item.fileName}`, id);
}

export async function undoItem(id: string): Promise<void> {
  const item = getItem(id);
  if (!item) return;
  try {
    const result = await native.renameUndo(id);
    updateItem(id, (current) => ({
      ...current,
      status: "queued",
      stage: "已撤销，等待重新处理",
      progress: 0,
      path: result.filePath,
      outputPath: null,
      suggestion: null,
      error: null,
      warning: null,
      preview: false,
      srtText: null,
      transcribeEngine: null,
      transcribeLanguage: null,
      timings: [],
    }));
    for (const warning of result.warnings ?? []) addLog("WARN", warning, id);
    addLog("INFO", `撤销更名：${item.fileName}`, id);
    toast("已撤销更名", { description: basename(result.filePath), kind: "success" });
  } catch (error) {
    const message = errorText(error);
    addLog("ERROR", `撤销更名失败：${item.fileName}：${message}`, id);
    toast("撤销失败", { description: message, kind: "error" });
  }
}

export function requeueItem(id: string): void {
  const item = getItem(id);
  if (!item || !["failed", "cancelled", "ignored"].includes(item.status)) return;
  updateItem(id, (current) => ({
    ...current,
    status: "queued",
    stage: "等待处理",
    progress: 0,
    error: null,
    warning: null,
    suggestion: null,
    outputPath: null,
    preview: false,
    srtText: null,
    transcribeEngine: null,
    transcribeLanguage: null,
    timings: [],
  }));
  addLog("INFO", `重新排队：${item.fileName}`, id);
}

/** Re-runs a preview-only result as a normal job; after turning off 「仅预览」 it can be edited and committed. */
export async function reprocessItem(id: string): Promise<void> {
  const item = getItem(id);
  if (!item || activeJobs.has(id)) return;
  if (item.status !== "pendingApproval" || !item.preview) {
    toast("无法重新处理", { description: "仅等待审批的「仅预览」条目可以重新处理。", kind: "info" });
    return;
  }
  updateItem(id, (current) => ({
    ...current,
    status: "queued",
    stage: "等待重新处理",
    progress: 0,
    error: null,
    warning: null,
    suggestion: null,
    outputPath: null,
    preview: false,
    srtText: null,
    transcribeEngine: null,
    transcribeLanguage: null,
    timings: [],
  }));
  addLog("INFO", `重新处理仅预览条目：${item.fileName}`, id);
  await runItemInternal(id);
}

export async function retryItem(id: string): Promise<void> {
  requeueItem(id);
  if (getItem(id)?.status === "queued") await runItemInternal(id);
}

export function removeItem(id: string): boolean {
  if (activeJobs.has(id)) {
    toast("任务正在处理", { description: "请先取消该任务，再将其移除。", kind: "warning" });
    return false;
  }
  const item = getItem(id);
  if (!item) return false;
  removeQueueItem(id);
  addLog("INFO", `移除队列条目：${item.fileName}`, id);
  return true;
}

export function clearQueue(): boolean {
  if (activeJobs.size > 0 || getBatchRunning()) {
    toast("队列正在处理", { description: "请先等待完成或取消全部任务，再清空队列。", kind: "warning" });
    return false;
  }
  const count = getQueue().length;
  if (!count) return true;
  clearQueueStore();
  addLog("INFO", `已清空队列（${count} 个条目）`);
  toast("队列已清空", { description: `移除 ${count} 个条目`, kind: "success" });
  return true;
}

/** Persists just the queue menu's auto-approve toggle without touching other draft settings. */
export async function setAutoApprove(enabled: boolean): Promise<void> {
  try {
    const env = await native.configSave({ ...getSettings(), autoApprove: enabled });
    applyConfig(env);
    addLog("INFO", `自动通过审批已${enabled ? "开启" : "关闭"}`);
    toast(enabled ? "已开启自动通过审批" : "已关闭自动通过审批", {
      description: enabled ? "AI 分析完成后将自动通过审批并更名落盘；仅预览开启时不会落盘。" : undefined,
      kind: "success",
    });
  } catch (error) {
    const message = errorText(error);
    addLog("ERROR", `保存自动通过审批设置失败：${message}`);
    toast("设置保存失败", { description: message, kind: "error" });
  }
}

export async function saveSettingsDraft(settings: Settings): Promise<ConfigEnvelope | null> {
  try {
    const env = await native.configSave(settings);
    applyConfig(env);
    addLog("INFO", "设置已保存");
    await refreshResources(env.settings);
    toast("设置已保存", { description: env.path, kind: "success" });
    return env;
  } catch (error) {
    const message = errorText(error);
    addLog("ERROR", `保存设置失败：${message}`);
    toast("保存设置失败", { description: message, kind: "error" });
    return null;
  }
}

export async function resetSettingsToDefault(): Promise<ConfigEnvelope | null> {
  try {
    const env = await native.configReset();
    applyConfig(env);
    addLog("WARN", "已恢复默认设置，API 密钥与预设已清空");
    await refreshResources(env.settings);
    toast("已恢复默认设置", { description: "API 密钥与自定义预设已清空", kind: "success" });
    return env;
  } catch (error) {
    const message = errorText(error);
    addLog("ERROR", `恢复默认设置失败：${message}`);
    toast("恢复默认设置失败", { description: message, kind: "error" });
    return null;
  }
}

export async function fetchModels(baseUrl: string, apiKey: string): Promise<string[]> {
  const ids = await listModels(baseUrl, apiKey);
  addLog("INFO", `获取模型列表成功：${ids.length} 个模型`);
  return ids;
}

export async function checkConnection(settings: Settings): Promise<void> {
  try {
    const message = await testConnection(settings);
    addLog("INFO", `测试连接：${message}`);
    toast("连接成功", { description: `${settings.baseUrl}`, kind: "success" });
  } catch (error) {
    const message = errorText(error);
    addLog("ERROR", `测试连接失败：${message}`);
    toast("连接失败", { description: message, kind: "error" });
  }
}

function downloadLabel(kind: string): string {
  switch (kind) {
    case "tinyasr-pack":
      return "TinyASR 语言包";
    case "tinyasr-vad":
      return "TinyASR Silero VAD 模型";
    case "tinyasr-lid":
      return "TinyASR tinylid 语种识别模型";
    case "whisper-engine":
      return "Whisper 引擎";
    case "whisper-model":
      return "Whisper 模型";
    case "whisper-vad":
      return "Whisper Silero VAD 模型";
    default:
      return kind;
  }
}

export async function startDownload(
  kind: "tinyasr-pack" | "tinyasr-vad" | "tinyasr-lid" | "whisper-engine" | "whisper-model" | "whisper-vad",
  options: { pack?: string; model?: string } = {},
): Promise<void> {
  const existing = getDownloads()[kind];
  if (existing?.running) {
    toast("下载正在进行", { description: existing.stage, kind: "info" });
    return;
  }
  try {
    const { jobId } = await native.startDownload({
      kind,
      pack: options.pack ?? getSettings().tinyasrPack,
      model: options.model ?? getSettings().whisperModel,
    });
    setDownloadState(kind, {
      kind,
      jobId,
      stage: "准备下载",
      progress: 0,
      downloaded: 0,
      total: null,
      running: true,
      error: null,
    });
    addLog("INFO", `开始下载：${downloadLabel(kind)}`);
    pollDownload(kind, jobId);
  } catch (error) {
    const message = errorText(error);
    addLog("ERROR", `启动下载失败（${downloadLabel(kind)}）：${message}`);
    toast("启动下载失败", { description: message, kind: "error" });
  }
}

function pollDownload(kind: string, jobId: string): void {
  const tick = async () => {
    const current = getDownloads()[kind];
    if (!current || current.jobId !== jobId) return;
    try {
      const progress = await native.jobProgress(jobId);
      const latest = getDownloads()[kind];
      if (!latest || latest.jobId !== jobId) return;
      updateDownload(kind, {
        stage: progress.stage || latest.stage,
        progress: Math.max(0, Math.min(100, progress.progress ?? 0)),
        downloaded: progress.downloaded ?? latest.downloaded,
        total: progress.total ?? null,
        error: progress.error ?? null,
      });
      if (progress.done) {
        updateDownload(kind, { running: false, progress: progress.error ? latest.progress : 100 });
        if (progress.error) {
          const cancelled = progress.error.includes("已取消");
          addLog(cancelled ? "WARN" : "ERROR", `下载${cancelled ? "已取消" : "失败"}（${downloadLabel(kind)}）：${progress.error}`);
          toast(cancelled ? "下载已取消" : "下载失败", {
            description: cancelled ? downloadLabel(kind) : progress.error,
            kind: cancelled ? "info" : "error",
          });
        } else {
          addLog("INFO", `下载完成：${downloadLabel(kind)}`);
          toast("下载完成", { description: downloadLabel(kind), kind: "success" });
          await refreshResources();
        }
        return;
      }
    } catch (error) {
      const message = errorText(error);
      updateDownload(kind, { running: false, error: message });
      addLog("ERROR", `查询下载进度失败（${downloadLabel(kind)}）：${message}`);
      toast("查询下载进度失败", { description: message, kind: "error" });
      return;
    }
    setTimeout(tick, 500);
  };
  setTimeout(tick, 250);
}

export async function cancelDownload(kind: string): Promise<void> {
  const state = getDownloads()[kind];
  if (!state?.running) return;
  try {
    await native.cancelJob(state.jobId);
    updateDownload(kind, { stage: "正在取消" });
  } catch (error) {
    toast("取消下载失败", { description: errorText(error), kind: "error" });
  }
}

function timestampSlug(): string {
  const d = new Date();
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}${pad(d.getMonth() + 1)}${pad(d.getDate())}-${pad(d.getHours())}${pad(d.getMinutes())}${pad(d.getSeconds())}`;
}

export async function exportLogsToFile(): Promise<void> {
  const entries = getLogs();
  if (!entries.length) {
    toast("暂无日志", { description: "运行任务后再导出日志。", kind: "info" });
    return;
  }
  try {
    const target = await FileDialog.saveFile({
      title: "导出运行日志",
      buttonLabel: "导出",
      fileName: `videoAIrename-log-${timestampSlug()}.txt`,
      filters: [{ name: "文本日志", extensions: ["txt", "log"] }],
    });
    if (!target) return;
    const ordered = entries.slice().reverse();
    const result = await native.exportLogs(target, ordered);
    addLog("INFO", `日志已导出：${result.path}（${result.count} 条）`);
    toast("日志已导出", { description: result.path, kind: "success" });
  } catch (error) {
    const message = errorText(error);
    addLog("ERROR", `导出日志失败：${message}`);
    toast("导出日志失败", { description: message, kind: "error" });
  }
}

export function clearAllLogs(): void {
  const count = getLogs().length;
  clearLogStore();
  toast("日志已清空", { description: `移除 ${count} 条记录`, kind: "success" });
}

export function removeQueueItemById(id: string): boolean {
  return removeItem(id);
}

export function resetQueueForTests(): void {
  activeJobs.clear();
  batchStopRequested = false;
  setQueue([]);
  setBatchRunning(false);
}
