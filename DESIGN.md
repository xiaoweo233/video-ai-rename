# videoAIrename 设计说明

## 设计目标

面向桌面（Windows 优先，同时保留 NSH 桌面/Web 输入习惯）的视频归档工具：导入视频 → 语音转写 → 抽帧 → AI 生成归档名/简介/标签 → 人工审批或自动更名，并安全写入 NFO/SRT、可撤销。界面语言为中文。

## 目标平台与密度

- 主目标：Windows 桌面（鼠标 + 键盘），主窗口默认 1280×820、最小 960×640。
- 信息密度：紧凑而可读；列表行承载状态、进度、缩略图、建议和操作。
- 交互约定：所有操作可键盘到达，焦点环由 `nsh-ui` 提供；危险操作（恢复默认、清空队列/日志）先确认。

## 视觉系统

- 主题：`nsh-ui` 0.2.1 默认 neutral 主题（浅色/深色由库跟随系统外观），不新增自定义主题文件。
- 颜色：只用语义 token 类：`bg-background`、`bg-card`、`bg-muted`、`text-foreground`、`text-muted-foreground`、`text-primary`、`text-primary-foreground`、`border-border`、`text-destructive`、`bg-destructive` 等；禁止在页面里写十六进制或 RGBA 颜色。
- 字体：继承 `nsh-ui` 与 NSH 默认字体层级；标题用 `CardTitle`/`DialogTitle`，说明用 `text-sm text-muted-foreground`，代码/路径可加 `font-mono`（如可用）或普通文本换行；不使用自定义字体文件。
- 间距：Tailwind 4px 刻度（`gap-2`=8、`gap-3`=12、`p-4`=16、`gap-6`=24）。
- 圆角：由 `nsh-ui` 组件内部 token 管理（`--radius`），页面不覆盖圆角。
- 图标：只用 `nsh-ui` 的 `Icon` 与 `IconName`（`plus`、`folder`、`upload`、`settings`、`activity`、`file`、`trash-2`、`check`、`x`、`info`、`triangle-alert` 等），不用字符或 emoji 充当图标。

## 应用结构

- 根：`App.tsx` → `<Window id="main" title="videoAIrename" defaultSize={{width:1280,height:820}} minSize={{width:960,height:640}}>` → 竖向 `Tabs` 外壳（左侧导航栏 + 右侧内容面板），`Toaster` 挂在根部；`Menu.setApplicationMenu` 提供文件/编辑/视图/窗口菜单；`setTranslator` 把 `nsh-ui` 内置词（加载中、关闭、月份、无匹配项等）翻译为中文。
- 导航（`Tabs` 竖向，`variant="line"`）：
  - `tasks` 任务（`activity`）：队列、导入、批量开始/取消/审批、逐条操作、详情对话框。仅预览结果只读展示、不可编辑/提交/落盘，关闭开关后「重新处理」才会正式执行。
  - `settings` 设置（`settings`）：AI 接口、命名与提示词、转写、模型与引擎；内层横向 `Tabs` 分节；未保存时页头显示「未保存」`Badge`，API 地址非法时用 `FieldError` 内联提示。
  - `logs` 日志（`file`）：虚拟化日志列表、级别 `Select` 过滤、导出、清空；内存保留最近 5000 条。
- 页面只做组合，基础控件全部来自 `nsh-ui`：`Button`、`Badge`、`Card`、`Input`、`Textarea`、`Field`/`FieldError`、`Select`、`Combobox`、`NumberInput`、`Switch`、`Tabs`、`Dialog`、`AlertDialog`、`DropdownMenu`、`Progress`、`Alert`、`Empty`、`Item`、`ScrollArea`、`DescriptionList`、`Toaster/toast`。不自行实现按钮、输入框、下拉框或弹窗。
- 原生布局原语只用于排布与滚动：`View`、`Text`、`List`、`Image`；不手写基础控件外观。
- 所有状态由 `src/store.ts` 的 signal 持有，页面通过导出的读取函数/动作访问；`List` 行内不创建 signal，按条目 id 读写。
- 详情对话框：`Dialog` + `ScrollArea` + `DescriptionList` 展示缩略图、媒体信息、转写引擎/语种、警告与错误；可编辑时提供标题/简介/标签 `Field`，并支持复制路径。转写不可用等非致命问题用 `Alert warning` 展示并继续流程。

## 动效清单（Motion inventory）

动效全部由 `nsh-ui` 组件内建，并遵循库的减弱动态设置；应用不新增自定义动画或原始时长。

