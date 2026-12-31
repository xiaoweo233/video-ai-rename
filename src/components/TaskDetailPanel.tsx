// Inline detail sidebar for the selected queue item, composed from official nsh-ui parts.

import { Clipboard, computed, Image, signal, Text, View } from "nsh";
import { revealPath } from "nsh/desktop";
import {
  Alert,
  AlertDescription,
  Badge,
  Button,
  DescriptionDetails,
  DescriptionItem,
  DescriptionList,
  DescriptionTerm,
  Empty,
  EmptyContent,
  EmptyDescription,
  EmptyHeader,
  EmptyMedia,
  EmptyTitle,
  Field,
  FieldLabel,
  Icon,
  Input,
  ScrollArea,
  Textarea,
  toast,
} from "nsh-ui";
import { getItem, getPreviewOnly } from "../store";
import { HintTooltip } from "./HintTooltip";
import {
  approveItem,
  cancelItem,
  editSuggestion,
  ignoreItem,
  removeItem,
  reprocessItem,
  requeueItem,
  retryItem,
  runItem,
  undoItem,
} from "../lib/pipeline";
import { formatBytes, formatDateTime, formatDuration, isBusyStatus, statusInfo } from "../lib/format";

function DetailHeader(props: { subtitle?: string; onCollapse: () => void }) {
  return (
    <View class="flex-row items-center justify-between gap-2 border-b border-border px-4 py-3 shrink-0">
      <View class="flex-1 gap-0.5">
        <Text class="font-semibold text-foreground">任务详情</Text>
        <If when={props.subtitle}>
          <Text class="text-xs text-muted-foreground">{props.subtitle}</Text>
        </If>
      </View>
      <Button
        size="sm"
        variant="ghost"
        icon="chevron-right"
        iconOnly
        accessibilityLabel="折叠详情栏"
        onPress={props.onCollapse}
      />
    </View>
  );
}

/** Shown when the detail sidebar is expanded but no queue item is selected. */
export function TaskDetailPlaceholder(props: { onCollapse: () => void }) {
  return (
    <View class="flex-1 min-h-0 flex-col bg-card border border-border rounded-xl overflow-hidden">
      <DetailHeader onCollapse={props.onCollapse} />
      <Empty class="flex-1">
        <EmptyHeader>
          <EmptyMedia>
            <Icon name="file" size="lg" />
          </EmptyMedia>
          <EmptyTitle>未选择任务</EmptyTitle>
          <EmptyDescription>点击队列条目的「详情」，在这里查看媒体信息与命名建议。</EmptyDescription>
        </EmptyHeader>
        <EmptyContent />
      </Empty>
    </View>
  );
}

