# desktop-workbench Specification Delta

## ADDED Requirements

### Requirement: 多栏桌面工作台零预热会话管理、共享队列输入与高频零失焦

桌面多栏工作台 MUST 订阅实时会话摘要并支持在三栏导航与受控弹窗中新建、切换、归档筛选及带二次确认弹窗的彻底硬删除，按授予权限范围隐藏无权操作入口，且切换既有历史会话时 MUST 仅读取只读展示快照与侧表完成首屏加载及向上倒序分页而不拉起底层执行进程；新建会话挂流后、切换冷会话、主动或程序性聚焦输入框及键入草稿全过程均 MUST NOT 发送 `session_prewarm` 预热脉冲；底部悬浮输入坞 MUST 支持免顶号入队、取消运行、上传临时附件与释放租约，高频流式更新下输入框焦点 MUST 保持稳定且双内核无溢出。

#### Scenario: 会话树零进程首屏、共享队列、临时附件租约释放与双内核焦点零丢失

- **WHEN** 在多栏工作台中订阅会话列表、切换权限范围验证入口裁剪、创建并切换会话执行向上倒序分页、对活跃会话在运行中排队提交携附件提示词随后移除未发附件与取消运行、执行二次确认硬删除，并在持续高频流式增量下于输入框连续输入字符时
- **THEN** 浏览历史会话 MUST 零拉起执行进程；运行中输入 MUST 成功入队并递增排队计数；移除待发附件 MUST 触发释放临时租约；硬删除确认弹窗 MUST 无原生系统选择控件且删除后列表即时移除；输入框焦点在高频增量期间 MUST 保持连续稳定，双内核渲染全程无水平/垂直溢出与脚本错误

#### Scenario: 新建会话、冷会话切换、聚焦输入框与键入草稿全程零预热脉冲

- **WHEN** 在桌面工作台中分别执行新建会话（不发送提示词）、点击切换冷历史会话并向上分页浏览、程序性或用户主动点击/`Tab` 聚焦底部输入框以及连续键入草稿文本（尚未提交发送）时
- **THEN** 全过程 `session_prewarm` 指令派发次数 MUST 严格为 `0` 且底层零后台子进程预拉起；仅当用户显式提交提示词时方才触发会话执行指令

### Requirement: 极简本地 Harness 四要素配置、只读安装指引与自定义路径防注入

桌面工作台 MUST 在新建会话、外部会话胶囊与预设中支持 `codex`、`agy` 与 `pi` 选项；仅对 `local_owner` / `local_admin` 在设置中心「Harness」标签页渲染四要素驱动卡片——① 驱动名称与单色图标、② 启用/停用开关、③ `PATH` 自动探测状态（未检测时提供只读官方终端安装命令复制框，禁内置安装更新与凭证表单）、④ `customProgram` 原生路径覆写（拦截 `.cmd`/`.bat` 与控制字符）；设置中心与 `topBanner` 均 MUST NOT 渲染全局并发池、风控熔断横幅或单租户合规提醒；`remote_client` / `remote_notifier` 下入口 MUST 隐藏且双内核零溢出。

#### Scenario: 四要素极简驱动卡片、Windows 批处理拦截、只读安装指引与远程权限隐藏

- **WHEN** 在单元测试及 Playwright `chromium` 与 `webkit` 双内核（覆盖 `1280×800` 与 `390×600` 视口及三套主题）中分别以 `local_owner` 与 `remote_client` / `remote_notifier` 加载设置中心：在 `local_owner` 下检查「Harness」标签页卡片结构、开启远程网关后检查 `Antigravity` 卡片、切换驱动启用状态、查看未检测驱动只读终端安装命令复制框、在 `customProgram` 输入 `.cmd`/`.bat` 路径与合法原生路径保存，以及在模拟驱动存在熔断标记时检查工作台顶栏与「Harness」标签页时
- **THEN** 「Harness」标签页 MUST 仅渲染四要素驱动卡片，全局并发进程池卡片、顶栏/行内风控熔断横幅及单租户网关合规说教卡片计数均 MUST 严格为 `0`（不派发 `host_concurrency_update` 或 `harness_circuit_reset`）；`.cmd` 与 `.bat` 路径（不区分大小写、含首尾引号）MUST 被前端内联拦截，不存在任何内置安装或凭证输入表单；`remote_client` 与 `remote_notifier` 下本地 Harness 配置入口 MUST 完全不可见，双视口三主题下零双轴溢出、零原生 `<select>`、零 `innerHTML` 与零控制台报错

### Requirement: 能力驱动的悬浮弹性输入坞、零预热状态栈与归档离线保护

桌面工作台输入坞 MUST 按需挂载可展开的只读 `PlanChecklist` 进度条（全部完成且回合结束后自动收起隐藏）、服务端只读排队展示（禁前端 `splice` 撤回）及离线重连横幅（离线锁定发送）；程序性聚焦、用户主动聚焦与键入草稿全过程均 MUST NOT 发送 `session_prewarm`；`archived === true` 时 MUST 禁用输入框及工具栏并提供「取消归档后继续」；工具栏 MUST 展示锁定驱动徽章与分叉菜单，并基于 `@kobalte/core` 零原生 `<select>`、零硬编码 CLI 标志按 `HarnessCapabilities` 动态显隐模型、推理强度与权限模式选择器（高危档显式警示）。

