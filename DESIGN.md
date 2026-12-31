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

- 根：`App.tsx` → `<Window id="main" title="videoAIrename" defaultSize={{width:1280,height:820}} minSize={{width:960,height:640}}>` → 左侧 `Tree` 导航栏 + 右侧内容面板，`Toaster` 挂在根部（右下角）；`Menu.setApplicationMenu` 提供文件/编辑/视图/窗口菜单；`setTranslator` 把 `nsh-ui` 内置词（加载中、关闭、月份、无匹配项等）翻译为中文。
- 左侧导航使用官方 `Tree`：顶层为「任务」「设置」「日志」；「设置」是 folder，展开后包含「AI 接口」「命名与提示词」「语音转写」「模型与引擎」子项。`Tree` 受控 `expanded`/`selected`，`renderItem` 绘制图标、标签与任务/日志计数；设置页当前分区由 store 的 `settingsSection` 持有，选中树子项即切换设置页内容，设置页不再内置第二套 Tabs。初始只显示三个顶层项，点击「设置」会展开并进入设置页，随后自动高亮当前分区子项。侧栏折叠为 `w-14` 图标栏时使用 `Button` 图标入口（任务/设置/日志）并提供完整 `accessibilityLabel`，展开后恢复 `Tree` 与之前的分组展开状态。
- 导航（`Tree` 侧栏）：
  - `tasks` 任务：页头单行工具栏（`PageHeader` 的 actions 自动换行）依次为添加视频、添加文件夹、开始全部、批量通过（N）、取消全部、清空队列与三点菜单；「仅预览（不落盘）」仅存在于三点菜单的 `DropdownMenuCheckboxItem` 中，未开启时按钮为描边，开启后按钮变 secondary 且页头说明追加「仅预览（不落盘）」。任务内容区用 `ResizablePanelGroup` 分为左侧队列与右侧详情侧栏：队列上方有一行项目计数与视图切换 `DropdownMenu`（`DropdownMenuRadioGroup` 选项「图标」/「信息列表」，触发器显示当前视图，默认信息列表），视图选择由 store 持有；「信息列表」为原有的富信息行（缩略图、元数据、建议、进度、行内操作），「图标」为 Explorer 风格缩略图网格——按主区 `onLayout` 宽度计算列数与卡片宽度，用 `List` 按行虚拟化、行内 `Each` 渲染卡片，卡片显示缩略图/文件名/状态/进度/建议名，点击卡片选中条目并展开右侧详情栏（详情栏操作条覆盖开始/取消/重试/重新处理/撤销/忽略/移除等状态操作，保证图标视图下功能完整）。右侧 `ResizablePanel` 固定宽度（默认 330，可拖动 260–560），折叠为 44 的窄栏并提供「展开详情栏」按钮；点击条目「详情」选中该条目并展开侧栏，选中条目的「详情」按钮呈 secondary；无选中时侧栏显示 `Empty` 占位。
  - `settings` 设置（含树子项 `settings/api|naming|transcribe|resources`）：AI 接口、命名与提示词、转写、模型与引擎；未保存时页头显示「未保存」`Badge`，API 地址非法时用 `FieldError` 内联提示。
  - `logs` 日志：虚拟化日志列表、级别 `Select` 过滤、导出、清空；内存保留最近 5000 条。
- 页面只做组合，基础控件全部来自 `nsh-ui`：`Button`、`Badge`、`Card`、`Input`、`Textarea`、`Field`/`FieldError`、`Select`、`Combobox`、`NumberInput`、`Switch`、`Tree`、`Dialog`、`AlertDialog`、`DropdownMenu`/`DropdownMenuCheckboxItem`、`ResizablePanelGroup`/`ResizablePanel`、`Progress`、`Alert`、`Empty`、`Item`、`ScrollArea`、`DescriptionList`、`Toaster/toast`。不自行实现按钮、输入框、下拉框或弹窗。
- 原生布局原语只用于排布与滚动：`View`、`Text`、`List`、`Image`；不手写基础控件外观。
- 所有状态由 `src/store.ts` 的 signal 持有，页面通过导出的读取函数/动作访问；`List` 行内不创建 signal，按条目 id 读写；任务页的选中项、详情栏折叠与宽度为任务页局部 signal。
- 右侧详情侧栏（`src/components/TaskDetailPanel.tsx`）：不再是模态弹窗，随选中条目实时更新；`ScrollArea` + `DescriptionList` 展示缩略图、媒体信息、转写引擎/语种、警告与错误；可编辑时在标题栏下方固定显示「保存修改」「通过并更名」操作条（避免被右下角 Toast 遮挡），表单提供标题/简介/标签 `Field`，并支持复制路径；仅预览结果只读、不落盘并提供说明；移除当前条目或清空队列时清除选中并回到占位态；转写不可用等非致命问题用 `Alert warning` 展示并继续流程。

