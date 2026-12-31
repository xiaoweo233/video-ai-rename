// Settings appearance section: light/dark/system, Theme Studio presets and custom theme JSON.
import { Clipboard, computed, signal, Text, View } from "nsh";
import { FileDialog } from "nsh/desktop";
import * as fs from "fs/promises";
import {
  Alert,
  AlertDescription,
  AlertTitle,
  Badge,
  Button,
  Card,
  CardAction,
  CardContent,
  CardHeader,
  CardTitle,
  Field,
  FieldLabel,
  Input,
  RadioGroup,
  RadioGroupItem,
  ScrollArea,
  Select,
  Textarea,
  toast,
} from "nsh-ui";
import type { AppearanceMode, Settings as AppSettings } from "../types";
import {
  APPEARANCE_PRESETS,
  CUSTOM_THEME_ID,
  customThemeFromPreset,
  DEFAULT_THEME_ID,
  parseCustomTheme,
  serializeCustomTheme,
  themePreviewColors,
  type ParsedCustomTheme,
} from "../lib/theme";
import type { ThemePreset } from "../themes/presets";
import { HintTooltip } from "./HintTooltip";

function ThemePresetCard(props: {
  preset: ThemePreset;
  selected: () => boolean;
  onSelect: () => void;
}) {
  const light = themePreviewColors(props.preset.theme.cssVars, "light");
  const dark = themePreviewColors(props.preset.theme.cssVars, "dark");
  return (
    <View
      class={
        props.selected()
          ? "w-[220px] gap-3 p-3 rounded-xl border-2 border-primary bg-muted/50"
          : "w-[220px] gap-3 p-3 rounded-xl border-2 border-border bg-card hover:bg-muted/30 active:opacity-90"
      }
      onPress={props.onSelect}
      focusable
      role="button"
      accessibilityLabel={`主题：${props.preset.label}`}
      tooltip={<HintTooltip text={props.preset.description} />}
    >
      <View class="flex-row gap-2">
        <View
          class="flex-1 gap-1.5 p-2 rounded-lg border border-border"
          style={{ backgroundColor: light.background }}
        >
          <View class="h-5 rounded" style={{ backgroundColor: light.primary }} />
          <View class="flex-row gap-1">
            <View class="flex-1 h-3 rounded" style={{ backgroundColor: light.card }} />
            <View class="flex-1 h-3 rounded" style={{ backgroundColor: light.accent }} />
          </View>
        </View>
        <View
          class="flex-1 gap-1.5 p-2 rounded-lg border border-border"
          style={{ backgroundColor: dark.background }}
        >
          <View class="h-5 rounded" style={{ backgroundColor: dark.primary }} />
          <View class="flex-row gap-1">
            <View class="flex-1 h-3 rounded" style={{ backgroundColor: dark.card }} />
            <View class="flex-1 h-3 rounded" style={{ backgroundColor: dark.accent }} />
          </View>
        </View>
      </View>
      <View class="flex-row items-center justify-between gap-2">
        <View class="flex-1 gap-0.5">
          <Text class="text-sm font-medium text-foreground">{props.preset.label}</Text>
          <Text class="text-xs text-muted-foreground">
            {props.preset.look ? `Look ${props.preset.look}` : "内置主题"}
          </Text>
        </View>
        <If when={props.selected()}>
          <Badge variant="secondary">当前</Badge>
        </If>
      </View>
    </View>
  );
}