| 界面/状态变化 | 工具（nsh-ui 内建） | 说明 |
| --- | --- | --- |
| 导航切换任务/设置/日志 | `Tabs` 选中指示条滑动 + 内容显隐 | 内容按选中状态挂载/释放 |
| 按钮悬停、按下、加载 | `Button` 状态样式 + 轻微下沉；`loading` 时显示旋转图标 | 减弱动态时取消位移 |
| 开关/复选切换 | `Switch` 滑块滑动、`Checkbox` 勾选 | 受控值由 store/页面 draft 持有 |
| 下拉选择、菜单、弹层 | `Select`/`Combobox` 弹层增长动画；`DropdownMenu` 展开/收起 | 触发器 slot 自动管理展开态 |
| 详情、确认、保存预设对话框 | `Dialog`/`AlertDialog` 淡入与面板缩放，关闭反向 | Escape/遮罩/按钮关闭由库负责 |
| 下载/转写/AI 进度 | `Progress` 填充平滑过渡；未知总时长时 `indeterminate` 平移 | 减弱动态时静止并降低透明度 |
| 提示消息 | `toast` 进入/退出与计时条 | 成功/失败/警告使用 kind |
| 列表滚动与数据更新 | `List` 虚拟化回收 | 行内仅用 item accessor 读数据 |

## 可访问性

- 每个输入/选择都有 `FieldLabel` + `accessibilityLabel`；图标按钮带 `accessibilityLabel`。
- 所有操作可用 Tab/方向键/Enter/Space/Escape 完成；对话框焦点由 `Dialog`/`AlertDialog` 锁定并归还。
- 状态不只靠颜色：`Badge` 带文字，`Alert` 带标题与说明，错误文本放在条目内和 toast 中。
- 减弱动态：依赖 `nsh-ui` 的 reduced-motion 行为，不写自定义动画。

## 收尾核对与验证记录（2026-12-31）

验证环境：Windows 桌面（PowerShell 7）、NSH `0.12.0 (7b4d3a7)`、`nsh-ui` 0.2.1；真实平台截图通过 `nsh test <visual> --target windows` 获取（1280×820 浅/深色任务、设置 AI/语音转写/非法 URL、日志浅/深色，以及 960×640 任务页）。

- **圆角与边框**：通过。全部来自 `nsh-ui` 组件（Card、Input、Alert、Badge、弹窗），无页面级圆角/边框覆盖；截图中卡片、输入框、虚线空态边框一致。
- **字体层级**：通过。页面标题粗体 760 级、分组标题 `CardTitle`、字段标签、正文与 `text-sm text-muted-foreground` 说明层级清楚；日志与设置路径无溢出。
- **间距与对齐**：通过。页头、筛选栏、卡片 4px 刻度一致；960×640 下导航、工具栏、空态与输入框仍完整可用。
- **颜色**：通过。页面仅使用语义 token 类（`bg-background`、`bg-card`、`bg-muted`、`text-foreground`、`text-muted-foreground`、`border-border`、`text-destructive` 等），无原始十六进制/RGBA；浅色与深色截图下正文、说明、警告/错误徽标均清晰。
- **状态**：通过。空态（任务/日志/筛选无结果）、禁用按钮、下载/转写进度、Alert 警告与错误、Toast、仅预览徽标、设置「未保存」徽标与 `FieldError` 内联错误均在测试或截图中呈现。
- **悬停/按下/焦点**：由 `nsh-ui` 组件内建状态样式与焦点环提供；本轮以真实平台静帧截图与 headless 按压/键盘标签操作验证可用性，未逐帧录制悬停与焦点环动画。
- **动效**：逐项对应动效清单：
  - 导航 `Tabs` 切换 —— App 测试点击任务/设置/日志；截图确认选中指示条。
  - `Select` 弹层与选择 —— 设置预设 Select、日志级别 Select 测试（过滤列表并出现空筛选态）。
  - `Dialog` / `AlertDialog` —— 预览 E2E 打开详情、只读校验并关闭；App 测试确认清空/恢复默认确认弹窗。
  - `Switch` —— 预览 E2E 切换仅预览开关并观察提交按钮出现/隐藏。
  - `Progress` —— 真实 TinyASR 转写 E2E 期间显示阶段进度；下载行具备进度条与取消。
  - `Toast` —— App/E2E 测试确认保存、导入、下载、错误等提示出现。
  - `List` 虚拟化 —— 日志列表与任务队列使用 `List`；日志过滤测试确认列表更新。
  - 以上由 `nsh-ui` 内建动效及减弱动态处理承担，应用未自定义动画；未单独做屏幕阅读器与 reduced-motion 自动验证。
- **功能与安全测试**：`nsh check`、`nsh build`、`cargo clippy --all-targets -- -D warnings` 通过；`nsh test` 40 项通过（Rust 22 + TSX 18）；`nsh package --target windows` 通过并生成 `.nsh/out/videoAIrename/` 与 `.nsh/out/videoAIrename.zip`，打包后的 `videoAIrename.exe` 启动正常（窗口标题 `videoAIrename`，隔离数据目录创建成功）；安装程序未构建（本机缺少 Inno Setup 6）。真实 E2E 使用合成中文 TTS 视频、TinyASR zh 真实转写与桩 AI 响应，验证了审批/更名/NFO/SRT/撤销、仅预览只读与重新处理、转写缺失时仅视觉分析不写 SRT。真实外部 AI、真实 Whisper 路径与长视频未实测。
