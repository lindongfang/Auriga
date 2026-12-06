## ADDED Requirements

### Requirement: 三栏 IDE 桌面工作台根入口总装配与旧面板物理清退

桌面工作台根入口（`/`）MUST 保持 SolidJS 受控视图栈并参照三栏工作台原型装配已验证模块：默认使用 `obsidian` 主题，集成精简顶栏、`topBanner` 槽位、左栏三级导航树与生命周期弹窗、中央时间线与底部 `ComposerDock`、右栏检视面板与双栏审阅/子 Agent 弹窗及六标签设置中心与 `⌘K` 命令中心；同时 MUST 物理移除旧版 `ExternalSessionsPanel`、`HostOpsPanel`、`NodeStoragePanel` 与 `RemotePairingModal` 及废弃引用样式，保留首次引导、`CloseGuard`、断连重连、`RawInspectorDrawer`、`RemoteNotifier` 分流及全部独立预览路由。

#### Scenario: 根入口三栏全模块跨屏串联闭环、桌面生命周期守护与双视口双内核零溢出

- **WHEN** 在 Playwright `chromium` 与 `webkit` 双内核（覆盖 `1280×800` 标准三栏视口与 `390×600` 窄视口抽屉自适应）访问工作台根入口 `/`，并结合桌面端管道验证依次演练：① 默认 `obsidian` 主题、精简顶栏与首次启动引导 / 关窗拦截 / 断连显式重连 / `RawInspectorDrawer` 生命周期守护；② 左栏节点-目录-会话三级树（新建 Worktree、重命名、Fork、归档与彻底删除、目录级单驱动外部会话懒加载与只读预览双路径接管）；③ 中央时间线（4 档密度、`PlanChecklistCard`、多题 `ElicitationCard`、`ApprovalCard`、`TurnFileChangesCard` 不可变快照与恶意载荷防 XSS）及底部 `ComposerDock`（动态模型/推理/权限切换、`@` 文件引用、附件租约与排队/转向）；④ 右栏文件树与子 Agent 列表、点击文件打开 `CodeReviewModal`（覆盖 `<= 128 KiB` 内联与 `> 128 KiB` Blob 旁路、行号区间回填 `@path:Lstart-Lend` 芯片及追问）与 `SubagentWorkbenchModal` 经 `Esc` / 「返回子 Agent」原路往返；⑤ 弹窗式 `SettingsModal`（网关热启、2A 角色降级/禁提级、全局并发池、熔断横幅重置、存储诊断备份）与 `⌘K` 命令中心跨面板导航时
- **THEN** 根入口 `/` MUST 无缝联动上述全部模块而不依赖任何已物理清退的旧版面板组件（源码与构建产物零残留死引用）；外部预览、离线节点、已归档会话与四级 `AccessScope`（含 `remote_notifier` 受限视图）裁剪全部准确生效；宽/窄双视口与双内核下根文档及外层壳 MUST 满足零横向/垂直溢出、零原生 `<select>`、零 `innerHTML`、零 `backdrop-filter: blur()` 与零控制台报错，且 `/?smoke=1` 及全部独立模块预览路由保持全绿零退化

## MODIFIED Requirements

### Requirement: 多栏桌面工作台会话管理、共享队列输入与高频零失焦

桌面多栏工作台 MUST 订阅实时会话摘要并支持在三栏导航与受控弹窗中新建、切换、归档筛选及带二次确认弹窗的彻底硬删除，按连接授予权限范围隐藏无权操作入口，且切换既有历史会话时 MUST 仅读取只读展示快照与侧表完成首屏加载及向上倒序分页而不拉起底层执行进程；具写权限时，新建会话在完成首屏加载与 `CursorStream` 订阅挂流后 MUST 异步发送非阻塞 `session_prewarm`（不得阻塞挂流），对非运行态冷会话输入框执行用户主动聚焦（排除程序自动聚焦）或键入首个非空字符时 MUST 异步防抖触发 `session_prewarm` 且失败静默降级；底部悬浮输入坞 MUST 支持免顶号入队、取消运行、上传临时附件与取消释放租约，高频流式更新期间输入框焦点 MUST 保持稳定且双内核无溢出报错。

#### Scenario: 会话树零进程首屏、共享队列、临时附件租约释放与双内核焦点零丢失

