// Tasks page: queue list, import actions, batch controls and per-item actions.

import { computed, List, signal, Text, View, Image } from "nsh";
import { revealPath } from "nsh/desktop";
import {
  Alert,
  AlertAction,
  AlertDescription,
  AlertTitle,
  Badge,
  Button,
  Card,
  DropdownMenu,
  DropdownMenuCheckboxItem,
  Empty,
  EmptyContent,
  EmptyDescription,
  EmptyHeader,
  EmptyMedia,
  EmptyTitle,
  Icon,
  Input,
  Progress,
  ResizablePanel,
  ResizablePanelGroup,
  toast,
} from "nsh-ui";
import { PageHeader } from "../components/PageHeader";
import { ConfirmDialog } from "../components/ConfirmDialog";
import { TaskDetailPanel, TaskDetailPlaceholder } from "../components/TaskDetailPanel";
import {
  getBatchRunning,
  getBoot,
  getPreviewOnly,
  getQueue,
  getResources,
  getSettings,
  setPage,
  setPreviewOnly,
} from "../store";
import {
  addFilesFromDialog,
  addFolderFromDialog,
  addPaths,
  approveBatch,
  approveItem,
  cancelAll,
  cancelItem,
  clearQueue,
  ignoreItem,
  removeItem,
  reprocessItem,
  requeueItem,
  retryItem,
  runItem,
  startBatch,
  undoItem,
} from "../lib/pipeline";
import {
  formatBytes,
  formatDateTime,
  formatDuration,
  isBusyStatus,
  queueSummary,
  statusInfo,
} from "../lib/format";

