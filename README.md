# videoAIrename

基于 [Native Shell (NSH)](https://nsh.dev) 的原生桌面应用：导入视频 → 本地语音转写（TinyASR / Whisper）→ ffmpeg 抽帧 → OpenAI 兼容接口生成命名建议 → 人工审批或自动更名，并安全写入 NFO / SRT、支持撤销。

界面全部用 **TSX + 官方 `nsh-ui` 组件库** 编写（`App.tsx`、`src/screens/`、`src/components/`），本地能力收口在薄 Rust 扩展 `ext/videoairename-native` 中；不包含 Tauri、WebView 前端或自写的基础 UI 控件。

## 功能

- **任务队列**：顶部一行集成「添加视频 / 添加文件夹 / 开始全部 / 批量通过 / 取消全部 / 清空队列」，「仅预览（不落盘）」收进三点菜单；左侧导航是官方 `nsh-ui` 的 `Tree`（任务 / 设置及其 AI 接口·命名与提示词·语音转写·模型与引擎子项 / 日志），可折叠为图标栏；队列内容区顶部提供资源管理器式视图切换 `DropdownMenu`（「图标」缩略图网格 / 「信息列表」详细信息行，默认信息列表），图标视图按可用宽度自动排成虚拟化网格、点击条目在右侧详情栏查看并操作；主区右侧是可用 `ResizablePanelGroup` 拖动调宽、可折叠的详情侧栏（点击条目的「详情」打开），支持编辑标题/简介/标签、审批、看转写引擎与媒体信息、复制路径；仅预览结果只读不落盘，关闭后重新处理才可提交；支持批量审批、撤销更名、打开所在位置、移除条目。
- **转写引擎**：`auto`（TinyASR → whisper-cli → openai-whisper）、`tinyasr`（显式选择不回退）、`whisper`（whisper-cli 失败即报错；无 CLI 时用 openai-whisper）。转写失败记录警告并继续仅视觉分析，不生成字幕。
- **TinyASR**：内嵌 `ext/vendor/tinyasr`（固定 commit），ffmpeg 解码 16 kHz 单声道 f32le 流式喂入；支持语言包 + Silero VAD、自动语种（多语种包需要 `tinylid.bin`）、词级时间戳生成 SRT、连续转写文本参考。模型在设置页按所选语言包下载、校验并解压。
- **AI 分析**：`/models` 拉取模型、`/chat/completions` 多帧 + 语音参考分析、宽松 JSON 解析与尾逗号修复、重试/超时/取消。
- **命名与文件安全**：与原型一致的命名清理规则和 `AI_RENAMED` 标记；不覆盖同名文件（自动编号）；NFO/SRT 先写暂存，失败回滚；撤销校验文件身份。
- **设置与日志**：AI 接口、命名与提示词预设、语音转写、模型与引擎/依赖检测与下载；日志级别过滤、导出、清空（内存保留最近 5000 条）。
- **桌面集成**：应用菜单（文件/编辑/视图/窗口）、中文库文案翻译（`setTranslator`）、明暗主题跟随系统；左侧边栏「关于」页展示作者 [xiaoweo233](https://github.com/xiaoweo233)、仓库地址 <https://github.com/xiaoweo233/video-ai-rename>、MIT 协议与第三方致谢。

**不包含** SenseVoice / `transcribe.cpp` / `transcribe-cli` 的代码、资源、下载地址、设置项或界面入口。旧配置里的 `sensevoice` / `openai-whisper` 引擎值会安全归一为 `auto`。

## 目录

```
nsh.json / nsh.lock          NSH 清单与锁定（nsh-ui 0.2.1、本地 nshm）
App.tsx                      入口：Window、竖向 Tabs、应用菜单、Toaster、翻译
App.test.tsx                 无界面 UI 流程测试（10 项）
test-fixtures/               测试用 4 字节占位视频（layout-check.mp4，不参与运行）
src/
  types.ts / store.ts        类型与全局信号（配置、队列、日志、资源、下载、页面）
  lib/                       native 封装、AI 请求、导入、流水线、取消、格式化、审批规则
  screens/Tasks|Settings|Logs|About.tsx
  components/                页面标题、确认弹窗、详情侧栏（仅业务组合）
ext/videoairename-native/    薄 Rust 扩展：JSON 路由 Native.request(route, body)
  src/{config,naming,tools,media,rename,resources,jobs,dto,lib}.rs
  src/speech/{mod,tinyasr,whisper,subtitle}.rs
ext/vendor/tinyasr/          上游固定提交源码（Apache-2.0）
DESIGN.md                    设计系统、动效清单、最终验证记录
THIRD-PARTY-NOTICES.md       第三方组件与许可说明
```

## 开发与运行

要求 NSH `0.12.0`（当前开发环境 `nsh 0.12.0 (7b4d3a7)`）与 Rust 工具链；本机另需 `ffmpeg` / `ffprobe` 在 PATH 或设置中指定路径。

```powershell
nsh run                       # Windows 开发宿主，TSX 热更新、Rust 变更自动重启
nsh check                     # Rust 检查 + TSX 类型检查
nsh build                     # 打包 TSX（同时校验 nsh.json capabilities）
nsh test                      # cargo test + 所有 *.test.tsx
nsh package --target windows  # 产出 Windows 安装/可执行包
```

测试会读写配置，建议用隔离数据目录避免影响开发宿主里的设置：

```powershell
$env:VAIR_DATA_DIR = "E:\AI\videoAIrename\.nsh\test-data"
nsh test
```

### 数据目录与权限

数据根目录优先 `VAIR_DATA_DIR`，其次可写的 `<程序目录>/vair-app`，再回退到 NSH `data_dir()/vair-app`。目录内包含 `settings.json`、`temp/`、`cache/`、`models/tinyasr/`、`models/whisper/`、`engine/whisper/`。

`nsh.json` 的 `capabilities` 显式声明了 TSX 用到的权限：

- `network.hosts: ["*"]`：访问任意 OpenAI 兼容 AI 服务（地址由用户在设置中填写）；
- `fs.read: ["/"]`（Windows 上代表本地所有盘符）：导入扫描、文件存在性检查；文件写入与更名由原生扩展执行；
- `picker`：文件/文件夹/保存对话框；`clipboard`：复制路径；`application`：应用菜单；`windows`：主窗口与对话框。

## 转写与资源

- TinyASR 源码固定在 commit `c2e03f26442ab2e4b9e14c3919a85eede2f86d84`（API version 10）；模型文件**不打包**，由设置页按需从同一 commit 的固定地址下载到 `models/tinyasr/`：
  `https://raw.githubusercontent.com/dkaraush/tinyasr/<commit>/models/{pack}.tzf.gz`、`silero_vad.onnx.gz`、`tinylid.bin.gz`。
- 下载使用 `.part` 临时文件，流式解压并限制解压体积，校验通过后原子移动；失败/取消清理临时文件。
- 显式 `tinyasr` 缺少语言包、VAD 或所需 `tinylid.bin` 时不会回退 Whisper；转写错误作为警告展示并继续视觉分析。
- Whisper 保持原型行为：whisper-cli 参数拆分、Silero VAD 占位符、openai-whisper JSON 转 SRT。本仓库不分发 Whisper 二进制与模型。

## 验证记录（2026-12-31）

| 项目 | 结果 |
| --- | --- |
| `nsh check` | 通过（无类型错误） |
| `nsh build` | 通过 |
| `nsh test` | 44 项通过（Rust 22 + TSX 22，含 App 10、AI 11、审批规则 1） |
| `cargo clippy --all-targets -- -D warnings` | 通过（仅上游 vendored tinyasr 自身一条 dead_code 提示，不作为本 crate 警告） |
| `nsh package --target windows` | 通过：`.nsh/out/videoAIrename/`（含 `videoAIrename.exe`）与 `.nsh/out/videoAIrename.zip`（约 19 MB）；已启动打包后的 exe，窗口标题为 `videoAIrename`，`VAIR_DATA_DIR` 数据目录正常创建。安装包 `.iss` 已生成，但本机未安装 Inno Setup 6，未构建安装程序 |
| 真实 Windows 截屏检查 | 浅色/深色、1280×820 与 960×640、`Tree` 侧边栏（设置分组展开与分节选中）、左右侧栏折叠状态、三点菜单、右侧详情栏（`nsh test --target windows`） |
| 真实 E2E（隔离数据目录） | 合成中文 TTS 视频 → TinyASR zh 真实转写 → 抽 5 帧 → 桩 AI → 在右侧详情栏编辑标题 → 保存并在侧栏审批更名 → 校验 NFO/SRT → 撤销恢复 |
| 真实模型下载 | TinyASR zh 语言包、Silero VAD、tinylid 通过应用设置页真实下载并校验就绪 |

未实测：真实外部 AI 服务（E2E 使用本地桩响应验证请求体、鉴权头与响应解析）、真实 whisper-cli / openai-whisper 路径（本机无 Whisper 资源）、长视频、macOS/Linux/Web 目标。

## 第三方

见 [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md)。

## 许可证

本项目源代码基于 [MIT License](LICENSE) 发布。

作者：xiaoweo233 · 项目地址：<https://github.com/xiaoweo233/video-ai-rename>
