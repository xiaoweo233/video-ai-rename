// Runtime theme resolution and application for the appearance settings page.
import { setColorScheme, setTheme, type Theme } from "nsh";
import type { AppearanceMode } from "../types";
import {
  NEUTRAL_BASE_THEME,
  THEME_PRESETS,
  type ThemeCssVars,
  type ThemePreset,
} from "../themes/presets";

export const DEFAULT_THEME_ID = "default";
export const CUSTOM_THEME_ID = "custom";
export const MAX_CUSTOM_THEME_CHARS = 64 * 1024;

export interface AppearanceSelection {
  appearanceMode: AppearanceMode;
  themeId: string;
  customThemeJson: string;
}

export interface ParsedCustomTheme {
  name: string;
  cssVars: Record<string, Record<string, string | number>>;
}

export const CHECKED_PRESET_IDS = ["default", ...THEME_PRESETS.map((preset) => preset.id), CUSTOM_THEME_ID];

export const DEFAULT_THEME_PRESET: ThemePreset = {
  id: DEFAULT_THEME_ID,
  look: "",
  label: "默认",
  description: "应用内置的默认主题，自动适配浅色与深色",
  theme: { cssVars: NEUTRAL_BASE_THEME },
};

/** The default theme followed by the seven Theme Studio looks. */
export const APPEARANCE_PRESETS: ThemePreset[] = [DEFAULT_THEME_PRESET, ...THEME_PRESETS];

export function getThemePreset(id: string): ThemePreset | undefined {
  return APPEARANCE_PRESETS.find((preset) => preset.id === id);
}

export function normalizeAppearanceMode(value: unknown): AppearanceMode {
  return value === "light" || value === "dark" || value === "system" ? value : "system";
}

export function normalizeThemeId(value: unknown): string {
  const id = typeof value === "string" ? value.trim() : "";
  return CHECKED_PRESET_IDS.includes(id) ? id : DEFAULT_THEME_ID;
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return !!value && typeof value === "object" && !Array.isArray(value);
}

/** Reads and structurally validates a Theme Studio theme JSON document. */
export function parseCustomTheme(text: string): ParsedCustomTheme {
  const source = text.trim();
  if (!source) throw new Error("自定义主题内容为空。");
  if (source.length > MAX_CUSTOM_THEME_CHARS) {
    throw new Error(`自定义主题过大（最多 ${MAX_CUSTOM_THEME_CHARS} 个字符）。`);
  }
  let parsed: unknown;
  try {
    parsed = JSON.parse(source);
  } catch (error) {
    throw new Error(`主题 JSON 格式错误：${error instanceof Error ? error.message : String(error)}`);
  }
  if (!isRecord(parsed) || !isRecord(parsed.cssVars)) {
    throw new Error("主题文件必须包含 cssVars 对象（theme / light / dark）。");
  }
  const cssVars: Record<string, Record<string, string | number>> = {};
  let count = 0;
  for (const part of ["theme", "light", "dark"]) {
    const section = parsed.cssVars[part];
    if (section === undefined) continue;
    if (!isRecord(section)) throw new Error(`cssVars.${part} 必须是对象。`);
    const out: Record<string, string | number> = {};
    for (const [name, value] of Object.entries(section)) {
      if (typeof value !== "string" && typeof value !== "number") {
        throw new Error(`cssVars.${part}.${name} 必须是字符串或数字。`);
      }
      out[name] = value;
      count++;
    }
    cssVars[part] = out;
  }
  if (count === 0) throw new Error("主题文件没有包含任何 token。");
  const name = typeof parsed.name === "string" && parsed.name.trim() ? parsed.name.trim() : "自定义主题";
  return { name, cssVars };
}

export function serializeCustomTheme(name: string, cssVars: object): string {
  return JSON.stringify({ name: name.trim() || "自定义主题", cssVars }, null, 2);
}

/** Creates a complete editable theme JSON from one of the built-in presets. */
export function customThemeFromPreset(preset: ThemePreset): string {
  return serializeCustomTheme(`${preset.label} 自定义`, preset.theme.cssVars);
}

export function resolveTheme(selection: Pick<AppearanceSelection, "themeId" | "customThemeJson">): Theme | null {
  if (selection.themeId === DEFAULT_THEME_ID) return null;
  if (selection.themeId === CUSTOM_THEME_ID) {
    const parsed = parseCustomTheme(selection.customThemeJson);
    return { cssVars: parsed.cssVars as unknown as Theme["cssVars"] };
  }
  const preset = getThemePreset(selection.themeId);
  if (!preset) throw new Error(`未知的主题预设：${selection.themeId}`);
  return { cssVars: preset.theme.cssVars as unknown as Theme["cssVars"] };
}

function errorText(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

/**
 * Applies a selection at once. The theme is set before the color scheme so an
 * invalid custom theme leaves both the previous theme and appearance intact.
 */
export function applyAppearanceSettings(selection: AppearanceSelection): { ok: boolean; error?: string } {
  const mode = normalizeAppearanceMode(selection.appearanceMode);
  try {
    const theme = resolveTheme(selection);
    setTheme(theme);
    setColorScheme(mode);
    return { ok: true };
  } catch (error) {
    return { ok: false, error: errorText(error) };
  }
}

/** Applies persisted settings; an invalid saved custom theme falls back to the built-in theme. */
export function applySavedAppearance(selection: AppearanceSelection): { ok: boolean; error?: string } {
  const result = applyAppearanceSettings(selection);
  if (result.ok) return result;
  try {
    setTheme(null);
  } catch {
    // The built-in theme is always valid; nothing else to do if the runtime rejects it.
  }
  setColorScheme(normalizeAppearanceMode(selection.appearanceMode));
  return result;
}

export interface ThemeColors {
  background: string;
  foreground: string;
  primary: string;
  card: string;
  accent: string;
  border: string;
  radius: string;
}

function tokenString(section: Record<string, string | number>, name: string, fallback: string): string {
  const value = section[name];
  return typeof value === "string" && value.trim() ? value : fallback;
}

/** Resolves representative colors for a preset preview tile without touching the live theme. */
export function themePreviewColors(
  cssVars: Partial<Record<"theme" | "light" | "dark", Record<string, string | number>>>,
  mode: "light" | "dark",
): ThemeColors {
  const theme = cssVars.theme ?? {};
  const section = cssVars[mode] ?? {};
  const neutral = NEUTRAL_BASE_THEME[mode];
  const neutralTheme = NEUTRAL_BASE_THEME.theme;
  return {
    background: tokenString(section, "background", tokenString(neutral, "background", mode === "light" ? "#ffffff" : "#0a0a0a")),
    foreground: tokenString(section, "foreground", tokenString(neutral, "foreground", mode === "light" ? "#0a0a0a" : "#fafafa")),
    primary: tokenString(section, "primary", tokenString(neutral, "primary", mode === "light" ? "#171717" : "#e5e5e5")),
    card: tokenString(section, "card", tokenString(neutral, "card", mode === "light" ? "#ffffff" : "#171717")),
    accent: tokenString(section, "accent", tokenString(neutral, "accent", mode === "light" ? "#f5f5f5" : "#262626")),
    border: tokenString(section, "border", tokenString(neutral, "border", mode === "light" ? "#e5e5e5" : "#ffffff26")),
    radius: typeof theme.radius === "string" ? theme.radius : typeof neutralTheme.radius === "string" ? neutralTheme.radius : "10px",
  };
}