## 动效清单（Motion inventory）

动效以 `nsh-ui` 组件内建为准；本应用仅新增左侧导航折叠的宽度过渡，并遵循库的减弱动态设置。

| 界面/状态变化 | 工具（nsh-ui 内建 / 应用过渡） | 说明 |
| --- | --- | --- |
| 侧栏 `Tree` 选择/展开与页面切换 | `Tree` 行选中/hover/focus、展开箭头旋转与子项增减 | 设置 folder 展开显示四个设置分区；选中子项切换页面内容 |
| 左侧导航折叠/展开 | `transition-all duration-200` 宽度过渡 | `w-52` Tree ↔ `w-14` 图标栏，图标栏按钮保持 Tab/键盘可达 |
| 右侧详情栏折叠/展开与宽度拖动 | `ResizablePanelGroup`/`ResizablePanel` 手柄与布局 + 折叠 rail | 拖动时显示库的手柄指示，宽度记忆在任务页 signal |
| 选中条目详情 | `ResizablePanel` 内容随选中 id 重建（`Each` keyed），`Button` secondary 状态 | 表单草稿按条目重置，避免串值 |
| 按钮悬停、按下、加载 | `Button` 状态样式 + 轻微下沉；`loading` 时显示旋转图标 | 减弱动态时取消位移 |
| 开关/复选切换 | `Switch` 滑块滑动；`DropdownMenuCheckboxItem` 勾选 | 预览开关由 store 持有 |
| 下拉选择、菜单、弹层 | `Select`/`Combobox` 弹层增长动画；`DropdownMenu` 展开/收起 | 触发器 slot 自动管理展开态 |
| 确认对话框 | `AlertDialog` 淡入与面板缩放，关闭反向 | Escape/遮罩/按钮关闭由库负责 |
| 下载/转写/AI 进度 | `Progress` 填充平滑过渡；未知总时长时 `indeterminate` 平移 | 减弱动态时静止并降低透明度 |
| 提示消息 | `toast` 进入/退出与计时条 | 成功/失败/警告使用 kind |
| 列表滚动与数据更新 | `List` 虚拟化回收 | 行内仅用 item accessor 读数据 |

## 可访问性

- 每个输入/选择都有 `FieldLabel` + `accessibilityLabel`；图标按钮带 `accessibilityLabel`。
- 所有操作可用 Tab/方向键/Enter/Space/Escape 完成；对话框焦点由 `Dialog`/`AlertDialog` 锁定并归还。
- 状态不只靠颜色：`Badge` 带文字，`Alert` 带标题与说明，错误文本放在条目内和 toast 中。
- 减弱动态：依赖 `nsh-ui` 的 reduced-motion 行为，不写自定义动画。

## 收尾核对与验证记录（2026-12-31）

验证环境：Windows 桌面（PowerShell 7）、NSH `0.12.0 (7b4d3a7)`、`nsh-ui` 0.2.1；真实平台截图通过 `nsh test <visual> --target windows` 获取（1280×820 浅/深色 `Tree` 侧栏、设置分组展开与 AI 接口/语音转写分区、日志与任务页、左右侧栏折叠、三点菜单、右侧详情栏，以及 960×640 布局）。

