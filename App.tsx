// App shell: loading state, application menu, vertical navigation Tabs and the global Toaster.

import { Button, Icon, setTranslator, Toaster, Tree } from "nsh-ui";
import type { IconName, Label, TreeEntry, TreeItem } from "nsh-ui";
import { mount, signal, Text, View } from "nsh";
import { Menu, Window } from "nsh/desktop";
import { Tasks } from "./src/screens/Tasks";
import { Settings } from "./src/screens/Settings";
import { Logs } from "./src/screens/Logs";
import { About } from "./src/screens/About";
import {
  bootstrap,
  getBoot,
  getLogs,
  getPage,
  getQueue,
  getSettingsSection,
  setPage,
  setSettingsSection,
} from "./src/store";
import { addFilesFromDialog, addFolderFromDialog, startBatch } from "./src/lib/pipeline";
import { isBusyStatus } from "./src/lib/format";
import type { SectionKey } from "./src/types";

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

const SETTINGS_SECTIONS: SectionKey[] = ["appearance", "api", "naming", "transcribe", "resources"];

const NAV_TREE: TreeItem[] = [
  { id: "tasks", label: "任务" },
  {
    id: "settings",
    label: "设置",
    children: [
      { id: "settings/appearance", label: "外观" },
      { id: "settings/api", label: "AI 接口" },
      { id: "settings/naming", label: "命名与提示词" },
      { id: "settings/transcribe", label: "语音转写" },
      { id: "settings/resources", label: "模型与引擎" },
    ],
  },
  { id: "logs", label: "日志" },
];

function navIcon(id: string): IconName {
  if (id === "tasks") return "activity";
  if (id === "logs") return "file";
  if (id === "about") return "info";
  return "settings";
}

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
        { label: "关于", shortcut: "mod+4", onSelect: () => setPage("about") },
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
  const sidebarCollapsed = signal(false);
  const treeExpanded = signal<string[]>([]);
  const activeCount = () => getQueue().filter((item) => isBusyStatus(item.status)).length;
  const logCount = () => getLogs().length;
  const treeSelected = () => {
    const page = getPage();
    if (page === "tasks" || page === "logs") return page;
    if (page !== "settings") return null;
    if (sidebarCollapsed() || !treeExpanded().includes("settings")) return "settings";
    return `settings/${getSettingsSection()}`;
  };
  const selectNav = (id: string) => {
    if (id === "tasks" || id === "logs" || id === "about") {
      setPage(id);
      return;
    }
    if (id === "settings") {
      setPage("settings");
      return;
    }
    if (id.startsWith("settings/")) {
      const next = id.slice("settings/".length) as SectionKey;
      if (SETTINGS_SECTIONS.includes(next)) {
        setSettingsSection(next);
        setPage("settings");
      }
    }
  };
  const renderNavItem = (entry: TreeEntry) => {
    if (entry.depth > 0) {
      return (
        <View class="flex-1 flex-row items-center gap-2">
          <Text class="text-sm">{entry.label}</Text>
        </View>
      );
    }
    return (
      <View class="flex-1 flex-row items-center gap-2">
        <Icon name={navIcon(entry.id)} size="sm" />
        <Text class="text-sm font-medium">{entry.label}</Text>
        <If when={entry.id === "tasks" && activeCount() > 0}>
          <Text class="ml-auto text-xs">{String(activeCount())}</Text>
        </If>
        <If when={entry.id === "logs" && logCount() > 0}>
          <Text class="ml-auto text-xs">{String(logCount())}</Text>
        </If>
      </View>
    );
  };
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
        <View class="flex-1 flex-row gap-0">
          <View
            class={
              sidebarCollapsed()
                ? "w-14 shrink-0 border-r border-border bg-card flex-col transition-all duration-200"
                : "w-52 shrink-0 border-r border-border bg-card flex-col transition-all duration-200"
            }
          >
            <View
              class={
                sidebarCollapsed()
                  ? "flex-row items-center justify-center px-2 pt-3 pb-1"
                  : "flex-row items-center justify-between px-3 pt-3 pb-1"
              }
            >
              <If when={!sidebarCollapsed()}>
                <Text class="text-xs font-medium text-muted-foreground">导航</Text>
              </If>
              <Button
                size="xs"
                variant="ghost"
                icon={sidebarCollapsed() ? "chevron-right" : "chevron-left"}
                iconOnly
                accessibilityLabel={sidebarCollapsed() ? "展开侧边栏" : "折叠侧边栏"}
                onPress={() => sidebarCollapsed.update((collapsed) => !collapsed)}
              />
            </View>
            <If
              when={sidebarCollapsed()}
              else={
                <Tree
                  class="flex-1 min-h-0 w-full"
                  items={NAV_TREE}
                  expanded={treeExpanded()}
                  onExpandedChange={({ expanded }) => treeExpanded.set(expanded)}
                  selected={treeSelected()}
                  onSelectedChange={({ selected }) => selectNav(selected)}
                  guides={false}
                  size="sm"
                  listClass="p-2 pt-1"
                  accessibilityLabel="主导航"
                  renderItem={renderNavItem}
                />
              }
            >
              <View class="flex-1 gap-1 p-2 pt-1">
                <Button
                  size="sm"
                  variant={getPage() === "tasks" ? "secondary" : "ghost"}
                  icon="activity"
                  iconOnly
                  accessibilityLabel={activeCount() > 0 ? `任务（${activeCount()} 个处理中）` : "任务"}
                  onPress={() => setPage("tasks")}
                />
                <Button
                  size="sm"
                  variant={getPage() === "settings" ? "secondary" : "ghost"}
                  icon="settings"
                  iconOnly
                  accessibilityLabel="设置"
                  onPress={() => setPage("settings")}
                />
                <Button
                  size="sm"
                  variant={getPage() === "logs" ? "secondary" : "ghost"}
                  icon="file"
                  iconOnly
                  accessibilityLabel={logCount() > 0 ? `日志（${logCount()} 条）` : "日志"}
                  onPress={() => setPage("logs")}
                />
              </View>
            </If>
            <View
              class={
                sidebarCollapsed()
                  ? "border-t border-border p-2 gap-1 items-center shrink-0"
                  : "border-t border-border p-2 gap-1 shrink-0"
              }
            >
              <If
                when={sidebarCollapsed()}
                else={
                  <Button
                    size="sm"
                    variant={getPage() === "about" ? "secondary" : "ghost"}
                    icon="info"
                    accessibilityLabel="关于"
                    onPress={() => setPage("about")}
                    class="w-full justify-start"
                  >
                    关于
                  </Button>
                }
              >
                <Button
                  size="sm"
                  variant={getPage() === "about" ? "secondary" : "ghost"}
                  icon="info"
                  iconOnly
                  accessibilityLabel="关于"
                  onPress={() => setPage("about")}
                />
              </If>
              <Text
                class={
                  sidebarCollapsed()
                    ? "text-xs text-muted-foreground"
                    : "px-2 text-xs text-muted-foreground"
                }
              >
                {sidebarCollapsed() ? "0.0.2" : "版本 0.0.2"}
              </Text>
            </View>
          </View>
          <View class="flex-1 min-w-0">
            {getPage() === "tasks" ? (
              <Tasks />
            ) : getPage() === "settings" ? (
              <Settings />
            ) : getPage() === "logs" ? (
              <Logs />
            ) : (
              <About />
            )}
          </View>
        </View>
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
