// OpenAI-compatible model access: connection testing, model listing and tolerant JSON parsing.

import type { MediaInfo, Settings } from "../types";
import { CancelledError, checkCancelled, createCancelToken, delay, onCancel, raceToken, type CancelToken } from "./cancel";

export interface SuggestionCore {
  title: string;
  plot: string;
  tags: string[];
}

export interface MessageParts {
  content: string;
  reasoning: string;
  finish: string;
}

export function normalizeBaseUrl(raw: string): string {
  return raw.trim().replace(/\/+$/, "");
}

export function validBaseUrl(raw: string): boolean {
  const value = raw.trim();
  if (!/^https?:\/\//i.test(value)) return false;
  let parsed: URL;
  try {
    parsed = new URL(value);
  } catch {
    return false;
  }
  if (!parsed.host) return false;
  if (parsed.username || parsed.password || parsed.search || parsed.hash) return false;
  return true;
}

export function validateSettingsForRun(settings: Settings): void {
  if (!settings.apiKey.trim()) throw new Error("请先在设置页输入 API 密钥");
  if (!/^https?:\/\//i.test(settings.baseUrl.trim())) throw new Error("API 地址必须以 http:// 或 https:// 开头");
  if (!validBaseUrl(settings.baseUrl)) throw new Error("请输入有效的 API 地址（不要包含账号、查询参数或片段）");
  if (
    settings.maxKeyframes < 1 ||
    settings.maxKeyframes > 20 ||
    settings.frameMaxSide < 64 ||
    settings.frameMaxSide > 2048 ||
    settings.aiWorkers < 1 ||
    settings.aiWorkers > 16 ||
    settings.aiTimeout < 1 ||
    settings.aiTimeout > 600 ||
    settings.retryTimes > 10
  ) {
    throw new Error("设置中的数量或超时超出允许范围");
  }
}

export function textOf(value: any): string {
  if (typeof value === "string") return value;
  if (Array.isArray(value)) {
    return value
      .map((part) => (part && typeof part.text === "string" ? part.text : ""))
      .join("");
  }
  return "";
}

export function messageParts(data: any): MessageParts {
  const message = data?.choices?.[0]?.message;
  const content = textOf(message?.content);
  const reasoning = textOf(message?.reasoning_content ?? message?.reasoning);
  const finish = typeof data?.choices?.[0]?.finish_reason === "string" ? data.choices[0].finish_reason : "";
  return { content, reasoning, finish };
}

export function balancedEnd(text: string, start: number): number | null {
  let depth = 0;
  let inString = false;
  let escaped = false;
  for (let i = start; i < text.length; i++) {
    const ch = text[i];
    if (inString) {
      if (escaped) {
        escaped = false;
      } else if (ch === "\\") {
        escaped = true;
      } else if (ch === '"') {
        inString = false;
      }
      continue;
    }
    if (ch === '"') {
      inString = true;
    } else if (ch === "{") {
      depth++;
    } else if (ch === "}") {
      depth--;
      if (depth === 0) return i;
    }
  }
  return null;
}

export function repairTrailingCommas(text: string): string {
  let out = "";
  let inString = false;
  let escaped = false;
  for (let i = 0; i < text.length; i++) {
    const ch = text[i];
    if (inString) {
      out += ch;
      if (escaped) {
        escaped = false;
      } else if (ch === "\\") {
        escaped = true;
      } else if (ch === '"') {
        inString = false;
      }
      continue;
    }
    if (ch === '"') {
      inString = true;
      out += ch;
      continue;
    }
    if (ch === ",") {
      let j = i + 1;
      while (j < text.length && /\s/.test(text[j])) j++;
      if (text[j] === "}" || text[j] === "]") continue;
    }
    out += ch;
  }
  return out;
}

function tryParseAt(slice: string): any | null {
  try {
    return JSON.parse(slice);
  } catch {
    try {
      return JSON.parse(repairTrailingCommas(slice));
    } catch {
      return null;
    }
  }
}

/** Extracts the first JSON object from a model reply, tolerating code fences and trailing commas. */
export function parseLooseJson(input: string): Record<string, any> | null {
  const cleaned = input.replace(/^\uFEFF/, "").replace(/```json/g, "```").replace(/```JSON/g, "```");
  for (let i = 0; i < cleaned.length; i++) {
    if (cleaned[i] !== "{") continue;
    const end = balancedEnd(cleaned, i);
    if (end === null) continue;
    const value = tryParseAt(cleaned.slice(i, end + 1));
    if (value && typeof value === "object" && !Array.isArray(value)) return value;
  }
  const start = cleaned.indexOf("{");
  const end = cleaned.lastIndexOf("}");
  if (start >= 0 && end > start) {
    const value = tryParseAt(cleaned.slice(start, end + 1));
    if (value && typeof value === "object" && !Array.isArray(value)) return value;
  }
  return null;
}

export function suggestionCoreFromValue(value: Record<string, any>): SuggestionCore {
  const title = typeof value.title === "string" ? value.title.trim() : "";
  if (!title) throw new Error("AI 返回的 JSON 缺少有效 title");
  const plot = typeof value.plot === "string" ? value.plot : "";
  const tags = Array.isArray(value.tags)
    ? value.tags
        .filter((t: any): t is string => typeof t === "string" && t.trim().length > 0)
        .slice(0, 20)
        .map((t: string) => t.trim())
    : [];
  return { title, plot, tags };
}

function preview(text: string, max: number): string {
  return text.length > max ? text.slice(0, max) : text;
}

async function getModels(settings: Settings, token?: CancelToken, timeoutMs = 10000): Promise<string[]> {
  const base = normalizeBaseUrl(settings.baseUrl);
  if (!validBaseUrl(base)) throw new Error("请输入有效的 API 地址");
  const headers: Record<string, string> = {};
  if (settings.apiKey.trim()) headers.Authorization = `Bearer ${settings.apiKey}`;
  const effectiveToken = token ?? createCancelToken();
  const controller = new AbortController();
  const off = onCancel(effectiveToken, () => controller.abort());
  const timer = setTimeout(() => controller.abort(), timeoutMs);
  try {
    const promise = fetch(`${base}/models`, { method: "GET", headers, signal: controller.signal });
    const response = await raceToken(promise, effectiveToken, timeoutMs, "连接超时");
    if (!response.ok) {
      throw new Error(`服务返回 HTTP ${response.status}，请检查地址、密钥与模型`);
    }
    let payload: any;
    try {
      payload = await response.json();
    } catch {
      throw new Error("模型服务返回的数据不是 JSON");
    }
    if (!payload || !Array.isArray(payload.data)) throw new Error("模型服务未返回 data 列表");
    const ids = new Set<string>();
    for (const item of payload.data) {
      if (item && typeof item.id === "string" && item.id.trim()) ids.add(item.id.trim());
    }
    return Array.from(ids).sort();
  } catch (err: any) {
    if (err?.name === "CancelledError") throw err;
    const message = String(err?.message ?? err);
    if (/abort|aborted/i.test(message) || message === "连接超时") throw new Error("连接模型服务超时");
    throw err instanceof Error ? err : new Error(message);
  } finally {
    clearTimeout(timer);
    off();
  }
}

export async function listModels(baseUrl: string, apiKey: string): Promise<string[]> {
  return getModels({ baseUrl, apiKey } as Settings, undefined, 10000);
}

export async function testConnection(settings: Settings): Promise<string> {
  if (!settings.apiKey.trim()) throw new Error("请先在设置页输入 API 密钥");
  if (!/^https?:\/\//i.test(settings.baseUrl.trim())) throw new Error("API 地址必须以 http:// 或 https:// 开头");
  await getModels(settings, undefined, 10000);
  return "连接成功";
}

function analyzeBody(settings: Settings, userText: string, frames: string[]) {
  const content: any[] = [{ type: "text", text: userText }];
  for (const image of frames) {
    content.push({ type: "image_url", image_url: { url: image } });
  }
  return {
    model: settings.model,
    messages: [
      { role: "system", content: settings.systemPrompt },
      { role: "user", content },
    ],
    max_tokens: 4096,
    temperature: 0.2,
  };
}

export async function analyze(
  settings: Settings,
  userText: string,
  frames: string[],
  token: CancelToken,
): Promise<SuggestionCore> {
  validateSettingsForRun(settings);
  const url = `${normalizeBaseUrl(settings.baseUrl)}/chat/completions`;
  const body = analyzeBody(settings, userText, frames);
  const timeoutMs = Math.max(1, settings.aiTimeout) * 1000;
  let last = "AI 请求失败";
  for (let attempt = 0; attempt <= settings.retryTimes; attempt++) {
    checkCancelled(token);
    const controller = new AbortController();
    const off = onCancel(token, () => controller.abort());
    const timer = setTimeout(() => controller.abort(), timeoutMs);
    let response: Response;
    try {
      response = await raceToken(
        fetch(url, {
          method: "POST",
          headers: {
            "Content-Type": "application/json",
            Authorization: `Bearer ${settings.apiKey}`,
          },
          body: JSON.stringify(body),
          signal: controller.signal,
        }),
        token,
        timeoutMs,
        "AI 请求超时",
      );
    } catch (err: any) {
      clearTimeout(timer);
      off();
      if (err instanceof CancelledError || err?.name === "CancelledError" || token.cancelled) throw new CancelledError();
      last = "无法连接 AI 服务或请求超时";
      if (attempt < settings.retryTimes) {
        await delay((attempt + 1) * 1000, token);
      }
      continue;
    }
    clearTimeout(timer);
    off();
    if (!response.ok) {
      last = `AI 服务返回 HTTP ${response.status}；请检查密钥、地址及模型`;
      if (!(response.status >= 500 || response.status === 429)) throw new Error(last);
    } else {
      let data: any;
      try {
        data = await response.json();
      } catch {
        throw new Error("服务响应不是 JSON");
      }
      const { content, reasoning, finish } = messageParts(data);
      const candidate = content.trim() ? content : reasoning;
      const parsed = parseLooseJson(candidate) ?? parseLooseJson(reasoning);
      if (parsed) {
        try {
          return suggestionCoreFromValue(parsed);
        } catch {
          last = `AI 返回的 JSON 缺少有效 title（finish=${finish}）：${preview(candidate, 200)}`;
        }
      } else if (!content.trim() && finish === "length") {
        last = "AI 在生成结果前被截断（推理过长），请增大最大输出或关闭思考模式";
      } else if (!candidate.trim()) {
        last = `AI 未返回有效内容（finish=${finish}）`;
      } else {
        last = `AI 返回的 title 或 JSON 无效（finish=${finish}）：${preview(candidate, 300)}`;
      }
    }
    if (attempt < settings.retryTimes) {
      await delay((attempt + 1) * 1000, token);
    }
  }
  throw new Error(last);
}

/** Builds the AI user text from prompt + reference + optional speech translation. */
export function buildUserText(prompt: string, auxReference: string, transcript: string): string {
  const speech = (transcript || "").trim();
  const suffix = speech ? `\n[语音转写参考] ${preview(speech, 1200)}` : "";
  return `${prompt}\n${auxReference}${suffix}`;
}

export function mediaLabel(media: MediaInfo | null | undefined): string {
  if (!media || !media.videoCodec) return "";
  return `${media.videoCodec} ${media.width}x${media.height} ${media.framerate}fps`;
}