#### Scenario: 能力组合动态显隐、配置更新、任务进度条状态、零预热脉冲及归档离线保护

- **WHEN** 在 Vitest 纯模型单测及 Playwright `chromium` / `webkit` 双内核验证入口（`/?composer-preview=1`）中依次验证：① 切换全能力预设（`codex`：有模型、有推理强度、有高危权限档）、真实 `agy` 预设、无推理强度能力预设（`supportsEffort: false` / `supportedEfforts: []`）与无推理/无权限预设（`pi`），切换模型、高危权限档及展开驱动分叉菜单；② 注入进行中与“全部完成 + 回合结束”的 `PlanChecklist`，同时校验服务端只读排队展示无撤回按钮；③ 触发程序性自动聚焦、用户主动点击聚焦与连续键入草稿字符；④ 切换至离线节点会话点击「立即重连」，以及切换至 `archived: true` 已归档会话并点击「取消归档后继续」时
- **THEN** 模型、推理强度与权限模式三类选择器 MUST 精确按 `HarnessCapabilities` 显隐（`supportsEffort` 为假或 `supportedEfforts` 为空时隐藏推理强度，`permissionModes` 为空时隐藏权限模式），高危权限档 MUST 呈现警示样式且切换模型/权限 MUST 派发 `session_config_update`；`PlanChecklist` MUST 支持原地展开/收起并在全部完成且回合结束后自动收起隐藏；服务端排队展示 MUST 保持纯只读；聚焦与输入草稿期间 `session_prewarm` 观测次数 MUST 严格为 `0`；离线态 MUST 锁定发送并允许重连恢复，归档态 MUST 禁用编辑与工具栏并在点击恢复后派发 `session_archive(archived=false)` 解锁

## MODIFIED Requirements

### Requirement: 维护诊断三卡片、物理绝对路径备份校验与全局命令中心导航

维护与诊断标签页 MUST 集成 `host_doctor` 脱敏自检（回显系统环境与纯粹驱动启用/探测状态，MUST NOT 拼装并发配额、熔断状态或部署合规提醒字段）、支持本机/远程节点切换的 `storage_stats` 与二次确认 `storage_compact_cold`（`remote_client` 隐匿物理路径与本机运维项），以及强制拦截 `~` 与相对路径的 `host_backup_create` 与只读终端恢复命令；`⌘K` 命令中心 MUST 支持键盘导航跳转会话（含已归档自动切筛选）、跳过二进制源码并令已删文件直达 `Split` 视图及切换主题/密度/设置页。

#### Scenario: 诊断自检、多节点存储权限裁剪与物理绝对路径备份拦截

- **WHEN** 管理员运行 `host_doctor` 审计脱敏报告、切换本机与远程节点查看存储账单并二次确认执行冷态瘦身，或在备份路径框输入 `~/backup.auribak`、相对路径与合法绝对路径后提交 `host_backup_create`，以及切换为 `remote_client` 访问维护页
- **THEN** `host_doctor` 自检报告 MUST 仅格式化输出系统基础指标与驱动启用/探测摘要（不含并发配额、熔断器或合规提醒冗余文本）且通过脱敏白名单校验；`~` 与相对路径被前端校验明确拦截，合法物理绝对路径生成 `.auribak` 结果并展示只读 `auri backup restore` 复制命令；`remote_client` 可查看远程存储账单但隐藏宿主机物理路径、健康自检与一致性备份卡。

#### Scenario: `⌘K` 命令中心键盘导航、已归档会话筛选切换与工作区文件过滤直达

- **WHEN** 用户按下 `⌘K` / `Ctrl+K`（或点击顶栏命令触发器）打开命令中心，使用 `ArrowUp`/`ArrowDown`/`Enter` 或搜索过滤选中已归档会话、未删除源码文件、已删源码文件（`changeKind === "deleted"`）、二进制文件或主题/展示密度/设置页入口
- **THEN** 二进制文件被跳过不出现在文件结果中；选中已归档会话自动切换侧栏筛选至 `archived` 并激活会话；选中已删源码文件直达 `Split` 对比模式；按 `Escape` 按 LIFO 焦点栈收起弹窗而不中断活跃运行回合。

### Requirement: 三栏 IDE 桌面工作台根入口总装配与旧面板物理清退

桌面工作台根入口（`/`）MUST 保持 SolidJS 受控视图栈并装配默认 `obsidian` 主题的三栏工作台：集成精简顶栏、`topBanner` 槽位（仅承载断连重连、只读作用域与状态横幅，零风控熔断横幅）、左栏三级树与弹窗、中央时间线与零预热 `ComposerDock`、右栏检视与审阅/子 Agent 弹窗及极简六标签设置中心与 `⌘K` 命令中心；同时 MUST 物理移除旧面板、`CircuitBreakerBanner` 与 `prewarm-controller` 及废弃样式，保留首次引导、`CloseGuard`、断连重连、`RawInspectorDrawer`、`RemoteNotifier` 分流与独立预览路由。

