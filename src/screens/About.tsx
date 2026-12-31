// About page: project information, author, repository link and MIT license.

import { Clipboard, openUrl, Text, View } from "nsh";
import {
  Badge,
  Button,
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
  DescriptionDetails,
  DescriptionItem,
  DescriptionList,
  DescriptionTerm,
  ScrollArea,
  toast,
} from "nsh-ui";
import { PageHeader } from "../components/PageHeader";

const AUTHOR = "xiaoweo233";
const REPO_URL = "https://github.com/xiaoweo233/video-ai-rename";

export function About() {
  const openRepository = async () => {
    try {
      const result = await openUrl(REPO_URL);
      if (!result.opened) throw new Error("系统未找到可打开链接的应用");
    } catch (error) {
      toast("无法打开 GitHub 仓库", {
        description: `请在浏览器访问：${REPO_URL}`,
        kind: "error",
      });
    }
  };

  const copyRepository = async () => {
    try {
      const result = await Clipboard.writeText(REPO_URL);
      if (result === "failed") throw new Error("系统剪贴板拒绝了写入");
      toast("已复制仓库地址", { description: REPO_URL, kind: "success" });
    } catch (error) {
      toast("复制失败", {
        description: error instanceof Error ? error.message : String(error),
        kind: "error",
      });
    }
  };

  return (
    <View class="flex-1 gap-4 p-6">
      <PageHeader title="关于" description="videoAIrename · 本地视频归档与 AI 重命名工具" />
      <ScrollArea class="flex-1">
        <View class="gap-4 pb-6 pr-2">
          <Card>
            <CardHeader>
              <CardTitle>videoAIrename</CardTitle>
              <CardDescription>
                把视频整理成可检索的归档：本地语音转写（TinyASR / Whisper）、ffmpeg 关键帧抽取、OpenAI 兼容接口分析命名建议，审批后安全改名并写入 NFO / SRT，可撤销。
              </CardDescription>
            </CardHeader>
            <CardContent class="gap-4">
              <DescriptionList columns={1} size="sm">
                <DescriptionItem>
                  <DescriptionTerm>作者</DescriptionTerm>
                  <DescriptionDetails>
                    <Text class="text-foreground">{AUTHOR}</Text>
                  </DescriptionDetails>
                </DescriptionItem>
                <DescriptionItem>
                  <DescriptionTerm>项目地址</DescriptionTerm>
                  <DescriptionDetails>
                    <Text class="text-foreground">{REPO_URL}</Text>
                  </DescriptionDetails>
                </DescriptionItem>
                <DescriptionItem>
                  <DescriptionTerm>开源协议</DescriptionTerm>
                  <DescriptionDetails>
                    <Badge variant="secondary">MIT License</Badge>
                  </DescriptionDetails>
                </DescriptionItem>
                <DescriptionItem>
                  <DescriptionTerm>技术栈</DescriptionTerm>
                  <DescriptionDetails>
                    Native Shell (NSH) · TSX · nsh-ui · Rust 扩展 · TinyASR
                  </DescriptionDetails>
                </DescriptionItem>
              </DescriptionList>
              <View class="flex-row items-center gap-2 flex-wrap">
                <Button icon="log-out" onPress={() => void openRepository()}>
                  打开 GitHub 仓库
                </Button>
                <Button variant="outline" icon="copy" onPress={() => void copyRepository()}>
                  复制仓库地址
                </Button>
              </View>
            </CardContent>
          </Card>

          <Card>
            <CardHeader>
              <CardTitle>MIT 协议</CardTitle>
              <CardDescription>本项目的源代码基于 MIT License 发布。</CardDescription>
            </CardHeader>
            <CardContent class="gap-3">
              <Text class="text-xs text-muted-foreground">Copyright (c) 2026 xiaoweo233</Text>
              <Text class="text-sm text-foreground">
                Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated documentation files (the "Software"), to deal in the Software without restriction, including without limitation the rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons to whom the Software is furnished to do so, subject to the following conditions:
              </Text>
              <Text class="text-sm text-foreground">
                The above copyright notice and this permission notice shall be included in all copies or substantial portions of the Software.
              </Text>
              <Text class="text-sm text-foreground">
                THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
              </Text>
            </CardContent>
          </Card>

          <Card>
            <CardHeader>
              <CardTitle>第三方与致谢</CardTitle>
              <CardDescription>本项目使用的开源组件与外部工具。</CardDescription>
            </CardHeader>
            <CardContent class="gap-2">
              <Text class="text-sm text-foreground">
                TinyASR（Apache-2.0，固定提交内嵌于 ext/vendor/tinyasr；模型文件按需下载，归属见仓库 THIRD-PARTY-NOTICES.md）。
              </Text>
              <Text class="text-sm text-foreground">
                Native Shell / nsh-ui（Apache-2.0）。FFmpeg 与 Whisper（whisper-cli / openai-whisper）为外部工具，不随应用分发。
              </Text>
            </CardContent>
          </Card>
        </View>
      </ScrollArea>
    </View>
  );
}
