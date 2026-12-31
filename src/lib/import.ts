// Video import scanning with fs/promises (recursive, bounded, deduplicated).

import * as fs from "fs/promises";
import { basename, extname, join } from "path";

export const VIDEO_EXTENSIONS = [
  "mp4", "mkv", "avi", "mov", "wmv", "flv", "webm", "m4v", "mpg", "mpeg", "ts", "m2ts",
  "3gp", "rmvb", "rm", "vob", "ogv", "mts",
];

const VIDEO_EXT_SET = new Set(VIDEO_EXTENSIONS);

export const MAX_SCAN_FILES = 1000;
export const MAX_SCAN_DEPTH = 5;

export function isVideoFile(filePath: string): boolean {
  const ext = extname(filePath).replace(/^\./, "").toLowerCase();
  return VIDEO_EXT_SET.has(ext);
}

export function fileStem(filePath: string): string {
  const name = basename(filePath);
  const ext = extname(name);
  return ext ? name.slice(0, -ext.length) : name;
}

export function keyOfPath(filePath: string): string {
  return filePath.replace(/\//g, "\\").toLowerCase();
}

function decodeUriPart(value: string): string | null {
  try {
    return decodeURIComponent(value);
  } catch {
    return null;
  }
}

/**
 * Converts a local `file:` URL (as delivered by a desktop file drop) to a filesystem path.
 * Returns null for non-file links. Windows drive paths use backslashes; UNC and POSIX paths
 * keep their leading separators.
 */
export function fileUriToPath(uri: string): string | null {
  const raw = uri.trim();
  if (!/^file:/i.test(raw)) return null;
  let rest = raw.slice(5);
  const cut = rest.search(/[?#]/);
  if (cut >= 0) rest = rest.slice(0, cut);

  let authority = "";
  if (rest.startsWith("//")) {
    rest = rest.slice(2);
    const slash = rest.indexOf("/");
    if (slash >= 0) {
      authority = rest.slice(0, slash);
      rest = rest.slice(slash);
    } else {
      authority = rest;
      rest = "";
    }
  }

  if (authority && authority.toLowerCase() !== "localhost") {
    const host = decodeUriPart(authority);
    const share = decodeUriPart(rest);
    if (host === null || share === null) return null;
    const unc = `//${host}${share}`;
    return /^\/\/[^/]+/.test(unc) ? unc.replace(/\//g, "\\") : null;
  }

  const decoded = decodeUriPart(rest);
  if (decoded === null) return null;
  // file://localhost/C:/... leaves a leading slash before the drive letter.
  let path = decoded;
  if (/^\/[A-Za-z]:/.test(path)) path = path.slice(1);
  if (/^[A-Za-z]:/.test(path)) return path.replace(/\//g, "\\");
  return path;
}

export interface ScanResult {
  files: string[];
  skipped: string[];
  errors: string[];
  truncated: boolean;
}

export async function collectVideoFiles(inputs: string[]): Promise<ScanResult> {
  const result: ScanResult = { files: [], skipped: [], errors: [], truncated: false };
  const seen = new Set<string>();
  const addFile = (path: string) => {
    const key = keyOfPath(path);
    if (seen.has(key)) return false;
    if (result.files.length >= MAX_SCAN_FILES) {
      result.truncated = true;
      return false;
    }
    seen.add(key);
    result.files.push(path);
    return true;
  };
  const walk = async (dir: string, depth: number): Promise<void> => {
    if (result.truncated) return;
    if (depth > MAX_SCAN_DEPTH) {
      result.skipped.push(`目录层级过深，已跳过：${dir}`);
      return;
    }
    let entries: any[];
    try {
      entries = await fs.readdir(dir, { withFileTypes: true });
    } catch (error: any) {
      result.errors.push(`无法读取目录 ${dir}：${error?.message ?? error}`);
      return;
    }
    for (const entry of entries) {
      if (result.truncated) return;
      const name = String(entry.name);
      const full = join(dir, name);
      try {
        if (entry.isDirectory && entry.isDirectory()) {
          await walk(full, depth + 1);
        } else if (entry.isFile && entry.isFile()) {
          if (isVideoFile(full)) addFile(full);
        }
      } catch (error: any) {
        result.errors.push(`读取条目失败 ${full}：${error?.message ?? error}`);
      }
    }
  };
  for (const raw of inputs) {
    const input = raw.trim();
    if (!input) continue;
    let info: any;
    try {
      info = await fs.stat(input);
    } catch (error: any) {
      result.errors.push(`路径不存在或无法访问：${input}`);
      continue;
    }
    if (info.isDirectory()) {
      await walk(input, 0);
    } else if (info.isFile()) {
      if (isVideoFile(input)) addFile(input);
      else result.skipped.push(`不是支持的视频文件：${input}`);
    }
  }
  return result;
}
