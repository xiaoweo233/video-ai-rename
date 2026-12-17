# AGENTS.md — video-ai-rename 工作区约定

## 项目
Rust + GPUI Kit（gpui-kit 1）桌面应用「视频 AI 改名器」，Windows x64。`src/core/` 是从 `原型/`（Tauri 后端）移植的业务核心；`src/app/` 是 GPUI Kit 界面；`原型/` 仅作参考保留。

## 命令
- `cargo check --locked` / `cargo test --locked --lib` / `cargo build --release --locked`（本机走 `.cargo/config.toml` 的 rsproxy 镜像）
- driver 冒烟：`GPUI_KIT_DRIVER=stdin`（PowerShell `$env:GPUI_KIT_DRIVER="stdin"`）配合 `cargo run --features driver -- ...`
- 本机只留源码：交付前删除 `target/` 与 exe/zip；构建产物只发布到 GitHub Releases。
- 每次改动完成写 `.AI/年-月-日.md` 并创建 git commit。

## 约定
- 中文交流与中文界面文案；界面只用 `cx.theme()` 语义 token，不写 hex/rgb。
- 不发明 gpui-kit API：查 `Cargo.lock` 锁定的 gpui-kit 1.0.0 源码（`C:Userseng2.cargoegistrysrcsproxy.cn-*gpui-kit-1.0.0`）或 gpui-kit.com 文档。
- 工作流 CI 中移除 `.cargo/config.toml` 以走 crates.io；本机保留镜像。

## 踩过的坑
- （待补充）