export function Tasks() {
  const selectedId = signal<string | null>(null);
  const confirmClearOpen = signal(false);
  const manualPath = signal("");
  const detailCollapsed = signal(false);
  const detailWidth = signal(330);
  const detailRailWidth = 44;
  const busyNow = computed(() => getBatchRunning() || getQueue().some((item) => isBusyStatus(item.status)));
  const queuedCount = computed(() => getQueue().filter((item) => item.status === "queued").length);
  const pendingCount = computed(
    () => getQueue().filter((item) => item.status === "pendingApproval" && !item.preview).length,
  );
  const activeCount = computed(() => getQueue().filter((item) => isBusyStatus(item.status)).length);
  const settings = () => getSettings();
  const resources = () => getResources();
  const tiny = () => resources()?.tinyasr;
  const whisper = () => resources()?.whisper;
  const showNoEngine = computed(() => {
    const res = resources();
    if (!res || !settings().enableWhisper) return false;
    return !res.tinyasr.ready && !res.whisper.ready;
  });
  const showTinyMissing = computed(() => {
    const res = resources();
    return (
      !!res &&
      settings().enableWhisper &&
      settings().transcribeEngine === "tinyasr" &&
      !res.tinyasr.ready
    );
  });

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

  const confirmClear = () => {
    const cleared = clearQueue();
    if (cleared) selectedId.set(null);
    confirmClearOpen.set(false);
  };

  const addManualPath = async () => {
    const value = manualPath().trim();
    if (!value) return;
    manualPath.set("");
    await addPaths(value.split(/\r?\n/));
  };

  return (
    <View class="flex-1 gap-4 p-6">
      <PageHeader
        title="任务队列"
        description={`${queueSummary(getQueue())}${getPreviewOnly() ? " · 仅预览（不落盘）" : ""}`}
      >
        <Button size="sm" icon="plus" onPress={() => void addFilesFromDialog()}>
          添加视频
        </Button>
        <Button size="sm" variant="outline" icon="folder" onPress={() => void addFolderFromDialog()}>
          添加文件夹
        </Button>
        <Button
          size="sm"
          icon="activity"
          variant="secondary"
          loading={getBatchRunning()}
          disabled={getBatchRunning() || queuedCount() === 0}
          onPress={() => void startBatch()}
        >
          开始全部
        </Button>
        <Button
          variant="outline"
          size="sm"
          icon="check"
          disabled={pendingCount() === 0}
          onPress={() => void approveBatch()}
        >
          {`批量通过（${pendingCount()}）`}
        </Button>
        <Button
          variant="outline"
          size="sm"
          icon="x"
          disabled={!busyNow() && queuedCount() === 0}
          onPress={() => void cancelAll()}
        >
          取消全部
        </Button>
        <Button
          variant="outline"
          size="sm"
          icon="trash-2"
          disabled={busyNow() || getQueue().length === 0}
          onPress={() => confirmClearOpen.set(true)}
        >
          清空队列
        </Button>
        <DropdownMenu
          trigger={
            <Button
              size="sm"
              variant={getPreviewOnly() ? "secondary" : "outline"}
              icon="ellipsis"
              iconOnly
              accessibilityLabel="更多队列操作"
            />
          }
        >
          <DropdownMenuCheckboxItem
            checked={getPreviewOnly()}
            onChange={({ checked }) => setPreviewOnly(checked)}
            description="仅展示分析结果，不写入磁盘；关闭后可重新处理并提交"
          >
            仅预览（不落盘）
          </DropdownMenuCheckboxItem>
        </DropdownMenu>
      </PageHeader>

      <If when={getBoot().error}>
        <Alert variant="destructive" icon="octagon-x">
          <AlertTitle>配置文件无法读取</AlertTitle>
          <AlertDescription>
            {getBoot().error} 原文件未被覆盖，可前往设置页检查或恢复默认设置。
          </AlertDescription>
          <AlertAction>
            <Button size="sm" variant="outline" onPress={() => setPage("settings")}>
              前往设置
            </Button>
          </AlertAction>
        </Alert>
      </If>

      <If when={resources() !== null && !resources()!.dependencies.ready}>
        <Alert variant="warning" icon="triangle-alert">
          <AlertTitle>FFmpeg 未就绪</AlertTitle>
          <AlertDescription>
            未找到 {resources()!.dependencies.ffmpeg ? "ffprobe" : "ffmpeg / ffprobe"}。请安装 FFmpeg 或在设置页填写可执行文件路径；缺少它无法读取视频信息与抽取关键帧。
          </AlertDescription>
          <AlertAction>
            <Button size="sm" variant="outline" onPress={() => setPage("settings")}>
              前往设置
            </Button>
          </AlertAction>
        </Alert>
      </If>

      <If when={showTinyMissing()}>
        <Alert variant="warning" icon="triangle-alert">
          <AlertTitle>TinyASR 模型未就绪</AlertTitle>
          <AlertDescription>
            {tiny()?.message ?? "请先在设置页下载 TinyASR 语言包与 Silero VAD 模型。"}
          </AlertDescription>
          <AlertAction>
            <Button size="sm" variant="outline" onPress={() => setPage("settings")}>
              前往设置
            </Button>
          </AlertAction>
        </Alert>
      </If>

      <If when={showNoEngine()}>
        <Alert variant="warning" icon="triangle-alert">
          <AlertTitle>转写引擎尚未就绪</AlertTitle>
          <AlertDescription>
            自动模式会依次尝试 TinyASR、Whisper CLI 与 openai-whisper。当前 TinyASR 与 Whisper 均未就绪，建议前往设置页下载模型，或安装 openai-whisper。
          </AlertDescription>
          <AlertAction>
            <Button size="sm" variant="outline" onPress={() => setPage("settings")}>
              前往设置
            </Button>
          </AlertAction>
        </Alert>
      </If>

      <ResizablePanelGroup
        axis="horizontal"
        class="flex-1"
        disabled={detailCollapsed()}
        handleAccessibilityLabel="调整详情栏宽度"
      >
        <ResizablePanel minSize={280}>
          <View class="flex-1 min-h-0 pr-3">
            <If
              when={getQueue().length === 0}
              else={
                <Card class="flex-1">
                  <List
                    each={getQueue()}
                    keyExtractor={(item) => item.id}
                    estimatedItemSize={188}
                    class="flex-1"
                  >
              {(item) => (
                <View class="border-b border-border p-4">
                  <View class="flex-row gap-3">
                    <View class="w-24 h-16 rounded-md border border-border bg-muted items-center justify-center overflow-hidden">
                      <If when={item().thumbnail} else={<Icon name="file" size="lg" class="text-muted-foreground" />}>
                        {() => <Image src={item().thumbnail ?? ""} class="w-full h-full object-cover" />}
                      </If>
                    </View>
                    <View class="flex-1 gap-2">
                      <View class="flex-row items-center gap-2 flex-wrap">
                        <Text class="font-medium text-foreground">{item().fileName}</Text>
                        <Badge variant={statusInfo(item().status).tone}>{statusInfo(item().status).label}</Badge>
                        <If when={item().preview}>
                          <Badge variant="outline">仅预览</Badge>
                        </If>
                        <If when={item().status === "renamed"}>
                          <Badge variant="success">已落盘</Badge>
                        </If>
                      </View>

                      <View class="flex-row items-center gap-3 flex-wrap">
                        <Text class="text-sm text-muted-foreground">{item().stage}</Text>
                        <Text class="text-sm text-muted-foreground">时长 {formatDuration(item().duration)}</Text>
                        <Text class="text-sm text-muted-foreground">体积 {formatBytes(item().sizeBytes)}</Text>
                        <If when={item().creationTime}>
                          <Text class="text-sm text-muted-foreground">{formatDateTime(item().creationTime)}</Text>
                        </If>
                      </View>

                      <If when={isBusyStatus(item().status)}>
                        <View class="gap-1">
                          <Progress value={item().progress} accessibilityLabel={`处理进度 ${item().fileName}`} />
                          <Text class="text-xs text-muted-foreground">{item().progress}%</Text>
                        </View>
                      </If>

                      <If when={item().error}>
                        <Alert variant="destructive" icon="octagon-x" role="none">
                          <AlertDescription>{item().error}</AlertDescription>
                        </Alert>
                      </If>
                      <If when={item().warning}>
                        <Alert variant="warning" icon="triangle-alert" role="none">
                          <AlertDescription>{item().warning}</AlertDescription>
                        </Alert>
                      </If>

                      <If when={item().suggestion}>
                        {(suggestion) => (
                          <View class="gap-1">
                            <Text class="text-sm text-foreground">建议标题：{suggestion().title}</Text>
                            <Text class="text-sm text-muted-foreground">新文件名：{suggestion().proposedName}</Text>
                            <If when={suggestion().plot}>
                              <Text class="text-sm text-muted-foreground">{suggestion().plot}</Text>
                            </If>
                            <If when={suggestion().tags.length > 0}>
                              <View class="flex-row flex-wrap gap-1 pt-1">
                                <Each of={suggestion().tags} key={(tag) => tag}>
                                  {(tag) => <Badge variant="secondary">{tag()}</Badge>}
                                </Each>
                              </View>
                            </If>
                          </View>
                        )}
                      </If>

                      <If when={item().outputPath}>
                        <Text class="text-sm text-foreground">输出文件：{item().outputPath}</Text>
                      </If>
                      <If when={item().status === "pendingApproval" && item().preview}>
                        <Text class="text-sm text-muted-foreground">
                          仅预览不会写入磁盘；关闭「仅预览」后点击「重新处理」即可编辑并提交。
                        </Text>
                      </If>

                      <View class="flex-row items-center gap-2 flex-wrap pt-1">
                        <If when={isBusyStatus(item().status)}>
                          <Button
                            size="sm"
                            variant="outline"
                            icon="x"
                            onPress={() => void cancelItem(item().id)}
                          >
                            取消处理
                          </Button>
                        </If>
                        <If when={item().status === "queued"}>
                          <Button size="sm" icon="activity" onPress={() => void runItem(item().id)}>
                            开始处理
                          </Button>
                        </If>
                        <If when={item().status === "pendingApproval" && !item().preview}>
                          <Button size="sm" icon="check" onPress={() => void approveItem(item().id)}>
                            通过并更名
                          </Button>
                          <Button size="sm" variant="ghost" onPress={() => ignoreItem(item().id)}>
                            忽略
                          </Button>
                        </If>
                        <If when={item().status === "pendingApproval" && item().preview}>
                          <Button
                            size="sm"
                            icon="activity"
                            disabled={getPreviewOnly()}
                            onPress={() => void reprocessItem(item().id)}
                          >
                            重新处理
                          </Button>
                          <Button size="sm" variant="ghost" onPress={() => ignoreItem(item().id)}>
                            忽略
                          </Button>
                        </If>
                        <If when={item().status === "failed" || item().status === "cancelled"}>
                          <Button size="sm" icon="activity" onPress={() => void retryItem(item().id)}>
                            重试
                          </Button>
                        </If>
                        <If when={item().status === "ignored"}>
                          <Button size="sm" variant="outline" onPress={() => requeueItem(item().id)}>
                            重新排队
                          </Button>
                        </If>
                        <If when={item().status === "renamed"}>
                          <Button size="sm" variant="outline" icon="trash-2" onPress={() => void undoItem(item().id)}>
                            撤销更名
                          </Button>
                          <If when={item().outputPath}>
                            <Button
                              size="sm"
                              variant="ghost"
                              icon="folder"
                              onPress={() => void openLocation(item().outputPath ?? "")}
                            >
                              打开位置
                            </Button>
                          </If>
                        </If>
                        <Button
                          size="sm"
                          variant={selectedId() === item().id ? "secondary" : "ghost"}
                          icon="file"
                          onPress={() => {
                            selectedId.set(item().id);
                            detailCollapsed.set(false);
                          }}
                        >
                          详情
                        </Button>
                        <If when={!isBusyStatus(item().status)}>
                          <Button
                            size="sm"
                            variant="ghost"
                            icon="trash-2"
                            iconOnly
                            accessibilityLabel={`移除 ${item().fileName}`}
                            onPress={() => {
                              const removed = removeItem(item().id);
                              if (removed && selectedId() === item().id) selectedId.set(null);
                            }}
                          />
                        </If>
                      </View>
                    </View>
                  </View>
                </View>
              )}
            </List>
          </Card>
        }
      >
        <Empty class="flex-1 border border-dashed border-border rounded-lg">
          <EmptyHeader>
            <EmptyMedia>
              <Icon name="folder" size="lg" />
            </EmptyMedia>
            <EmptyTitle>队列里还没有视频</EmptyTitle>
            <EmptyDescription>
              添加视频文件，或扫描一个文件夹。文件名含处理标记且开启“跳过已处理”时，会自动跳过。
            </EmptyDescription>
          </EmptyHeader>
          <EmptyContent>
            <View class="gap-3 items-center">
              <View class="flex-row items-center gap-2">
                <Button icon="plus" onPress={() => void addFilesFromDialog()}>
                  添加视频
                </Button>
                <Button variant="outline" icon="folder" onPress={() => void addFolderFromDialog()}>
                  添加文件夹
                </Button>
              </View>
              <View class="flex-row items-center gap-2">
                <View class="flex-1">
                  <Input
                    value={manualPath()}
                    onChange={({ value }) => manualPath.set(value)}
                    onSubmit={() => void addManualPath()}
                    placeholder="或粘贴视频/文件夹路径"
                    accessibilityLabel="手动输入路径"
                  />
                </View>
                <Button
                  variant="outline"
                  disabled={!manualPath().trim()}
                  onPress={() => void addManualPath()}
                >
                  添加路径
                </Button>
              </View>
            </View>
          </EmptyContent>
        </Empty>
      </If>
          </View>
        </ResizablePanel>
        <ResizablePanel
          preferredSize={detailCollapsed() ? detailRailWidth : detailWidth()}
          minSize={detailCollapsed() ? detailRailWidth : 260}
          maxSize={detailCollapsed() ? detailRailWidth : 560}
          fixed
          onResize={({ size }) => {
            if (!detailCollapsed()) detailWidth.set(Math.round(size));
          }}
        >
          <View class="flex-1 min-h-0 flex-col">
            <If
              when={detailCollapsed()}
              else={
                <Each of={selectedId() ? [selectedId()!] : []} key={(id) => id}>
                  {(id) => <TaskDetailPanel id={id()} onCollapse={() => detailCollapsed.set(true)} />}
                </Each>
              }
            >
              <View class="flex-1 min-h-0 flex-col items-center bg-card pt-3">
                <Button
                  size="sm"
                  variant="ghost"
                  icon="chevron-left"
                  iconOnly
                  accessibilityLabel="展开详情栏"
                  onPress={() => detailCollapsed.set(false)}
                />
              </View>
            </If>
            <If when={!detailCollapsed() && !selectedId()}>
              <TaskDetailPlaceholder onCollapse={() => detailCollapsed.set(true)} />
            </If>
          </View>
        </ResizablePanel>
      </ResizablePanelGroup>

      <ConfirmDialog
        open={confirmClearOpen()}
        title="清空任务队列？"
        description={`将移除全部 ${getQueue().length} 个条目，不会删除任何视频文件，但会丢失尚未提交的命名建议。`}
        confirmLabel="清空队列"
        destructive
        onOpenChange={(open) => confirmClearOpen.set(open)}
        onConfirm={confirmClear}
      />
    </View>
  );
}