- **WHEN** 在多栏工作台中订阅会话列表、切换权限范围验证入口裁剪、创建并切换会话执行向上倒序分页、对活跃会话在运行中排队提交携附件提示词随后移除未发附件与取消运行、执行二次确认硬删除，并在持续高频流式增量下于输入框连续输入字符时
- **THEN** 浏览历史会话 MUST 零拉起执行进程；运行中输入 MUST 成功入队并递增排队计数；移除待发附件 MUST 触发释放临时租约；硬删除确认弹窗 MUST 无原生系统选择控件且删除后列表即时移除；输入框焦点在高频增量期间 MUST 保持连续稳定，双内核渲染全程无水平/垂直溢出与脚本错误

#### Scenario: 桌面工作台新建挂流后与冷会话主动聚焦/首字输入无阻塞后台预热

- **WHEN** 在 `local_owner`、`local_admin` 与 `remote_notifier` 视图下分别执行：新建会话（注入 `session_prewarm` 延迟观测挂流顺序）、点击切换冷历史会话纯浏览并经过自动聚焦窗口、模拟程序性自动聚焦、在运行态会话输入、在冷会话主动聚焦及键入首个非空字符触发防抖预热，以及注入 `session_prewarm` 失败后再发送 `session_prompt` 时
- **THEN** 新建会话 MUST 严格按 `session_create` → `Subscribe(CursorStream)` → 异步 `session_prewarm` 顺序执行且不阻塞实时流；纯浏览冷历史会话、程序性聚焦、只读权限与运行中会话均 MUST 零发出 `session_prewarm`；具写权限冷会话主动聚焦或首字输入时 MUST 在冷却窗内防抖发出单次 `session_prewarm`，且预热失败 MUST 静默降级不阻断后续正常发送

### Requirement: 外部原生会话零落库浏览、只读预览与一键登记恢复

桌面工作台 MUST 为具备会话读权限的连接在左侧目录树内按需懒加载提供外部原生会话浏览能力，支持按目录与单驱动切换胶囊（受控原语，零原生 `<select>`）分页列举原生会话、以受控纯文本（零 `innerHTML`）只读预览历史，并对 `CapabilityUnsupported` 展示优雅降级提示；具写权限时支持经底部输入坞「登记并接管（`text: null`）」或「发送并接管（非空消息）」并切入主会话订阅 `CursorStream`，浏览阶段零新增本地落库条目。

#### Scenario: 外部原生会话分页列举、不支持降级提示、防 XSS 只读预览与登记切入主会话

- **WHEN** 在桌面工作台左侧目录树展开外部原生会话浏览器，依次执行显式加载第一页并点击“加载更多”游标分页、切换至不支持 `session/list` 的 Harness 观测 `CapabilityUnsupported` 响应、预览内含 `<script>`/`onerror`/`javascript:` 恶意载荷的外部会话条目、以及在具备写权限下点击“登记并接管”或提交首条续聊消息时
- **THEN** 分页列表 MUST 准确追加下一页且完整展示已登记标识，原生 `<select>` 计数为 `0`；不支持 `session/list` 时 MUST 显示可读降级说明而工作台维持可用；预览条目中的恶意载荷 MUST 仅以纯文本安全显示且零脚本执行；点击登记或继续后 MUST 调用 `external_session_prompt` 并切换回常规主会话视图激活对应 `sessionId` 订阅，而未登记前的浏览/预览 MUST 零新增对话列表项

### Requirement: 权限裁剪的宿主运维、脱敏诊断、一致性备份、原始载荷检查器与生命周期提醒

工作台 MUST 按 `grantedScope` 仅对 `local_owner` / `local_admin` 在设置中心开放本机宿主运维能力（`remote_client` / `remote_notifier` 隐藏全部本机管理入口，`local_admin` 可正常直达设置运维与诊断而不受会话读写无权阻塞），支持实时状态观测、`host_doctor` 脱敏诊断、`host_backup_create` 物理绝对路径备份向导（明示终端 `auri backup restore` 指引）、二次确认停机、受控 `RawInspector` 原始 JSON 抽屉，以及关窗活跃确认与断连重连前端闭环。

