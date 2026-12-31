// Settings page: API, naming/prompts, transcription engines and resource downloads.

import { computed, effect, signal, Text, View } from "nsh";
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
  Combobox,
  DescriptionDetails,
  DescriptionItem,
  DescriptionList,
  DescriptionTerm,
  Field,
  FieldError,
  FieldLabel,
  Input,
  Item,
  ItemActions,
  ItemContent,
  ItemTitle,
  NumberInput,
  Popover,
  PopoverHeader,
  PopoverTitle,
  Progress,
  ScrollArea,
  Select,
  Switch,
  Textarea,
  toast,
} from "nsh-ui";
import { PageHeader } from "../components/PageHeader";
import { ConfirmDialog } from "../components/ConfirmDialog";
import { HintTooltip } from "../components/HintTooltip";
import { AppearanceSettings } from "../components/AppearanceSettings";
import {
  applyAppearanceSettings,
  applySavedAppearance,
  CUSTOM_THEME_ID,
  parseCustomTheme,
  type AppearanceSelection,
} from "../lib/theme";
import {
  addLog,
  getBoot,
  getCatalog,
  getConfigPath,
  getDownloads,
  getResources,
  getSettings,
  getSettingsSection,
  refreshResources,
} from "../store";
import {
  cancelDownload,
  checkConnection,
  fetchModels,
  resetSettingsToDefault,
  saveSettingsDraft,
  startDownload,
} from "../lib/pipeline";
import { formatBytes } from "../lib/format";
import { validBaseUrl } from "../lib/ai";
import type { PromptPreset, Settings as AppSettings } from "../types";

type DownloadKind = "tinyasr-pack" | "tinyasr-vad" | "tinyasr-lid" | "whisper-engine" | "whisper-model" | "whisper-vad";

const ENGINE_OPTIONS = [
  { value: "auto", title: "自动（TinyASR → Whisper CLI → openai-whisper）" },
  { value: "tinyasr", title: "TinyASR（本地，小模型；显式选择不回退）" },
  { value: "whisper", title: "Whisper（whisper-cli；失败即报错）" },
];

const WHISPER_MODEL_FALLBACK = ["tiny", "base", "small", "large-v3", "large-v3-turbo"];
const WHISPER_LANG_FALLBACK = [
  "auto", "zh", "en", "ja", "ko", "fr", "de", "es", "ru", "pt", "it", "pl", "tr", "ar", "hi",
  "th", "vi", "id", "uk", "nl",
];

function cloneSettings(source: AppSettings): AppSettings {
  return {
    ...source,
    promptPresets: source.promptPresets.map((preset) => ({ ...preset })),
  };
}

/** Key-order independent value used to compare the draft with the saved settings. */
function stableValue(value: unknown): unknown {
  if (Array.isArray(value)) return value.map(stableValue);
  if (value && typeof value === "object") {
    const source = value as Record<string, unknown>;
    const sorted: Record<string, unknown> = {};
    for (const key of Object.keys(source).sort()) sorted[key] = stableValue(source[key]);
    return sorted;
  }
  return value;
}

function languageTitle(code: string): string {
  const names: Record<string, string> = {
    auto: "自动识别",
    zh: "中文",
    en: "英语",
    ja: "日语",
    ko: "韩语",
    fr: "法语",
    de: "德语",
    es: "西班牙语",
    ru: "俄语",
    pt: "葡萄牙语",
    it: "意大利语",
    pl: "波兰语",
    tr: "土耳其语",
    ar: "阿拉伯语",
    hi: "印地语",
    th: "泰语",
    vi: "越南语",
    id: "印尼语",
    uk: "乌克兰语",
    nl: "荷兰语",
  };
  return names[code] ? `${names[code]}（${code}）` : code;
}

function SwitchRow(props: {
  title: string;
  description: string;
  checked: boolean;
  label: string;
  onChange: (checked: boolean) => void;
}) {
  return (
    <Item variant="outline" size="sm" tooltip={<HintTooltip text={props.description} />}>
      <ItemContent>
        <ItemTitle>{props.title}</ItemTitle>
      </ItemContent>
      <ItemActions>
        <Switch
          checked={props.checked}
          onChange={({ checked }) => props.onChange(checked)}
          accessibilityLabel={props.label}
          accessibilityDescription={props.description}
        />
      </ItemActions>
    </Item>
  );
}

function DownloadRow(props: {
  kind: DownloadKind;
  title: string;
  description: string;
  pack?: () => string;
  model?: () => string;
}) {
  const state = () => getDownloads()[props.kind];
  const onDownload = () => {
    void startDownload(props.kind, { pack: props.pack?.(), model: props.model?.() });
  };
  return (
    <Item variant="outline" size="sm" testID={`download-${props.kind}`} tooltip={<HintTooltip text={props.description} />}>
      <ItemContent>
        <ItemTitle>{props.title}</ItemTitle>
        <If when={state()}>
          <View class="gap-1 pt-2">
            <Progress
              value={state()?.progress ?? 0}
              indeterminate={(state()?.running ?? false) && (state()?.progress ?? 0) <= 0}
              accessibilityLabel={`${props.title}下载进度`}
            />
            <Text class="text-xs text-muted-foreground">
              {state()?.stage ?? ""}
              {state()?.total ? ` · ${formatBytes(state()?.downloaded ?? 0)} / ${formatBytes(state()?.total ?? 0)}` : ""}
              {state()?.running ? ` · ${Math.round(state()?.progress ?? 0)}%` : ""}
            </Text>
            <If when={state()?.error}>
              <Text class="text-xs text-destructive">{state()?.error ?? ""}</Text>
            </If>
          </View>
        </If>
      </ItemContent>
      <ItemActions>
        <If when={state()?.running}>
          <Button size="sm" variant="outline" icon="x" onPress={() => void cancelDownload(props.kind)}>
            取消
          </Button>
        </If>
        <Button
          size="sm"
          variant="outline"
          icon="download"
          loading={state()?.running ?? false}
          disabled={state()?.running ?? false}
          onPress={onDownload}
        >
          {state()?.error ? "重试" : "下载"}
        </Button>
      </ItemActions>
    </Item>
  );
}

