## ADDED Requirements

### Requirement: 右侧工作区文件与子 Agent 检视面板

桌面工作台 `src/workbench/inspector/` 检视面板层 SHALL 提供面向当前活动会话的右侧「文件 / 子 Agent」双标签检视面板，支持会话变更优先过滤、截断友好提示、目录变更色点聚合、单击直接打开代码审阅窗、悬浮 `@` 一键注入引用芯片以及子 Agent 详情入口。

#### Scenario: 右侧文件标签页筛选、截断提示、刷新与目录变更色点聚合
- **WHEN** 用户在右侧面板切换到「文件」标签页（默认聚焦「会话变更」并可切换至「工作区文件」）、输入路径关键字过滤、点击刷新按钮或折叠包含变更文件的子目录
- **THEN** 面板 MUST 调用 `workspace_files_list` 展示对应文件树，并在服务端返回 `truncated == true` 时显示明确友好的截断提示与总数统计
- **AND** 折叠的目录节点 MUST 聚合展示其子树内的修改、新增与删除状态色点，且在按关键字或「会话变更」筛选时自动过滤空目录并展开匹配子树

#### Scenario: 单击文件行直达代码审阅窗与悬浮 `@` 一键加入输入框引用芯片
- **WHEN** 用户在右侧文件树单击任意文件行（或触发键盘激活），或点击文件行尾的 `@` 引用按钮
- **THEN** 单击文件行 MUST 直接在代码审阅窗打开对应文件（不额外嵌套二次确认）
- **AND** 点击行尾 `@` 按钮 MUST 阻止冒泡（不触发打开代码审阅窗）并将该工作区相对路径注入当前会话的输入框引用芯片

#### Scenario: 右侧子 Agent 标签页展示委派列表、状态圆点、驱动徽章与详情入口
- **WHEN** 当前会话包含委派的子 Agent 记录且用户切换至右侧「子 Agent」标签页并点击任意子 Agent 条目
- **THEN** 面板 MUST 展示各子 Agent 的标题、运行/待审/待答/完成状态圆点（含运行中或待决门禁脉冲提示）、驱动徽章与最近摘要，并在无子代理时展示明确空态
- **AND** 点击任意子 Agent 条目 MUST 打开对应子 Agent 协同审阅弹窗

### Requirement: 双栏只读源码与 Split Diff 代码审阅工作台及双源加载

桌面工作台 `src/components/code/` 原语层与 `src/workbench/inspector/` 代码审阅弹窗层 SHALL 在严守 `styles -> components -> workbench` 单向分层与零 `innerHTML` 的前提下，提供兼容「内联直返 + `auriga-blob` 旁路双源」和「不可变历史轮次快照」的只读 `源码 / Split Diff` 双栏审阅工作台，并支持新版行号区间连选与 `@relative/path:Lstart-Lend` 引用回填。

#### Scenario: 顶栏仅保留源码与 Split 双视图及变更导航、上下文折叠、换行、搜索与 `[`/`]` 切换
- **WHEN** 用户打开代码审阅模态框并在顶栏切换视图模式、步进变更块、折叠或展开未修改上下文、开关自动换行、按 `⌘F`/`Ctrl+F`（或点击搜索图标）执行页内搜索并以 `Enter`/`Shift+Enter` 跳转、或按 `[` / `]` 切换文件
- **THEN** 顶栏 MUST 仅保留 `源码`（默认）与 `Split` 双视图切换，严禁出现单栏 Unified Diff 视图或任何工作区文件还原/写入按钮
- **AND** 变更块步进 MUST 定位至上一个/下一个变更块并显示游标计数；Split 视图在非搜索态下 MUST 自动折叠超过 5 行的连续未修改上下文并允许逐块或全量展开/收起；`⌘F`/`Ctrl+F` MUST 激活页内搜索框并按全局命中序号高亮定位，且搜索框打开时首按 `Esc` MUST 经 LIFO 焦点栈优先关闭搜索框而非关闭审阅窗

#### Scenario: 实时工作区双源透明加载、并发竞态隔离、安全拦截与已删文件引导
- **WHEN** 代码审阅窗处于实时工作区模式加载小文件（`<= 128 KiB`）、大文件（`128..=512 KiB`）、二进制文件、超限文件（`> 512 KiB`）或已删除文件，或在加载未完成时快速切换至另一文件
- **THEN** 当 `workspace_read_file` 返回内联 `content`/`baseContent` 时 MUST 直接渲染；当返回 `contentBlobId`/`baseContentBlobId` 时 MUST 自动通过 `HostPlatformPort`（`auriga-blob`）拉取全文；快速切换或关闭弹窗 MUST 中止并丢弃过期请求的返回
- **AND** 当 `isBinary == true` 或 `exceedsSizeLimit == true` 时 MUST 展示只读安全拦截卡片；当文件已删除且当前处于 `源码` 视图时 MUST 展示已删引导并提供一键切换至 `Split` 查看旧版基线代码的按钮