#### Scenario: 宿主运维面板权限裁剪、脱敏诊断、一致性备份向导、停机确认与 `RawInspector`

- **WHEN** 分别以 `local_owner`、`local_admin`、`remote_client` 与 `remote_notifier` 授权加载工作台，在合规范围下打开设置中心与常用预设、触发 `host_doctor` 与 `host_backup_create`、打开关机二次确认（先取消再确认），并在时间线某条含恶意文本的条目上打开 `RawInspector` 抽屉时
- **THEN** `remote_client` 与 `remote_notifier` 下本机宿主运维及全部管理按钮 MUST 不可见，`local_admin` 下工作台 MUST 正常进入且不卡死于会话权限错误；`host_doctor` 与 `host_backup_create` MUST 准确回显脱敏字段与备份指纹/路径并附带终端恢复指引；`host_shutdown` MUST 经受控确认弹窗防护后才发出；`RawInspector` MUST 以受控纯文本 `<pre><code>` 完整呈现条目 JSON 字段且零触发 XSS

#### Scenario: 关窗活跃确认弹窗、异常断连显式重连与双内核新面板防溢出零退化

- **WHEN** 在 Playwright `chromium`（Blink）与 `webkit`（WebKit）双内核窄视口与标准多栏视口下分别触发 `auriga://close-guard-active` 关窗拦截事件并点击确认关闭按钮、注入 `auriga://host-disconnected` 断连通知随后点击“重新连接宿主”并完成握手、以及打开设置中心、代码/子 Agent 弹窗与包含超宽 JSON 的 `RawInspectorDrawer`，并复跑既有 `/?smoke=1` 冒烟用例时
- **THEN** 收到关窗拦截事件 MUST 弹出受控确认弹窗且点击确认后触发桥接确认关窗，点击取消则保持打开；断连重连点击后 MUST 先清理旧流与状态、重新引导建连并恢复 `HostStatus` / `SessionsSummary` 订阅与已连接状态；全部面板、抽屉与检查器在双内核窄视口下根文档 `document.documentElement` 与外层工作台壳层 MUST 满足 `scrollWidth <= clientWidth`、`scrollHeight <= clientHeight` 零水平/垂直溢出（且内部 `.scroll-region` 保持 `scrollWidth <= clientWidth` 零水平外溢），既有 `/?smoke=1` 与 `/` 核心用例全部通过且零 `console.error`/`pageerror`

### Requirement: 桌面工作台 `Antigravity (agy)` 会话预设、本地 Harness 配置与风控熔断运维交互

桌面工作台 MUST 在新建会话弹窗、外部原生会话切换胶囊与本地预设中选择 `agy`（`Antigravity (agy)`）选项；仅在具备宿主管理权限（`local_owner` / `local_admin`）的设置中心「Harness」标签页中提供本地节点 Harness 全局并发池、启用开关、自定义可执行路径（禁止 `.cmd`/`.bat`）与合规提示（零凭证触碰与远程网关开启时的 BYOK 建议），并在任意启用 Harness 进入熔断态时在设置中心与工作台 `topBanner` 槽位展示脱敏风控告警横幅及受控「手动重置熔断」交互；`remote_client` 与 `remote_notifier` 下所有本地 Harness 配置与熔断控制入口 MUST 完全不可见，且全部界面在 `chromium` 与 `webkit` 双内核下保持零原生 `<select>`、零 `innerHTML` 及零水平/垂直溢出。

#### Scenario: `local_owner` 配置 `agy`、触发风控熔断手动重置与 `remote_client` 入口隐藏及双内核无溢出

- **WHEN** 在 Playwright `chromium` 与 `webkit` 双内核中分别以 `local_owner` 与 `remote_client` 加载工作台，在 `local_owner` 下打开设置中心「Harness」与「维护与诊断」修改 `agy` 启用开关/自定义路径并保存、触发 `host_doctor` 查看 `agy` 诊断与合规提示、观测工作台顶栏与行内风控熔断告警横幅后点击手动重置，以及在 `remote_client` 下检查对应导航与控件可见性时
- **THEN** `local_owner` 下配置保存、扩展诊断回显与熔断手动重置均 MUST 按预期更新界面状态并恢复正常态；`remote_client` 下全部本地 Harness 配置与熔断控制入口 MUST 不可见；全过程原生 `<select>` 数为 `0`、无 `innerHTML` 违规、无 `console.error`/`pageerror`，且窄视口下 `document.documentElement` 与外层工作台壳层满足零水平/垂直溢出