export function Settings() {
  const initial = getSettings();
  const draft = signal<AppSettings>(cloneSettings(initial));
  const section = () => getSettingsSection();
  const saving = signal(false);
  const resetOpen = signal(false);
  const modelOptions = signal<string[]>(initial.model ? [initial.model] : []);
  const loadingModels = signal(false);
  const testing = signal(false);
  const selectedPreset = signal<string | null>(null);
  const presetName = signal("");
  const tinyPopoverOpen = signal(false);
  const whisperPopoverOpen = signal(false);

  const patch = (partial: Partial<AppSettings>) => {
    draft.update((current) => ({ ...current, ...partial }));
  };
  const res = () => getResources();
  const saved = () => getSettings();
  const baseUrlInvalid = computed(() => !validBaseUrl(draft().baseUrl));
  const dirty = computed(
    () => JSON.stringify(stableValue(draft())) !== JSON.stringify(stableValue(saved())),
  );
  const appearanceError = signal("");
  const appearanceSignature = computed(
    () => {
      const current = draft();
      return JSON.stringify({
        appearanceMode: current.appearanceMode,
        themeId: current.themeId,
        customThemeJson: current.customThemeJson,
      });
    },
    { equals: (previous, next) => previous === next },
  );
  // Preview appearance changes immediately; leaving Settings restores the saved appearance.
  effect(() => {
    const selection = JSON.parse(appearanceSignature()) as AppearanceSelection;
    const result = applyAppearanceSettings(selection);
    appearanceError.set(result.ok ? "" : result.error ?? "主题无法应用");
    return () => {
      applySavedAppearance(saved());
    };
  });

  const packOptions = computed(() => {
    const catalog = getCatalog();
    if (catalog?.packs?.length) return catalog.packs.map((pack) => ({ value: pack.id, title: pack.title }));
    return [{ value: "zh", title: "中文（普通话）（zh）" }, { value: "yue", title: "粤语（yue）" }];
  });
  const tinyLanguageOptions = computed(() => {
    const pack = draft().tinyasrPack;
    const codes = pack.split("-").filter(Boolean);
    return [
      { value: "auto", title: "自动识别语种" },
      ...codes.map((code) => ({ value: code, title: languageTitle(code) })),
    ];
  });
  const tinyLanguageHint = computed(() => {
    const pack = draft().tinyasrPack;
    if (!draft().tinyasrLanguage || draft().tinyasrLanguage === "auto") {
      return pack.includes("-")
        ? "多语种包自动识别需要 tinylid.bin；也可以直接指定一个语种。"
        : "单一语种包自动识别不需要 tinylid.bin。";
    }
    return `显式指定 ${draft().tinyasrLanguage} 时不会加载 tinylid.bin。`;
  });
  const tinyPackTitle = computed(
    () => packOptions().find((option) => option.value === draft().tinyasrPack)?.title ?? draft().tinyasrPack,
  );
  const tinyLanguageLabel = computed(
    () =>
      tinyLanguageOptions().find((option) => option.value === draft().tinyasrLanguage)?.title ??
      draft().tinyasrLanguage,
  );
  const whisperModelOptions = computed(() => {
    const list = getCatalog()?.whisperModels ?? WHISPER_MODEL_FALLBACK;
    return list.map((model) => ({ value: model, title: model }));
  });
  const whisperLanguageOptions = computed(() => {
    const list = getCatalog()?.whisperLanguages ?? WHISPER_LANG_FALLBACK;
    return list.map((code) => ({ value: code, title: languageTitle(code) }));
  });
  const presetOptions = computed(() =>
    draft().promptPresets.map((preset) => ({ value: preset.name, title: preset.name })),
  );
  const modelComboOptions = computed(() => modelOptions().map((id) => ({ value: id, title: id })));

  const save = async () => {
    if (draft().themeId === CUSTOM_THEME_ID) {
      try {
        parseCustomTheme(draft().customThemeJson);
      } catch (error) {
        const message = error instanceof Error ? error.message : String(error);
        appearanceError.set(message);
        toast("无法保存设置", { description: `自定义主题无效：${message}`, kind: "error" });
        return;
      }
    }
    saving.set(true);
    try {
      const env = await saveSettingsDraft(draft());
      if (env) {
        draft.set(cloneSettings(env.settings));
        const applied = applyAppearanceSettings(env.settings);
        appearanceError.set(applied.ok ? "" : applied.error ?? "主题无法应用");
        selectedPreset.set(null);
        const ids = new Set(modelOptions());
        if (env.settings.model) ids.add(env.settings.model);
        modelOptions.set(Array.from(ids));
      }
    } finally {
      saving.set(false);
    }
  };

  const doReset = async () => {
    resetOpen.set(false);
    const env = await resetSettingsToDefault();
    if (env) {
      draft.set(cloneSettings(env.settings));
      selectedPreset.set(null);
      presetName.set("");
      modelOptions.set(env.settings.model ? [env.settings.model] : []);
    }
  };

  const doTestConnection = async () => {
    testing.set(true);
    try {
      await checkConnection(draft());
    } finally {
      testing.set(false);
    }
  };

  const doFetchModels = async () => {
    loadingModels.set(true);
    try {
      const ids = await fetchModels(draft().baseUrl, draft().apiKey);
      const unique = Array.from(new Set([...(draft().model ? [draft().model] : []), ...ids]));
      modelOptions.set(unique);
      if (!draft().model && ids.length) patch({ model: ids[0] });
      toast("模型列表已更新", {
        description: ids.length ? `共 ${ids.length} 个模型` : "服务未返回模型 ID",
        kind: ids.length ? "success" : "warning",
      });
    } catch (error) {
      const message = error instanceof Error ? error.message : String(error);
      addLog("ERROR", `获取模型列表失败：${message}`);
      toast("获取模型列表失败", { description: message, kind: "error" });
    } finally {
      loadingModels.set(false);
    }
  };

  const applyPreset = (name: string | null) => {
    selectedPreset.set(name);
    if (!name) return;
    const preset = draft().promptPresets.find((item) => item.name === name);
    if (preset) {
      patch({ systemPrompt: preset.systemPrompt, prompt: preset.prompt });
      toast("已应用预设", { description: preset.name, kind: "info" });
    }
  };

  const savePreset = () => {
    const name = presetName().trim();
    if (!name) {
      toast("请输入预设名称", { kind: "warning" });
      return;
    }
    if (name.length > 64) {
      toast("预设名称过长", { description: "最多 64 个字符", kind: "warning" });
      return;
    }
    if (draft().promptPresets.some((item) => item.name.toLowerCase() === name.toLowerCase())) {
      toast("预设名称已存在", { description: "请换一个名称；如需更新请先删除旧预设。", kind: "warning" });
      return;
    }
    if (draft().promptPresets.length >= 50) {
      toast("预设数量已达上限", { description: "最多 50 条预设。", kind: "warning" });
      return;
    }
    const preset: PromptPreset = {
      name,
      systemPrompt: draft().systemPrompt,
      prompt: draft().prompt,
    };
    patch({ promptPresets: [...draft().promptPresets, preset] });
    presetName.set("");
    selectedPreset.set(name);
    toast("预设已添加", { description: `${name}（保存设置后生效）`, kind: "success" });
  };

  const deletePreset = () => {
    const name = selectedPreset();
    if (!name) {
      toast("请先选择要删除的预设", { kind: "info" });
      return;
    }
    patch({ promptPresets: draft().promptPresets.filter((item) => item.name !== name) });
    selectedPreset.set(null);
    toast("预设已删除", { description: `${name}（保存设置后生效）`, kind: "success" });
  };

  return (
    <View class="flex-1 gap-4 p-6">
      <PageHeader title="设置" description={getConfigPath() ? `配置文件：${getConfigPath()}` : "配置保存在本机数据目录"}>
        <If when={dirty()}>
          <Badge variant="warning">未保存</Badge>
        </If>
        <Button variant="outline" onPress={() => resetOpen.set(true)}>
          恢复默认
        </Button>
        <Button icon="check" loading={saving()} onPress={() => void save()}>
          保存设置
        </Button>
      </PageHeader>

      <If when={getBoot().error}>
        <Alert variant="destructive" icon="octagon-x">
          <AlertTitle>当前配置文件无法读取</AlertTitle>
          <AlertDescription>
            {getBoot().error} 可直接填写并保存设置覆盖，或点击“恢复默认”。
          </AlertDescription>
        </Alert>
      </If>

      <If when={section() === "appearance"}>
        <AppearanceSettings draft={draft} patch={patch} error={appearanceError} />
      </If>

      <If when={section() === "api"}>
        <View class="flex-1">
          <ScrollArea class="flex-1">
            <View class="gap-4 pb-6 pr-2">
              <Card>
                <CardHeader>
                  <CardTitle
                    tooltip={
                      <HintTooltip text="兼容 OpenAI 的 /chat/completions 接口；密钥只保存在本机配置文件，不写入日志。" />
                    }
                  >
                    AI 服务连接
                  </CardTitle>
                </CardHeader>
                <CardContent class="gap-4">
                  <Field invalid={baseUrlInvalid()}>
                    <FieldLabel
                      tooltip={<HintTooltip text="必须以 http:// 或 https:// 开头，末尾可带 /v1。" />}
                    >
                      API 地址
                    </FieldLabel>
                    <Input
                      value={draft().baseUrl}
                      onChange={({ value }) => patch({ baseUrl: value })}
                      placeholder="http://127.0.0.1:3425/v1"
                      accessibilityLabel="API 地址"
                    />
                    <If when={baseUrlInvalid()}>
                      <FieldError>请输入合法的 http:// 或 https:// 地址。</FieldError>
                    </If>
                  </Field>
                  <Field>
                    <FieldLabel
                      tooltip={
                        <HintTooltip text="保存时使用本机配置文件（settings.json）明文保存，请勿共享该文件。" />
                      }
                    >
                      API 密钥
                    </FieldLabel>
                    <Input
                      value={draft().apiKey}
                      onChange={({ value }) => patch({ apiKey: value })}
                      masked
                      placeholder="输入 Bearer 密钥"
                      accessibilityLabel="API 密钥"
                    />
                  </Field>
                  <Field>
                    <FieldLabel
                      tooltip={
                        <HintTooltip text="点击“获取模型列表”读取 /models；也可以直接输入服务端可用的模型 ID。" />
                      }
                    >
                      模型
                    </FieldLabel>
                    <View class="flex-row gap-2 items-center">
                      <View class="flex-1">
                        <Combobox
                          items={modelComboOptions()}
                          value={draft().model ? [draft().model] : []}
                          onChange={({ value }) => patch({ model: value[0] ?? "" })}
                          onCreate={({ query }) => {
                            const name = query.trim();
                            if (!name) return;
                            if (!modelOptions().includes(name)) modelOptions.set([...modelOptions(), name]);
                            patch({ model: name });
                          }}
                          creatable
                          cleanable
                          accessibilityLabel="模型名称"
                          inputTestID="model-name-input"
                          placeholder="选择或输入模型名称"
                        />
                      </View>
                      <Button variant="outline" icon="download" loading={loadingModels()} onPress={() => void doFetchModels()}>
                        获取模型列表
                      </Button>
                    </View>
                  </Field>
                  <View class="flex-row gap-2 items-center">
                    <Button
                      variant="secondary"
                      icon="activity"
                      loading={testing()}
                      onPress={() => void doTestConnection()}
                      tooltip={<HintTooltip text="使用当前表单填写（尚未保存也可测试）。" />}
                    >
                      测试连接
                    </Button>
                  </View>
                </CardContent>
              </Card>

              <Card>
                <CardHeader>
                  <CardTitle
                    tooltip={<HintTooltip text="数量、并发与超时的允许范围会同时在保存设置时校验。" />}
                  >
                    分析与并发参数
                  </CardTitle>
                </CardHeader>
                <CardContent class="gap-4">
                  <View class="flex-row gap-4">
                    <View class="flex-1">
                      <Field>
                        <FieldLabel tooltip={<HintTooltip text="1–600 秒。" />}>AI 超时（秒）</FieldLabel>
                        <NumberInput
                          value={draft().aiTimeout}
                          onChange={({ value }) => patch({ aiTimeout: value ?? 0 })}
                          min={1}
                          max={600}
                          accessibilityLabel="AI 超时（秒）"
                        />
                      </Field>
                    </View>
                    <View class="flex-1">
                      <Field>
                        <FieldLabel tooltip={<HintTooltip text="0–10 次；429 与 5xx 会退避重试。" />}>
                          重试次数
                        </FieldLabel>
                        <NumberInput
                          value={draft().retryTimes}
                          onChange={({ value }) => patch({ retryTimes: value ?? 0 })}
                          min={0}
                          max={10}
                          accessibilityLabel="AI 重试次数"
                        />
                      </Field>
                    </View>
                    <View class="flex-1">
                      <Field>
                        <FieldLabel tooltip={<HintTooltip text="同时进行的 AI 请求数，1–16。" />}>
                          AI 并发数
                        </FieldLabel>
                        <NumberInput
                          value={draft().aiWorkers}
                          onChange={({ value }) => patch({ aiWorkers: value ?? 0 })}
                          min={1}
                          max={16}
                          accessibilityLabel="AI 并发数"
                        />
                      </Field>
                    </View>
                  </View>
                  <View class="flex-row gap-4">
                    <View class="flex-1">
                      <Field>
                        <FieldLabel tooltip={<HintTooltip text="1–20 张，均匀覆盖视频时长。" />}>
                          关键帧数量
                        </FieldLabel>
                        <NumberInput
                          value={draft().maxKeyframes}
                          onChange={({ value }) => patch({ maxKeyframes: value ?? 0 })}
                          min={1}
                          max={20}
                          accessibilityLabel="关键帧数量"
                        />
                      </Field>
                    </View>
                    <View class="flex-1">
                      <Field>
                        <FieldLabel tooltip={<HintTooltip text="64–2048；越大越清晰，请求体也越大。" />}>
                          关键帧最大边长（像素）
                        </FieldLabel>
                        <NumberInput
                          value={draft().frameMaxSide}
                          onChange={({ value }) => patch({ frameMaxSide: value ?? 0 })}
                          min={64}
                          max={2048}
                          accessibilityLabel="关键帧最大边长"
                        />
                      </Field>
                    </View>
                    <View class="flex-1" />
                  </View>
                </CardContent>
              </Card>
            </View>
          </ScrollArea>
        </View>
      </If>

      <If when={section() === "naming"}>
        <View class="flex-1">
          <ScrollArea class="flex-1">
            <View class="gap-4 pb-6 pr-2">
              <Card>
                <CardHeader>
                  <CardTitle
                    tooltip={<HintTooltip text="更名不会覆盖已有文件；冲突时追加 _1、_2 等序号。" />}
                  >
                    命名与落盘
                  </CardTitle>
                </CardHeader>
                <CardContent class="gap-4">
                  <View class="flex-row gap-4">
                    <View class="flex-1">
                      <Field>
                        <FieldLabel
                          tooltip={<HintTooltip text="写入文件名，用于识别已处理视频（忽略大小写）。" />}
                        >
                          处理标记
                        </FieldLabel>
                        <Input
                          value={draft().processedMarker}
                          onChange={({ value }) => patch({ processedMarker: value })}
                          placeholder="AI_RENAMED"
                          accessibilityLabel="处理标记"
                        />
                      </Field>
                    </View>
                    <View class="flex-1" />
                  </View>
                  <SwitchRow
                    title="文件名包含日期"
                    description="按视频创建时间生成 YYYYMMDD-HHMM，放在标题前面。"
                    checked={draft().includeDate}
                    label="文件名包含日期"
                    onChange={(checked) => patch({ includeDate: checked })}
                  />
                  <SwitchRow
                    title="文件名保留原文件名"
                    description="在标题和处理标记之后追加原始文件名主干。"
                    checked={draft().includeOriginal}
                    label="文件名保留原文件名"
                    onChange={(checked) => patch({ includeOriginal: checked })}
                  />
                  <SwitchRow
                    title="写入处理标记"
                    description="在生成的文件名中加入上面的处理标记。"
                    checked={draft().enableMarker}
                    label="写入处理标记"
                    onChange={(checked) => patch({ enableMarker: checked })}
                  />
                  <SwitchRow
                    title="跳过已处理文件"
                    description="导入或处理前，文件名已含处理标记则跳过。"
                    checked={draft().enableSkip}
                    label="跳过已处理文件"
                    onChange={(checked) => patch({ enableSkip: checked })}
                  />
                  <SwitchRow
                    title="生成 NFO 文件"
                    description="与视频同名保存影片信息（标题、简介、标签、流信息）。"
                    checked={draft().enableNfo}
                    label="生成 NFO 文件"
                    onChange={(checked) => patch({ enableNfo: checked })}
                  />
                  <SwitchRow
                    title="生成 SRT 字幕"
                    description="转写成功后，与视频同名保存 SRT 字幕。"
                    checked={draft().enableSrt}
                    label="生成 SRT 字幕"
                    onChange={(checked) => patch({ enableSrt: checked })}
                  />
                  <SwitchRow
                    title="AI 分析后自动通过"
                    description="开启后，分析完成会立即更名落盘；队列页“仅预览”开关会让结果只展示、不落盘，关闭后重新处理才可提交。"
                    checked={draft().autoApprove}
                    label="AI 分析后自动通过"
                    onChange={(checked) => patch({ autoApprove: checked })}
                  />
                </CardContent>
              </Card>

              <Card>
                <CardHeader>
                  <CardTitle
                    tooltip={<HintTooltip text="预设随配置保存；内置“默认预设”可在首次使用或误改后恢复。" />}
                  >
                    提示词与预设
                  </CardTitle>
                </CardHeader>
                <CardContent class="gap-4">
                  <Field>
                    <FieldLabel>System 提示词</FieldLabel>
                    <Textarea
                      value={draft().systemPrompt}
                      onChange={({ value }) => patch({ systemPrompt: value })}
                      accessibilityLabel="System 提示词"
                      placeholder="设定模型角色与输出边界"
                    />
                  </Field>
                  <Field>
                    <FieldLabel
                      tooltip={
                        <HintTooltip text="实际请求会在提示词后附加原始文件名、时长与转写参考（最多 1200 字）。" />
                      }
                    >
                      用户提示词
                    </FieldLabel>
                    <Textarea
                      value={draft().prompt}
                      onChange={({ value }) => patch({ prompt: value })}
                      accessibilityLabel="用户提示词"
                      placeholder="要求模型返回包含 plot、tags、title 的 JSON"
                    />
                  </Field>
                  <View class="flex-row gap-4 items-start">
                    <View class="flex-1">
                      <Field>
                        <FieldLabel>应用预设</FieldLabel>
                        <Select
                          items={presetOptions()}
                          value={selectedPreset()}
                          onChange={({ value }) => applyPreset(value)}
                          placeholder={presetOptions().length ? "选择一个预设" : "暂无预设"}
                          cleanable
                          accessibilityLabel="应用提示词预设"
                        />
                      </Field>
                    </View>
                    <View class="flex-1">
                      <Field>
                        <FieldLabel>新预设名称</FieldLabel>
                        <Input
                          value={presetName()}
                          onChange={({ value }) => presetName.set(value)}
                          placeholder="例如：纪录片风格"
                          accessibilityLabel="新预设名称"
                        />
                      </Field>
                    </View>
                  </View>
                  <View class="flex-row gap-2 items-center flex-wrap">
                    <Button variant="outline" icon="plus" onPress={savePreset}>
                      保存当前为预设
                    </Button>
                    <Button variant="outline" icon="trash-2" disabled={!selectedPreset()} onPress={deletePreset}>
                      删除所选预设
                    </Button>
                    <Text class="text-sm text-muted-foreground">
                      当前共 {draft().promptPresets.length} 条预设（最多 50 条）。
                    </Text>
                  </View>
                </CardContent>
              </Card>
            </View>
          </ScrollArea>
        </View>
      </If>

      <If when={section() === "transcribe"}>
        <View class="flex-1">
          <ScrollArea class="flex-1">
            <View class="gap-4 pb-6 pr-2">
              <Card>
                <CardHeader>
                  <CardTitle
                    tooltip={
                      <HintTooltip text="转写结果用于生成 SRT 字幕，并作为 AI 分析的语音参考；完全本地运行，不上传音频。" />
                    }
                  >
                    语音转写
                  </CardTitle>
                </CardHeader>
                <CardContent class="gap-4">
                  <SwitchRow
                    title="启用语音转写"
                    description="关闭后不生成字幕，也不向 AI 提供转写文本。"
                    checked={draft().enableWhisper}
                    label="启用语音转写"
                    onChange={(checked) => patch({ enableWhisper: checked })}
                  />
                  <View class="flex-row gap-4 items-start">
                    <View class="flex-1">
                      <Field>
                        <FieldLabel
                          tooltip={<HintTooltip text="显式选择 TinyASR 时不会回退到 Whisper。" />}
                        >
                          转写引擎
                        </FieldLabel>
                        <Select
                          items={ENGINE_OPTIONS}
                          value={draft().transcribeEngine}
                          onChange={({ value }) => patch({ transcribeEngine: value ?? "auto" })}
                          accessibilityLabel="转写引擎"
                        />
                      </Field>
                    </View>
                    <View class="flex-1">
                      <Field>
                        <FieldLabel
                          tooltip={<HintTooltip text="0 表示自动（当前为 2）；范围 0–16。" />}
                        >
                          转写并发数
                        </FieldLabel>
                        <NumberInput
                          value={draft().transcribeWorkers}
                          onChange={({ value }) => patch({ transcribeWorkers: value ?? 0 })}
                          min={0}
                          max={16}
                          accessibilityLabel="转写并发数"
                        />
                      </Field>
                    </View>
                  </View>
                </CardContent>
              </Card>

              <Card>
                <CardHeader>
                  <CardTitle
                    tooltip={
                      <HintTooltip text="模型文件来自 dkaraush/tinyasr 固定提交；每个模型包按所选语种加载，自动语种需要 tinylid。" />
                    }
                  >
                    TinyASR（默认，本地）
                  </CardTitle>
                  <CardAction>
                    <Popover
                      trigger={
                        <Button size="sm" variant="outline" icon="settings">
                          参数
                        </Button>
                      }
                      open={tinyPopoverOpen()}
                      onOpenChange={({ open }) => tinyPopoverOpen.set(open)}
                      align="end"
                      class="w-[440px]"
                    >
                      <View class="gap-4">
                        <PopoverHeader>
                          <PopoverTitle>TinyASR 参数</PopoverTitle>
                        </PopoverHeader>
                        <Field>
                          <FieldLabel
                            tooltip={<HintTooltip text="切换语言包会把 TinyASR 语种重置为自动识别。" />}
                          >
                            语言包
                          </FieldLabel>
                          <Select
                            items={packOptions()}
                            value={draft().tinyasrPack}
                            onChange={({ value }) => {
                              if (!value) return;
                              patch({ tinyasrPack: value, tinyasrLanguage: "auto" });
                            }}
                            searchable
                            accessibilityLabel="TinyASR 语言包"
                          />
                        </Field>
                        <Field>
                          <FieldLabel tooltip={<HintTooltip text={tinyLanguageHint()} />}>
                            识别语种
                          </FieldLabel>
                          <Select
                            items={tinyLanguageOptions()}
                            value={draft().tinyasrLanguage}
                            onChange={({ value }) => patch({ tinyasrLanguage: value ?? "auto" })}
                            accessibilityLabel="TinyASR 识别语种"
                          />
                        </Field>
                        <Field>
                          <FieldLabel
                            tooltip={<HintTooltip text="0 为自动（按 CPU，最多 8 线程）。" />}
                          >
                            TinyASR 线程数
                          </FieldLabel>
                          <NumberInput
                            value={draft().tinyasrThreads}
                            onChange={({ value }) => patch({ tinyasrThreads: value ?? 0 })}
                            min={0}
                            max={64}
                            accessibilityLabel="TinyASR 线程数"
                          />
                        </Field>
                        <View class="flex-row justify-end">
                          <Button size="sm" onPress={() => tinyPopoverOpen.set(false)}>
                            完成
                          </Button>
                        </View>
                      </View>
                    </Popover>
                  </CardAction>
                </CardHeader>
                <CardContent class="gap-4">
                  <Text class="text-sm text-muted-foreground">
                    {`语言包：${tinyPackTitle()} · 语种：${tinyLanguageLabel()} · 线程：${draft().tinyasrThreads > 0 ? draft().tinyasrThreads : "自动"}`}
                  </Text>
                  <If when={res()?.tinyasr}>
                    <Alert variant={res()?.tinyasr.ready ? "success" : "warning"} icon={res()?.tinyasr.ready ? "circle-check" : "triangle-alert"} role="none">
                      <AlertTitle>{res()?.tinyasr.ready ? "TinyASR 已就绪（已保存设置）" : "TinyASR 尚未就绪（已保存设置）"}</AlertTitle>
                      <AlertDescription>{res()?.tinyasr.message ?? ""}</AlertDescription>
                    </Alert>
                  </If>
                </CardContent>
              </Card>

              <Card>
                <CardHeader>
                  <CardTitle
                    tooltip={
                      <HintTooltip text="自动模式在 TinyASR 不可用或失败时尝试 whisper-cli；whisper-cli 失败时回退 openai-whisper。无需 API 密钥。" />
                    }
                  >
                    Whisper（可选回退）
                  </CardTitle>
                  <CardAction>
                    <Popover
                      trigger={
                        <Button size="sm" variant="outline" icon="settings">
                          参数与路径
                        </Button>
                      }
                      open={whisperPopoverOpen()}
                      onOpenChange={({ open }) => whisperPopoverOpen.set(open)}
                      align="end"
                      class="w-[440px]"
                    >
                      <View class="gap-4">
                        <PopoverHeader>
                          <PopoverTitle>Whisper 参数与路径</PopoverTitle>
                        </PopoverHeader>
                        <Field>
                          <FieldLabel tooltip={<HintTooltip text="留空自动查找 whisper-cli。" />}>
                            whisper-cli 路径（可选）
                          </FieldLabel>
                          <Input
                            value={draft().whisperEnginePath}
                            onChange={({ value }) => patch({ whisperEnginePath: value })}
                            placeholder="留空自动查找"
                            accessibilityLabel="whisper-cli 路径"
                          />
                        </Field>
                        <Field>
                          <FieldLabel
                            tooltip={
                              <HintTooltip text="留空使用数据目录 models/whisper 下的 ggml 模型。" />
                            }
                          >
                            Whisper 模型路径（可选）
                          </FieldLabel>
                          <Input
                            value={draft().whisperModelPath}
                            onChange={({ value }) => patch({ whisperModelPath: value })}
                            placeholder="留空使用数据目录 models/whisper 下的 ggml 模型"
                            accessibilityLabel="Whisper 模型路径"
                          />
                        </Field>
                        <Field>
                          <FieldLabel
                            tooltip={
                              <HintTooltip text="留空使用数据目录 models/whisper/silero 模型。" />
                            }
                          >
                            Whisper VAD 模型路径（可选）
                          </FieldLabel>
                          <Input
                            value={draft().whisperVadPath}
                            onChange={({ value }) => patch({ whisperVadPath: value })}
                            placeholder="留空使用数据目录 models/whisper/silero 模型"
                            accessibilityLabel="Whisper VAD 模型路径"
                          />
                        </Field>
                        <Field>
                          <FieldLabel
                            tooltip={
                              <HintTooltip text="每行/空格分隔；支持双引号与 ^ 分隔符；%VAD_MODEL% 会替换为 VAD 路径或自动丢弃。" />
                            }
                          >
                            whisper-cli 自定义参数
                          </FieldLabel>
                          <Textarea
                            value={draft().whisperArgs}
                            onChange={({ value }) => patch({ whisperArgs: value })}
                            accessibilityLabel="whisper-cli 自定义参数"
                          />
                        </Field>
                        <Field>
                          <FieldLabel
                            tooltip={<HintTooltip text="仅当开启 VAD 且找到 VAD 模型时追加。" />}
                          >
                            Whisper VAD 参数
                          </FieldLabel>
                          <Textarea
                            value={draft().whisperVadArgs}
                            onChange={({ value }) => patch({ whisperVadArgs: value })}
                            accessibilityLabel="Whisper VAD 参数"
                          />
                        </Field>
                        <View class="flex-row justify-end">
                          <Button size="sm" onPress={() => whisperPopoverOpen.set(false)}>
                            完成
                          </Button>
                        </View>
                      </View>
                    </Popover>
                  </CardAction>
                </CardHeader>
                <CardContent class="gap-4">
                  <View class="flex-row gap-4 items-start">
                    <View class="flex-1">
                      <Field>
                        <FieldLabel>Whisper 模型</FieldLabel>
                        <Select
                          items={whisperModelOptions()}
                          value={draft().whisperModel}
                          onChange={({ value }) => value && patch({ whisperModel: value })}
                          accessibilityLabel="Whisper 模型"
                        />
                      </Field>
                    </View>
                    <View class="flex-1">
                      <Field>
                        <FieldLabel>Whisper 语言</FieldLabel>
                        <Select
                          items={whisperLanguageOptions()}
                          value={draft().whisperLanguage}
                          onChange={({ value }) => value && patch({ whisperLanguage: value })}
                          searchable
                          accessibilityLabel="Whisper 语言"
                        />
                      </Field>
                    </View>
                  </View>
                  <SwitchRow
                    title="Whisper 启用 Silero VAD"
                    description="检测到 VAD 模型时跳过静音片段，减少无效转写。"
                    checked={draft().whisperVad}
                    label="Whisper 启用 Silero VAD"
                    onChange={(checked) => patch({ whisperVad: checked })}
                  />
                  <SwitchRow
                    title="Whisper 使用 GPU"
                    description="CUDA 构建默认使用设备 0；关闭或没有 CUDA 时勾选“使用 GPU”可能导致失败，建议关闭。"
                    checked={draft().whisperGpu}
                    label="Whisper 使用 GPU"
                    onChange={(checked) => patch({ whisperGpu: checked })}
                  />
                </CardContent>
              </Card>

              <Card>
                <CardHeader>
                  <CardTitle
                    tooltip={
                      <HintTooltip text="留空时自动在数据目录、程序目录与 PATH 中查找 ffmpeg 与 ffprobe。" />
                    }
                  >
                    FFmpeg 路径（可选）
                  </CardTitle>
                </CardHeader>
                <CardContent class="gap-4">
                  <View class="flex-row gap-4">
                    <View class="flex-1">
                      <Field>
                        <FieldLabel>ffmpeg 路径</FieldLabel>
                        <Input
                          value={draft().ffmpegPath}
                          onChange={({ value }) => patch({ ffmpegPath: value })}
                          placeholder={"例如 C:\\tools\\ffmpeg\\bin\\ffmpeg.exe"}
                          accessibilityLabel="ffmpeg 路径"
                        />
                      </Field>
                    </View>
                    <View class="flex-1">
                      <Field>
                        <FieldLabel>ffprobe 路径</FieldLabel>
                        <Input
                          value={draft().ffprobePath}
                          onChange={({ value }) => patch({ ffprobePath: value })}
                          placeholder={"例如 C:\\tools\\ffmpeg\\bin\\ffprobe.exe"}
                          accessibilityLabel="ffprobe 路径"
                        />
                      </Field>
                    </View>
                  </View>
                </CardContent>
              </Card>
            </View>
          </ScrollArea>
        </View>
      </If>

      <If when={section() === "resources"}>
        <View class="flex-1">
          <ScrollArea class="flex-1">
            <View class="gap-4 pb-6 pr-2">
              <Alert variant="info" icon="info" role="none">
                <AlertTitle>状态按已保存的设置显示</AlertTitle>
                <AlertDescription>
                  下载按钮使用当前表单选择的 TinyASR 语言包与 Whisper 模型；下载完成后请保存设置并刷新状态。
                </AlertDescription>
              </Alert>

              <Card>
                <CardHeader>
                  <CardTitle
                    tooltip={
                      <HintTooltip text="语言包与 VAD 必需；自动语种识别还需 tinylid。文件安装到数据目录 models/tinyasr。" />
                    }
                  >
                    TinyASR 模型
                  </CardTitle>
                  <CardAction>
                    <Button size="sm" variant="outline" icon="download" onPress={() => void refreshResources()}>
                      刷新状态
                    </Button>
                  </CardAction>
                </CardHeader>
                <CardContent class="gap-3">
                  <If when={res()?.tinyasr}>
                    <Alert variant={res()?.tinyasr.ready ? "success" : "warning"} icon={res()?.tinyasr.ready ? "circle-check" : "triangle-alert"} role="none">
                      <AlertTitle>{res()?.tinyasr.ready ? "TinyASR 可用" : "TinyASR 未就绪"}</AlertTitle>
                      <AlertDescription>{res()?.tinyasr.message ?? ""}</AlertDescription>
                    </Alert>
                  </If>
                  <View class="flex-row gap-2 flex-wrap">
                    <Badge variant={res()?.tinyasr.packReady ? "success" : "secondary"}>
                      语言包 {res()?.tinyasr.pack ?? saved().tinyasrPack}：{res()?.tinyasr.packReady ? "就绪" : "缺失"}
                    </Badge>
                    <Badge variant={res()?.tinyasr.vadReady ? "success" : "secondary"}>
                      Silero VAD：{res()?.tinyasr.vadReady ? "就绪" : "缺失"}
                    </Badge>
                    <Badge variant={res()?.tinyasr.lidReady ? "success" : "secondary"}>
                      tinylid：{res()?.tinyasr.lidReady ? "就绪" : "缺失"}
                    </Badge>
                  </View>
                  <DownloadRow
                    kind="tinyasr-pack"
                    title="下载 TinyASR 语言包"
                    description="从 GitHub raw 按固定提交下载并解压到 models/tinyasr；约 30–40 MB。"
                    pack={() => draft().tinyasrPack}
                  />
                  <DownloadRow
                    kind="tinyasr-vad"
                    title="下载 TinyASR Silero VAD"
                    description="必需模型 silero_vad.onnx（约 1.9 MB），用于语音活动检测。"
                  />
                  <DownloadRow
                    kind="tinyasr-lid"
                    title="下载 TinyASR tinylid"
                    description="多语种包自动识别语种时使用（约 3.9 MB）；显式指定语种时不需要。"
                  />
                </CardContent>
              </Card>

              <Card>
                <CardHeader>
                  <CardTitle
                    tooltip={
                      <HintTooltip text="仅在需要 Whisper 回退时下载；已安装 whisper-cli 或 openai-whisper 可跳过。" />
                    }
                  >
                    Whisper 资源（可选）
                  </CardTitle>
                </CardHeader>
                <CardContent class="gap-3">
                  <If when={res()?.whisper}>
                    <Alert variant={res()?.whisper.ready ? "success" : "info"} icon={res()?.whisper.ready ? "circle-check" : "info"} role="none">
                      <AlertTitle>{res()?.whisper.ready ? "Whisper CLI 可用" : "Whisper CLI 未就绪"}</AlertTitle>
                      <AlertDescription>{res()?.whisper.message ?? ""}</AlertDescription>
                    </Alert>
                  </If>
                  <DownloadRow
                    kind="whisper-engine"
                    title="下载 Whisper 引擎"
                    description="Windows CUDA 12.4 构建 whisper-bin（约 700 MB）；自动解压并查找 whisper-cli.exe。"
                  />
                  <DownloadRow
                    kind="whisper-model"
                    title="下载 Whisper 模型"
                    description="从 ModelScope、hf-mirror 或 HuggingFace 下载 ggml 模型到 models/whisper。"
                    model={() => draft().whisperModel}
                  />
                  <DownloadRow
                    kind="whisper-vad"
                    title="下载 Whisper Silero VAD"
                    description="ggml-silero-v5.1.2（约 0.9 MB），用于跳过静音片段。"
                  />
                </CardContent>
              </Card>

              <Card>
                <CardHeader>
                  <CardTitle
                    tooltip={<HintTooltip text="FFmpeg 不随应用下载；请自行安装并确保可执行文件可运行。" />}
                  >
                    FFmpeg 与数据目录
                  </CardTitle>
                </CardHeader>
                <CardContent class="gap-3">
                  <If when={res()?.dependencies}>
                    <Alert variant={res()?.dependencies.ready ? "success" : "warning"} icon={res()?.dependencies.ready ? "circle-check" : "triangle-alert"} role="none">
                      <AlertTitle>{res()?.dependencies.ready ? "FFmpeg 可用" : "FFmpeg 未就绪"}</AlertTitle>
                      <AlertDescription>
                        ffmpeg：{res()?.dependencies.ffmpeg ?? "未找到"}；ffprobe：{res()?.dependencies.ffprobe ?? "未找到"}
                      </AlertDescription>
                    </Alert>
                  </If>
                  <DescriptionList columns={1} size="sm">
                    <DescriptionItem>
                      <DescriptionTerm>数据目录</DescriptionTerm>
                      <DescriptionDetails>{res()?.paths.appDir ?? "—"}</DescriptionDetails>
                    </DescriptionItem>
                    <DescriptionItem>
                      <DescriptionTerm>配置文件</DescriptionTerm>
                      <DescriptionDetails>{getConfigPath() || "—"}</DescriptionDetails>
                    </DescriptionItem>
                    <DescriptionItem>
                      <DescriptionTerm>TinyASR 模型目录</DescriptionTerm>
                      <DescriptionDetails>{res()?.tinyasr.dir ?? "—"}</DescriptionDetails>
                    </DescriptionItem>
                  </DescriptionList>
                </CardContent>
              </Card>
            </View>
          </ScrollArea>
        </View>
      </If>

      <ConfirmDialog
        open={resetOpen()}
        title="恢复默认设置？"
        description="将清空 API 密钥、自定义提示词预设与所有自定义路径，并重置转写、命名与并发参数。此操作会覆盖当前配置文件。"
        confirmLabel="恢复默认"
        destructive
        onOpenChange={(open) => resetOpen.set(open)}
        onConfirm={() => void doReset()}
      />
    </View>
  );
}