#### Scenario: 不可变轮次快照模式消费内联预览或 `diffBlobId` 并与实时工作区完全隔离
- **WHEN** 用户从时间线文件变更卡打开某历史轮次的文件审阅快照（包含 `FileDiffPayload` 内联 `preview` 与截断走 `diffBlobId` 旁路补丁两种场景）
- **THEN** 审阅窗 MUST 基于该不可变轮次快照数据解析渲染 `源码`（新版行内容）与 `Split`（旧/新对比）视图，且后续实时工作区的文件变更、还原或覆写 MUST NOT 篡改该历史快照内容
- **AND** 顶栏 MUST 显式标识当前处于「历史轮次快照 · 只读」模式，并将左侧目录树限定为该快照所含文件集合

#### Scenario: 新版行号单击与 `Shift + 单击` 区间连选生成 `@relative/path:Lstart-Lend` 引用且禁止旧版坐标引用
- **WHEN** 用户在 `源码` 视图或 `Split` 视图右栏（Working Tree / New）点击行号并配合 `Shift + 单击` 连选行区间，或尝试点击 `Split` 视图左栏（Base / Old）旧版删除行号
- **THEN** 点击与 `Shift + 单击` 新版行号 MUST 选中规范化后的闭区间并在底部弹出选区胶囊，展示 `@relative/path:Lstart` 或 `@relative/path:Lstart-Lend` 与选中行数，支持「复制选区」、「引用到输入框」（回填精确 `@relative/path:Lstart-Lend` 芯片）与「追问选区」（附带问题文本提交追问）
- **AND** `Split` 视图左栏旧版行号 MUST 保持不可交互的只读坐标展示，严禁将其作为 `@relative/path:L...` 当前文件引用坐标

### Requirement: 双栏子 Agent 协同审阅弹窗与 Esc 往返焦点栈

桌面工作台 `src/workbench/inspector/` SHALL 提供与代码审阅窗外壳 1:1 统一的双栏子 Agent 协同审阅弹窗，右侧主视口直接复用主/子共用受控 `TimelineView` 渲染器，并接入全局 LIFO `Escape` 焦点栈以支持从关联文件代码审阅窗原路返回子 Agent 弹窗。

#### Scenario: 双栏子 Agent 弹窗外壳统一、复用 `TimelineView`、4 档密度切换与取消归属提示
- **WHEN** 用户打开子 Agent 协同审阅弹窗并切换左侧子代理、调整顶栏 4 档展示密度（`expanded` / `all` / `compact` / `zen`）、使用 `[` / `]` 步进切换或查看底部工具范围与关联文件胶囊
- **THEN** 弹窗 MUST 保持与代码审阅窗统一的双栏结构与底栏规范，右侧主视口 MUST 直接复用受控 `TimelineView`（`isSubagent = true`）并支持复制完整委派对话文本
- **AND** 子 Agent 弹窗内 MUST NOT 提供独立的子代理停止按钮，当子 Agent 处于 `running` 状态时顶栏 MUST 显式提示「随主回合统一取消」

#### Scenario: 关联文件跳转代码审阅窗、「返回子 Agent」按钮与 `Esc` 往返栈及窄视口零溢出
- **WHEN** 用户在子 Agent 弹窗底部点击关联文件（或子代理时间线内的文件变更卡）打开代码审阅窗，随后点击顶栏「返回子 Agent」或按 `Esc` 键；并在 Obsidian / Slate / Daylight 三主题与 `390x600` 窄视口及 `chromium` / `webkit` 双内核下执行上述交互
- **THEN** 打开代码审阅窗时 MUST 记录来源 `returnToSubagentId`，点击「返回子 Agent」或按 `Esc`（在无页内搜索框展开时）MUST 关闭代码审阅窗并原路退回至原来源子 Agent 弹窗，再次按 `Esc` MUST 关闭子 Agent 弹窗
- **AND** 全部新增源码 MUST 严格零 `innerHTML`、零反向层导入，且在 `chromium` 与 `webkit` 双内核的常规与 `390x600` 窄视口下均保持零水平溢出（`scrollWidth <= clientWidth`）与零控制台未捕获错误
