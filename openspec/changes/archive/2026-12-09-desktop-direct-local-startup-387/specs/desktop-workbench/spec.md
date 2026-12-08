# desktop-workbench Delta Specification

## REMOVED Requirements

### Requirement: 桌面首次启动二选一引导、纯远程无本机视图与多节点会话工作台

**Reason**: 产品收敛桌面运行形态，移除首次启动二选一引导弹窗及纯远程客户端无本机视图/一键开启本机入口，默认且恒定直启「本机 + 远程多节点」主工作台。

**Migration**: 原多节点分组侧栏、权限裁剪与跨节点大载荷透传契约由新增需求 `本机默认直启与多节点分组会话工作台` 承接。

## ADDED Requirements

### Requirement: 本机默认直启与多节点分组会话工作台

桌面工作台界面在启动后 MUST 直接进入「本机 + 远程多节点」主工作台视图，不得展示首次启动模式选择引导弹窗或纯远程客户端空态/切换本机入口；连接本机与多远程节点后左侧会话树 MUST 按节点清晰分组展示在线状态、会话列表与按节点权限裁剪后的操作按钮，并透传含 `nodeId` 的大载荷访问路径，且对远程节点隐藏设置中心本机宿主运维入口。

#### Scenario: 默认直启本机与多节点分组侧栏在双内核下无溢出渲染

- **WHEN** 在 Playwright `chromium` 与 `webkit` 双内核及窄视口下验证同时挂载本机节点与两台不同状态的远程节点启动根工作台视图：检查首屏是否存在模式选择引导弹窗、展示分组会话树、切换节点会话查看时间线及跨节点大载荷、并验证远程节点隐藏设置中心本机管理入口与按 `grantedScope` 正确显示/隐藏写入口时
- **THEN** 根工作台 MUST 直接进入主界面且零出现模式选择引导弹窗或纯远程空态/开启本机按钮；多节点会话树 MUST 按节点正确分组与切换互不串线；远程节点视图下本机运维入口 MUST 保持隐藏；双内核下所有分组侧栏、面板与按钮均 MUST 无原生 `<select>`、零 `innerHTML` 违规且无水平或垂直溢出报错

## MODIFIED Requirements

### Requirement: 平台中立可拖拽三栏插槽壳层、窄视口抽屉自适应与全局 LIFO Escape 焦点栈

桌面工作台壳层 MUST 提供无边框可拖拽顶栏（仅包含左栏开关、品牌标识、居中命令搜索触发器与右栏开关）以及承载顶栏横幅、左栏、主画布、右栏与全局模态层的标准插槽；左侧栏默认宽 `276px`（拖拽边界钳位 `240..=360px`）、右侧面板默认宽 `288px`（拖拽边界钳位 `240..=640px`），均 MUST 支持边缘指针拖拽调宽与双击复位；视口宽度小于 `1140px` 时 MUST 自动收起右侧面板，小于 `768px` 时左侧栏 MUST 转为带实色半透明遮罩的浮层抽屉且在 `1280×800` 与 `390×600` 双视口注入超宽长文本下保持根文档与外层壳零水平/垂直溢出；全局 `Escape` 键 MUST 经统一 LIFO 焦点栈按“浮动下拉菜单 → 模态内子态 → 顶层模态框 → 行内编辑取消”逐层剥离，栈空时仅令当前输入控件失焦而严禁误杀后台运行回合；壳层 MUST 提供活跃关窗守卫、原始载荷检查器及 `RemoteNotifier` 受限只读视图的标准挂接与权限分流能力。

#### Scenario: 三栏拖拽钳位与双击复位、断点收起抽屉零溢出、LIFO 逐层剥离与外围守护挂接

- **WHEN** 在 Playwright `chromium` 与 `webkit` 双内核及单元逻辑测试中依次执行：① 在 `1280×800` 视口拖拽左右分隔条至超界后双击复位；② 切换至 `1000×800` 与 `390×600` 窄视口并展开/按 `Escape` 收起左栏抽屉，同时注入超宽不可换行文本；③ 在叠加“浮动菜单 + 模态内子态 + 顶层模态框 + 行内编辑”且聚焦输入框、后台回合处于运行态时连续按 `Escape`；④ 验证关窗守卫、原始载荷检查器以及 `remote_notifier` 受限视图分流，并复跑既有 `/?smoke=1` 与 `/` 桌面回归时
- **THEN** 左右两栏宽度 MUST 严格钳位在各自合法区间并可通过双击复位；`1000×800` 下右栏 MUST 自动收起，`390×600` 下左栏抽屉展开与收起及双视口超宽注入均 MUST 保持 `scrollWidth <= clientWidth` 与 `scrollHeight <= clientHeight` 零溢出；连续按 `Escape` MUST 严格按四级 LIFO 优先级逐层单步剥离并在栈空时仅使输入框失焦，全程零误停后台运行回合；外围守护组件与 `RemoteNotifier` 受限分流 MUST 正常工作，且既有 `/?smoke=1` 与 `/` 全套回归保持全绿零退化

