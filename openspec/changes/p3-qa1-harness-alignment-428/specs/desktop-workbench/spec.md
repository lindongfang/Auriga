## MODIFIED Requirements

### Requirement: 主子共用结构化时间线、4 档过程展示密度与提问审批清单变更卡片套件

桌面工作台 `src/components/timeline/` 原语层 MUST 在绝对不反向导入任何 `src/workbench/*` 模块的前提下，提供主会话与子 Agent 1:1 共用的结构化时间线渲染器，落地 `expanded` / `all` / `compact` / `zen` 4 档过程展示密度过滤、只读任务清单卡、本轮文件变更卡、多题左右翻页提问卡、按 `kind` 薄排位且全量保留选项的权限审批卡及非对称消息气泡操作。

#### Scenario: 4 档过程展示密度过滤与专注模式保底可见规则
- **WHEN** 共用时间线渲染器分别以 `expanded`、`all`（标准）、`compact`（精简）与 `zen`（专注）四种展示密度渲染包含思考块、只读工具组、常规工具调用、只读任务清单、子 Agent 委派、文件变更、运行中/失败工具及待决审批与待决提问的时间线
- **THEN** `expanded` MUST 默认展开思考块、只读工具组、任务清单、常规工具输出与子代理面板；`all` MUST 将连续只读探索工具合并为默认折叠摘要组并对常规工具输出施加 `196px` 封顶与按需 `auriga-blob` 分片拉取全文能力；`compact` MUST 将连续已完成可折叠中间活动收敛为单行「已执行 N 步工作流」折叠条
- **AND** `zen` MUST 隐藏中间思考/工具/变更/用量卡片与被同轮后续回复取代的中间助手消息，但待决审批、待决提问、带待决冒泡门禁的子代理、运行中与失败工具调用及错误提示条目（含错误状态工具或失败 `unknown` 提示）在 `zen` 模式下 MUST 永不隐藏

#### Scenario: 多题左右翻页 `ElicitationCard` 推荐预选计数隔离、自由取消与终态锁定回显
- **WHEN** 渲染多子题结构化提问卡 `ElicitationCard`（含 `recommended` 默认预选项与 `allowCustomInput` 门控）并执行切题、取消选中最后一项、填写补充说明及提交或跳过裁决
- **THEN** 卡片 MUST 严格区分「推荐预选」与「已确认」进度计数，支持顶部题号 Tab 与底部上一题/下一题左右翻页，单选与多选点击已选项时 MUST 允许自由取消最后一项，且自定义补充说明输入与提交载荷 MUST 受 `allowCustomInput` 严格门控
- **AND** 提交或跳过成功后卡片 MUST 立即终态锁定，并提供「全部对照 / 左右翻看」两种只读模式完整回显每道题干、所选答案及自定义补充说明（跳过态明确标识已跳过）

