// Tasks page: queue views (icon grid / info list), toolbar, import actions and detail sidebar.

import { computed, signal, Text, View } from "nsh";
import {
  Alert,
  AlertAction,
  AlertDescription,
  AlertTitle,
  Button,
  DropdownMenu,
  DropdownMenuCheckboxItem,
  DropdownMenuLabel,
  DropdownMenuRadioGroup,
  DropdownMenuRadioItem,
  Empty,
  EmptyContent,
  EmptyDescription,
  EmptyHeader,
  EmptyMedia,
  EmptyTitle,
  Icon,
  Input,
  ResizablePanel,
  ResizablePanelGroup,
} from "nsh-ui";
import { PageHeader } from "../components/PageHeader";
import { ConfirmDialog } from "../components/ConfirmDialog";
import { TaskDetailPanel, TaskDetailPlaceholder } from "../components/TaskDetailPanel";
import { QueueInfoList } from "../components/QueueInfoList";
import { QueueIconGrid } from "../components/QueueIconGrid";
import {
  getBatchRunning,
  getBoot,
  getPreviewOnly,
  getQueue,
  getQueueView,
  getResources,
  getSettings,
  setPage,
  setPreviewOnly,
  setQueueView,
} from "../store";
import {
  addFilesFromDialog,
  addFolderFromDialog,
  addPaths,
  approveBatch,
  cancelAll,
  clearQueue,
  removeItem,
  startBatch,
} from "../lib/pipeline";
import { isBusyStatus, queueSummary } from "../lib/format";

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
  const settings = () => getSettings();
  const resources = () => getResources();
  const tiny = () => resources()?.tinyasr;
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

  const selectItem = (id: string) => {
    selectedId.set(id);
    detailCollapsed.set(false);
  };

  const handleRemove = (id: string) => {
    const removed = removeItem(id);
    if (removed && selectedId() === id) selectedId.set(null);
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
          <View class="flex-1 min-h-0 pr-3 gap-2">
            <View class="flex-row items-center justify-between gap-2 shrink-0">
              <Text class="text-xs text-muted-foreground">
                {getQueue().length > 0 ? `${getQueue().length} 个项目` : "队列"}
              </Text>
              <DropdownMenu
                trigger={
                  <Button
                    size="sm"
                    variant="outline"
                    icon={getQueueView() === "icons" ? "layout-dashboard" : "file"}
                    accessibilityLabel="切换队列视图"
                  >
                    {getQueueView() === "icons" ? "图标" : "信息列表"}
                  </Button>
                }
              >
                <DropdownMenuLabel>队列视图</DropdownMenuLabel>
                <DropdownMenuRadioGroup
                  value={getQueueView()}
                  onChange={({ value }) => {
                    if (value === "icons" || value === "list") setQueueView(value);
                  }}
                >
                  <DropdownMenuRadioItem
                    value="icons"
                    icon="layout-dashboard"
                    description="缩略图网格，点击条目查看详情"
                  >
                    图标
                  </DropdownMenuRadioItem>
                  <DropdownMenuRadioItem
                    value="list"
                    icon="file"
                    description="紧凑行，显示媒体信息、建议与操作"
                  >
                    信息列表
                  </DropdownMenuRadioItem>
                </DropdownMenuRadioGroup>
              </DropdownMenu>
            </View>

            <If
              when={getQueue().length === 0}
              else={
                <If
                  when={getQueueView() === "icons"}
                  else={
                    <QueueInfoList
                      selectedId={() => selectedId()}
                      onSelect={selectItem}
                      onRemove={handleRemove}
                    />
                  }
                >
                  <QueueIconGrid selectedId={() => selectedId()} onSelect={selectItem} />
                </If>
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
                  {(id) => (
                    <TaskDetailPanel
                      id={id()}
                      onCollapse={() => detailCollapsed.set(true)}
                      onRemoved={() => selectedId.set(null)}
                    />
                  )}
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