### Requirement: 桌面工作台 `RemoteNotifier` 2A 审批角色警示、推送绑定脱敏摘要与分级撤销治理界面

具备本机管理权限（`local_owner` / `local_admin`）的桌面工作台设置中心「环境节点」本机远程网关区 MUST 在 2A 待审队列及审批弹窗中显式区分 `notifier` 与 `client` 角色，支持对 `client` 请求确认原角色或单向降级为 `notifier`，批准 `notifier` 前 MUST 突出展示只读 `RemoteNotifier` 受限作用域警示与 64 位分段公钥指纹（并禁止提级为 `client`）；在已配对设备列表中 MUST 脱敏呈现 `notifier` 的 `boundPushTargetCount` 与 `client` 的推送绑定就绪状态（严禁在 DOM 渲染原始 HPKE 公钥或完整 `pt_<32hex>`）；撤销确认弹窗 MUST 按角色分级提示级联影响；`remote_client`/`remote_notifier` 视图下上述治理界面 MUST 完全不可见，且遵守零 `innerHTML`、零原生 `<select>` 与双内核窄视口防溢出。

#### Scenario: `local_owner` 审批 `notifier` 2A 请求、核查脱敏绑定摘要、按角色分级撤销及 `remote_client` 视图隔离

- **WHEN** 在 Playwright `chromium` 与 `webkit` 双内核下（覆盖标准视口与 `390×600` 窄视口）及配套前端纯模型单测中，分别以 `local_owner` 与 `remote_client` 加载工作台并传入涵盖 `notifier` 与 `client` 的 2A 待审请求、已配对设备（含 `pushTargetConfigured`、`pushBindingNotifierId`、`boundPushTargetCount` 及实时 `paired_devices` 增量变更）时：① 在 `local_owner` 设置中心展开网关 2A 待审队列点击审批 `notifier` 请求并核对弹窗禁提级提示（及对 `client` 请求的单向降级选择）；② 查看已配对设备列表中的角色统计、推送中继绑定计数与客户端已绑定/未绑定徽标，同时全量检视 DOM 文本与属性确认不含原始 HPKE 公钥与 `pt_<32hex>` 路由串；③ 分别触发 `notifier` 与 `client` 设备撤销确认弹窗（先测取消再测确认撤销 `notifier` 引发级联状态刷新）；④ 切换至 `remote_client` 节点核对治理区域可见性与 DOM 布局溢出状态时
- **THEN** `local_owner` 界面 MUST 清晰标注 `notifier` 待审请求的受限只读中继提示与分段公钥指纹；已配对列表 MUST 准确呈现脱敏绑定状态与中继受管计数并在 `paired_devices` 更新后实时同步且零出现原始 HPKE 公钥或 `pt_*`；撤销确认弹窗 MUST 准确区分 `notifier`（踢断中继并级联擦除受管推送目标）与 `client`（清除客户端 HPKE 公钥与绑定）影响提示；`remote_client` 下远程设备治理卡片计数保持为 `0`；双内核下全程原生 `<select>` 数为 `0`、零 `innerHTML` 违规、零水平/垂直溢出且零 `console.error`/`pageerror`

### Requirement: 桌面首次启动二选一引导、纯远程无本机视图与多节点会话工作台

桌面工作台界面 MUST 在首次启动处于待选模式时呈现「本机 + 远程宿主」与「纯远程客户端」二选一受控引导卡片（不阻断已有本机用户直接工作）；纯远程模式下 MUST 隐藏设置中心本机宿主运维入口、正常提供多节点远程能力并展示一键开启本机宿主入口；连接多节点后左侧会话树 MUST 按节点清晰分组展示在线状态、会话列表与按节点权限裁剪后的操作按钮，并透传含 `nodeId` 的大载荷访问路径。

#### Scenario: 首次引导选择纯远程、启用本机与多节点分组侧栏在双内核下无溢出渲染