function errorText(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

export function AppearanceSettings(props: {
  draft: () => AppSettings;
  patch: (partial: Partial<AppSettings>) => void;
  error: () => string;
}) {
  const basePresetId = signal("b1NFH");

  const customParse = computed<{ theme: ParsedCustomTheme | null; error: string }>(() => {
    const text = props.draft().customThemeJson;
    if (!text.trim()) return { theme: null, error: "尚未创建自定义主题。" };
    try {
      return { theme: parseCustomTheme(text), error: "" };
    } catch (error) {
      return { theme: null, error: errorText(error) };
    }
  });

  const basePresetOptions = computed(() =>
    APPEARANCE_PRESETS.map((preset) => ({ value: preset.id, title: preset.label })),
  );

  const setToken = (part: "theme" | "light" | "dark", name: string, value: string) => {
    const parsed = customParse().theme;
    if (!parsed) return;
    const next: Record<string, Record<string, string | number>> = {};
    for (const section of ["theme", "light", "dark"]) {
      const current = parsed.cssVars[section];
      next[section] = current ? { ...current } : {};
    }
    if (!next[part]) next[part] = {};
    if (value.trim()) next[part][name] = value.trim();
    else delete next[part][name];
    props.patch({
      customThemeJson: serializeCustomTheme(parsed.name, next),
      themeId: CUSTOM_THEME_ID,
    });
  };

  const tokenValue = (part: "theme" | "light" | "dark", name: string): string => {
    const parsed = customParse().theme;
    const value = parsed?.cssVars[part]?.[name];
    return value === undefined ? "" : String(value);
  };

  const createFromPreset = () => {
    const preset =
      APPEARANCE_PRESETS.find((item) => item.id === basePresetId()) ?? APPEARANCE_PRESETS[0];
    props.patch({
      customThemeJson: customThemeFromPreset(preset),
      themeId: CUSTOM_THEME_ID,
    });
    toast("已基于预设创建自定义主题", {
      description: "下方可继续编辑 JSON 或常用颜色，保存设置后生效。",
      kind: "success",
    });
  };

  const importCustomTheme = async () => {
    try {
      const files = await FileDialog.openFiles({
        title: "选择主题 JSON 文件",
        buttonLabel: "导入主题",
        filters: [{ name: "主题 JSON", extensions: ["json"] }],
      });
      if (!files.length) return;
      const text = await fs.readFile(files[0], "utf8");
      parseCustomTheme(text);
      props.patch({ customThemeJson: text, themeId: CUSTOM_THEME_ID });
      toast("自定义主题已导入", { description: files[0], kind: "success" });
    } catch (error) {
      toast("导入主题失败", { description: errorText(error), kind: "error" });
    }
  };

  const copyCustomTheme = async () => {
    const text = props.draft().customThemeJson;
    if (!text.trim()) {
      toast("没有可复制的自定义主题", { kind: "info" });
      return;
    }
    try {
      const result = await Clipboard.writeText(text);
      if (result === "failed") throw new Error("系统剪贴板拒绝了写入");
      toast("已复制自定义主题 JSON", { kind: "success" });
    } catch (error) {
      toast("复制失败", { description: errorText(error), kind: "error" });
    }
  };

  const clearCustomTheme = () => {
    props.patch({ customThemeJson: "", themeId: DEFAULT_THEME_ID });
  };

  return (
    <View class="flex-1">
      <ScrollArea class="flex-1">
        <View class="gap-4 pb-6 pr-2">
          <If when={props.error()}>
            <Alert variant="destructive" icon="octagon-x" role="none">
              <AlertTitle>当前外观设置无法应用</AlertTitle>
              <AlertDescription>{props.error()}</AlertDescription>
            </Alert>
          </If>

          <Card>
            <CardHeader>
              <CardTitle tooltip={<HintTooltip text="控制应用在浅色、深色或跟随系统外观之间切换。" />}>
                外观模式
              </CardTitle>
            </CardHeader>
            <CardContent class="gap-3">
              <RadioGroup
                value={props.draft().appearanceMode}
                onChange={({ value }) => props.patch({ appearanceMode: value as AppearanceMode })}
                accessibilityLabel="外观模式"
                class="flex-row gap-6"
              >
                <RadioGroupItem value="system">跟随系统</RadioGroupItem>
                <RadioGroupItem value="light">浅色</RadioGroupItem>
                <RadioGroupItem value="dark">深色</RadioGroupItem>
              </RadioGroup>
            </CardContent>
          </Card>

          <Card>
            <CardHeader>
              <CardTitle
                tooltip={
                  <HintTooltip text="选择内置默认主题，或来自 nsh-ui Theme Studio 的 7 套预设主题；卡片悬停可查看风格说明。" />
                }
              >
                主题预设
              </CardTitle>
            </CardHeader>
            <CardContent>
              <View class="flex-row flex-wrap gap-3">
                <Each of={APPEARANCE_PRESETS} key={(preset) => preset.id}>
                  {(preset) => (
                    <ThemePresetCard
                      preset={preset()}
                      selected={() => props.draft().themeId === preset().id}
                      onSelect={() => props.patch({ themeId: preset().id })}
                    />
                  )}
                </Each>
              </View>
            </CardContent>
          </Card>

          <Card>
            <CardHeader>
              <CardTitle
                tooltip={
                  <HintTooltip text="导入或粘贴 Theme Studio 导出的主题 JSON（含 cssVars），或从预设创建后编辑常用 token。" />
                }
              >
                自定义主题
              </CardTitle>
              <CardAction>
                <View class="flex-row items-center gap-2">
                  <Button
                    size="sm"
                    variant={props.draft().themeId === CUSTOM_THEME_ID ? "secondary" : "outline"}
                    disabled={!customParse().theme}
                    onPress={() => props.patch({ themeId: CUSTOM_THEME_ID })}
                  >
                    使用自定义主题
                  </Button>
                </View>
              </CardAction>
            </CardHeader>
            <CardContent class="gap-4">
              <View class="flex-row flex-wrap items-end gap-2">
                <View class="flex-1 min-w-[180px]">
                  <Field>
                    <FieldLabel>从预设创建</FieldLabel>
                    <Select
                      items={basePresetOptions()}
                      value={basePresetId()}
                      onChange={({ value }) => value && basePresetId.set(value)}
                      accessibilityLabel="自定义主题基础预设"
                    />
                  </Field>
                </View>
                <Button variant="outline" icon="plus" onPress={createFromPreset}>
                  创建自定义主题
                </Button>
                <Button variant="outline" icon="folder" onPress={() => void importCustomTheme()}>
                  导入 JSON
                </Button>
                <Button variant="outline" icon="copy" onPress={() => void copyCustomTheme()}>
                  复制 JSON
                </Button>
                <Button variant="ghost" icon="trash-2" disabled={!props.draft().customThemeJson} onPress={clearCustomTheme}>
                  清空
                </Button>
              </View>

              <Field invalid={!!props.draft().customThemeJson.trim() && !customParse().theme}>
                <FieldLabel tooltip={<HintTooltip text="完整 Theme Studio 主题 JSON，结构为 { name, cssVars: { theme, light, dark } }。保存设置前仅实时预览。" />}>
                  主题 JSON
                </FieldLabel>
                <Textarea
                  value={props.draft().customThemeJson}
                  onChange={({ value }) =>
                    props.patch({ customThemeJson: value, themeId: CUSTOM_THEME_ID })
                  }
                  placeholder='粘贴 Theme Studio 导出的 JSON，例如 {"name":"my-theme","cssVars":{"light":{...},"dark":{...}}}'
                  accessibilityLabel="自定义主题 JSON"
                  class="h-56 font-mono"
                />
                <If when={!!props.draft().customThemeJson.trim() && !customParse().theme}>
                  <Text class="text-xs text-destructive">{customParse().error}</Text>
                </If>
              </Field>

              <View class="gap-3">
                <Text
                  class="text-sm font-medium text-foreground"
                  tooltip={<HintTooltip text="先创建或导入有效的自定义主题，再编辑主色、背景色与圆角。" />}
                >
                  常用 token 快捷编辑
                </Text>
                <If when={customParse().theme}>
                  <View class="gap-4">
                    <View class="flex-row gap-4">
                      <View class="flex-1">
                        <Field>
                          <FieldLabel tooltip={<HintTooltip text="写入自定义主题的 cssVars.light.primary。" />}>
                            浅色主色
                          </FieldLabel>
                          <Input
                            value={tokenValue("light", "primary")}
                            onChange={({ value }) => setToken("light", "primary", value)}
                            placeholder="#2563eb"
                            accessibilityLabel="自定义主题浅色主色"
                          />
                        </Field>
                      </View>
                      <View class="flex-1">
                        <Field>
                          <FieldLabel tooltip={<HintTooltip text="写入自定义主题的 cssVars.dark.primary。" />}>
                            深色主色
                          </FieldLabel>
                          <Input
                            value={tokenValue("dark", "primary")}
                            onChange={({ value }) => setToken("dark", "primary", value)}
                            placeholder="#60a5fa"
                            accessibilityLabel="自定义主题深色主色"
                          />
                        </Field>
                      </View>
                    </View>
                    <View class="flex-row gap-4">
                      <View class="flex-1">
                        <Field>
                          <FieldLabel tooltip={<HintTooltip text="写入自定义主题的 cssVars.light.background。" />}>
                            浅色背景
                          </FieldLabel>
                          <Input
                            value={tokenValue("light", "background")}
                            onChange={({ value }) => setToken("light", "background", value)}
                            placeholder="#ffffff"
                            accessibilityLabel="自定义主题浅色背景"
                          />
                        </Field>
                      </View>
                      <View class="flex-1">
                        <Field>
                          <FieldLabel tooltip={<HintTooltip text="写入自定义主题的 cssVars.dark.background。" />}>
                            深色背景
                          </FieldLabel>
                          <Input
                            value={tokenValue("dark", "background")}
                            onChange={({ value }) => setToken("dark", "background", value)}
                            placeholder="#0a0a0a"
                            accessibilityLabel="自定义主题深色背景"
                          />
                        </Field>
                      </View>
                    </View>
                    <View class="flex-row gap-4">
                      <View class="flex-1">
                        <Field>
                          <FieldLabel tooltip={<HintTooltip text="写入自定义主题的 cssVars.theme.radius，例如 8px 或 0.5rem。" />}>
                            圆角
                          </FieldLabel>
                          <Input
                            value={tokenValue("theme", "radius")}
                            onChange={({ value }) => setToken("theme", "radius", value)}
                            placeholder="10px"
                            accessibilityLabel="自定义主题圆角"
                          />
                        </Field>
                      </View>
                      <View class="flex-1" />
                    </View>
                  </View>
                </If>
              </View>
            </CardContent>
          </Card>
        </View>
      </ScrollArea>
    </View>
  );
}
