// Queue list view: rich rows with thumbnails, media metadata, suggestions and inline actions.

import { Image, List, Text, View } from "nsh";
import { revealPath } from "nsh/desktop";
import { Alert, AlertDescription, Badge, Button, Card, Icon, Progress, toast } from "nsh-ui";
import { getPreviewOnly, getQueue } from "../store";
import {
  approveItem,
  cancelItem,
  ignoreItem,
  reprocessItem,
  requeueItem,
  retryItem,
  runItem,
  undoItem,
} from "../lib/pipeline";
import { formatBytes, formatDateTime, formatDuration, isBusyStatus, statusInfo } from "../lib/format";

export function QueueInfoList(props: {
  selectedId: () => string | null;
  onSelect: (id: string) => void;
  onRemove: (id: string) => void;
}) {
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
    <Card class="flex-1">
      <List each={getQueue()} keyExtractor={(item) => item.id} estimatedItemSize={188} class="flex-1">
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
                    <Button size="sm" variant="outline" icon="x" onPress={() => void cancelItem(item().id)}>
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
                    variant={props.selectedId() === item().id ? "secondary" : "ghost"}
                    icon="file"
                    onPress={() => props.onSelect(item().id)}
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
                      onPress={() => props.onRemove(item().id)}
                    />
                  </If>
                </View>
              </View>
            </View>
          </View>
        )}
      </List>
    </Card>
  );
}