#### Scenario: 双形态 `ApprovalCard`、只读 `PlanChecklistCard`、`TurnFileChangesCard` 与气泡非对称操作
- **WHEN** 时间线渲染命令/补丁双形态 `ApprovalCard`（覆盖 ≤ 4 项与 > 4 项动态选项列表，含未知自定义规则与 `kind` 混合排位）、`PlanChecklistCard`、`TurnFileChangesCard`、`SubagentDelegationCard` 及带能力门控的用户/助手气泡
- **THEN** `ApprovalCard` MUST 区分命令与补丁预览形态、100% 依据服务端 `options` 零截断动态渲染按钮（按标准 `kind` 语义统一排位配色并在超过 4 项时优雅收纳折叠而非丢弃，回送原始精确 `optionId`）并保留显式「取消本轮」语义，子代理冒泡审批 MUST 标注来源并提供跳转查看子 Agent；`PlanChecklistCard` MUST 保持纯单向只读且禁止任何假勾选控件；`TurnFileChangesCard` MUST 展示文件增删统计并触发点击审阅回调；`SubagentDelegationCard` 折叠态 MUST 同步呈现子代理待审/待答/运行冒泡计数徽章并在展开后 1:1 复用共用时间线渲染器
- **AND** 用户气泡 MUST 保留 `cancelled_queued`「已取消（未派发）」徽章并按 `supportsRevert` 门控「重新编辑」（二次确认明确声明仅回退对话、不改动磁盘文件），且底部操作栏不展示轮次序号或常驻 `</>` 原始载荷图标；已完成助手气泡 MUST 左对齐展示模型（取自会话 `model` 或条目可选覆盖）、可选运行时耗时、「复制」与按 `supportsFork` 门控单条 `Fork`，并在用户操作栏左侧（操作按钮前）与已完成助手底栏右侧（紧跟操作按钮后）形成镜像排布，以本地 `MM-DD HH:mm` 格式展示持久化时间戳 `createdAtMs`（无时间戳的旧库历史条目优雅省略），上述输入/回复底栏默认隐藏，鼠标悬停或键盘聚焦对应消息块时展示（触屏设备常显）；对话区正文对齐 `14px / 1.65`，不在对话消息底栏或独立时间线行渲染 `Tokens ...` 遥测文本（底层 `turnUsage` 与 `createdAtMs` 字段保留在原始载荷中），同时过滤后端空正文 `:turn_end` 哨兵条目并将全部条目的 `RawInspector` 原始载荷检查入口统一收纳至受控右键上下文菜单

### Requirement: 会话顶栏工作区拓扑胶囊、顶部唯一待介入聚合提醒条与冷历史锚点分页画布

桌面工作台 `src/workbench/conversation/` 画布容器层 SHALL 连接多节点会话状态存储，提供会话顶栏与工作区拓扑详情弹层、对话区顶部唯一待介入聚合提醒条、消费 `SessionSummary.idleWarning` 的内存态活跃回合静默软提示轻条、顶部向上分页滚动锚点保持与底部悬浮「最新输出」回底胶囊，并在 `chromium` 与 `webkit` 双内核（含 `390x600` 窄视口）下保持零溢出与零控制台错误。

#### Scenario: 顶栏工作区拓扑与密度切换、顶部唯一提醒条定位与冷历史滚动锚点保真
- **WHEN** 用户在对话画布中点击顶栏工作区胶囊打开拓扑详情与 Fork 入口、切换 4 档展示模式并使用 `Esc` 关闭弹层、在顶部唯一聚合提醒条通过 `◀ / ▶` 切换未决提问/待审并点击「定位处理」、观测活跃会话收到 `idleWarning: { idleSecs, triggeredAtMs }` 与后续清零为 `null`、或在长对话中点击顶部「加载更早历史轮次」及底部「最新输出」回底胶囊
- **THEN** 顶栏弹层 MUST 接入全局 LIFO `Escape` 焦点栈优先逐层收起；顶部待介入提醒条 MUST 聚合主会话与嵌套子/孙会话全部待提问与待审批计数（绝不提供高危盲批按钮），点击「定位处理」后 MUST 自动展开目标祖先子代理链、平滑滚动至目标卡片并施加高亮闪烁
- **AND** 收到 `idleWarning` 时画布 MUST 展示非破坏性静默无响应轻提示条及手动「中断本轮」引导（提示不自动强杀），并在 `idleWarning` 清零或回合结束时自动消退；向上加载更早历史轮次插入时间线顶部后 MUST 计算高度差并保持当前阅读滚动锚点不跳动，全部交互在 `390x600` 窄视口及 `chromium` + `webkit` 双内核下零水平/垂直溢出且无未捕获错误

### Requirement: 会话上下文菜单与四类受控生命周期弹窗（重命名/新建/Fork/归档硬删除）