export function TaskDetailPanel(props: { id: string; onCollapse: () => void; onRemoved?: () => void }) {
  const initial = getItem(props.id);
  const titleDraft = signal(initial?.suggestion?.title ?? "");
  const plotDraft = signal(initial?.suggestion?.plot ?? "");
  const tagsDraft = signal((initial?.suggestion?.tags ?? []).join("，"));
  const saving = signal(false);
  const approving = signal(false);
  const item = () => getItem(props.id);
  const editable = computed(
    () => item()?.status === "pendingApproval" && !!item()?.suggestion && !item()?.preview,
  );

  const save = async () => {
    saving.set(true);
    try {
      await editSuggestion(props.id, titleDraft(), plotDraft(), tagsDraft());
    } finally {
      saving.set(false);
    }
  };
  const approve = async () => {
    approving.set(true);
    try {
      await approveItem(props.id);
    } finally {
      approving.set(false);
    }
  };
  const copyPath = async () => {
    const path = item()?.path ?? "";
    try {
      const result = await Clipboard.writeText(path);
      if (result === "failed") throw new Error("系统剪贴板拒绝了写入");
      toast("已复制路径", { description: path, kind: "success" });
    } catch (error) {
      toast("复制失败", { description: error instanceof Error ? error.message : String(error), kind: "error" });
    }
  };
  const openLocation = async (path: string) => {
    try {
      await revealPath(path);
    } catch (error) {
      toast("无法打开文件位置", {
        description: error instanceof Error ? error.message : String(error),
        kind: "error",
      });
    }
  };

  return (
    <View class="flex-1 min-h-0 flex-col bg-card border border-border rounded-xl overflow-hidden">
      <DetailHeader subtitle={item()?.fileName ?? ""} onCollapse={props.onCollapse} />
      <If when={item()}>
        <View class="flex-row items-center justify-end gap-2 flex-wrap border-b border-border px-4 py-2 shrink-0">
          <If when={isBusyStatus(item()?.status ?? "queued")}>
            <Button
              size="sm"
              variant="outline"
              icon="x"
              onPress={() => void cancelItem(props.id)}
            >
              取消处理
            </Button>
          </If>
          <If when={item()?.status === "queued"}>
            <Button size="sm" icon="activity" onPress={() => void runItem(props.id)}>
              开始处理
            </Button>
          </If>
          <If when={editable()}>
            <Button size="sm" variant="outline" loading={saving()} onPress={() => void save()}>
              保存修改
            </Button>
            <Button
              size="sm"
              icon="check"
              loading={approving()}
              accessibilityLabel="详情通过并更名"
              onPress={() => void approve()}
            >
              通过并更名
            </Button>
            <Button size="sm" variant="ghost" onPress={() => ignoreItem(props.id)}>
              忽略
            </Button>
          </If>
          <If when={item()?.status === "pendingApproval" && item()?.preview}>
            <Button
              size="sm"
              icon="activity"
              disabled={getPreviewOnly()}
              onPress={() => void reprocessItem(props.id)}
            >
              重新处理
            </Button>
            <Button size="sm" variant="ghost" onPress={() => ignoreItem(props.id)}>
              忽略
            </Button>
          </If>
          <If when={item()?.status === "failed" || item()?.status === "cancelled"}>
            <Button size="sm" icon="activity" onPress={() => void retryItem(props.id)}>
              重试
            </Button>
          </If>
          <If when={item()?.status === "ignored"}>
            <Button size="sm" variant="outline" onPress={() => requeueItem(props.id)}>
              重新排队
            </Button>
          </If>
          <If when={item()?.status === "renamed"}>
            <Button size="sm" variant="outline" icon="trash-2" onPress={() => void undoItem(props.id)}>
              撤销更名
            </Button>
            <If when={item()?.outputPath}>
              <Button
                size="sm"
                variant="ghost"
                icon="folder"
                onPress={() => void openLocation(item()?.outputPath ?? "")}
              >
                打开位置
              </Button>
            </If>
          </If>
          <If when={item() && !isBusyStatus(item()!.status)}>
            <Button
              size="sm"
              variant="ghost"
              icon="trash-2"
              iconOnly
              accessibilityLabel={`移除 ${item()?.fileName ?? ""}`}
              onPress={() => {
                if (removeItem(props.id)) props.onRemoved?.();
              }}
            />
          </If>
        </View>
      </If>
      <If
        when={item()}
        else={
          <Empty class="flex-1">
            <EmptyHeader>
              <EmptyMedia>
                <Icon name="file" size="lg" />
              </EmptyMedia>
              <EmptyTitle>任务已不在队列</EmptyTitle>
              <EmptyDescription>该条目可能已被移除或清空，请从队列中选择其他任务。</EmptyDescription>
            </EmptyHeader>
            <EmptyContent />
          </Empty>
        }
      >
        <ScrollArea class="flex-1 min-h-0">
          <View class="gap-4 p-4">
            <If when={item()?.thumbnail}>              <View class="w-full h-40 rounded-md border border-border bg-muted items-center justify-center overflow-hidden">
                <Image src={item()?.thumbnail ?? ""} class="w-full h-40 object-contain" />
              </View>
            </If>
            <View class="gap-2">
              <View class="flex-row items-center gap-2 flex-wrap">
                <Text class="font-medium text-foreground">{item()?.fileName ?? ""}</Text>
                <Badge variant={item() ? statusInfo(item()!.status).tone : "secondary"}>
                  {item() ? statusInfo(item()!.status).label : "—"}
                </Badge>
                <If when={item()?.preview}>
                  <Badge variant="outline">仅预览（不落盘）</Badge>
                </If>
              </View>
              <View class="flex-row items-start gap-2">
                <Text class="flex-1 text-xs text-muted-foreground">路径：{item()?.path ?? ""}</Text>
                <Button size="xs" variant="ghost" icon="copy" iconOnly accessibilityLabel="复制路径" onPress={() => void copyPath()} />
              </View>
              <DescriptionList columns={1} size="sm">
                <DescriptionItem>
                  <DescriptionTerm>时长</DescriptionTerm>
                  <DescriptionDetails>{formatDuration(item()?.duration ?? 0)}</DescriptionDetails>
                </DescriptionItem>
                <DescriptionItem>
                  <DescriptionTerm>体积</DescriptionTerm>
                  <DescriptionDetails>{formatBytes(item()?.sizeBytes ?? 0)}</DescriptionDetails>
                </DescriptionItem>
                <DescriptionItem>
                  <DescriptionTerm>创建时间</DescriptionTerm>
                  <DescriptionDetails>{formatDateTime(item()?.creationTime ?? "")}</DescriptionDetails>
                </DescriptionItem>
                <DescriptionItem>
                  <DescriptionTerm>转写引擎</DescriptionTerm>
                  <DescriptionDetails>{item()?.transcribeEngine ?? "未转写"}</DescriptionDetails>
                </DescriptionItem>
                <DescriptionItem>
                  <DescriptionTerm>转写语种</DescriptionTerm>
                  <DescriptionDetails>{item()?.transcribeLanguage ?? "—"}</DescriptionDetails>
                </DescriptionItem>
                <DescriptionItem>
                  <DescriptionTerm>分辨率</DescriptionTerm>
                  <DescriptionDetails>
                    {item()?.media ? `${item()!.media!.width}×${item()!.media!.height}（${item()!.media!.aspect}）` : "—"}
                  </DescriptionDetails>
                </DescriptionItem>
                <DescriptionItem>
                  <DescriptionTerm>视频编码</DescriptionTerm>
                  <DescriptionDetails>
                    {item()?.media ? `${item()!.media!.videoCodec} / ${item()!.media!.framerate} fps` : "—"}
                  </DescriptionDetails>
                </DescriptionItem>
                <DescriptionItem>
                  <DescriptionTerm>音频</DescriptionTerm>
                  <DescriptionDetails>
                    {item()?.media
                      ? `${item()!.media!.audioCodec || "—"} / ${item()!.media!.audioChannels} 声道 / ${item()!.media!.sampleRate || "—"} Hz`
                      : "—"}
                  </DescriptionDetails>
                </DescriptionItem>
              </DescriptionList>
              <If when={item()?.outputPath}>
                <Text class="text-sm text-foreground">已更名到：{item()?.outputPath}</Text>
              </If>
              <If when={item()?.error}>
                <Alert variant="destructive" icon="octagon-x" role="none">
                  <AlertDescription>{item()?.error ?? ""}</AlertDescription>
                </Alert>
              </If>
              <If when={item()?.warning}>
                <Alert variant="warning" icon="triangle-alert" role="none">
                  <AlertDescription>{item()?.warning ?? ""}</AlertDescription>
                </Alert>
              </If>
              <If when={item()?.preview && item()?.status === "pendingApproval"}>
                <Alert variant="info" icon="info" role="none">
                  <AlertDescription>
                    仅预览结果不会写入磁盘。关闭三点菜单中的「仅预览（不落盘）」后，在列表点击「重新处理」即可编辑并提交。
                  </AlertDescription>
                </Alert>
              </If>
            </View>
            <If
              when={item()?.suggestion}
              else={
                <Alert variant="info" icon="info" role="none">
                  <AlertDescription>该条目还没有命名建议。请先在任务列表中开始处理。</AlertDescription>
                </Alert>
              }
            >
              <View class="gap-3">
                <Field>
                  <FieldLabel
                    tooltip={
                      <HintTooltip text="保存时按文件名规则清理非法字符；留空会被拒绝。" />
                    }
                  >
                    建议标题
                  </FieldLabel>
                  <Input
                    value={titleDraft()}
                    onChange={({ value }) => titleDraft.set(value)}
                    disabled={!editable()}
                    accessibilityLabel="建议标题"
                    placeholder="用于生成文件名的标题"
                  />
                </Field>
                <Field>
                  <FieldLabel>简介</FieldLabel>
                  <Textarea
                    value={plotDraft()}
                    onChange={({ value }) => plotDraft.set(value)}
                    disabled={!editable()}
                    accessibilityLabel="建议简介"
                    placeholder="视频内容简介"
                  />
                </Field>
                <Field>
                  <FieldLabel
                    tooltip={
                      <HintTooltip text="用逗号分隔；重复标签会被去除，最多保留 20 个。" />
                    }
                  >
                    标签
                  </FieldLabel>
                  <Input
                    value={tagsDraft()}
                    onChange={({ value }) => tagsDraft.set(value)}
                    disabled={!editable()}
                    accessibilityLabel="建议标签"
                    placeholder="用逗号分隔，最多 20 个"
                  />
                </Field>
                <Text class="text-sm text-muted-foreground">
                  当前建议文件名：{item()?.suggestion?.proposedName ?? "—"}
                </Text>
              </View>
            </If>
          </View>
        </ScrollArea>
      </If>
    </View>
  );
}
