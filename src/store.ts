// App-wide state as private signals; pages and the pipeline read and change it through these functions.

import { signal } from "nsh";
import type {
  BootState,
  ConfigEnvelope,
  DownloadState,
  LogEntry,
  PageKey,
  QueueItem,
  QueueViewMode,
  ResourceStatus,
  SectionKey,
  Settings,
  SpeechCatalog,
} from "./types";
import { configLoad, resourcesStatus, speechCatalog } from "./lib/native";
import { applySavedAppearance } from "./lib/theme";

export function fallbackSettings(): Settings {
  return {
    appearanceMode: "system",
    themeId: "default",
    customThemeJson: "",
    baseUrl: "http://127.0.0.1:3425/v1",
    model: "qwen3.8-27b",
    apiKey: "",
    aiTimeout: 60,
    retryTimes: 3,
    maxKeyframes: 5,
    frameMaxSide: 640,
    aiWorkers: 2,
    systemPrompt: "",
    prompt: "",
    includeDate: true,
    includeOriginal: false,
    enableMarker: true,
    processedMarker: "AI_RENAMED",
    enableSkip: true,
    enableNfo: true,
    enableSrt: true,
    enableWhisper: true,
    autoApprove: false,
    transcribeWorkers: 0,
    transcribeEnginePath: "",
    transcribeModelPath: "",
    transcribeEngine: "auto",
    whisperModel: "large-v3",
    whisperEnginePath: "",
    whisperModelPath: "",
    whisperLanguage: "auto",
    whisperVad: true,
    whisperGpu: true,
    whisperVadPath: "",
    whisperArgs: "-mc 0",
    whisperVadArgs:
      '--vad --vad-model "%VAD_MODEL%" --vad-min-speech-duration-ms 250 --vad-min-silence-duration-ms 500 --vad-max-speech-duration-s 30 --vad-speech-pad-ms 200 --vad-threshold 0.1',
    promptPresets: [],
    ffmpegPath: "",
    ffprobePath: "",
    tinyasrPack: "zh",
    tinyasrLanguage: "auto",
    tinyasrThreads: 0,
  };
}

const settingsSignal = signal<Settings>(fallbackSettings());
const configPathSignal = signal("");
const queueSignal = signal<QueueItem[]>([]);
const logsSignal = signal<LogEntry[]>([]);
const resourcesSignal = signal<ResourceStatus | null>(null);
const catalogSignal = signal<SpeechCatalog | null>(null);
const bootSignal = signal<BootState>({ ready: false });
const previewOnlySignal = signal(false);
const downloadsSignal = signal<Record<string, DownloadState>>({});
const batchRunningSignal = signal(false);
const pageSignal = signal<PageKey>("tasks");
const settingsSectionSignal = signal<SectionKey>("api");
const queueViewSignal = signal<QueueViewMode>("list");

let logSeq = 1;
let bootStarted = false;

export const getSettings = (): Settings => settingsSignal();
export const getConfigPath = (): string => configPathSignal();
export const getQueue = (): QueueItem[] => queueSignal();
export const getLogs = (): LogEntry[] => logsSignal();
export const getResources = (): ResourceStatus | null => resourcesSignal();
export const getCatalog = (): SpeechCatalog | null => catalogSignal();
export const getBoot = (): BootState => bootSignal();
export const getPreviewOnly = (): boolean => previewOnlySignal();
export const getDownloads = (): Record<string, DownloadState> => downloadsSignal();
export const getBatchRunning = (): boolean => batchRunningSignal();
export const setBatchRunning = (next: boolean) => batchRunningSignal.set(next);
export const getPage = (): PageKey => pageSignal();
export const setPage = (next: PageKey) => pageSignal.set(next);
export const getSettingsSection = (): SectionKey => settingsSectionSignal();
export const setSettingsSection = (next: SectionKey) => settingsSectionSignal.set(next);
export const getQueueView = (): QueueViewMode => queueViewSignal();
export const setQueueView = (next: QueueViewMode) => queueViewSignal.set(next);