- **WHEN** 在 Playwright `chromium` 与 `webkit` 双内核及窄视口下依次验证① 待选模式引导弹窗与选择“纯远程模式”后的零本机空态/启用本机按钮，② 同时挂载本机节点与两台不同状态的远程节点展示分组会话树、切换节点会话查看时间线及跨节点大载荷、验证远程节点隐藏设置中心本机管理入口与按 `grantedScope` 正确显示/隐藏写入口时
- **THEN** 纯远程模式下本机运维入口 MUST 保持隐藏且一键启用本机后完整恢复本机节点视图；多节点会话树 MUST 按节点正确分组与切换互不串线；双内核下所有引导弹窗、分组侧栏与按钮均 MUST 无原生 `<select>`、零 `innerHTML` 违规且无水平或垂直溢出报错

### Requirement: 本机宿主远程网关热开关、配对码签发、2A 待审审批与已配对设备撤销界面

具备本机宿主管理权限（`local_owner` 或 `local_admin`）的设置中心「环境节点」本机远程网关区 MUST 提供远程接入与设备信任管控功能：经受控确认弹窗展示绑定监听地址、TLS 模式与服务端 SPKI 指纹后热开启/关闭本机远程网关；按需签发短期 `auriga-pair:v1:` 配对码并支持一键复制（明示网络可达性前提，不回显永久秘钥）；实时展示并核对 2A 待审请求公钥指纹进行批准或拒绝；以及列出已配对设备列表并经二次确认撤销设备授权。

#### Scenario: 宿主运维面板热启远程网关、签发配对码、核对指纹审批 2A 请求与撤销设备

- **WHEN** 在工作台以 `local_owner` 身份进入设置中心「环境节点」本机远程网关区（并对照 `remote_client` 下确认隐藏全部远程管理按钮），依次确认弹窗热开启远程网关、设置参数生成短期配对码并复制、在待审队列中出现新配对请求后核对 64 位分段公钥指纹点击批准（另测拒绝一次），最后对已配对列表中的远程设备点击撤销并确认时
- **THEN** `remote_client` 下所有远程配置与审批控件均 MUST 彻底不可见；`local_owner` 开启远程网关前 MUST 经过受控确认弹窗并展示准确地址与 SPKI 指纹；签发配对码后界面 MUST 显示倒计时与可达性提示并在复制时通过安全方式写入剪贴板；批准 2A 待审请求与撤销设备均 MUST 即时更新列表并在宿主实时生效（撤销使受影响远程设备立即离线）

### Requirement: 多节点存储拆解账单、软水位提醒与权限裁剪的一键冷态瘦身界面

桌面工作台设置中心「维护与诊断」存储卡 MUST 为可读或可管理的已连接节点（含本机与 `remote_client` 节点切换，隐藏宿主机物理路径）提供存储拆解账单、纯提示性软水位预警与一键冷态瘦身入口：触发前 MUST 经受控二次确认明确仅折叠冷态过程而永久保留主对话与图像附件，确认后执行 `storage_compact_cold` 并刷新；对 `remote_client` 物理隐藏网关/配对/设备/备份/停机，对 `remote_notifier` 零暴露存储，且符合双内核零溢出与安全红线。

#### Scenario: 本机与远程节点存储账单展示、软水位提示、二次确认瘦身及远程权限严格裁剪

- **WHEN** 在 Playwright `chromium` 与 `webkit` 双内核窄视口及标准视口下，依次验证① 本机 `local_owner` 打开设置中心「维护与诊断」加载存在软水位提示的存储账单、点击一键瘦身先取消再确认并观测释放反馈与账单更新；② 切换至 `remote_client` 远程节点打开其存储视图加载脱敏账单（无宿主机绝对路径暴露）并完成一键瘦身，同时核实全部本机专属管理按钮依然完全不可见；③ 切换至 `remote_notifier` 确认不暴露存储操作与内容时
- **THEN** 本机与 `remote_client` 视图均可准确拆解展示数据库/WAL/空闲页/子代理占比/`blobs/` 占用与纯提示性软水位预警，取消确认弹窗零派发命令，确认瘦身后立即刷新释放统计；`remote_client` 下本机专属管理入口与按钮计数保持为 `0`；双内核下全程无水平/垂直溢出、零原生 `<select>`、零 `innerHTML` 违规且零 `console.error`/`pageerror`