### Requirement: 会话上下文菜单与四类受控生命周期弹窗（重命名/新建/Fork/归档硬删除）

桌面工作台会话行 MUST 提供防溢出上下文菜单及四类 `@kobalte/core/dialog` + `Escape` 栈模态框：① 重命名对接 `session_rename`；② 新建按 `(nodeId, harnessId)` 隔离 `HarnessCapabilities`（支持无历史会话远程节点能力发现），过滤禁用驱动并顺延/全禁用拦截，按该节点驱动独立配置的 `defaultPermissionMode` 回填 `permissionMode`（未配置回退驱动 `capabilities.defaultPermissionMode`，无枚举时隐藏并传 `null`），搭配 `model` 枚举、预设路径、`useWorktree`（默认 `false`）与离线拦截；③ Fork 锁定外部预览，异构/不支持降级 Worktree；④ 归档/硬删除默认 `cleanupWorktree: false`；双内核 `390×600` 零原生 `<select>`、零 `innerHTML` 与零溢出。

#### Scenario: 上下文菜单、四类受控弹窗生命周期、Fork 降级护栏、默认不清理 Worktree 与 390×600 双内核零溢出

- **WHEN** 在单元测试与 Playwright `chromium` / `webkit` 双内核（含 `1280×800` 与 `390×600` 窄视口及抽屉/弹窗打开态）中依次验证：① 打开上下文菜单执行重命名；② 打开新建会话弹窗测试常用预设填充、Worktree 切换、在「Harness」设置页为驱动保存独立 `defaultPermissionMode` 后切换 `codex`、`agy` 与无权限模式枚举驱动 `pi` 验证 `session_create.{model, permissionMode}` 回填与透传，切换异构多节点（本机与含禁用驱动及不同模型/权限枚举的远程节点）、在无历史会话远程节点场景新建会话、在设置停用单个/全部驱动后重开弹窗，以及选中离线节点时的强拦截与「前往环境设置」回调；③ 分别在外部只读预览、支持原生分叉的 `Codex` 会话（切同驱动 vs 切 `Antigravity` 异构驱动）及重名分支输入下触发 Fork 弹窗；④ 对含受管未清理 Worktree 的会话先后打开归档弹窗（不勾选清理直接确认）与彻底删除弹窗（先验证默认未勾选再显式勾选清理确认），以及对已归档会话取消归档时
- **THEN** `session_rename`、`session_create`、`session_fork`、`session_archive` 与 `session_delete_hard` 均 MUST 按精确参数发出（其中未手动改选模型时默认下发 `model: null` 沿用驱动本机默认配置、显式改选其他模型时携带所选合法候选 `model`，并携带该驱动配置/默认的 `permissionMode`，`pi` 精确透传 `permissionMode: null`）；跨节点切换与无历史会话远程节点新建 MUST 严格按目标 `nodeId` 隔离展示已启用驱动芯片、候选模型与权限档位（零跨节点污染），被禁用驱动 MUST 被过滤且全禁用时 MUST 阻断提交并引导跳转「Harness」设置，离线节点新建 MUST 禁点提交且回调环境设置跳转；外部预览 MUST 无法触发分叉；异构或不支持原生分叉 MUST 自动降级为独立 Worktree 新建且重名/非法分支 MUST 被拦截；`cleanupWorktree` 复选框每次打开 MUST 默认为 `false`（未勾选传 `false`，显式勾选传 `true`）；双视口全流程 MUST 零原生 `<select>`、零 `innerHTML`、零 `backdrop-filter: blur()`、零 `console.error`/`pageerror` 且 `document.documentElement` 与 `[data-testid="workbench-shell"]` 零水平/垂直溢出

### Requirement: 双栏弹窗式设置中心、环境节点运维、失败关闭配对与本机 2A 角色降级治理

工作台设置中心 MUST 按「环境节点 → Harness → 会话与权限 → 外观与排版 → 快捷键 → 维护与诊断」排序渲染双栏弹窗（窄屏切换顶部标签栏且 `390×600` 零溢出），按四级 `AccessScope` 裁剪入口，并在粘贴配对码后立即擦除密码框 DOM 值及支持 2A 批准时单向降级为 `RemoteNotifier`（禁止越权提级与泄露原始 HPKE 公钥或 `pt_*`）。

#### Scenario: 四级 `AccessScope` 裁剪、环境节点启停与失败关闭配对码擦除