桌面工作台会话行 MUST 提供防溢出上下文菜单及四类 `@kobalte/core/dialog` + `Escape` 栈模态框：① 重命名对接 `session_rename`；② 新建按 `canWriteSessions` 过滤并拦截无写权限节点、按 `(nodeId, harnessId)` 隔离能力与禁用驱动、遵守零隐式覆写（未主动修改或等于驱动原生默认项时 `model` 与 `permissionMode` 下发 `null`）、`~/`/目录浏览/目录行 `+` 预填（零预设芯片）与离线拦截，失败仅弹窗内回显；③ Fork 锁定外部预览、异构降级 Worktree；④ 归档/硬删除默认 `cleanupWorktree: false`；双内核 `390×600` 零原生 `<select>`、零 `innerHTML` 与零溢出。

#### Scenario: 上下文菜单、四类受控弹窗生命周期、Fork 降级护栏、默认不清理 Worktree 与 390×600 双内核零溢出

- **WHEN** 在单元测试与 Playwright `chromium` / `webkit` 双内核（含 `1280×800` 与 `390×600` 窄视口及抽屉/弹窗打开态）中依次验证：① 打开上下文菜单执行重命名；② 打开新建会话弹窗验证无写权限节点（如 `remote_notifier`）已被过滤且不渲染预设芯片列表、支持手动路径输入与目录行 `+` 自动预填、Worktree 切换、在未主动改选或选中驱动原生默认项 vs 显式改选非默认 `model` / `permissionMode`（覆盖无权限枚举 `pi` 与有枚举 `codex`/`agy`）提交 `session_create`，切换异构多节点、无历史会话远程节点、停用单个/全部驱动与离线节点回调；③ 分别在外部只读预览、支持原生分叉的 `Codex` 会话及重名分支输入下触发 Fork 弹窗；④ 对含受管未清理 Worktree 的会话先后打开归档弹窗与彻底删除弹窗，以及对已归档会话取消归档时
- **THEN** `session_rename`、`session_create`、`session_fork`、`session_archive` 与 `session_delete_hard` 均 MUST 按精确参数发出（其中未主动修改或等于驱动默认项时 `model: null`、`permissionMode: null` 零隐式覆写交由原生决策，仅显式选择非默认项时透传目标值）；跨节点切换与无历史会话远程节点新建 MUST 严格按目标 `nodeId` 隔离展示已启用驱动芯片、候选模型与权限档位（零跨节点污染），被禁用驱动 MUST 被过滤且全禁用时 MUST 阻断提交并引导跳转「Harness」设置，离线节点新建 MUST 禁点提交且回调环境设置跳转；外部预览 MUST 无法触发分叉；异构或不支持原生分叉 MUST 自动降级为独立 Worktree 新建且重名/非法分支 MUST 被拦截；`cleanupWorktree` 复选框每次打开 MUST 默认为 `false`（未勾选传 `false`，显式勾选传 `true`）；双视口全流程 MUST 零原生 `<select>`、零 `innerHTML`、零 `backdrop-filter: blur()`、零 `console.error`/`pageerror` 且 `document.documentElement` 与 `[data-testid="workbench-shell"]` 零水平/垂直溢出

### Requirement: 极简本地 Harness 四要素配置、只读安装指引与自定义路径防注入

桌面工作台「会话与权限」页 MUST 仅保留通用会话策略；仅 `local_owner`/`local_admin` 可在「Harness」页管理已集成项与 `availableCatalog`：支持添删声明式集成（内置不可移除、防 `.cmd`/`.bat` 与控制字符注入）、按真实能力选默认权限及手动触发 `harness_reload_env`；零并发/熔断卡片且远程全隐藏。

#### Scenario: 四要素极简驱动卡片、Windows 批处理拦截、只读安装指引与远程权限隐藏

