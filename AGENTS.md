# AGENTS.md — video-ai-rename 工作区约定

## 项目
Rust + GPUI Kit（gpui-kit 1）桌面应用「视频 AI 改名器」，Windows x64。`src/core/` 是从 `原型/`（Tauri 后端）移植的业务核心；`src/app/` 是 GPUI Kit 界面；`原型/` 仅作参考保留。

## 命令
- 本机编译：先 `cmd /c ".AI\tmp\check_env3.bat"`（vcvars64 + `CARGO_PROFILE_DEV_DEBUG=0` + `cargo check --offline`），看 `.AI/tmp/check5.log`。
- 测试：同环境 `cargo test --offline --lib`（勿加 `--locked`，除非 lock 已同步）。
- CI：`cargo test --locked --lib` → `cargo build --release --locked` → 打包 zip → tag `v*` 发布 Release。
- driver 冒烟：`GPUI_KIT_DRIVER=stdin` 配合带 `--features driver` 的 debug 构建；Windows driver 不支持截图。
- 本机只留源码：交付前删除 `target/` 与 exe/zip；构建产物只发布到 GitHub Releases。
- 每次改动完成写 `.AI/年-月-日.md` 并创建 git commit。

## 约定
- 中文交流与中文界面文案；界面只用 `cx.theme()` 语义 token，不写 hex/rgb。
- 不发明 gpui-kit API：查 `Cargo.lock` 锁定的 gpui-kit 1.0.0 源码（`C:\Users\feng2\.cargo\registry\src\rsproxy.cn-e3de039b2554c837\`）或 gpui-kit.com 文档。
- 工作流 CI 中移除 `.cargo/config.toml` 以走 crates.io；本机保留镜像。

## 踩过的坑
- **ring 0.17 C 编译失败**：无 vcvars 时 `cl.exe` 找不到 stddef.h（C1083）；有 vcvars 但带 debuginfo 时 D8050（命令行放不下调试记录）。解决：先 `vcvars64.bat`，再设 `CARGO_PROFILE_DEV_DEBUG=0`、`CARGO_PROFILE_RELEASE_DEBUG=0`。
- **git 推送**：本机直连 GitHub 超时，schannel/openssl 无凭据。需 repo-local `http.proxy=http://127.0.0.1:10101`、`https.proxy` 同值、`credential.helper=!gh auth git-credential`；不要改全局配置。`gh` 自身网络正常。
- **子智能体曾继承 plan mode**：exit_plan_mode 对子智能体不可用（human interaction unavailable），导致子智能体无法写文件；plan mode 解除后 send_message 让其继续即可。
- **gpui-kit API**：`IconName` 没有 `Download`（用 `ArrowDown`）、没有 `Trash`（用 `Delete`）；`Theme` 类型在 `gpui_kit::component::theme::Theme` 之外需查导出；`ElementId` 不支持 `(&str, String)`（支持 `(&str, usize)`、`(ElementId, impl Into<SharedString>)`）；`when/when_some` 在 `.id(...)` 后需 `FluentBuilder` trait 且 `Stateful` 上也生效。
- **GPUI 借用**：`render` 中先算好所有标量/克隆，再构建元素；返回 `impl IntoElement` 的方法会捕获 `&mut self` 借用，需尽早 `.into_any_element()` 或拆成纯函数。
- `run_blocking`/`run_async` 的 done 回调没有 `window`：需要 `window` 的操作（InputState::set_value、弹窗）放到 `cx.listener` 里；表单重建可 `form = None` 后在下一次 render 懒建。
- 窗口关闭前需 `.detach()` 的 `cx.spawn` 任务，注意不要持有会阻塞的锁。
- **read 工具有行数上限**：不传 `limit` 时大文件会被截断（约 1200 行）；改写整文件前务必确认 `totalLines` 与读到的行数一致，或用 `edit`/`apply_patch` 做局部替换，避免写回截断内容。
- **设置页表单**：`SettingsPage.form: Option<Entity<SettingsForm>>`，保存/重置成功后置 `None` 并在下一次 `render` 里懒重建（`cx.new` 需要 `window`）；`run_blocking`/`run_async` 的 done 回调里没有 `window`。
- **ModelProgress 的 model key**：`sensevoice-small`、`transcribe-cli`、`whisper-cli`、`whisper-vad`、`whisper-{tiny|base|small|large-v3|large-v3-turbo}`；下载 Whisper 模型读取的是**已保存**的 `settings.whisper_model`，界面提示先保存再下载。