export const setSettings = (next: Settings) => settingsSignal.set(next);
export const setConfigPath = (path: string) => configPathSignal.set(path);
export const setQueue = (next: QueueItem[]) => queueSignal.set(next);
export const setLogs = (next: LogEntry[]) => logsSignal.set(next);
export const setResources = (next: ResourceStatus | null) => resourcesSignal.set(next);
export const setCatalog = (next: SpeechCatalog | null) => catalogSignal.set(next);
export const setBoot = (next: BootState) => bootSignal.set(next);
export const setPreviewOnly = (next: boolean) => previewOnlySignal.set(next);
export const setDownloads = (next: Record<string, DownloadState>) => downloadsSignal.set(next);

export const getItem = (id: string): QueueItem | undefined => queueSignal().find((item) => item.id === id);

export function updateItem(id: string, patch: Partial<QueueItem> | ((item: QueueItem) => QueueItem)): void {
  queueSignal.update((list) =>
    list.map((item) => {
      if (item.id !== id) return item;
      return typeof patch === "function" ? patch(item) : { ...item, ...patch };
    }),
  );
}

export function addQueueItems(items: QueueItem[]): void {
  if (!items.length) return;
  queueSignal.update((list) => [...list, ...items]);
}

export function removeQueueItem(id: string): void {
  queueSignal.update((list) => list.filter((item) => item.id !== id));
}

export function clearQueue(): void {
  queueSignal.set([]);
}

export function addLog(level: LogEntry["level"], message: string, itemId?: string | null): void {
  const entry: LogEntry = {
    id: `log-${Date.now()}-${logSeq++}`,
    timestamp: new Date().toISOString(),
    level,
    message,
    itemId: itemId ?? null,
  };
  logsSignal.update((list) => [entry, ...list].slice(0, 5000));
}

export function clearLogStore(): void {
  logsSignal.set([]);
}

export function logFromError(prefix: string, error: unknown): string {
  const message = error instanceof Error ? error.message : String(error);
  addLog("ERROR", `${prefix}：${message}`);
  return message;
}

export function updateDownload(kind: string, patch: Partial<DownloadState>): void {
  downloadsSignal.update((all) => {
    const current = all[kind];
    if (!current) return all;
    return { ...all, [kind]: { ...current, ...patch } };
  });
}

export function setDownloadState(kind: string, state: DownloadState): void {
  downloadsSignal.update((all) => ({ ...all, [kind]: state }));
}

export function applyConfig(env: ConfigEnvelope): void {
  settingsSignal.set(env.settings);
  configPathSignal.set(env.path);
  const theme = applySavedAppearance(env.settings);
  if (!theme.ok) addLog("WARN", `外观设置已回退到默认主题：${theme.error ?? "主题无法应用"}`);
}

export async function refreshResources(settings?: Settings): Promise<ResourceStatus | null> {
  const current = settings ?? settingsSignal();
  try {
    const status = await resourcesStatus(current);
    resourcesSignal.set(status);
    return status;
  } catch (error) {
    const message = error instanceof Error ? error.message : String(error);
    addLog("WARN", `检查依赖与模型状态失败：${message}`);
    return null;
  }
}

export function bootstrap(): void {
  if (bootStarted) return;
  bootStarted = true;
  void (async () => {
    try {
      const catalog = await speechCatalog();
      catalogSignal.set(catalog);
    } catch (error) {
      addLog("WARN", `读取转写目录失败：${error instanceof Error ? error.message : String(error)}`);
    }
    let loadError: string | null = null;
    let settings = fallbackSettings();
    try {
      const env = await configLoad();
      settings = env.settings;
      configPathSignal.set(env.path);
      settingsSignal.set(env.settings);
      addLog("INFO", `配置已加载：${env.path}`);
    } catch (error) {
      loadError = error instanceof Error ? error.message : String(error);
      settingsSignal.set(settings);
      addLog("ERROR", `加载配置失败：${loadError}`);
    }
    const theme = applySavedAppearance(settings);
    if (!theme.ok) addLog("WARN", `外观设置已回退到默认主题：${theme.error ?? "主题无法应用"}`);
    bootSignal.set({ ready: true, error: loadError });
    await refreshResources(settings);
  })();
}