- **WHEN** 用户在 `local_owner` 模式下二次确认停机（`host_shutdown`）或重连本机宿主，或在远程节点详情页二次确认仅断开本地连接并释放暂存附件租约（`desktop_remove_remote_node`），以及在配对抽屉密码框粘贴或输入 `auriga-pair:v1:` 配对码
- **THEN** 合法配对码仅接受 `https://` 或 `wss://` 无参数端点与 64 位十六进制 SPKI 指纹并立即令 DOM 密码框 `input.value === ""`，非法格式失败关闭阻断提交；`remote_client` 与 `remote_notifier` 物理隐藏本机运维及网关管理入口。

#### Scenario: 本机远程网关热启确认、配对码倒计时与 2A 最小权限角色降级及分级撤销

- **WHEN** `local_owner` 或 `local_admin` 确认网关热启回显信息（监听地址、TLS 模式、分组 SPKI 指纹）、刷新单次配对码倒计时、对 `client` 申请的待审 2A 请求选择确认原角色或单向降级为 `notifier` 提交 `pairing_request_decide`、对 `notifier` 申请核验禁提级警示，或按角色分级二次确认撤销已配对设备
- **THEN** 请求按 `grantedRole` 写入或拒绝越权提级，已授权设备列表仅展示角色徽章、分组指纹与脱敏推送绑定计数（`Client` 委派中继或 `Notifier` 绑定数），全量 DOM 零暴露原始 HPKE 公钥或 `pt_*` 令牌。

### Requirement: 三栏 IDE 桌面工作台根入口总装配与旧面板物理清退

桌面工作台根入口（`/`）MUST 保持 SolidJS 受控视图栈并装配默认 `obsidian` 主题的三栏工作台：集成精简顶栏、`topBanner` 槽位（仅承载断连重连、只读作用域与状态横幅，零风控熔断横幅）、左栏三级树与弹窗、中央时间线与零预热 `ComposerDock`、右栏检视与审阅/子 Agent 弹窗及极简六标签设置中心与 `⌘K` 命令中心；同时 MUST 物理移除旧面板、`CircuitBreakerBanner`、`prewarm-controller`、`StartupModeDialog`、纯远程空态视图及废弃样式，启动后直接进入工作台并保留 `CloseGuard`、断连重连、`RawInspectorDrawer`、`RemoteNotifier` 分流与独立预览路由。

#### Scenario: 根入口三栏全模块跨屏串联闭环、桌面生命周期守护与双视口双内核零溢出

- **WHEN** 在 Playwright `chromium` 与 `webkit` 双内核（覆盖 `1280×800` 标准三栏视口与 `390×600` 窄视口抽屉自适应）访问工作台根入口 `/` 依次演练：① 默认 `obsidian` 主题、精简顶栏、直接进入主工作台（零启动模式引导弹窗）与关窗拦截 / 断连显式重连 / `RawInspectorDrawer` 生命周期守护；② 左栏节点-目录-会话三级树（新建 Worktree、重命名、Fork、归档与彻底删除、目录级单驱动外部会话懒加载与只读预览双路径接管）；③ 中央时间线（4 档密度、`PlanChecklistCard`、多题 `ElicitationCard`、`ApprovalCard`、`TurnFileChangesCard` 不可变快照与恶意载荷防 XSS）及底部 `ComposerDock`（切换冷会话/主动聚焦/键入草稿零 `session_prewarm`、动态模型/推理/权限切换、`@` 文件引用、附件租约与排队/转向）；④ 右栏文件树与子 Agent 列表、点击文件打开 `CodeReviewModal`（覆盖 `<= 128 KiB` 内联与 `> 128 KiB` Blob 旁路、行号区间回填 `@path:Lstart-Lend` 芯片及追问）与 `SubagentWorkbenchModal` 经 `Esc` / 「返回子 Agent」原路往返；⑤ 弹窗式 `SettingsModal`（网关热启、2A 角色降级/禁提级、极简四要素 Harness 卡片与 `.cmd`/`.bat` 拦截、精简 `host_doctor` 诊断与存储瘦身备份）与 `⌘K` 命令中心跨面板导航时
- **THEN** 根入口 `/` MUST 无缝联动上述全部模块而不依赖任何已物理清退的组件或预热控制器（源码与构建产物零残留死引用，且新建未发消息、冷切换、聚焦与键入草稿期间 `session_prewarm` 次数严格为 `0`，设置中心与顶栏零并发池/零熔断/零合规说教横幅）；外部预览、离线节点、已归档会话与四级 `AccessScope`（含 `remote_notifier` 受限视图）裁剪全部准确生效；宽/窄双视口与双内核下根文档及外层壳 MUST 满足零横向/垂直溢出、零原生 `<select>`、零 `innerHTML`、零 `backdrop-filter: blur()` 与零控制台报错，且 `/?smoke=1` 及全部独立模块预览路由保持全绿零退化
