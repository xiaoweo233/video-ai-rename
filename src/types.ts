// Shared data shapes between the TSX screens and the native JSON routes.

export type PageKey = "tasks" | "settings" | "logs" | "about";
export type SectionKey = "appearance" | "api" | "naming" | "transcribe" | "resources";
export type QueueViewMode = "icons" | "list";
export type AppearanceMode = "system" | "light" | "dark";

export interface PromptPreset {
  name: string;
  systemPrompt: string;
  prompt: string;
}

export interface Settings {
  appearanceMode: AppearanceMode;
  themeId: string;
  customThemeJson: string;
  baseUrl: string;
  model: string;
  apiKey: string;
  aiTimeout: number;
  retryTimes: number;
  maxKeyframes: number;
  frameMaxSide: number;
  aiWorkers: number;
  systemPrompt: string;
  prompt: string;
  includeDate: boolean;
  includeOriginal: boolean;
  enableMarker: boolean;
  processedMarker: string;
  enableSkip: boolean;
  enableNfo: boolean;
  enableSrt: boolean;
  enableWhisper: boolean;
  autoApprove: boolean;
  transcribeWorkers: number;
  transcribeEnginePath: string;
  transcribeModelPath: string;
  transcribeEngine: string;
  whisperModel: string;
  whisperEnginePath: string;
  whisperModelPath: string;
  whisperLanguage: string;
  whisperVad: boolean;
  whisperGpu: boolean;
  whisperVadPath: string;
  whisperArgs: string;
  whisperVadArgs: string;
  promptPresets: PromptPreset[];
  ffmpegPath: string;
  ffprobePath: string;
  tinyasrPack: string;
  tinyasrLanguage: string;
  tinyasrThreads: number;
}

export interface MediaInfo {
  videoCodec: string;
  width: number;
  height: number;
  framerate: string;
  videoBitrate: string;
  pixFmt: string;
  profile: string;
  videoDuration: number;
  aspect: string;
  colorSpace: string;
  colorRange: string;
  colorTransfer: string;
  colorPrimaries: string;
  level: string;
  scanType: string;
  audioCodec: string;
  audioChannels: number;
  sampleRate: string;
  channelLayout: string;
  audioLanguage: string;
  audioBitrate: string;
}

export interface Suggestion {
  title: string;
  plot: string;
  tags: string[];
  proposedName: string;
}

export type QueueStatus =
  | "queued"
  | "processing"
  | "transcribing"
  | "analyzing"
  | "pendingApproval"
  | "renamed"
  | "ignored"
  | "failed"
  | "cancelled";

export interface StepTiming {
  step: string;
  ms: number;
}

export interface QueueItem {
  id: string;
  path: string;
  fileName: string;
  sizeBytes: number;
  duration: number;
  creationTime: string;
  status: QueueStatus;
  stage: string;
  progress: number;
  runId?: string | null;
  preview: boolean;
  suggestion?: Suggestion | null;
  error?: string | null;
  /** A non-fatal problem (for example transcription unavailable, visual-only analysis). */
  warning?: string | null;
  outputPath?: string | null;
  thumbnail?: string | null;
  media?: MediaInfo | null;
  timings: StepTiming[];
  srtText?: string | null;
  transcribeEngine?: string | null;
  transcribeLanguage?: string | null;
}

export interface LogEntry {
  id: string;
  timestamp: string;
  level: "INFO" | "WARN" | "ERROR" | string;
  message: string;
  itemId?: string | null;
}

export interface Dependencies {
  ffmpeg: string | null;
  ffprobe: string | null;
  ready: boolean;
}

export interface TinyasrStatus {
  pack: string;
  language: string;
  packReady: boolean;
  vadReady: boolean;
  lidReady: boolean;
  lidRequired: boolean;
  ready: boolean;
  message: string;
  dir: string;
  packPath: string;
  vadPath: string;
  lidPath: string;
}

export interface WhisperStatus {
  model: string;
  requestedModel: string;
  language: string;
  ready: boolean;
  engineReady: boolean;
  modelReady: boolean;
  vadReady: boolean;
  enginePath: string;
  modelPath: string;
  vadPath: string;
  message: string;
}

export interface AppPaths {
  appDir: string;
  dataRoot: string;
  configPath?: string;
  tempDir?: string;
  cacheDir?: string;
}

export interface ResourceStatus {
  dependencies: Dependencies;
  tinyasr: TinyasrStatus;
  whisper: WhisperStatus;
  paths: AppPaths;
}

export interface TinyasrPack {
  id: string;
  title: string;
  singleLanguage: boolean;
}

export interface SpeechCatalog {
  revision: string;
  packs: TinyasrPack[];
  sampleRate: number;
  note: string;
  whisperLanguages: string[];
  whisperModels: string[];
}

export interface JobProgress {
  jobId: string;
  kind?: string;
  stage: string;
  downloaded: number;
  total?: number | null;
  progress: number;
  done: boolean;
  error?: string | null;
}

export interface SpeechOutcome {
  engine: string;
  requestedEngine?: string;
  language: string;
  model: string;
  transcript: string;
  srtText: string;
  fallbackReason?: string | null;
}

export interface RenameOutcome {
  id: string;
  outputPath: string;
  renamed: boolean;
  nfoPath?: string | null;
  srtPath?: string | null;
}

export interface UndoOutcome {
  id: string;
  filePath: string;
  restored: boolean;
  warnings: string[];
}

export interface ProbeOutcome {
  duration: number;
  creationTime: string;
  sizeBytes: number;
  media: MediaInfo;
}

export interface FramesOutcome {
  frames: string[];
  thumbnail?: string | null;
  duration: number;
}

export interface ConfigEnvelope {
  settings: Settings;
  path: string;
}

export interface DownloadState {
  kind: string;
  jobId: string;
  stage: string;
  progress: number;
  downloaded: number;
  total?: number | null;
  running: boolean;
  error?: string | null;
}

export interface BootState {
  ready: boolean;
  error?: string | null;
}