- **圆角与边框**：通过。全部来自 `nsh-ui` 组件（Card、Input、Alert、Badge、Button、Tree、DropdownMenu、ResizablePanel 手柄），无页面级圆角/边框覆盖；任务页主页与右侧详情栏用 `ResizablePanelGroup` 手柄细线分隔，折叠 rail 与图标栏用 `border-border`。
- **字体层级**：通过。任务页标题、工具栏按钮（`size="sm"` 统一高度）、条目文件名/状态徽标/元信息、右侧详情标题与字段层级清楚；`Tree` 侧栏父子行层级、选中态与计数清晰；1280 与 960 宽度下无横向溢出。
- **间距与对齐**：通过。顶部工具栏在 1280 宽度与标题同处一行；960 宽度下标题独占首行、工具栏按钮整体换到第二行并右对齐；`Tree` 行图标/标签/计数与折叠 rail 图标居中对齐；右侧详情栏 330 默认宽度下字段与操作条对齐；960 宽度下队列条目操作可单行排列。
- **颜色**：通过。页面仅使用语义 token 类（`bg-background`、`bg-card`、`bg-muted`、`text-foreground`、`text-muted-foreground`、`border-border`、`text-destructive` 等），无原始十六进制/RGBA；任务页与 `Tree` 侧栏浅色/深色截图下文字、选中行前景、徽标与手柄均清晰可读。
- **状态**：通过。空态（队列/未选择任务/日志/筛选无结果）、禁用按钮、进度、Alert 警告与错误、Toast、仅预览徽标与页头提示、选中条目的「详情」secondary 状态、设置「未保存」徽标与 `FieldError` 内联错误均在测试或截图中呈现。
- **悬停/按下/焦点**：由 `nsh-ui` 组件内建状态样式与焦点环提供（含 `Tree` 行 hover/selected/focus）；本轮以真实平台静帧截图与 headless 按压操作验证可用性，未逐帧录制悬停与焦点环动画。
- **动效**：逐项对应动效清单：
  - `Tree` 侧栏选择/展开与页面切换、左侧导航折叠/展开 —— App 测试点击折叠/展开并在折叠态切换任务/设置；测试展开设置并进入语音转写/模型与引擎分区；截图确认行选中、分组展开与图标栏。
  - 右侧详情栏折叠/展开与选中详情 —— App 测试折叠/展开、点击详情显示条目并在移除后回到占位态；真实 E2E 在侧栏编辑、保存、审批并跟随撤销更新。
  - `ResizablePanel` 拖动手柄 —— 真实 Windows 截图中可见分隔线与可拖区域；本轮未自动化拖动宽度测试（手柄行为由 `nsh-ui` 提供）。
  - `Select` 弹层与选择 —— 设置预设 Select、日志级别 Select 测试（过滤列表并出现空筛选态）。
  - `DropdownMenuCheckboxItem` —— App 测试打开三点菜单切换仅预览并验证页头说明变化。
  - 队列视图切换（`DropdownMenuRadioGroup`）—— 视图菜单提供「图标」/「信息列表」并保持单选；图标网格与信息列表共用队列与右侧详情数据，网格按 `onLayout` 宽度重排。
  - `AlertDialog` —— App 测试确认清空日志、恢复默认确认弹窗。
  - `Progress` —— 真实 TinyASR 转写 E2E 期间显示阶段进度；下载行具备进度条与取消。
  - `Toast` —— App/E2E 测试确认保存、导入、下载、错误等提示出现；详情栏操作条上移到标题下方，避免与右下角 Toast 重叠。
  - `List` 虚拟化 —— 日志列表与任务队列使用 `List`；日志过滤测试确认列表更新。
  - 未单独做屏幕阅读器与 reduced-motion 自动验证；左侧折叠宽度过渡未单独校验减弱动态分支。
- **功能与安全测试**：`nsh check`、`nsh build`、`cargo clippy --all-targets -- -D warnings` 通过；`nsh test` 44 项通过（Rust 22 + TSX 22：App 10 + AI 11 + 审批规则 1）；`nsh package --target windows` 通过并生成 `.nsh/out/videoAIrename/` 与 `.nsh/out/videoAIrename.zip`（安装程序未构建，本机缺少 Inno Setup 6）。真实 E2E 使用合成中文 TTS 视频、TinyASR zh 真实转写与桩 AI 响应，验证了顶部工具栏添加视频、右侧详情栏编辑标题/保存/审批更名、NFO/SRT 生成与撤销恢复；此前已验证仅预览只读与重新处理、转写缺失时仅视觉分析不写 SRT。真实外部 AI、真实 Whisper 路径与长视频未实测。
