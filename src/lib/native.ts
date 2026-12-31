// Typed wrappers over the native extension's single JSON route boundary.

import { Native } from "videoairename-native";
import type {
  ConfigEnvelope,
  Dependencies,
  FramesOutcome,
  JobProgress,
  ProbeOutcome,
  RenameOutcome,
  ResourceStatus,
  Settings,
  SpeechCatalog,
  SpeechOutcome,
  UndoOutcome,
} from "../types";

export async function request<T>(route: string, body: unknown = {}): Promise<T> {
  const raw = await Native.request(route, JSON.stringify(body));
  return JSON.parse(raw) as T;
}

export const nativeVersion = (): string => Native.version();

export const configLoad = () => request<ConfigEnvelope>("config.load");
export const configSave = (settings: Settings) => request<ConfigEnvelope>("config.save", { settings });
export const configReset = () => request<ConfigEnvelope>("config.reset");

export const depsCheck = (settings: Settings) => request<Dependencies>("deps.check", { settings });
export const resourcesStatus = (settings: Settings) => request<ResourceStatus>("resources.status", { settings });

export interface DownloadRequest {
  kind: "tinyasr-pack" | "tinyasr-vad" | "tinyasr-lid" | "whisper-engine" | "whisper-model" | "whisper-vad";
  pack?: string;
  model?: string;
}

export const startDownload = (body: DownloadRequest) =>
  request<{ jobId: string }>("resources.download", body);
export const jobProgress = (jobId: string) => request<JobProgress>("resources.progress", { jobId });
export const cancelJob = (jobId: string) => request<{ cancelled: boolean }>("resources.cancel", { jobId });

export const speechCatalog = () => request<SpeechCatalog>("speech.catalog");

export const mediaProbe = (path: string, settings: Settings) =>
  request<ProbeOutcome>("media.probe", { path, settings });
export const mediaFrames = (path: string, count: number, maxSide: number, settings: Settings) =>
  request<FramesOutcome>("media.frames", { path, count, maxSide, settings });

export const speechTranscribe = (jobId: string, path: string, settings: Settings) =>
  request<SpeechOutcome>("speech.transcribe", { jobId, path, settings });
export const speechProgress = (jobId: string) => request<JobProgress>("speech.progress", { jobId });
export const speechCancel = (jobId: string) => request<{ cancelled: boolean }>("speech.cancel", { jobId });

export const namingClean = (input: string, max = 50) =>
  request<{ value: string }>("naming.clean", { input, max }).then((r) => r.value);
export const namingProposed = (settings: Settings, path: string, creationTime: string, title: string) =>
  request<{ value: string }>("naming.proposed", { settings, path, creationTime, title }).then((r) => r.value);
export const namingHasMarker = (stem: string, marker: string) =>
  request<{ value: boolean }>("naming.hasMarker", { stem, marker }).then((r) => r.value);
export const namingAux = (fileName: string, duration: number, speech: string) =>
  request<{ value: string }>("naming.aux", { fileName, duration, speech }).then((r) => r.value);

export const renameApprove = (body: Record<string, unknown>) => request<RenameOutcome>("rename.approve", body);
export const renameUndo = (id: string) => request<UndoOutcome>("rename.undo", { id });

export const exportLogs = (path: string, entries: unknown[]) =>
  request<{ path: string; count: number }>("logs.export", { path, entries });
