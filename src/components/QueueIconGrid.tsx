// Queue icon view: Explorer-style large thumbnail tiles in a responsive, virtualized grid.

import { computed, Image, List, signal, Text, View } from "nsh";
import { Badge, Card, Icon, Progress } from "nsh-ui";
import { getQueue } from "../store";
import { isBusyStatus, statusInfo } from "../lib/format";
import type { QueueItem } from "../types";

export function QueueIconGrid(props: { selectedId: () => string | null; onSelect: (id: string) => void }) {
  const gridWidth = signal(660);
  const gridAreaWidth = computed(() => Math.max(140, gridWidth() - 44));
  const gridColumns = computed(() => Math.max(1, Math.min(6, Math.floor((gridAreaWidth() + 12) / 162))));
  const tileWidth = computed(() => {
    const cols = gridColumns();
    return Math.max(120, Math.floor((gridAreaWidth() - (cols - 1) * 12) / cols));
  });
  const gridRows = computed(() => {
    const items = getQueue();
    const cols = gridColumns();
    const rows: QueueItem[][] = [];
    for (let i = 0; i < items.length; i += cols) rows.push(items.slice(i, i + cols));
    return rows;
  });

  return (
    <Card class="flex-1">
      <View
        class="flex-1 min-h-0"
        onLayout={(event) => {
          const width = Math.round(event.bounds.size.width);
          if (width > 0 && width !== gridWidth()) gridWidth.set(width);
        }}
      >
        <List
          each={gridRows()}
          keyExtractor={(row) => row.map((item) => item.id).join("|")}
          estimatedItemSize={212}
          class="flex-1"
        >
          {(row) => (
            <View class="flex-row gap-3 px-4 pt-3 pb-1">
              <Each of={row()} key={(item) => item.id}>
                {(item) => (
                  <View
                    style={{ width: tileWidth() }}
                    class={
                      props.selectedId() === item().id
                        ? "rounded-lg border border-primary bg-muted p-2 gap-2"
                        : "rounded-lg border border-border bg-card p-2 gap-2"
                    }
                    role="button"
                    accessibilityLabel={`${item().fileName}，${statusInfo(item().status).label}，点击查看详情`}
                    onPress={() => props.onSelect(item().id)}
                  >
                    <View class="w-full h-24 rounded-md border border-border bg-muted items-center justify-center overflow-hidden">
                      <If when={item().thumbnail} else={<Icon name="file" size="lg" class="text-muted-foreground" />}>
                        {() => <Image src={item().thumbnail ?? ""} class="w-full h-full object-cover" />}
                      </If>
                    </View>
                    <View class="gap-1">
                      <Text class="text-sm font-medium text-foreground truncate">{item().fileName}</Text>
                      <View class="flex-row items-center gap-1 flex-wrap">
                        <Badge variant={statusInfo(item().status).tone}>{statusInfo(item().status).label}</Badge>
                        <If when={item().preview}>
                          <Badge variant="outline">仅预览</Badge>
                        </If>
                      </View>
                      <If when={isBusyStatus(item().status)}>
                        <View class="gap-1">
                          <Progress value={item().progress} accessibilityLabel={`处理进度 ${item().fileName}`} />
                          <Text class="text-xs text-muted-foreground truncate">
                            {item().progress}% · {item().stage}
                          </Text>
                        </View>
                      </If>
                      <If when={!isBusyStatus(item().status)}>
                        <Text class="text-xs text-muted-foreground truncate">{item().stage}</Text>
                      </If>
                      <If when={item().suggestion}>
                        <Text class="text-xs text-muted-foreground truncate">
                          {item().suggestion?.proposedName ?? ""}
                        </Text>
                      </If>
                    </View>
                  </View>
                )}
              </Each>
            </View>
          )}
        </List>
      </View>
    </Card>
  );
}