#### Scenario: 根入口三栏全模块跨屏串联闭环、桌面生命周期守护与双视口双内核零溢出

- **WHEN** 在 Playwright `chromium` 与 `webkit` 双内核（覆盖 `1280×800` 标准三栏视口与 `390×600` 窄视口抽屉自适应）访问工作台根入口 `/` 依次演练：① 默认 `obsidian` 主题、精简顶栏与首次启动引导 / 关窗拦截 / 断连显式重连 / `RawInspectorDrawer` 生命周期守护；② 左栏节点-目录-会话三级树（新建 Worktree、重命名、Fork、归档与彻底删除、目录级单驱动外部会话懒加载与只读预览双路径接管）；③ 中央时间线（4 档密度、`PlanChecklistCard`、多题 `ElicitationCard`、`ApprovalCard`、`TurnFileChangesCard` 不可变快照与恶意载荷防 XSS）及底部 `ComposerDock`（切换冷会话/主动聚焦/键入草稿零 `session_prewarm`、动态模型/推理/权限切换、`@` 文件引用、附件租约与排队/转向）；④ 右栏文件树与子 Agent 列表、点击文件打开 `CodeReviewModal`（覆盖 `<= 128 KiB` 内联与 `> 128 KiB` Blob 旁路、行号区间回填 `@path:Lstart-Lend` 芯片及追问）与 `SubagentWorkbenchModal` 经 `Esc` / 「返回子 Agent」原路往返；⑤ 弹窗式 `SettingsModal`（网关热启、2A 角色降级/禁提级、极简四要素 Harness 卡片与 `.cmd`/`.bat` 拦截、精简 `host_doctor` 诊断与存储瘦身备份）与 `⌘K` 命令中心跨面板导航时
- **THEN** 根入口 `/` MUST 无缝联动上述全部模块而不依赖任何已物理清退的组件或预热控制器（源码与构建产物零残留死引用，且新建未发消息、冷切换、聚焦与键入草稿期间 `session_prewarm` 次数严格为 `0`，设置中心与顶栏零并发池/零熔断/零合规说教横幅）；外部预览、离线节点、已归档会话与四级 `AccessScope`（含 `remote_notifier` 受限视图）裁剪全部准确生效；宽/窄双视口与双内核下根文档及外层壳 MUST 满足零横向/垂直溢出、零原生 `<select>`、零 `innerHTML`、零 `backdrop-filter: blur()` 与零控制台报错，且 `/?smoke=1` 及全部独立模块预览路由保持全绿零退化

## REMOVED Requirements

### Requirement: 多栏桌面工作台会话管理、共享队列输入与高频零失焦

**Reason**: 桌面端后台 `session_prewarm` 预热脉冲已随后端预热下线而清退，原需求块绑定的“新建挂流后与冷会话主动聚焦/首字输入无阻塞后台预热”场景不再适用。

**Migration**: 会话树零进程浏览、共享队列输入、附件租约释放、高频零失焦及全程零 `session_prewarm` 脉冲约束统一由新增的 `### Requirement: 多栏桌面工作台零预热会话管理、共享队列输入与高频零失焦` 承接。

### Requirement: 桌面工作台 `Antigravity (agy)` 会话预设、本地 Harness 配置与风控熔断运维交互

**Reason**: 桌面端二态锁死风控熔断器、顶栏与行内熔断手动重置横幅及单租户合规说教卡片已下线，避免保留已被设置中心极简四要素需求覆盖的早期独立需求块。

**Migration**: `Antigravity (agy)` 会话预设、只读官方安装命令指引、`customProgram` 的 Windows `.cmd` / `.bat` 拦截及四级权限隔离统一由 `### Requirement: 极简本地 Harness 四要素配置、只读安装指引与自定义路径防注入` 承接。

### Requirement: Harness 全局并发进程池、只读安装指引、自定义路径防注入与风控熔断横幅

**Reason**: 配合后端清退节点级全局并发进程池、二态风控熔断器与单租户合规提醒，原需求中的并发池调参及熔断横幅重置场景已整体废止。

**Migration**: 四要素极简驱动配置、只读安装命令复制、Windows `.cmd` / `.bat` 路径拦截与权限裁剪统一由 `### Requirement: 极简本地 Harness 四要素配置、只读安装指引与自定义路径防注入` 承接。

### Requirement: 能力驱动的悬浮弹性输入坞、状态栈与归档离线保护

**Reason**: 输入坞冷会话防抖预热控制器（`prewarm-controller.ts`）与 `session_prewarm` 触发门控已物理下线，原需求块绑定的冷预热门控场景不再适用。

**Migration**: 能力驱动选择器、`PlanChecklist` 状态栈、服务端只读排队、全程零预热脉冲及归档/离线保护统一由 `### Requirement: 能力驱动的悬浮弹性输入坞、零预热状态栈与归档离线保护` 承接。
