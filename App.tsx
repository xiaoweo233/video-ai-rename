// App shell: loading state, application menu, vertical navigation Tabs and the global Toaster.

import { Icon, setTranslator, Tabs, TabsContent, TabsList, TabsTrigger, Toaster } from "nsh-ui";
import type { Label } from "nsh-ui";
import { mount, Text, View } from "nsh";
import { Menu, Window } from "nsh/desktop";
import { Tasks } from "./src/screens/Tasks";
import { Settings } from "./src/screens/Settings";
import { Logs } from "./src/screens/Logs";
import { bootstrap, getBoot, getLogs, getPage, getQueue, setPage } from "./src/store";
import { addFilesFromDialog, addFolderFromDialog, startBatch } from "./src/lib/pipeline";
import { isBusyStatus } from "./src/lib/format";
import type { PageKey } from "./src/types";

// nsh-ui's own words (spinners, date pickers, empty lists) are translated here; all app copy is already Chinese.
const ZH_LABELS: Partial<Record<Label, string>> = {
  loading: "加载中",
  close: "关闭",
  back: "返回",
  "weekday-0": "周日",
  "weekday-1": "周一",
  "weekday-2": "周二",
  "weekday-3": "周三",
  "weekday-4": "周四",
  "weekday-5": "周五",
  "weekday-6": "周六",
  "month-1": "一月",
  "month-2": "二月",
  "month-3": "三月",
  "month-4": "四月",
  "month-5": "五月",
  "month-6": "六月",
  "month-7": "七月",
  "month-8": "八月",
  "month-9": "九月",
  "month-10": "十月",
  "month-11": "十一月",
  "month-12": "十二月",
  "month-short-1": "1月",
  "month-short-2": "2月",
  "month-short-3": "3月",
  "month-short-4": "4月",
  "month-short-5": "5月",
  "month-short-6": "6月",
  "month-short-7": "7月",
  "month-short-8": "8月",
  "month-short-9": "9月",
  "month-short-10": "10月",
  "month-short-11": "11月",
  "month-short-12": "12月",
  "previous-month": "上个月",
  "next-month": "下个月",
  time: "时间",
  "pick-a-date": "选择日期",
  previous: "上一个",
  next: "下一个",
  "go-to-previous-page": "上一页",
  "go-to-next-page": "下一页",
  pagination: "分页",
  "select-row": "选择此行",
  "select-all": "全选",
  "no-items": "没有匹配项",
  clear: "清除",
  remove: "移除",
  "value-range": "数值范围",
  "start-date": "开始日期",
  "end-date": "结束日期",
  date: "日期",
  cancel: "取消",
  apply: "应用",
  done: "完成",
  search: "搜索",
  create: "创建",
  "show-password": "显示密码",
  "count-selected": "已选数量",
  "clear-selection": "清除选择",
  "close-tab-hint": "关闭",
  "command-palette": "命令面板",
  breadcrumb: "面包屑导航",
  "step-of": "步骤",
  "step-of-completed": "已完成",
  "more-tabs": "更多标签页",
};
setTranslator((key: Label) => ZH_LABELS[key] ?? null);

function installApplicationMenu(): void {
  Menu.setApplicationMenu([
    {
      label: "文件",
      submenu: [
        {
          label: "添加视频…",
          shortcut: "mod+o",
          onSelect: () => {
            setPage("tasks");
            void addFilesFromDialog();
          },
        },
        {
          label: "添加文件夹…",
          shortcut: "mod+shift+o",
          onSelect: () => {
            setPage("tasks");
            void addFolderFromDialog();
          },
        },
        { type: "separator" },
        {
          label: "开始全部",
          shortcut: "mod+enter",
          onSelect: () => {
            setPage("tasks");
            void startBatch();
          },
        },
        { type: "separator" },
        { label: "设置", shortcut: "mod+,", onSelect: () => setPage("settings") },
        { type: "separator" },
        { role: "close", label: "关闭窗口" },
        { role: "quit", label: "退出" },
      ],
    },
    {
      label: "编辑",
      submenu: [
        { role: "undo", label: "撤销" },
        { role: "redo", label: "重做" },
        { type: "separator" },
        { role: "cut", label: "剪切" },
        { role: "copy", label: "复制" },
        { role: "paste", label: "粘贴" },
        { role: "selectAll", label: "全选" },
      ],
    },
    {
      label: "视图",
      submenu: [
        { label: "任务", shortcut: "mod+1", onSelect: () => setPage("tasks") },
        { label: "设置", shortcut: "mod+2", onSelect: () => setPage("settings") },
        { label: "日志", shortcut: "mod+3", onSelect: () => setPage("logs") },
        { type: "separator" },
        { role: "toggleFullScreen", label: "切换全屏" },
      ],
    },
    {
      label: "窗口",
      submenu: [
        { role: "minimize", label: "最小化" },
        { role: "zoom", label: "缩放" },
      ],
    },
  ]);
}

function App() {
  bootstrap();
  try {
    installApplicationMenu();
  } catch (error) {
    // Headless test runners have no native menu bar; the window still works without it.
    console.warn("application menu unavailable:", error instanceof Error ? error.message : String(error));
  }
  const activeCount = () => getQueue().filter((item) => isBusyStatus(item.status)).length;
  const logCount = () => getLogs().length;
  return (
    <View class="flex-1 bg-background">
      <If
        when={getBoot().ready}
        else={
          <View class="flex-1 items-center justify-center gap-3">
            <Icon name="loader-circle" spin size="lg" class="text-muted-foreground" />
            <Text class="text-muted-foreground">正在加载设置与依赖…</Text>
          </View>
        }
      >
        <Tabs
          orientation="vertical"
          value={getPage()}
          onChange={({ value }) => setPage(value as PageKey)}
          class="flex-1 gap-0"
        >
          <TabsList
            variant="line"
            accessibilityLabel="主导航"
            class="w-52 shrink-0 border-r border-border bg-card p-3 gap-1"
          >
            <TabsTrigger
              value="tasks"
              icon="activity"
              count={activeCount() > 0 ? String(activeCount()) : null}
            >
              任务
            </TabsTrigger>
            <TabsTrigger value="settings" icon="settings">
              设置
            </TabsTrigger>
            <TabsTrigger value="logs" icon="file" count={logCount() > 0 ? String(logCount()) : null}>
              日志
            </TabsTrigger>
          </TabsList>
          <TabsContent value="tasks" class="flex-1">
            <Tasks />
          </TabsContent>
          <TabsContent value="settings" class="flex-1">
            <Settings />
          </TabsContent>
          <TabsContent value="logs" class="flex-1">
            <Logs />
          </TabsContent>
        </Tabs>
      </If>
      <Toaster />
    </View>
  );
}

mount(() => (
  <Window
    id="main"
    title="videoAIrename"
    defaultSize={{ width: 1280, height: 820 }}
    minSize={{ width: 960, height: 640 }}
    restoreBounds
  >
    {App}
  </Window>
));
