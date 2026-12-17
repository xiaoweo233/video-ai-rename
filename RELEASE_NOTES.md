# 视频 AI 改名器 v0.1.1（Windows x64 便携版）

## 本次更新

- **队列缩略图**：条目直接显示视频关键帧缩略图，分析后自动生成；没有缩略图时显示占位图标。
- **AI 建议上移到条目**：文件名下方直接显示 AI 建议名称，详细查看模式下同时展示简介和标签，不用再打开右侧栏找建议。
- **三种查看模式**：队列工具栏新增「查看」下拉菜单，可切换大图标、小图标、详细信息。
- **队列顶部 Toolbar**：新增搜索（文件名 / AI 建议）、撤销最近一次改名、全部通过、回到顶部、详情折叠按钮。
- **右侧详情折叠**：详情栏可以收起，给队列留出更大空间。
- **日志筛选与搜索**：日志页支持按级别（全部 / DEBUG / INFO / WARN / ERROR）筛选，并可按内容或条目 ID 搜索。
- **界面组件化**：继续使用 gpui-kit 的 Sidebar、Toolbar、DropdownButton、Tag、Empty、GroupBox、DescriptionList、DataTable 等组件。
- **下载加速**：统一分片下载器支持多源探测、Range 并行分片、失败重试和单流回退，模型与引擎下载更快更稳。


## 修复

- **导入视频后崩溃**：缩略图任务改走 tokio runtime（`bridge::run_async`），修复「there is no reactor running」panic。
- **队列缩略图空白**：把 data URI 缩略图 base64 解码后交给 GPUI `Image::from_bytes` 渲染。
- **debug 构建启动栈溢出**：`build.rs` 为 Windows 可执行文件预留 16MB 栈。

## 安装使用

解压 `video-ai-rename-windows-x64.zip` 后运行 `video-ai-rename.exe`。
需要 Windows 10/11 x64，并自备 ffmpeg / ffprobe（可放在 PATH 或在设置页指定路径）与 OpenAI 兼容的视觉模型 API。

设置与转写模型保存在程序同目录的 `vair-app/` 文件夹内。

## 构建

由 GitHub Actions `windows-latest` 使用 Rust stable（MSVC）执行 `cargo build --release --locked` 构建。