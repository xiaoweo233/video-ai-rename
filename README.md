# 视频 AI 改名器（video-ai-rename）

使用AI给视频文件批量重命名

用 Rust + [GPUI Kit](https://gpui-kit.com) 重写的桌面应用：导入视频后提取关键帧、可选语音转写，交给 OpenAI 兼容的视觉模型分析内容，给出中文标题/简介/标签建议，再经你确认后把文件改名为规范名称并归档 NFO/SRT。

> 本仓库的 `src/core/` 业务核心移植自 `原型/`（Tauri 后端）的 Rust 代码，界面层 `src/app/` 是全新的 GPUI Kit 原生实现；`原型/` 仅作参考保留，不参与构建。

## 下载

安装包只通过 GitHub Actions 构建并发布，不提交到仓库：

- **Releases**：<https://github.com/xiaoweo233/video-ai-rename/releases> — 下载 `video-ai-rename-windows-x64.zip`，解压后运行 `video-ai-rename.exe`。
- **Actions** 的每次构建也会上传同名 artifact（保留 14 天）。

## 功能

- **队列**：添加视频文件/文件夹（可选递归子目录）、单个或批量开始分析、预览模式（只分析不自动改名）、取消、移除、清空；按状态给出通过/忽略/撤销等操作。
- **AI 分析**：从关键帧与可选语音转写文本生成标题、简介与标签；支持提示词预设；API 地址/密钥/模型可配置，可测试连接、拉取模型列表。
- **命名与归档**：日期/原片名/处理标记开关、跳过已处理文件、NFO、SRT、自动通过。
- **语音转写**：支持 whisper.cpp（CUDA 版引擎、多种 ggml 模型、可选 VAD）与 SenseVoice（transcribe-cli）；在设置页检查并下载引擎/模型。
- **设置**：全部选项集中管理，保存到程序同目录 `vair-app/settings.json`；恢复默认设置会二次确认。
- **日志**：实时记录运行日志，可导出为文本文件。

## 系统要求

- Windows 10/11 x64（当前只构建这一平台；核心里的 Win32 文件移动/撤销逻辑也是 Windows 专用的）。
- [ffmpeg / ffprobe](https://ffmpeg.org/)：放在 PATH 中，或在「设置 → 依赖与模型」填写路径。
- 一个 OpenAI 兼容的视觉模型 API（`base_url`、`api_key`、`model`）。
- 语音转写引擎/模型按需在设置页下载，或手动指定已有路径。

## 使用

1. 打开「设置 → AI 接口」，填写 API 地址、密钥、模型，点「保存并测试连接」；可点「拉取模型列表」选择模型。
2. 按需在「设置 → 依赖与模型」检查 ffmpeg/ffprobe 与转写资源。
3. 回到「队列」，添加视频文件或文件夹。
4. 点单个条目的「开始」或工具栏「开始全部」；默认分析完成后进入「待确认」，由你「通过」改名或「忽略」；开启「自动通过」则会自动改名。
5. 改名可在本次运行内「撤销」；NFO/SRT 与改名结果一同写入。
6. 「日志」页可查看运行记录并导出。

## 开发

```powershell
cargo check
cargo test --lib
cargo run
```

- 本仓库 `.cargo/config.toml` 使用 rsproxy 国内镜像；CI 中会移除该文件改用 crates.io。
- 本机 Windows 若遇到 MSVC `cl.exe` 编译 `ring` 失败（D8050 等），请先在「x64 Native Tools Command Prompt」/ 已 `vcvars64.bat` 的环境中构建，并可设置 `CARGO_PROFILE_DEV_DEBUG=0` 关闭调试信息。
- 需要 Rust stable（edition 2024）。

### UI 冒烟（GPUI Kit driver）

```powershell
$env:GPUI_KIT_DRIVER = "stdin"
"find role:button`nclick label:设置`nscreenshot .AI\tmp\settings.png" | cargo run --features driver
```

Windows 下 driver 可以查找/点击控件，但不支持截图；视觉检查需看真实窗口。

## 项目结构

```
src/
  main.rs            程序入口（windows_subsystem = "windows"）
  lib.rs             库入口，重导出 core 与 app
  core/              业务核心（从原型移植）：ai、config、dependencies、pipeline、queue、rename、state、transcribe、types
  app/               GPUI Kit 界面
    mod.rs           AppView：侧栏导航、状态栏、事件泵、启动流程
    queue.rs         队列页（含 item_detail.rs 详情面板）
    settings.rs      设置页（含 settings_form.rs 表单）
    logs.rs          日志页
    bridge.rs        后台任务与 UI 线程桥接、rfd 文件对话框
    dialogs.rs       确认框与通知辅助
    format.rs        纯格式化函数
原型/               旧 Tauri 后端参考代码，不参与构建
.github/workflows/windows-release.yml   CI 测试 + Release 构建
.AI/                 开发记录（按日期）
```

## 配置与数据位置

- 设置：`<exe 所在目录>/vair-app/settings.json`（损坏时不会覆盖，启动会报错并退出，请备份后修复）。
- 转写引擎与模型：`<exe 所在目录>/vair-app/` 下的 `engine/`、`models/`、`whisper/` 等子目录。
- 便携版即解压目录；请确保目录可写。

## 已知限制

- 仅支持 Windows x64。
- 提示词预设可应用与保留，但不能在界面内新建/编辑/删除预设（保存在设置文件里）。
- 语音转写依赖外部引擎与模型下载，网络不可用时对应功能不可用；视觉分析会继续。
- 界面不显示缩略图（后端仍提供 `get_thumbnail` 能力，未在界面使用）。
- 改名撤销只在本次运行内有效。

## 许可

MIT
