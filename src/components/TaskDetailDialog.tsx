// Video detail and naming-suggestion editor, composed from official Dialog/Field/DescriptionList parts.

import { Clipboard, computed, Image, signal, Text, View } from "nsh";
import {
  Alert,
  AlertDescription,
  Badge,
  Button,
  DescriptionDetails,
  DescriptionItem,
  DescriptionList,
  DescriptionTerm,
  Dialog,
  DialogClose,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
  Field,
  FieldDescription,
  FieldLabel,
  Input,
  ScrollArea,
  Textarea,
  toast,
} from "nsh-ui";
import { getItem } from "../store";
import { approveItem, editSuggestion } from "../lib/pipeline";
import { formatBytes, formatDateTime, formatDuration, statusInfo } from "../lib/format";

export function TaskDetailDialog(props: { id: string; onClose: () => void }) {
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
      const ok = await approveItem(props.id);
      if (ok) props.onClose();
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

  return (
    <Dialog
      open={true}
      onOpenChange={({ open }) => {
        if (!open) props.onClose();
      }}
    >
      <DialogContent class="max-w-[680px] w-full">
        <DialogHeader>
          <DialogTitle>视频详情与命名建议</DialogTitle>
          <DialogDescription>{item()?.fileName ?? ""}</DialogDescription>
        </DialogHeader>
        <ScrollArea class="max-h-[26rem]">
          <View class="gap-4 pr-2">
            <If when={item()?.thumbnail}>
              <View class="w-full h-56 rounded-md border border-border bg-muted items-center justify-center overflow-hidden">
                <Image src={item()?.thumbnail ?? ""} class="w-full h-56 object-contain" />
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
              <View class="flex-row items-center gap-2">
                <Text class="flex-1 text-sm text-muted-foreground">路径：{item()?.path ?? ""}</Text>
                <Button size="xs" variant="ghost" icon="copy" onPress={() => void copyPath()}>
                  复制路径
                </Button>
              </View>
              <DescriptionList columns={2} size="sm">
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
                    仅预览结果不会写入磁盘。关闭任务页的「仅预览」开关后，在列表点击「重新处理」即可编辑并提交。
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
                  <FieldLabel>建议标题</FieldLabel>
                  <Input
                    value={titleDraft()}
                    onChange={({ value }) => titleDraft.set(value)}
                    disabled={!editable()}
                    accessibilityLabel="建议标题"
                    placeholder="用于生成文件名的标题"
                  />
                  <FieldDescription>保存时按文件名规则清理非法字符；留空会被拒绝。</FieldDescription>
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
                  <FieldLabel>标签</FieldLabel>
                  <Input
                    value={tagsDraft()}
                    onChange={({ value }) => tagsDraft.set(value)}
                    disabled={!editable()}
                    accessibilityLabel="建议标签"
                    placeholder="用逗号分隔，最多 20 个"
                  />
                  <FieldDescription>用逗号分隔；重复标签会被去除，最多保留 20 个。</FieldDescription>
                </Field>
                <Text class="text-sm text-muted-foreground">
                  当前建议文件名：{item()?.suggestion?.proposedName ?? "—"}
                </Text>
              </View>
            </If>
          </View>
        </ScrollArea>
        <DialogFooter>
          <DialogClose>关闭</DialogClose>
          <If when={editable()}>
            <Button variant="outline" loading={saving()} onPress={() => void save()}>
              保存修改
            </Button>
            <Button icon="check" loading={approving()} onPress={() => void approve()}>
              通过并更名
            </Button>
          </If>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