- **WHEN** 在单元测试及 Playwright `chromium` 与 `webkit` 双内核（覆盖 `1280×800` 与 `390×600` 视口及三套主题）中分别以 `local_owner` 与 `remote_client` / `remote_notifier` 加载设置中心：在 `local_owner` 下检查「会话与权限」与「Harness」标签页，依次验证已集成驱动配置（启停、`defaultPermissionMode` 遵循原生默认、`.cmd`/`.bat` 拦截）、从未安装目录添加自定义/声明式 ACP 集成（含 `displayName`、`customProgram`、`customArgs` 与非法参数防注入拦截）并移除可移除声明式项、点击「重载环境并平滑重启」按钮触发 `harness_reload_env`，再切换为 `remote_client` / `remote_notifier` 检查设置页与传输命令日志时
- **THEN** 「会话与权限」标签页 MUST 不包含全局 4 档权限预设；「Harness」标签页 MUST 清晰区分已集成项与可发现目录、支持声明式集成添加/移除（内置不可移除）及 `customArgs` 防注入校验、「重载环境并平滑重启」按钮正确派发 `harness_reload_env` 并展示脱敏反馈，全局并发进程池卡片、顶栏/行内风控熔断横幅及单租户网关合规说教卡片计数均 MUST 严格为 `0`；`.cmd`/`.bat` 与含控制字符参数 MUST 被前端内联拦截；`remote_client` 与 `remote_notifier` 下本地 Harness 配置及环境重载入口 MUST 完全不可见，双视口三主题下零双轴溢出、零原生 `<select>`、零 `innerHTML` 与零控制台报错

### Requirement: 能力驱动的悬浮弹性输入坞、零预热状态栈与归档离线保护

桌面工作台输入坞 MUST 按需挂载可展开的只读 `PlanChecklist` 进度条（全部完成且回合结束后自动收起隐藏）、服务端只读排队展示（禁前端 `splice` 撤回）及离线重连横幅（离线锁定发送）；程序性聚焦、用户主动聚焦与键入草稿全过程均 MUST NOT 发送 `session_prewarm`；`archived === true` 时 MUST 禁用输入框及工具栏并提供「取消归档后继续」；工具栏 MUST 展示锁定驱动徽章与分叉菜单，并基于 `@kobalte/core` 零原生 `<select>`、零硬编码 CLI 标志按 `HarnessCapabilities` 与观测态（Observed）动态显隐模型、推理强度与权限模式选择器（冷态空模型列表自然隐藏不展示伪造名单，展示观测态绝不自动触发 `session_config_update` 覆写，高危档显式警示）。

#### Scenario: 能力组合动态显隐、配置更新、任务进度条状态、零预热脉冲及归档离线保护

- **WHEN** 在 Vitest 纯模型单测及 Playwright `chromium` / `webkit` 双内核验证入口（`/?composer-preview=1`）中依次验证：① 切换全能力预设（`codex`）、冷态空模型列表预设（`models: []`）、无推理强度能力预设与无推理/无权限预设（`pi`），核查仅展示 `observedModel` / `observedPermissionMode` 而不自动触发覆写，且仅在用户显式切换模型/权限模式时派发 `session_config_update`（含切换至默认档位，选回默认推理强度时在 `session_prompt` 透传 `effort: null`）；② 注入进行中与“全部完成 + 回合结束”的 `PlanChecklist` 及服务端只读排队展示；③ 触发程序性自动聚焦、用户主动点击聚焦与连续键入草稿字符；④ 切换至离线节点会话点击「立即重连」，以及切换至 `archived: true` 已归档会话并点击「取消归档后继续」时
- **THEN** 模型、推理强度与权限模式三类选择器 MUST 精确按 `HarnessCapabilities` 显隐（冷态空模型表自然隐藏不伪造静态名单，`supportsEffort` 为假或 `supportedEfforts` 为空时隐藏推理强度，`permissionModes` 为空时隐藏权限模式），观测态展示绝不引发自动 `session_config_update` 覆写，高危权限档 MUST 呈现警示样式；`PlanChecklist` MUST 支持原地展开/收起并在全部完成且回合结束后自动收起隐藏；聚焦与输入草稿期间 `session_prewarm` 观测次数 MUST 严格为 `0`；离线态 MUST 锁定发送并允许重连恢复，归档态 MUST 禁用编辑与工具栏并在点击恢复后派发 `session_archive(archived=false)` 解锁
