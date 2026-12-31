// Logs page: virtualized, level-filtered log list with export and clear actions.

import { computed, List, signal, Text, View } from "nsh";
import {
  Badge,
  Button,
  Card,
  Empty,
  EmptyContent,
  EmptyDescription,
  EmptyHeader,
  EmptyMedia,
  EmptyTitle,
  Icon,
  Select,
} from "nsh-ui";
import { PageHeader } from "../components/PageHeader";
import { ConfirmDialog } from "../components/ConfirmDialog";
import { getLogs } from "../store";
import { clearAllLogs, exportLogsToFile } from "../lib/pipeline";
import { formatDateTime, levelTone } from "../lib/format";

const LEVEL_OPTIONS = [
  { value: "ALL", title: "全部级别" },
  { value: "INFO", title: "信息 INFO" },
  { value: "WARN", title: "警告 WARN" },
  { value: "ERROR", title: "错误 ERROR" },
];

export function Logs() {
  const confirmClear = signal(false);
  const exporting = signal(false);
  const levelFilter = signal("ALL");
  const filtered = computed(() => {
    const level = levelFilter();
    const list = getLogs();
    return level === "ALL" ? list : list.filter((entry) => entry.level === level);
  });

  const doExport = async () => {
    exporting.set(true);
    try {
      await exportLogsToFile();
    } finally {
      exporting.set(false);
    }
  };

  return (
    <View class="flex-1 gap-4 p-6">
      <PageHeader
        title="运行日志"
        description={`共 ${getLogs().length} 条，当前显示 ${filtered().length} 条（最多保留最近 5000 条；最新记录在最上方）`}
      >
        <Select
          items={LEVEL_OPTIONS}
          value={levelFilter()}
          onChange={({ value }) => levelFilter.set(value ?? "ALL")}
          accessibilityLabel="日志级别过滤"
          class="w-40"
        />
        <Button
          variant="outline"
          icon="download"
          loading={exporting()}
          disabled={getLogs().length === 0}
          onPress={() => void doExport()}
        >
          导出日志
        </Button>
        <Button
          variant="outline"
          icon="trash-2"
          disabled={getLogs().length === 0}
          onPress={() => confirmClear.set(true)}
        >
          清空日志
        </Button>
      </PageHeader>

      <If
        when={getLogs().length === 0}
        else={
          <Card class="flex-1">
            <If
              when={filtered().length === 0}
              else={
                <List
                  each={filtered()}
                  keyExtractor={(entry) => entry.id}
                  estimatedItemSize={72}
                  class="flex-1"
                >
                  {(entry) => (
                    <View class="border-b border-border px-4 py-3 gap-1">
                      <View class="flex-row items-center gap-2 flex-wrap">
                        <Badge variant={levelTone(entry().level)}>{entry().level}</Badge>
                        <Text class="text-xs text-muted-foreground">{formatDateTime(entry().timestamp, true)}</Text>
                        <If when={entry().itemId}>
                          <Text class="text-xs text-muted-foreground">条目 {entry().itemId}</Text>
                        </If>
                      </View>
                      <Text class="text-sm text-foreground">{entry().message}</Text>
                    </View>
                  )}
                </List>
              }
            >
              <Empty class="flex-1">
                <EmptyHeader>
                  <EmptyMedia>
                    <Icon name="file" size="lg" />
                  </EmptyMedia>
                  <EmptyTitle>该级别暂无日志</EmptyTitle>
                  <EmptyDescription>切换日志级别筛选，或等待新的运行记录。</EmptyDescription>
                </EmptyHeader>
                <EmptyContent />
              </Empty>
            </If>
          </Card>
        }
      >
        <Empty class="flex-1 border border-dashed border-border rounded-lg">
          <EmptyHeader>
            <EmptyMedia>
              <Icon name="file" size="lg" />
            </EmptyMedia>
            <EmptyTitle>暂无运行日志</EmptyTitle>
            <EmptyDescription>
              导入视频、转写、AI 分析、更名与下载等操作会记录在这里，便于排查问题和导出反馈。
            </EmptyDescription>
          </EmptyHeader>
          <EmptyContent />
        </Empty>
      </If>

      <ConfirmDialog
        open={confirmClear()}
        title="清空全部运行日志？"
        description={`将移除当前 ${getLogs().length} 条日志记录；此操作不可撤销，建议先导出日志。`}
        confirmLabel="清空日志"
        destructive
        onOpenChange={(open) => confirmClear.set(open)}
        onConfirm={() => {
          confirmClear.set(false);
          clearAllLogs();
        }}
      />
    </View>
  );
}
