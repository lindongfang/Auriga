# desktop-workbench Specification

## Purpose

定义 Auriga 客户端响应式传输内核与桌面多栏会话工作台的对外可观察行为，涵盖传输无关协议状态机、时间线游标恢复与归并投影、受控安全时间线与子会话原语、严格权限审批交互、多栏会话树管理、共享队列输入、外部原生会话零落库浏览/预览与一键登记、权限裁剪宿主运维/诊断/备份与 `RawInspector`、生命周期提醒与双内核防 XSS/防溢出约束，以及默认直启本机宿主、多节点协调内核、远程配对向导和本机远程网关运维管控。

## Requirements

### Requirement: 纯协议响应式传输内核与流恢复状态机

纯协议客户端内核 MUST 在零浏览器 DOM 与零桌面宿主运行时绑定下，提供传输无关的强类型指令调度、状态覆盖订阅与有序增量流管理；支持直接握手与复用预握手权威信息，按请求标识精确关联并发乱序响应并映射公开错误分类，幂等管理退订并在断连时清理在途请求；对时间线换代重置 MUST 清空过期投影，对慢流滞后通知 MUST 自动暂停旧流、分页补齐持久化水位并重续订阅；状态存储 MUST 按节点与会话复合标识隔离，且时间线条目归并 MUST 按稳定锚点原位执行追加或覆盖并隔离主子会话作用域。

#### Scenario: 传输内核并发指令、退订清理、`StreamLagged` 恢复与多节点状态归并

- **WHEN** 在纯无界面运行时驱动传输内核先后执行并发乱序指令、幂等退订、连接被动断开清理、收到时间线换代重置与慢流滞后通知，以及向不同节点或同一主会话与派生子会话交错写入追加与覆盖增量时
- **THEN** 并发响应 MUST 精确匹配各自请求标识且断连时拒绝全部在途命令；重复退订仅发一次退订帧；滞后通知 MUST 触发历史分页补齐并以最新水位重续订阅；不同节点与主子会话状态 MUST 严格隔离且按稳定锚点准确原位拼接或覆盖

### Requirement: 受控安全时间线原语与子会话及严格审批渲染

时间线视图原语 MUST 以受控文本与结构化元素渲染对话消息、可折叠思考块、工具调用卡、代码变更对比、派生子会话委派卡与权限审批卡，严禁使用原始 HTML 注入；当用户提示词携带 `cancelled_queued` 状态时，纯逻辑投影器 MUST 准确透传状态且消息卡片 MUST 以受控元素清晰标注“已取消（未派发）”状态徽章并完整保留原始用户文本（无须改写或污染用户正文）；大体积工具输出默认 MUST 截断高度预览并支持按需经受鉴权大载荷旁路按区间拉取全文；连续只读探索工具调用 MUST 自动折叠为摘要组并可展开逐条查看；子会话委派卡片 MUST 支持在父步骤内按正序分页展开与加载更多；权限审批卡 MUST 原样展示全部候选选项并回传选定选项标识或取消裁决，严禁压扁为布尔开关，且任何恶意模型输出均 MUST 不得触发脚本执行。

#### Scenario: 大输出按需加载、只读折叠、子会话展开、严格审批与恶意输出零执行

- **WHEN** 在时间线视图中渲染包含连续只读工具调用、超长工具输出与结构化变更对比、父步骤内嵌套子会话委派、多选项权限审批请求（含子会话发起审批），以及内含脚本标签与危险链接协议的恶意模型载荷时
- **THEN** 连续只读工具 MUST 自动折叠并支持展开；大输出 MUST 先呈现受限摘要并在用户触发后经大载荷旁路流式拉取完整正文；子会话展开 MUST 按正序分页拉取子历史；审批裁决 MUST 提交精确选项标识并同步更新卡片终态；恶意载荷 MUST 仅以纯文本安全展示且零触发脚本执行

#### Scenario: 未派发已取消排队提示词保留原文与状态徽章安全渲染

- **WHEN** 在 `@auriga/contract-client` 投影单测及 Playwright `chromium` 与 `webkit` 双内核桌面工作台（标准视口与窄视口）中，向运行中会话入队发送含文本的提示词并点击「取消运行」，或回放包含 `promptStatus: "cancelled_queued"` 的历史条目（含恶意脚本字符串）时
- **THEN** 投影条目 MUST 精确携带 `promptStatus = "cancelled_queued"` 与原始未污染正文；时间线消息卡片 MUST 在卡片头部渲染可读的“已取消（未派发）”状态徽章及区分样式属性并安全展示原文，全程零 `innerHTML` 违规、零脚本执行与零双内核溢出报错

### Requirement: 多栏桌面工作台零预热会话管理、共享队列输入与高频零失焦

桌面多栏工作台 MUST 订阅实时会话摘要并支持在三栏导航与受控弹窗中新建、切换、归档筛选及带二次确认弹窗的彻底硬删除，按授予权限范围隐藏无权操作入口，且切换既有历史会话时 MUST 仅读取只读展示快照与侧表完成首屏加载及向上倒序分页而不拉起底层执行进程；新建会话挂流后、切换冷会话、主动或程序性聚焦输入框及键入草稿全过程均 MUST NOT 发送 `session_prewarm` 预热脉冲；底部悬浮输入坞 MUST 支持免顶号入队、取消运行、上传临时附件与释放租约，高频流式更新下输入框焦点 MUST 保持稳定且双内核无溢出。

#### Scenario: 会话树零进程首屏、共享队列、临时附件租约释放与双内核焦点零丢失

- **WHEN** 在多栏工作台中订阅会话列表、切换权限范围验证入口裁剪、创建并切换会话执行向上倒序分页、对活跃会话在运行中排队提交携附件提示词随后移除未发附件与取消运行、执行二次确认硬删除，并在持续高频流式增量下于输入框连续输入字符时
- **THEN** 浏览历史会话 MUST 零拉起执行进程；运行中输入 MUST 成功入队并递增排队计数；移除待发附件 MUST 触发释放临时租约；硬删除确认弹窗 MUST 无原生系统选择控件且删除后列表即时移除；输入框焦点在高频增量期间 MUST 保持连续稳定，双内核渲染全程无水平/垂直溢出与脚本错误

#### Scenario: 新建会话、冷会话切换、聚焦输入框与键入草稿全程零预热脉冲

- **WHEN** 在桌面工作台中分别执行新建会话（不发送提示词）、点击切换冷历史会话并向上分页浏览、程序性或用户主动点击/`Tab` 聚焦底部输入框以及连续键入草稿文本（尚未提交发送）时
- **THEN** 全过程 `session_prewarm` 指令派发次数 MUST 严格为 `0` 且底层零后台子进程预拉起；仅当用户显式提交提示词时方才触发会话执行指令

### Requirement: 外部原生会话零落库浏览、只读预览与一键登记恢复

桌面工作台 MUST 为具备会话读权限且在线的节点在项目目录右侧「更多」菜单与目录右键菜单中提供「浏览 / 导入外部会话…」入口（目录底部不常驻外挂入口，离线或无读权限时禁用），打开接入 `Escape` 焦点栈的受控浏览弹窗（零原生 `<select>` 与 `innerHTML`，移除「单驱动查询」等底层术语）分页列举与纯文本只读预览原生会话，并对 `CapabilityUnsupported` 展示友好降级；具写权限时支持「登记并接管（`text: null`）」或「发送并接管」，浏览阶段零新增本地落库条目。

#### Scenario: 外部原生会话分页列举、不支持降级提示、防 XSS 只读预览与登记切入主会话

- **WHEN** 在桌面工作台左侧项目目录右侧「更多」菜单或目录右键菜单点击「浏览 / 导入外部会话…」打开外部原生会话受控弹窗，依次执行显式加载第一页并点击“加载更多”游标分页、切换至不支持 `session/list` 的 Harness 观测 `CapabilityUnsupported` 响应、预览内含 `<script>`/`onerror`/`javascript:` 恶意载荷的外部会话条目、以及在具备写权限下点击“登记并接管”或提交首条续聊消息时
- **THEN** 主会话树目录底部 MUST 无常驻外部历史入口且弹窗不含「单驱动查询」工程术语；分页列表 MUST 准确追加下一页且完整展示已登记标识，原生 `<select>` 计数为 `0`；不支持 `session/list` 时 MUST 显示可读降级说明而工作台维持可用；预览条目中的恶意载荷 MUST 仅以纯文本安全显示且零脚本执行；点击条目进入预览后弹窗自动关闭，点击登记或继续后 MUST 调用 `external_session_prompt` 并切换回常规主会话视图激活对应 `sessionId` 订阅，而未登记前的浏览/预览 MUST 零新增对话列表项

### Requirement: 权限裁剪的宿主运维、脱敏诊断、一致性备份、原始载荷检查器与生命周期提醒

工作台 MUST 按 `grantedScope` 仅对 `local_owner` / `local_admin` 在设置中心开放本机宿主运维能力（`remote_client` / `remote_notifier` 隐藏全部本机管理入口，`local_admin` 可正常直达设置运维与诊断而不受会话读写无权阻塞），支持实时状态观测、`host_doctor` 脱敏诊断、`host_backup_create` 物理绝对路径备份向导（明示终端 `auri backup restore` 指引）、二次确认停机、受控 `RawInspector` 原始 JSON 抽屉，以及关窗活跃确认与断连重连前端闭环。

#### Scenario: 宿主运维面板权限裁剪、脱敏诊断、一致性备份向导、停机确认与 `RawInspector`

- **WHEN** 分别以 `local_owner`、`local_admin`、`remote_client` 与 `remote_notifier` 授权加载工作台，在合规范围下打开设置中心与常用预设、触发 `host_doctor` 与 `host_backup_create`、打开关机二次确认（先取消再确认），并在时间线某条含恶意文本的条目上打开 `RawInspector` 抽屉时
- **THEN** `remote_client` 与 `remote_notifier` 下本机宿主运维及全部管理按钮 MUST 不可见，`local_admin` 下工作台 MUST 正常进入且不卡死于会话权限错误；`host_doctor` 与 `host_backup_create` MUST 准确回显脱敏字段与备份指纹/路径并附带终端恢复指引；`host_shutdown` MUST 经受控确认弹窗防护后才发出；`RawInspector` MUST 以受控纯文本 `<pre><code>` 完整呈现条目 JSON 字段且零触发 XSS

#### Scenario: 关窗活跃确认弹窗、异常断连显式重连与双内核新面板防溢出零退化

- **WHEN** 在 Playwright `chromium`（Blink）与 `webkit`（WebKit）双内核窄视口与标准多栏视口下分别触发 `auriga://close-guard-active` 关窗拦截事件并点击确认关闭按钮、注入 `auriga://host-disconnected` 断连通知随后点击“重新连接宿主”并完成握手、以及打开设置中心、代码/子 Agent 弹窗与包含超宽 JSON 的 `RawInspectorDrawer`，并复跑既有 `/?smoke=1` 冒烟用例时
- **THEN** 收到关窗拦截事件 MUST 弹出受控确认弹窗且点击确认后触发桥接确认关窗，点击取消则保持打开；断连重连点击后 MUST 先清理旧流与状态、重新引导建连并恢复 `HostStatus` / `SessionsSummary` 订阅与已连接状态；全部面板、抽屉与检查器在双内核窄视口下根文档 `document.documentElement` 与外层工作台壳层 MUST 满足 `scrollWidth <= clientWidth`、`scrollHeight <= clientHeight` 零水平/垂直溢出（且内部 `.scroll-region` 保持 `scrollWidth <= clientWidth` 零水平外溢），既有 `/?smoke=1` 与 `/` 核心用例全部通过且零 `console.error`/`pageerror`

### Requirement: 纯协议多节点连接内核、状态按节点隔离与断线分类提示

纯协议客户端内核 MUST 在零浏览器 DOM 与零桌面宿主耦合约束下提供多节点协调管理能力：为每个节点独立维护握手机制、强类型指令与订阅生命周期，按 `(nodeId, sessionId)` 复合作用域隔离会话列表、时间线游标与重连状态，单节点断线或重连 MUST 不影响其他节点通信，且 MUST 区分网络不可达、证书固定不匹配与未授权/设备撤销等公开断线类别。

#### Scenario: 多节点内核隔离调度、独立重连与错误分类上报

- **WHEN** 在无界面 Node 运行时驱动多节点客户端内核同时管理本机与两个远程节点，向各节点交错发指令、使节点 A 遭遇网络中断并恢复、节点 B 遭遇证书 SPKI 不匹配与后续撤销拒绝，同时观测节点 C 的活跃流订阅时
- **THEN** 节点 A、B、C 的会话与时间线投影 MUST 互不污染；节点 C 的实时增量流全程零中断；节点 A 与节点 B 的异常 MUST 精确映射各自断连/错误分类而互不连带错误状态

### Requirement: 本机默认直启与多节点分组会话工作台

桌面工作台界面在启动后 MUST 直接进入「本机 + 远程多节点」主工作台视图，不得展示首次启动模式选择引导弹窗或纯远程客户端空态/切换本机入口；连接本机与多远程节点后左侧会话树 MUST 按节点清晰分组展示在线状态、会话列表与按节点权限裁剪后的操作按钮，并透传含 `nodeId` 的大载荷访问路径，且对远程节点隐藏设置中心本机宿主运维入口。

#### Scenario: 默认直启本机与多节点分组侧栏在双内核下无溢出渲染

- **WHEN** 在 Playwright `chromium` 与 `webkit` 双内核及窄视口下验证同时挂载本机节点与两台不同状态的远程节点启动根工作台视图：检查首屏是否存在模式选择引导弹窗、展示分组会话树、切换节点会话查看时间线及跨节点大载荷、并验证远程节点隐藏设置中心本机管理入口与按 `grantedScope` 正确显示/隐藏写入口时
- **THEN** 根工作台 MUST 直接进入主界面且零出现模式选择引导弹窗或纯远程空态/开启本机按钮；多节点会话树 MUST 按节点正确分组与切换互不串线；远程节点视图下本机运维入口 MUST 保持隐藏；双内核下所有分组侧栏、面板与按钮均 MUST 无原生 `<select>`、零 `innerHTML` 违规且无水平或垂直溢出报错

### Requirement: 桌面端发起远程配对连接与断开重连及权限范围视图裁剪

桌面工作台 MUST 提供受控添加与配对远程节点向导：支持粘贴 `auriga-pair:v1:` 配对码并可视化校验解析出的节点地址与分段 SPKI 指纹，提交配对请求并实时展示待审轮询状态（含待审等待、批准自动连入、拒绝与过期错误反馈），以及管理已保存节点的重连、断开、移除和休眠/在线自动探活通知联动。

#### Scenario: 粘贴配对码验证指纹提交 2A 配对、状态轮询反馈与重连删除

- **WHEN** 在工作台打开添加远程节点弹窗并分别输入格式无效文本、有效配对码后提交 2A 待审并观测待审中 → 批准自动转在线、拒绝/过期错误反馈、以及针对已添加节点执行手动断开/重连与删除操作时
- **THEN** 无效配对码 MUST 在界面拦截并给出明确可读错误而不触发请求；有效配对码提交前 MUST 清楚展示节点标识与分段 SPKI 指纹并脱敏隐藏配对令牌原文；待审批准后节点 MUST 自动出现于在线侧栏；断连错误提示 MUST 清楚区分网络不可达与认证失败/撤销；全页面无原语违规或布局溢出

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

### Requirement: 桌面工作台 `RemoteNotifier` 2A 审批角色警示、推送绑定脱敏摘要与分级撤销治理界面

具备本机管理权限（`local_owner` / `local_admin`）的桌面工作台设置中心「环境节点」本机远程网关区 MUST 在 2A 待审队列及审批弹窗中显式区分 `notifier` 与 `client` 角色，支持对 `client` 请求确认原角色或单向降级为 `notifier`，批准 `notifier` 前 MUST 突出展示只读 `RemoteNotifier` 受限作用域警示与 64 位分段公钥指纹（并禁止提级为 `client`）；在已配对设备列表中 MUST 脱敏呈现 `notifier` 的 `boundPushTargetCount` 与 `client` 的推送绑定就绪状态（严禁在 DOM 渲染原始 HPKE 公钥或完整 `pt_<32hex>`）；撤销确认弹窗 MUST 按角色分级提示级联影响；`remote_client`/`remote_notifier` 视图下上述治理界面 MUST 完全不可见，且遵守零 `innerHTML`、零原生 `<select>` 与双内核窄视口防溢出。

#### Scenario: `local_owner` 审批 `notifier` 2A 请求、核查脱敏绑定摘要、按角色分级撤销及 `remote_client` 视图隔离

- **WHEN** 在 Playwright `chromium` 与 `webkit` 双内核下（覆盖标准视口与 `390×600` 窄视口）及配套前端纯模型单测中，分别以 `local_owner` 与 `remote_client` 加载工作台并传入涵盖 `notifier` 与 `client` 的 2A 待审请求、已配对设备（含 `pushTargetConfigured`、`pushBindingNotifierId`、`boundPushTargetCount` 及实时 `paired_devices` 增量变更）时：① 在 `local_owner` 设置中心展开网关 2A 待审队列点击审批 `notifier` 请求并核对弹窗禁提级提示（及对 `client` 请求的单向降级选择）；② 查看已配对设备列表中的角色统计、推送中继绑定计数与客户端已绑定/未绑定徽标，同时全量检视 DOM 文本与属性确认不含原始 HPKE 公钥与 `pt_<32hex>` 路由串；③ 分别触发 `notifier` 与 `client` 设备撤销确认弹窗（先测取消再测确认撤销 `notifier` 引发级联状态刷新）；④ 切换至 `remote_client` 节点核对治理区域可见性与 DOM 布局溢出状态时
- **THEN** `local_owner` 界面 MUST 清晰标注 `notifier` 待审请求的受限只读中继提示与分段公钥指纹；已配对列表 MUST 准确呈现脱敏绑定状态与中继受管计数并在 `paired_devices` 更新后实时同步且零出现原始 HPKE 公钥或 `pt_*`；撤销确认弹窗 MUST 准确区分 `notifier`（踢断中继并级联擦除受管推送目标）与 `client`（清除客户端 HPKE 公钥与绑定）影响提示；`remote_client` 下远程设备治理卡片计数保持为 `0`；双内核下全程原生 `<select>` 数为 `0`、零 `innerHTML` 违规、零水平/垂直溢出且零 `console.error`/`pageerror`

### Requirement: 三主题语义设计令牌、分模块样式隔离与受控单色矢量图标体系

桌面工作台 MUST 提供 `Obsidian`（默认深空黑）、`Slate`（深海蓝灰）与 `Daylight`（高对比浅色）三套三层语义设计令牌（包含 Diff 增删对比色阶、语法高亮色阶与实色半透明模态遮罩），并将旧版 `"dark"` 与 `"light"` 主题标识兼容映射至 `"obsidian"` 与 `"daylight"`；界面 MUST 保持三桌面平台安全区属性契约，所有模态与抽屉遮罩 MUST 仅使用实色半透明遮罩而严禁大面积模糊滤镜；界面图标 MUST 通过受控单色矢量图标库内联渲染（覆盖工作台常用线性图标与 `codex` / `agy` / `pi` 专属单色驱动图标），默认对辅助技术隐藏、零外部 CDN 且严禁任何原始 HTML 注入；样式文件 MUST 按壳层与预留功能模块物理分文件隔离以支撑并行开发零冲突。

#### Scenario: 三套主题切换、旧别名兼容映射、三平台安全区与受控单色图标零模糊渲染

- **WHEN** 在桌面壳预览入口与纯模型单元测试中依次将主题切换为 `obsidian`、`slate`、`daylight` 及旧版 `"dark"` / `"light"`，在 Windows、macOS、Linux 三平台标识间切换，并检查内联渲染的受控单色矢量图标及模态/抽屉遮罩计算样式时
- **THEN** 根节点 `data-theme` MUST 准确归一化为 `obsidian` / `slate` / `daylight` 并激活对应语义背景色与强调色；三平台安全区变量与顶栏快捷键提示（`⌘K`/`⌘J` vs `Ctrl+K`/`Ctrl+J`）MUST 准确切换；全部受控 SVG 图标与 `codex` / `agy` / `pi` 驱动图标 MUST 保持内联零外部资源且默认具备 `aria-hidden="true"`；模态与抽屉遮罩的 `backdrop-filter` MUST 为 `none` 且全源码零 `innerHTML` 与零原生 `<select>`

### Requirement: 平台中立可拖拽三栏插槽壳层、窄视口抽屉自适应与全局 LIFO Escape 焦点栈

桌面工作台壳层 MUST 提供无边框可拖拽顶栏（仅包含左栏开关、品牌标识、居中命令搜索触发器与右栏开关）以及承载顶栏横幅、左栏、主画布、右栏与全局模态层的标准插槽；左侧栏默认宽 `276px`（拖拽边界钳位 `240..=360px`）、右侧面板默认宽 `288px`（拖拽边界钳位 `240..=640px`），均 MUST 支持边缘指针拖拽调宽与双击复位；视口宽度小于 `1140px` 时 MUST 自动收起右侧面板，小于 `768px` 时左侧栏 MUST 转为带实色半透明遮罩的浮层抽屉且在 `1280×800` 与 `390×600` 双视口注入超宽长文本下保持根文档与外层壳零水平/垂直溢出；全局 `Escape` 键 MUST 经统一 LIFO 焦点栈按“浮动下拉菜单 → 模态内子态 → 顶层模态框 → 行内编辑取消”逐层剥离，栈空时仅令当前输入控件失焦而严禁误杀后台运行回合；壳层 MUST 提供活跃关窗守卫、原始载荷检查器及 `RemoteNotifier` 受限只读视图的标准挂接与权限分流能力。

#### Scenario: 三栏拖拽钳位与双击复位、断点收起抽屉零溢出、LIFO 逐层剥离与外围守护挂接

- **WHEN** 在 Playwright `chromium` 与 `webkit` 双内核及单元逻辑测试中依次执行：① 在 `1280×800` 视口拖拽左右分隔条至超界后双击复位；② 切换至 `1000×800` 与 `390×600` 窄视口并展开/按 `Escape` 收起左栏抽屉，同时注入超宽不可换行文本；③ 在叠加“浮动菜单 + 模态内子态 + 顶层模态框 + 行内编辑”且聚焦输入框、后台回合处于运行态时连续按 `Escape`；④ 验证关窗守卫、原始载荷检查器以及 `remote_notifier` 受限视图分流，并复跑既有 `/?smoke=1` 与 `/` 桌面回归时
- **THEN** 左右两栏宽度 MUST 严格钳位在各自合法区间并可通过双击复位；`1000×800` 下右栏 MUST 自动收起，`390×600` 下左栏抽屉展开与收起及双视口超宽注入均 MUST 保持 `scrollWidth <= clientWidth` 与 `scrollHeight <= clientHeight` 零溢出；连续按 `Escape` MUST 严格按四级 LIFO 优先级逐层单步剥离并在栈空时仅使输入框失焦，全程零误停后台运行回合；外围守护组件与 `RemoteNotifier` 受限分流 MUST 正常工作，且既有 `/?smoke=1` 与 `/` 全套回归保持全绿零退化

### Requirement: 全字段时间线结构化投影与主子会话树待决门禁聚合

纯协议客户端时间线投影引擎 MUST 在零浏览器 DOM 与零桌面宿主绑定下，完整透传并投影历史快照与实时增量的全部结构化字段（含文件变更对比、轮次用量遥测、冷态折叠元数据、任务规划清单与多题提问卡），并在后续增量携显式 `null` 时保留既有非空结构化载荷；针对整棵主子会话树，纯逻辑聚合器 MUST 按稳定条目键与单调事件序号去重汇总全部活跃 `pending` 态权限审批与结构化提问，并向祖先子会话累加子树待决计数。

#### Scenario: 历史分页与实时流式增量全字段投影及嵌套孙会话待决门禁聚合冒泡

- **WHEN** 在 `@auriga/contract-client` 纯 Node 单元测试中分别执行：① 通过历史分页与实时 `append` / `replace` 流式增量注入携带 `fileDiff`、`turnUsage`、`compactedAtMs`、`payloadRawBytes`、`planChecklist` 与 `elicitationCard` 的条目，再发送包含显式 `null` 结构化字段的后续增量帧；② 构造包含根会话、一级子会话与二级嵌套孙会话的多层委派树，在各层交错注入 `pending` 态 `approval_card` 与 `elicitation_card`，随后向其中部分卡片写入较晚事件序号的 `approved` / `submitted` / `cancelled` 终态覆盖或尝试构造环状父子索引时
- **THEN** 历史回读与实时增量投影条目 MUST 精确完整透传全部六个结构化字段且显式 `null` 更新 MUST 不清除已有非空载荷；`collectSessionTreePendingGates` MUST 准确返回根及各级嵌套子/孙会话的活跃 `pending` 审批与提问清单、正确将孙会话待决计数向上累加至直接父子会话与各级祖先、在收到终态更新后立即移出待决列表并清零祖先冒泡计数，且在存在异常环引用时 MUST 有界终止而不发生无限循环

### Requirement: 多节点工作台活跃回合状态机、防跳台守卫、复合键草稿租约隔离与零落库外部预览槽位

桌面多节点工作台状态存储 MUST 分离判定实况运行与等待用户阻塞门禁（待决审批与待决提问），确保回合完结后确定性回落至完成态；MUST 解耦用户主动筛选切换与活动会话状态流转，杜绝筛选态下操作卡片引发画布跳台；MUST 按复合会话键隔离输入草稿、`@` 工作区引用芯片与待发附件并在四类清理场景按所属节点释放临时 `Blob` 租约；点击外部原生历史只读预览时 MUST 仅驻留独立内存槽位，切走即销毁且零落库；模拟传输驱动 MUST 对齐子/孙会话审批外层归属并覆盖当前有效扩展契约响应。

#### Scenario: 活跃回合状态机闭环、筛选态防跳台、跨会话草稿与四类租约释放、零落库外部预览及确定性 Mock 契约覆盖

- **WHEN** 在 Vitest 纯模型单测与 Playwright `chromium` / `webkit` 双内核回归中依次验证：① 同一会话经历“待决提问 → 运行中 → 待决审批 → 全部完结”完整周期后计算生命周期状态；② 在侧栏处于「待介入」或「运行中」筛选条件时，对当前打开会话执行回答提问或批准审批使其状态转为完成，对照用户随后主动点击另一筛选胶囊时的行为；③ 在同节点多会话与跨节点会话间分别录入草稿文本、`@` 引用芯片与待发临时附件并来回切换，随后仅在当前会话执行发送；④ 分别触发移除未发附件、硬删除会话、断开与移除远程节点及离开未接管的外部预览会话；⑤ 打开外部原生会话预览并校验已登记会话列表长度与内容，随后切回常规会话或登记转正；⑥ 在 `mock-transport.ts` 按权限矩阵调用会话与工作区指令（`session_rename`、`session_config_update`、Worktree 创建/归档清理、`elicitation_respond`、`workspace_files_list`、`workspace_read_file` 含内联、`Blob` 旁路、二进制、`> 512 KiB` 超限返回 `exceedsSizeLimit: true` 与路径穿越拒绝）、本机管理指令（`pairing_request_decide` 角色降级/防提级）及展开子会话检验审批归属时
- **THEN** 会话状态 MUST 精确按 `question -> running -> approval -> done` 收敛且终态零残留运行态；在非用户主动换筛选操作期间 `canKeepActiveThreadPinned` MUST 保持返回 `true` 杜绝画布跳台，仅在用户主动切换筛选后按新条件重选会话；同节点及跨节点切会话草稿、引用芯片与待发附件 MUST 零串台且发送仅消费当前会话自身数据；全部四类清理场景 MUST 按所属 `nodeId` 触发 `blob_lease_release`（单项异常不阻断其余释放）；外部预览槽位 MUST 零写入 `sessions` 并在离开时销毁清理；`mock-transport.ts` 全部现行契约响应与子/孙会话外层 `subagentSessionId` 归属 MUST 确定性通过，且全仓静态检查与双内核全量回归保持全绿零退化

### Requirement: 零 innerHTML 块级 Markdown 与流式词法着色渲染器

桌面工作台组件层 SHALL 提供纯 AST/Token 驱动、严格零 `innerHTML` 的块级 Markdown 与流式代码块词法着色渲染器，支持 CRLF 归一化、流式未闭合代码块围栏、多语言族词法高亮、一键复制代码及危险协议链接纯文本降级。

#### Scenario: CRLF 归一化、流式未闭合代码块词法高亮与危险链接安全降级
- **WHEN** 渲染器接收包含 CRLF（`\r\n`）换行、标题/列表/引用/行内代码、流式尚未闭合的 fenced 代码块（涵盖 Shell 含 URL `#` 片段、CSS 含 `#hex` 色值、Python 与 Rust/TypeScript），以及 `javascript:`/`data:`/`vbscript:`/`file:` 等危险协议链接的不可信文本
- **THEN** 渲染器 MUST 先执行 CRLF 归一化并将正文与代码全部以结构化 SolidJS 节点渲染（严禁任何 `innerHTML` / 原始 HTML 注入）
- **AND** 流式未闭合代码块 MUST 即时识别围栏语言、保持高亮渲染并展示流式输出中指示，且提供一键复制代码按钮
- **AND** Shell 仅将行首或空白后的 `#` 识别为注释（URL 中 `#fragment` 不误判为注释），CSS `#hex` 色值 MUST 着色为字面量而非注释，仅 `http(s)://` 链接保留受控外链，危险协议链接一律降级为不可点击纯文本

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

### Requirement: 右侧工作区文件与子 Agent 检视面板

桌面工作台 `src/workbench/inspector/` 检视面板层 SHALL 提供面向当前活动会话的右侧「文件 / 子 Agent」双标签检视面板，支持会话变更优先过滤、截断友好提示、目录变更色点聚合、单击直接打开代码审阅窗、悬浮 `@` 一键注入引用芯片、右上角独立的 `×` 面板收起按钮以及子 Agent 详情入口。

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
- **THEN** 面板 MUST 展示各子 Agent 的标题、运行/待审/待答/完成状态圆点（含运行中强调色脉冲与存在待决审批/待回答门禁时的 `--amber` 琥珀色警示脉冲提示）、驱动徽章与最近摘要，并在无子代理时展示明确空态
- **AND** 点击任意子 Agent 条目 MUST 打开对应子 Agent 协同审阅弹窗；点击面板标签栏右上角 `×` 收起按钮 MUST 联动折叠工作台右侧面板

### Requirement: 双栏只读源码与 Split Diff 代码审阅工作台及双源加载

桌面工作台 `src/components/code/` 原语层与 `src/workbench/inspector/` 代码审阅弹窗层 SHALL 在严守 `styles -> components -> workbench` 单向分层与零 `innerHTML` 的前提下，提供兼容「内联直返 + `auriga-blob` 旁路双源」和「不可变历史轮次快照」的只读 `源码 / Split Diff` 双栏审阅工作台，并支持新版行号区间连选与 `@relative/path:Lstart-Lend` 引用回填。

#### Scenario: 顶栏仅保留源码与 Split 双视图及变更导航、上下文折叠、换行、搜索与 `[`/`]` 切换
- **WHEN** 用户打开代码审阅模态框并在顶栏切换视图模式、步进变更块、折叠或展开未修改上下文、开关自动换行、按 `⌘F`/`Ctrl+F`（或点击搜索图标）执行页内搜索并以 `Enter`/`Shift+Enter` 跳转、或按 `[` / `]` 切换文件
- **THEN** 顶栏 MUST 仅保留 `源码`（默认）与 `Split` 双视图切换及增删行数与受控 5 格 `DiffStatMeter` 比例条，严禁出现单栏 Unified Diff 视图或任何工作区文件还原/写入按钮；底栏 MUST 展示文件总行数（`N lines`）及「复制全文」「引用整份文件」快捷按钮；当在实时模式从 `Split` 视图切换至无变更文件时 MUST 自动切回 `源码` 视图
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
- **THEN** 点击与 `Shift + 单击` 新版行号 MUST 选中规范化后的闭区间并在底部弹出选区胶囊，展示 `@relative/path:Lstart` 或 `@relative/path:Lstart-Lend` 与选中行数，支持再次单击已选单行取消选区、「复制选区」、「引用回对话」（注入 `@relative/path:Lstart-Lend` 芯片、关闭弹窗并聚焦主输入框）与「追问选区 → 带选区填入对话」（将 `@relative/path:Lstart-Lend` 芯片与追问问题合并填入主对话输入坞草稿、关闭弹窗并聚焦输入框而不直接发出请求）；点击主输入坞中带 `:Lstart-Lend` 后缀的引用芯片重新打开代码审阅窗时 MUST 自动高亮目标行区间并平滑滚动可见；活跃行选区 MUST 注册到 `EscapeStack`（`modal_substate` 层），使首次按 `Esc` 优先清除行选区而非直接关闭弹窗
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

### Requirement: 左侧「节点-目录-会话」三级可折叠导航树、筛选与断连重连

桌面工作台左侧导航栏 MUST 提供环境节点选择器、一键折叠/展开、新建入口、单行四态活跃筛选（`全部 / 待介入 / 运行 / 已完成`）及最左侧垂直活动栏（支持层级树、状态优先级与归档箱三视图切换及偏好持久化），支持跨平台同名目录消歧、目录置顶、单目录默认 3 条折叠、断连探针与底部 Ghost 设置入口。

#### Scenario: 三级导航树折叠、跨平台同名目录消歧、状态筛选、超 3 条折叠、断连探针与底部设置入口

- **WHEN** 在单元测试（传入含 Windows `\` 盘符、UNC 与 POSIX `/` 路径的同节点同名目录及超过 3 条会话的目录）与 Playwright `chromium` / `webkit` 双内核独立侧栏预览视图中，依次执行切换环境节点范围、核验状态筛选在默认 `276px` 宽度下完整可见并切换筛选、置顶/取消置顶目录、展开/收起超过 3 条的历史会话、折叠节点或全部目录、点击断连节点重连探针按钮及点击底部整行无边框设置按钮并验证断连告警按需显隐，并核对会话行文本与 DOM 结构时
- **THEN** 同节点同名目录 MUST 自动补齐父路径段消歧（Windows 与 POSIX 路径分隔符均正确解析）；默认 `276px` 宽度下顶部单行四态活跃筛选按钮（`全部 / 待介入 / 运行 / 已完成`）MUST 无折行裁切且与 Activity Bar 三视图（层级树 / 状态优先级（待决策置顶 → 运行中 → 空闲/已完成沉底，附跨节点消歧目录与环境徽标） / 归档箱；`<768px` 窄视口整合进左栏抽屉，`RemoteNotifier` 受限态物理隐藏；`localStorage` 持久化偏好且冷启动不停留在归档箱）及列表过滤准确联动；超 3 条目录默认仅显示 3 条且支持展开与收起；断连节点一键重连 MUST 触发探针回调；会话行 MUST 不含 `+N / -M` 代码增删行数噪音、正确展示状态文字胶囊与右对齐驱动标识且原生 `<select>` 计数为 `0`；底部设置行 MUST 沉底贴合左栏下边缘并在恢复全在线后移除异常告警且点击任意热区触发设置入口回调

### Requirement: 防脉冲单驱动外部原生会话按需懒加载与零落库双路径接管

左侧项目目录底部不常驻「加载外部历史会话」按钮，而在目录行右侧「更多」菜单与右键菜单提供「浏览 / 导入外部会话…」入口（离线或无读权限时禁用）。启动、刷新、切节点或仅打开菜单时 MUST 保持零自动扫描（`external_sessions_list` 次数为 `0`）；仅显式打开受控弹窗后方按选中单一驱动（界面不含「单驱动查询」术语）分页查询并拦截过期乱序响应，不支持时展示降级提示；点击条目自动关窗写入只读预览槽位（零落库），并支持 `external_session_prompt` 双路径接管。

#### Scenario: 零自动扫描、单驱动懒加载与不支持降级、零落库预览与双路径接管

- **WHEN** 在 Playwright `chromium` 与 `webkit` 双内核中打开侧栏预览视图：先观测首屏加载及切换节点范围选择器后的命令调用记录，核实目录底部无常驻外部会话按钮且离线节点目录菜单中的「浏览 / 导入外部会话…」为禁用态；随后通过在线目录右侧「更多」菜单点击「浏览 / 导入外部会话…」打开接入 `EscapeStack` 的受控弹窗、点击「加载更多」游标分页、切换至不支持枚举的 `Pi` 驱动、切回 `Codex` 点击两条外部会话分别查看只读预览（含超长早期截断提示）并分别通过「登记并接管」与「直接发消息接管」完成接管时
- **THEN** 首屏启动与节点范围切换期间 `external_sessions_list` 调用次数 MUST 严格为 `0`，弹窗内不含「单驱动查询」技术文案；显式点击打开弹窗与切驱动每次 MUST 仅请求单个 Harness；`Pi` 返回 `capability_unsupported` 时 MUST 呈现明确友好提示；点击预览 MUST 自动关闭弹窗、写入只读预览槽位并显示截断提醒而不写入已登记会话列表；两条接管路径均 MUST 准确调用 `external_session_prompt`（无文本路径传 `text: null`，直发路径传非空 `text`）并将新登记会话切入常规会话列表

### Requirement: 会话上下文菜单与四类受控生命周期弹窗（重命名/新建/Fork/归档硬删除）

桌面工作台会话行 MUST 提供防溢出上下文菜单及四类 `@kobalte/core/dialog` + `Escape` 栈模态框：① 重命名对接 `session_rename`；② 新建按 `canWriteSessions` 过滤并拦截无写权限节点、按 `(nodeId, harnessId)` 隔离能力与禁用驱动、遵守零隐式覆写（未主动修改或等于驱动原生默认项时 `model` 与 `permissionMode` 下发 `null`）、`~/`/目录浏览/目录行 `+` 预填（零预设芯片）与离线拦截，失败仅弹窗内回显；③ Fork 锁定外部预览、异构降级 Worktree；④ 归档/硬删除默认 `cleanupWorktree: false`；双内核 `390×600` 零原生 `<select>`、零 `innerHTML` 与零溢出。

#### Scenario: 上下文菜单、四类受控弹窗生命周期、Fork 降级护栏、默认不清理 Worktree 与 390×600 双内核零溢出

- **WHEN** 在单元测试与 Playwright `chromium` / `webkit` 双内核（含 `1280×800` 与 `390×600` 窄视口及抽屉/弹窗打开态）中依次验证：① 打开上下文菜单执行重命名；② 打开新建会话弹窗验证无写权限节点（如 `remote_notifier`）已被过滤且不渲染预设芯片列表、支持手动路径输入与目录行 `+` 自动预填、Worktree 切换、在未主动改选或选中驱动原生默认项 vs 显式改选非默认 `model` / `permissionMode`（覆盖无权限枚举 `pi` 与有枚举 `codex`/`agy`）提交 `session_create`，切换异构多节点、无历史会话远程节点、停用单个/全部驱动与离线节点回调；③ 分别在外部只读预览、支持原生分叉的 `Codex` 会话及重名分支输入下触发 Fork 弹窗；④ 对含受管未清理 Worktree 的会话先后打开归档弹窗与彻底删除弹窗，以及对已归档会话取消归档时
- **THEN** `session_rename`、`session_create`、`session_fork`、`session_archive` 与 `session_delete_hard` 均 MUST 按精确参数发出（其中未主动修改或等于驱动默认项时 `model: null`、`permissionMode: null` 零隐式覆写交由原生决策，仅显式选择非默认项时透传目标值）；跨节点切换与无历史会话远程节点新建 MUST 严格按目标 `nodeId` 隔离展示已启用驱动芯片、候选模型与权限档位（零跨节点污染），被禁用驱动 MUST 被过滤且全禁用时 MUST 阻断提交并引导跳转「Harness」设置，离线节点新建 MUST 禁点提交且回调环境设置跳转；外部预览 MUST 无法触发分叉；异构或不支持原生分叉 MUST 自动降级为独立 Worktree 新建且重名/非法分支 MUST 被拦截；`cleanupWorktree` 复选框每次打开 MUST 默认为 `false`（未勾选传 `false`，显式勾选传 `true`）；双视口全流程 MUST 零原生 `<select>`、零 `innerHTML`、零 `backdrop-filter: blur()`、零 `console.error`/`pageerror` 且 `document.documentElement` 与 `[data-testid="workbench-shell"]` 零水平/垂直溢出

### Requirement: 双栏弹窗式设置中心、环境节点运维、失败关闭配对与本机 2A 角色降级治理

工作台设置中心 MUST 按「环境节点 → Harness → 会话与权限 → 外观与排版 → 快捷键 → 维护与诊断」排序渲染双栏弹窗（窄屏切换顶部标签栏且 `390×600` 零溢出），按四级 `AccessScope` 裁剪入口，并在粘贴配对码后立即擦除密码框 DOM 值及支持 2A 批准时单向降级为 `RemoteNotifier`（禁止越权提级与泄露原始 HPKE 公钥或 `pt_*`）。

#### Scenario: 四级 `AccessScope` 裁剪、环境节点启停与失败关闭配对码擦除
- **WHEN** 用户在 `local_owner` 模式下二次确认停机（`host_shutdown`）或重连本机宿主，或在远程节点详情页二次确认仅断开本地连接并释放暂存附件租约（`desktop_remove_remote_node`），以及在配对抽屉密码框粘贴或输入 `auriga-pair:v1:` 配对码
- **THEN** 合法配对码仅接受 `https://` 或 `wss://` 无参数端点与 64 位十六进制 SPKI 指纹并立即令 DOM 密码框 `input.value === ""`，非法格式失败关闭阻断提交；`remote_client` 与 `remote_notifier` 物理隐藏本机运维及网关管理入口。

#### Scenario: 本机远程网关热启确认、配对码倒计时与 2A 最小权限角色降级及分级撤销
- **WHEN** `local_owner` 或 `local_admin` 确认网关热启回显信息（监听地址、TLS 模式、分组 SPKI 指纹）、刷新单次配对码倒计时、对 `client` 申请的待审 2A 请求选择确认原角色或单向降级为 `notifier` 提交 `pairing_request_decide`、对 `notifier` 申请核验禁提级警示，或按角色分级二次确认撤销已配对设备
- **THEN** 请求按 `grantedRole` 写入或拒绝越权提级，已授权设备列表仅展示角色徽章、分组指纹与脱敏推送绑定计数（`Client` 委派中继或 `Notifier` 绑定数），全量 DOM 零暴露原始 HPKE 公钥或 `pt_*` 令牌。

### Requirement: 极简本地 Harness 四要素配置、只读安装指引与自定义路径防注入

桌面工作台「会话与权限」页 MUST 仅保留通用会话策略；仅 `local_owner`/`local_admin` 可在「Harness」页管理已集成项与 `availableCatalog`：支持添删声明式集成（内置不可移除、防 `.cmd`/`.bat` 与控制字符注入）、按真实能力选默认权限及手动触发 `harness_reload_env`；零并发/熔断卡片且远程全隐藏。

#### Scenario: 四要素极简驱动卡片、Windows 批处理拦截、只读安装指引与远程权限隐藏

- **WHEN** 在单元测试及 Playwright `chromium` 与 `webkit` 双内核（覆盖 `1280×800` 与 `390×600` 视口及三套主题）中分别以 `local_owner` 与 `remote_client` / `remote_notifier` 加载设置中心：在 `local_owner` 下检查「会话与权限」与「Harness」标签页，依次验证已集成驱动配置（启停、`defaultPermissionMode` 遵循原生默认、`.cmd`/`.bat` 拦截）、从未安装目录添加自定义/声明式 ACP 集成（含 `displayName`、`customProgram`、`customArgs` 与非法参数防注入拦截）并移除可移除声明式项、点击「重载环境并平滑重启」按钮触发 `harness_reload_env`，再切换为 `remote_client` / `remote_notifier` 检查设置页与传输命令日志时
- **THEN** 「会话与权限」标签页 MUST 不包含全局 4 档权限预设；「Harness」标签页 MUST 清晰区分已集成项与可发现目录、支持声明式集成添加/移除（内置不可移除）及 `customArgs` 防注入校验、「重载环境并平滑重启」按钮正确派发 `harness_reload_env` 并展示脱敏反馈，全局并发进程池卡片、顶栏/行内风控熔断横幅及单租户网关合规说教卡片计数均 MUST 严格为 `0`；`.cmd`/`.bat` 与含控制字符参数 MUST 被前端内联拦截；`remote_client` 与 `remote_notifier` 下本地 Harness 配置及环境重载入口 MUST 完全不可见，双视口三主题下零双轴溢出、零原生 `<select>`、零 `innerHTML` 与零控制台报错

### Requirement: 维护诊断三卡片、物理绝对路径备份校验与全局命令中心导航

维护与诊断标签页 MUST 集成 `host_doctor` 脱敏自检（回显系统环境与纯粹驱动启用/探测状态，MUST NOT 拼装并发配额、熔断状态或部署合规提醒字段）、支持本机/远程节点切换的 `storage_stats` 与二次确认 `storage_compact_cold`（`remote_client` 隐匿物理路径与本机运维项），以及强制拦截 `~` 与相对路径的 `host_backup_create` 与只读终端恢复命令；`⌘K` 命令中心 MUST 支持键盘导航跳转会话（支持按 `gitBranch` 分支名检索及已归档自动切筛选）、跳过二进制源码并令已删文件直达 `Split` 视图及切换主题/密度/设置页。

#### Scenario: 诊断自检、多节点存储权限裁剪与物理绝对路径备份拦截

- **WHEN** 管理员运行 `host_doctor` 审计脱敏报告、切换本机与远程节点查看存储账单并二次确认执行冷态瘦身，或在备份路径框输入 `~/backup.auribak`、相对路径与合法绝对路径后提交 `host_backup_create`，以及切换为 `remote_client` 访问维护页
- **THEN** `host_doctor` 自检报告 MUST 仅格式化输出系统基础指标与驱动启用/探测摘要（不含并发配额、熔断器或合规提醒冗余文本）且通过脱敏白名单校验；`~` 与相对路径被前端校验明确拦截，合法物理绝对路径生成 `.auribak` 结果并展示只读 `auri backup restore` 复制命令；`remote_client` 可查看远程存储账单但隐藏宿主机物理路径、健康自检与一致性备份卡。

#### Scenario: `⌘K` 命令中心键盘导航、已归档会话筛选切换与工作区文件过滤直达

- **WHEN** 用户按下 `⌘K` / `Ctrl+K`（或点击顶栏命令触发器）打开命令中心，使用 `ArrowUp`/`ArrowDown`/`Enter` 或搜索过滤选中已归档会话、未删除源码文件、已删源码文件（`changeKind === "deleted"`）、二进制文件或主题/展示密度/设置页入口
- **THEN** 二进制文件被跳过不出现在文件结果中；选中已归档会话自动切换至 Activity Bar 归档箱视图（`archived`）并激活会话；选中已删源码文件直达 `Split` 对比模式；按 `Escape` 按 LIFO 焦点栈收起弹窗而不中断活跃运行回合。

### Requirement: 能力驱动的悬浮弹性输入坞、零预热状态栈与归档离线保护

桌面工作台输入坞 MUST 按需挂载可展开的只读 `PlanChecklist` 进度条（全部完成且回合结束后自动收起隐藏）、服务端只读排队展示（禁前端 `splice` 撤回）及离线重连横幅（离线锁定发送）；程序性聚焦、用户主动聚焦与键入草稿全过程均 MUST NOT 发送 `session_prewarm`；`archived === true` 时 MUST 禁用输入框及工具栏并提供「取消归档后继续」；工具栏 MUST 展示锁定驱动徽章与分叉菜单，并基于 `@kobalte/core` 零原生 `<select>`、零硬编码 CLI 标志按 `HarnessCapabilities` 与观测态（Observed）动态显隐模型、推理强度与权限模式选择器（冷态空模型列表自然隐藏不展示伪造名单，展示观测态绝不自动触发 `session_config_update` 覆写，高危档显式警示）。

#### Scenario: 能力组合动态显隐、配置更新、任务进度条状态、零预热脉冲及归档离线保护

- **WHEN** 在 Vitest 纯模型单测及 Playwright `chromium` / `webkit` 双内核验证入口（`/?composer-preview=1`）中依次验证：① 切换全能力预设（`codex`）、冷态空模型列表预设（`models: []`）、无推理强度能力预设与无推理/无权限预设（`pi`），核查仅展示 `observedModel` / `observedPermissionMode` 而不自动触发覆写，且仅在用户显式切换模型/权限模式时派发 `session_config_update`（含切换至默认档位，选回默认推理强度时在 `session_prompt` 透传 `effort: null`）；② 注入进行中与“全部完成 + 回合结束”的 `PlanChecklist` 及服务端只读排队展示；③ 触发程序性自动聚焦、用户主动点击聚焦与连续键入草稿字符；④ 切换至离线节点会话点击「立即重连」，以及切换至 `archived: true` 已归档会话并点击「取消归档后继续」时
- **THEN** 模型、推理强度与权限模式三类选择器 MUST 精确按 `HarnessCapabilities` 显隐（冷态空模型表自然隐藏不伪造静态名单，`supportsEffort` 为假或 `supportedEfforts` 为空时隐藏推理强度，`permissionModes` 为空时隐藏权限模式），观测态展示绝不引发自动 `session_config_update` 覆写，高危权限档 MUST 呈现警示样式；`PlanChecklist` MUST 支持原地展开/收起并在全部完成且回合结束后自动收起隐藏；聚焦与输入草稿期间 `session_prewarm` 观测次数 MUST 严格为 `0`；离线态 MUST 锁定发送并允许重连恢复，归档态 MUST 禁用编辑与工具栏并在点击恢复后派发 `session_archive(archived=false)` 解锁

### Requirement: 单一事实源 @ 文件引用浮层、附件租约与活跃回合排队转向操控

输入坞 MUST 维护 `@` 工作区相对路径引用与附件租约芯片并动态切换动作组：输入或点击 `@` MUST 弹出浮层（剔除二进制与 `deleted` 文件），选中剥离 `@query` 并存入带完整相对路径与可选行号的芯片，提交前提取手打 `@path:Lstart-Lend`（同名歧义保留原文）；文件选择与粘贴截图 MUST 校验 `16 MiB` 硬上限（移除释放 `blob_lease_release`），纯图片或纯芯片无正文 MUST 允许发送；活跃回合无草稿显示「停止 / 取消本轮」（具写权限且无选区 `Ctrl+C` 中断），有草稿显示「取消本轮」、「加入排队（`Enter`）」及按 `supportsSteer` 门控的「转向纠偏（`⌘Enter`/`Ctrl+Enter`）」；外部预览区分「登记并接管（`text: null`）」与「发送并接管」；`720px` 与 `390×600` 下 MUST 弹性换行零溢出且零 `innerHTML`。

#### Scenario: @文件过滤与手打提取、16 MiB 附件校验、纯芯片/纯图片发送、活跃回合排队转向与窄视口零溢出

- **WHEN** 在 Vitest 单测与 Playwright `chromium` / `webkit` 双内核中依次执行：① 键入 `@` 或点击 `@` 按钮打开浮层检查二进制（含显式标记与常见二进制扩展名）及 `deleted` 文件过滤结果，键盘选中并剥离 `@query`，测试手打 `@<相对路径>:L1-L5` 与 Monorepo 同名歧义保留行为；② 测试超过 `16 MiB` 的超限文件拒收、正常本地文件/粘贴截图生成芯片、移除芯片触发 `blob_lease_release`，以及纯图片附件或纯 `@` 引用芯片无正文直接发送；③ 在外部预览态验证「登记并接管」与输入后「发送并接管」；④ 在活跃回合下测试具写权限且无草稿时无选区 `Ctrl+C` 快捷中断（对比只读权限、有草稿与有选区均不误中断）、输入草稿后测试「加入排队（`Enter`）」与「转向纠偏（对比 `supportsSteer: true` 与 `false` 的显隐及 `Ctrl/⌘+Enter` 派发 `session_steer`）」；⑤ 在 `720px` 阅读列宽与 `390×600` 窄视口及多主题下校验弹性换行与溢出度量时
- **THEN** 浮层 MUST 剔除所有二进制与 `deleted` 文件且选中后文本 `@query` 精确剥离、完整相对路径与 `:Lstart-Lend` 留存芯片，Monorepo 同名歧义不误替换；超 `16 MiB` 文件 MUST 被拒绝并提示上限，正常附件移除 MUST 释放租约，纯图片或纯芯片无正文 MUST 成功发送有效非空载荷；外部预览无草稿 MUST 发送 `text: null` 登记指令、有草稿 MUST 发送非空接管指令；仅当具写权限、无草稿且无选区时 `Ctrl+C` MUST 派发 `session_cancel`，`Enter` MUST 入队而仅当 `supportsSteer === true` 时显示转向按钮并由 `Ctrl/⌘+Enter` 派发 `session_steer`；全视口与三主题下零原生 `<select>`、零 `innerHTML`、零模糊滤镜且根文档、输入坞及工具栏按钮均零溢出无裁剪

### Requirement: 三栏 IDE 桌面工作台根入口总装配与旧面板物理清退

桌面工作台根入口（`/`）MUST 保持 SolidJS 受控视图栈并装配默认 `obsidian` 主题的三栏工作台：集成精简顶栏、`topBanner` 槽位（仅承载断连重连、只读作用域与状态横幅，零风控熔断横幅）、左栏三级树与弹窗、中央时间线与零预热 `ComposerDock`、右栏检视与审阅/子 Agent 弹窗及极简六标签设置中心与 `⌘K` 命令中心；同时 MUST 物理移除旧面板、`CircuitBreakerBanner`、`prewarm-controller`、`StartupModeDialog`、纯远程空态视图及废弃样式，启动后直接进入工作台并保留 `CloseGuard`、断连重连、`RawInspectorDrawer`、`RemoteNotifier` 分流与独立预览路由。

#### Scenario: 根入口三栏全模块跨屏串联闭环、桌面生命周期守护与双视口双内核零溢出

- **WHEN** 在 Playwright `chromium` 与 `webkit` 双内核（覆盖 `1280×800` 标准三栏视口与 `390×600` 窄视口抽屉自适应）访问工作台根入口 `/` 依次演练：① 默认 `obsidian` 主题、精简顶栏、直接进入主工作台（零启动模式引导弹窗）与关窗拦截 / 断连显式重连 / `RawInspectorDrawer` 生命周期守护；② 左栏节点-目录-会话三级树（新建 Worktree、重命名、Fork、归档与彻底删除、目录级单驱动外部会话懒加载与只读预览双路径接管）；③ 中央时间线（4 档密度、`PlanChecklistCard`、多题 `ElicitationCard`、`ApprovalCard`、`TurnFileChangesCard` 不可变快照与恶意载荷防 XSS）及底部 `ComposerDock`（切换冷会话/主动聚焦/键入草稿零 `session_prewarm`、动态模型/推理/权限切换、`@` 文件引用、附件租约与排队/转向）；④ 右栏文件树与子 Agent 列表、点击文件打开 `CodeReviewModal`（覆盖 `<= 128 KiB` 内联与 `> 128 KiB` Blob 旁路、行号区间回填 `@path:Lstart-Lend` 芯片及追问）与 `SubagentWorkbenchModal` 经 `Esc` / 「返回子 Agent」原路往返；⑤ 弹窗式 `SettingsModal`（网关热启、2A 角色降级/禁提级、极简四要素 Harness 卡片与 `.cmd`/`.bat` 拦截、精简 `host_doctor` 诊断与存储瘦身备份）与 `⌘K` 命令中心跨面板导航时
- **THEN** 根入口 `/` MUST 无缝联动上述全部模块而不依赖任何已物理清退的组件或预热控制器（源码与构建产物零残留死引用，且新建未发消息、冷切换、聚焦与键入草稿期间 `session_prewarm` 次数严格为 `0`，设置中心与顶栏零并发池/零熔断/零合规说教横幅）；外部预览、离线节点、已归档会话与四级 `AccessScope`（含 `remote_notifier` 受限视图）裁剪全部准确生效；宽/窄双视口与双内核下根文档及外层壳 MUST 满足零横向/垂直溢出、零原生 `<select>`、零 `innerHTML`、零 `backdrop-filter: blur()` 与零控制台报错，且 `/?smoke=1` 及全部独立模块预览路由保持全绿零退化

### Requirement: 本机与远程节点统一受控目录浏览弹窗与假预设清理

桌面工作台 MUST 彻底清理 `ops-helpers.ts` 中的冗余工作区预设持久化及 `NewSessionModal` 内的预设芯片列表（零 `new-session-preset-*` 渲染，路径提示精简为浏览宿主机目录或手动输入 `~/`），并在路径输入框旁提供「浏览文件夹」入口，使本机与远程在线节点统一弹出受控 `DirectoryBrowserModal`：支持面包屑导航、返回上级、主目录、盘符切换、过滤、Git 标识、不可达回退、防竞态与基于 `Escape` 栈的嵌套保护。

#### Scenario: 假预设清理、目录面包屑纯模型、Mock 权限校验与双内核本机/远程目录浏览交互

- **WHEN** 在 Vitest 单元测试与 Playwright `chromium` / `webkit` 双内核端到端回归中依次验证：① 校验 `ops-helpers.ts` 与 `session-modals-model.ts` 已彻底移除冗余工作区预设导出、`buildDirectoryBreadcrumbs`（Windows / UNC / POSIX）、`filterDirectoryEntries`、`normalizeDirectoryErrorMessage` 及 `mock-transport` 对 `local_owner`/`~` 放行与 `remote_notifier` 拒绝；② 在 `/?multinode=1` 打开 `NewSessionModal` 确认不渲染预设芯片并填写标题后，依次对本机节点与远程在线节点点击「浏览文件夹」打开 `DirectoryBrowserModal`，测试主目录/盘符切换、进入子目录、识别 `Git` 仓库徽章、按 `Esc` 仅关闭目录弹窗而不丢表单，以及点击「选中」/「选择当前目录」回填路径输入框时
- **THEN** 冗余工作区预设链路 MUST 彻底清除且纯模型单测全绿；`DirectoryBrowserModal` 层叠层级 MUST 高于外层 `NewSessionModal` 遮罩以正常响应点击，本机（Windows 盘符与路径）及远程节点（Linux 目录树与节点徽章）均可自由浏览并回填所选路径，按 `Esc` MUST 仅收起目录浏览弹窗而保留 `NewSessionModal` 打开状态及已填标题，且双内核与窄视口下零溢出、零控制台报错

### Requirement: Codex 超集原生内联代码审查（session_review）受控交互入口

桌面工作台 MUST 基于当前选中会话所属驱动的能力标记 `capabilities.supportsReview`、连接写权限、节点在线态、非归档态与非外部只读预览态提供 `session_review` 原生内联代码审查交互入口（严禁硬编码驱动名称）；用户可通过右栏检视面板或 `⌘K` 命令中心打开基于 `@kobalte/core/dialog` 与全局 LIFO `Escape` 焦点栈的受控审查弹窗（零原生 `<select>`），选择 `uncommittedChanges`、`baseBranch`、`commit` 或 `custom` 四类标准 `ReviewTargetWire` 并发起 `session_review`，由主时间线实时承接审查流输出与 `FileDiff` 结果；当会话处于忙碌回合、有排队输入或有待决审批/追问时 MUST 按控制面互斥规则禁用触发并提示原因。

#### Scenario: 能力权威门控、四类目标受控弹窗与双内核全链路交互闭环

- **WHEN** 在 Vitest 单元测试与 Playwright `chromium` / `webkit` 双内核（覆盖 `1280×800` 与 `390×600` 视口）依次验证：① 对 `supportsReview: true` 的活跃空闲可写会话，从右栏文件面板「启动代码审查」入口与 `⌘K` 命令中心条目分别唤起 `SessionReviewModal`，测试 `Esc` 关闭与空输入校验拦截，并依次提交 `uncommittedChanges`、`baseBranch`、`commit`（含可选标题）与 `custom` 四类 `ReviewTargetWire`；② 切换至 `supportsReview: false`（`pi` / `agy`）会话、只读作用域（`remote_notifier`）、外部只读预览会话、已归档会话及离线节点；③ 切换至活跃运行中/排队/待决审批或追问会话
- **THEN** ① 可写且支持审查的空闲会话 MUST 成功派发 `session_review` 并在主时间线实时渲染内联审查文本流与 `FileDiff` 卡片；② 不支持审查、只读作用域、外部预览、已归档或离线节点下，右栏与 `⌘K` 中的代码审查入口 MUST 严格隐藏且绝不误触发；③ 活跃运行中、排队输入或存在待决审批/追问时入口保持禁用并明确提示等待当前回合或待决交互完成；④ 全部新增 UI 与样式 MUST 满足零原生 `<select>`、零 `innerHTML`、零 `backdrop-filter: blur()`、零水平溢出与零控制台未捕获报错

### Requirement: 目录浏览弹窗统一「新建文件夹」交互、前端预校验与嵌套焦点栈保护

桌面工作台 `DirectoryBrowserModal` MUST 为本机与远程在线节点统一提供「新建文件夹」内联创建入口（经 `host_create_directory` 受控协议执行）：支持在当前浏览目录下输入新文件夹名称并按客户端跨平台规则预校验，展开新建输入条时按 `Esc` 优先收起新建输入条而不关闭外层目录弹窗或 `NewSessionModal`；发生非法名称、重名已存在、无写权限或无权限角色错误时展示脱敏中文错误提示；创建成功后自动刷新当前目录列表并提供「进入目录」与「直接选中」快捷操作，选中后将新路径回填至 `NewSessionModal` 用于新建项目会话。

#### Scenario: 新建文件夹纯模型校验、Mock 权限/冲突处理与双内核本机/远程创建交互闭环

- **WHEN** 在 Vitest 单元测试与 Playwright `chromium` / `webkit` 双内核（含 `1280×800` 与 `390×600` 视口）中依次验证：① `validateNewDirectoryName` 对合法名、空白、`.`/`..`、`/`/`\`、控制字符、非法符号、尾随点/空格及 Windows 保留设备名的拦截结果，`normalizeCreateDirectoryErrorMessage` 错误映射，以及 `mock-transport` 对 `local_owner`/`remote_client` 创建、重名冲突、只读目录拒写与 `remote_notifier` 拒绝的行为；② 在 `/?multinode=1` 打开 `NewSessionModal` 并唤起 `DirectoryBrowserModal`，分别在本机节点（`C:/Users/mock/projects`）与远程在线节点（`/home/remote-dev/projects` 及只读目录 `/srv/readonly`）触发「新建文件夹」：校验非法名拦截、按 `Esc` 仅收起新建输入条不关弹窗、在只读目录触发无写权限提示、合法创建后列表更新、重复创建同一名称报错及通过「直接选中」或「进入目录 + 选择当前目录」回填路径并提交创建会话时
- **THEN** 纯模型校验与 Mock 权限/冲突单测 MUST 全部通过；双内核下本机与远程节点均 MUST 正常展开内联创建条、遵守嵌套 `Escape` 焦点栈逐层收起顺序、准确展示脱敏中文错误并在创建成功后刷新目录与回填新建路径完成会话创建，且宽/窄双视口下零横向/垂直溢出、零原生 `<select>`、零 `innerHTML` 与零控制台报错

### Requirement: 桌面工作台 URL 模式网页授权安全确认卡与未知反向请求只读诊断提示卡

桌面工作台 `ElicitationCard` 在 `mode === "url"` 时 MUST 仅消费脱敏 `urlAuth`：仅本机 `local_owner` 显示打开系统浏览器（`elicitation_open_url`）、完成授权与取消按钮，远程节点 MUST 仅展示本机授权只读引导且零按钮；`DiagnosticNoticeCard` MUST 纯声明式只读渲染诊断通知，严禁使用 `innerHTML`。

#### Scenario: 本机 URL 网页授权确认交互、远程只读引导隔离与 DiagnosticNoticeCard 只读防 XSS 渲染

- **WHEN** 在 Vitest 单元测试与前端规范检查中验证：① `ElicitationCard` 在 `local_owner` 与 `remote_client` 作用域分别渲染携带 `mode: "url"` 与 `urlAuth` 的卡片（覆盖触发 `elicitation_open_url`、提交 `url_auth_completed` 与 `cancelled` 及远程拒权）；② `DiagnosticNoticeCard` 与时间线投影层接收 `UnsupportedReverseRequest` 与 `BlockedExternalUrlAuth` 并经历史分页/流式合并渲染；③ 对桌面包执行静态检查、安全边界检查与 Playwright 双内核回归时
- **THEN** 本机 `local_owner` 场景下 MUST 依次通过 `elicitation_open_url` 与 `elicitation_respond` 闭环交互且卡片仅展示脱敏来源摘要与状态引导；远程节点（`remote_client`/`remote_notifier`/`local_admin`）下 `mode: "url"` 卡片 MUST 彻底隐藏打开浏览器与完成确认按钮，仅展示本机只读操作引导；`DiagnosticNoticeCard` MUST 纯声明式只读安全转义渲染诊断摘要（零 `innerHTML`、零交互操作指令）；全部类型检查、`eslint-plugin-solid`、安全边界检查及 Playwright 双内核套件 MUST 全绿通过

### Requirement: 桌面工作台接入图像/外部会话能力边界并清除非图标领域硬编码 `"codex"` 特判

桌面工作台 `@auriga/desktop-workbench` MUST 保守默认新增能力位为 `false`：`ComposerDock` 依据 `supportsImageAttachments` 前置过滤与拒收图片同时放行文档附件；外部会话弹窗以非阻断态势标识支持与不支持列举/预览/恢复的驱动并兼容既有 `WKBN-029` 切换降级检查；除品牌视觉图标映射与测试夹具外，全工作台非图标业务源码 MUST 消除 `"codex"` 硬编码特判，改由公共通用驱动解析与首项可用驱动推导。

#### Scenario: 图像附件能力边界前端拦截、外部会话能力提示及全组件去 `"codex"` 特判验证

- **WHEN** 在 Vitest 单元测试与 Playwright 双内核 E2E 中运行：（1）在选中驱动声明 `supportsImageAttachments: false`（但允许文档附件）与 `supportsImageAttachments: true` 两种状态下分别触发图片选择/粘贴及普通文本文件选择；（2）打开目录外部会话弹窗校验支持与不支持 `supportsExternalSessions`/`supportsExternalPreview` 驱动的能力标记及 `WKBN-029` 切换降级兼容；（3）仅配置自定义驱动（不含 `"codex"`）打开新建弹窗、派生分支弹窗、检查器、外部预览及设置页，并运行前端类型/Lint/安全静态检查时
- **THEN** 场景（1）`supportsImageAttachments: false` 下 `<input accept>` 不包含 `image/*` 且选择/粘贴图片立即提示不支持并阻止上传（文档附件不受影响），`true` 时完整支持图片发送；场景（2）能力标签清晰反映外部列举/预览支持状态且既有降级查看流程保持可达；场景（3）非 `"codex"` 环境下默认选用首个可用驱动且展示/分支命名自然泛化，Vitest、`eslint-plugin-solid`、`tsc`、前端安全护栏与 Playwright Chromium/WebKit 双内核套件全绿通过

### Requirement: Harness 设置按宿主来源、参数与移除权限分别呈现

工作台 MUST 只在本机可管理节点提供配置操作，协议轨道不得决定集成来源或授予移除权限。

#### Scenario: 添加目录项与自定义接入

- **WHEN** 本机管理员从目录添加原生或标准 ACP 项，或通过自定义表单添加
- **THEN** 目录请求 MUST 省略 `source` 与 `customArgs`，由宿主解析来源及默认参数；自定义请求 MUST 明示 `declarative_acp` 并保留验证后的参数

#### Scenario: 相同轨道的不同来源与旧节点

- **WHEN** 查看或编辑内置、声明式或缺少可选字段的旧节点条目
- **THEN** 仅声明式来源 MUST 显示自定义标记；标准 ACP、声明式或已有非空参数的项 MUST 能编辑启动参数，未修改参数时 MUST 省略参数覆写；仅明确可移除且非内置的项可移除，缺省不可移除

#### Scenario: 远端节点无配置入口

- **WHEN** 远程客户端或通知端查看设置
- **THEN** 工作台 MUST 隐藏本机管理入口，不发送配置写入、移除或环境重载命令

### Requirement: 原生恢复风险提示与原会话输入保护

工作台 MUST 区分恢复能力声明、本次执行结果与历史可读性。工作台 MUST NOT 自动重发、自动新建、迁移草稿或因恢复提示新增探测、预热与权限入口。

#### Scenario: 新建与会话状态按已有证据说明有效期

- **WHEN** 打开新建入口或选择既有会话，能力缺失、为假或明确支持原生恢复
- **THEN** 新建前 MUST 说明不支持恢复的临时会话只在原上下文存续期间可续聊，回收或退出后可能需要新建。既有会话仅自身明确支持时可显示支持原生恢复，不承诺成功。缺失与假值 MUST 保持未知并提示临时风险，不能据此禁发或断言失效

#### Scenario: 直接发送失败保留草稿并按本次结果提示

- **WHEN** 直接发送得到恢复不支持、暂时失败、账号限制、其他能力错误或回执不明，随后用户重试或手动新建
- **THEN** 输入区 MUST 以纯文本呈现宿主脱敏提示，明确结束时依提示手动新建并保留可读历史，暂时失败可主动重试，不按文案或通用类别推断阶段或锁定会话。结果不明时 MUST 提醒先核对历史，不能宣称未发送。原会话保留草稿和仍有效引用，成功仅消费对应输入，新会话不带入旧草稿

#### Scenario: 切换与重连隔离恢复反馈

- **WHEN** 在 Chromium 与 WebKit 宽窄视口切换节点或会话、浏览历史与外部只读预览、断线后重连
- **THEN** 反馈与草稿 MUST 按节点和会话隔离，旧回执不得污染新输入，重连不重发且不复活已释放附件，沿用权限与租约清理。浏览历史 MUST NOT 启动工具，外部预览保持可达，界面无溢出或未处理异常

### Requirement: 独立 Vue 五区工作台预览

仅在独立 Vue 预览中，以下默认主题、五区布局与返回顺序 MUST 取代旧生产三栏与默认深色规则。旧生产入口保持原行为。预览 MUST 标明示例数据且不访问真实宿主、不持久化。

#### Scenario: 三主题与五区响应式布局

- **WHEN** 打开预览并切换主题或改变窗口大小
- **THEN** 首次 MUST 默认 Daylight，有效示例偏好优先，可切换 Obsidian 和 Slate。宽窗左导航轨、会话栏、主对话、协作区、右导航轨依次排列，默认宽度为 48、264、自适应、340、40 像素。小于 1140 时协作区转抽屉，小于 809 时会话栏也转抽屉，两抽屉默认关闭且互斥。小于 768 时导航轨缩为 42 与 36，小于 640 时隐藏右轨并保留协作入口。三平台安全区不得遮挡操作

#### Scenario: 调宽与逐层返回

- **WHEN** 用指针或方向键调宽停靠面板，往返宽窄窗口，在抽屉内打开搜索并按 Esc
- **THEN** 工作台 MUST 恢复偏好宽度，缩窗不覆盖偏好。输入法组合期间不返回。依次清空搜索、关闭搜索还焦、关闭抽屉还焦，一次至多消费一层，隐藏面板不可聚焦

#### Scenario: 示例会话与窗口资源隔离

- **WHEN** 编辑草稿、切换示例会话及协作页、接收模拟消息，再销毁窗口级绑定
- **THEN** 选择、消息和草稿 MUST 按节点及会话隔离，后台更新不切换当前会话。协作区可切换文件、任务与子代理。销毁后监听与订阅恢复基线，迟到事件无效，不发送真实请求或写入用户数据

### Requirement: 时间线范围快照与增量订阅

纯协议客户端 MUST 提供按节点、根会话、代际与主子作用域隔离的增量投影。读取方可取得有版本的范围或单条快照，后续操作不得改写已返回的快照。合并与待决聚合保持现行全字段投影语义。

#### Scenario: 历史与有序增量衔接

- **WHEN** 回放历史重叠、补缺页、同锚点插入、正文追加与替换、重复帧、主子同名条目及嵌套审批提问的终态
- **THEN** 顺序、条目字段、水位和待决汇总 MUST 与原投影一致，重复帧不重复追加。旧代际帧及过期请求结果不得回滚当前投影，显式换代须清除旧索引并通知重读

#### Scenario: 订阅衔接与释放

- **WHEN** 读取方订阅、按版本读取、错过通知后重读或释放订阅
- **THEN** 初始快照与后续变化 MUST 无缝衔接，正文只影响目标行且无关行保留引用，结构变动通知范围或重置。卡片和待决计数同版本可读。释放幂等且不再收到回调

#### Scenario: 大历史下的流式更新

- **WHEN** 在 100、1000、10000 条历史或 20 个独立会话中持续更新普通正文并按键读取
- **THEN** 单条既有正文更新 MUST 不扫描或复制全部历史，不重算整棵待决树，正常尾部新增不得全表排序；历史合并与必要重建成本单列

### Requirement: Vue 只读宿主候选与会话摘要

独立 Vue 宿主候选 MUST 使用真实桌面桥，复用宿主握手，隔离示例和旧生产代码。只读阶段 MUST 仅展示节点和未归档会话摘要，不得启动驱动、发起写命令或在无宿主时回退到示例。

#### Scenario: 独立构建与本机接入

- **WHEN** 分别构建旧生产、示例和候选，启动候选
- **THEN** 三份产物 MUST 分目录且互不覆盖。候选 MUST 先注册监听再读取启动状态，不重复发送 Hello，无桥或本机断开时给出脱敏提示，不得假就绪

#### Scenario: 节点授权与摘要刷新

- **WHEN** 本机和多个远程节点具有不同权限，列表与摘要推送交错返回
- **THEN** 候选 MUST 按节点分组并按连接授权读取，仅本机所有者和远程会话客户端可读取各自的会话；同名会话独立，较早的列表不得覆盖已收到的推送，加载、空、无权限及失败可区分

#### Scenario: 重连隔离与销毁

- **WHEN** 单节点断开、换代或窗口释放后旧响应、订阅事件或异步注册返回
- **THEN** 候选 MUST 清除失效连接的摘要，拒绝旧结果，其他节点不受单节点断线影响。重复释放安全，撤销订阅和监听，不得停止宿主任务

### Requirement: Vue 候选会话管理与历史快照

Vue 宿主候选 MUST 在原只读摘要基础上为在线本机所有者和远程会话客户端提供显式管理入口。进入后本要求取代只读阶段的操作限制。未进入时仍仅显示摘要及入口，不自动读取正文、探测或写入。旧生产、示例和宿主裁决保持不变。

#### Scenario: 授权管理与危险操作确认

- **WHEN** 在可管理节点进入会话管理，执行新建、重命名、归档、恢复及彻底删除
- **THEN** MUST 使用当前节点启用的驱动配置及用户输入的工作目录，未修改配置零覆写。归档可按需查看和恢复，归档和删除均须显示目标并单独确认，默认不清理工作树。操作不得并发重复提交，失败提示脱敏，结果未知不自动重试

#### Scenario: 历史与更早轮次

- **WHEN** 切换既有会话，查看历史并向前翻页
- **THEN** MUST 只读取历史页与子会话索引，按作用域和代际合并去重并保留结构，显示缺口，错误可重读。展示使用安全文本节点，不得触发预热或发送，不能把快照标作实时流

#### Scenario: 断开与过期操作

- **WHEN** 切换、删除、断开、换代、降权或卸载后旧结果到达
- **THEN** MUST 清除失效目标及弹窗，不让迟到历史、配置或操作回执污染新目标，不向新连接重放写入。无权节点不提供管理入口

### Requirement: Vue 候选的安全消息与实时跟随

在 Vue 宿主候选中，Markdown 的受控 Vue 节点 MUST 取代旧规格的 SolidJS 节点要求，其他内容安全要求保持。以下跟随规则扩展会话管理阶段的只读历史快照，未跟随时保持快照语义。不得因跟随启动驱动、发送消息或代为裁决。

#### Scenario: 安全富文本与过程记录

- **WHEN** 查看包含标题、列表、表格、引用、行内样式、未闭合代码围栏、思考、工具与不可信链接的历史或实时消息
- **THEN** MUST 用受控节点展示，只允许 HTTP 和 HTTPS 外链，不执行 HTML。代码按语言着色，保留未闭合提示及复制反馈。思考和工具可展开，结构化非文本条目保持原数据和明确类型，待决事件不得隐藏

#### Scenario: 跟随与隔离

- **WHEN** 打开运行中的未归档会话或主动跟随普通会话，切换视图、停止跟随、断开重连、降权或退出窗口
- **THEN** MUST 从已应用快照水位衔接有序流，重复事件不得重放，后台会话不干扰当前视图。断开后清除无效正文，只有同节点重新授权并核对会话后才可重读并续接。停止、删除、降权和退出时释放对应订阅，迟到帧不得污染新状态

#### Scenario: 滞后和换代

- **WHEN** 收到流滞后、重置、拒绝或关闭通知
- **THEN** MUST 按协议补齐并重订阅，换代后废弃旧页和旧水位，重建期间不得遗漏有效增量。缺口、补齐不足及失败给出脱敏提示并可重新读取，不得宣称已完整恢复

#### Scenario: 长历史和流式更新

- **WHEN** 连续追加正文、替换条目、翻阅长历史或滚动回最新
- **THEN** MUST 按条目局部刷新并复用稳定解析块，终态等价于完整解析。长历史限制挂载条数，前插保持可见锚点；用户上翻后不强制滚到底部，可主动回到最新

### Requirement: Vue 普通会话输入、共享队列和停止

Vue 候选的普通会话 MUST 使用单一主按钮，取代旧输入区的转向按钮、组合键和命令派发。旧生产入口及外部接管不变。

#### Scenario: 单按钮与零预热

- **WHEN** 选择会话、输入草稿、发送、排队或停止
- **THEN** MUST 仅在线可写未归档会话允许提交。聚焦和编辑不预热、不覆写。Enter 提交有效草稿，组合输入与 Shift/Ctrl/⌘+Enter 不提交。运行中有草稿交宿主排队，已有三条时保留草稿并阻止提交。运行中无草稿可按主按钮停止，无选区时允许在输入框 Ctrl+C 停止。不得派发转向。

#### Scenario: 引用与临时附件

- **WHEN** 选择或手打 @ 文件引用、上传文件、粘贴图片、移除或提交
- **THEN** MUST 排除已删和二进制文件，保留相对路径和行号，同名歧义保留原文。超过 16 MiB 拒绝。普通会话允许纯引用或纯图片。移除和丢弃释放未发送租约，已转正附件不得释放。

#### Scenario: 草稿隔离与结果核对

- **WHEN** 切换会话、接收高频流、等待提交结果或断开连接
- **THEN** MUST 隔离节点和会话草稿，保持当前输入焦点。防止重复提交。仅确认成功后消费对应内容，明确失败保留原稿，未知结果提示核对且不自动重发。旧连接回执不得污染新状态。双内核宽窄窗不得溢出或执行不可信内容。

### Requirement: Vue 候选的显式审批与回答

Vue 候选 MUST 在普通会话主时间线接入显式审批与提问，扩展只读跟随阶段，不因接收事件或切换视图自动提交。仅在线可写、未归档且投影有效时允许操作，以宿主投影为准。

#### Scenario: 精确审批与防重复

- **WHEN** 收到命令或补丁审批，用户选择选项或取消本轮
- **THEN** MUST 展示全部候选、来源和终态，完整保留未知选项，按原标识或取消决定回传。按根会话与待决项隔离，提交中和确认后禁止重复，失效、撤权或旧回执不得污染新会话。失败提示脱敏，结果不明不自动重试。

#### Scenario: 多题提交和回看

- **WHEN** 用户切题、取消选中、填写说明、提交或跳过
- **THEN** MUST 区分推荐与已确认，支持单选、多选和取消最后一项，说明受能力与字节上限约束，完整提交结构化答案。终态只读，支持逐题和全部回看，跳过明确标记。

#### Scenario: 本机授权与只读诊断

- **WHEN** 展示网页授权、未知模式或诊断通知
- **THEN** MUST 仅本机所有者可显式请求宿主打开、确认或取消网页授权，远程只读引导。授权仅展示脱敏信息，不自行打开网页。诊断和未知模式无裁决入口，受控文本渲染，宽窄窗安全可达。

### Requirement: Vue 候选会话模型与权限配置

Vue 候选 MUST 依赖当前节点驱动或当前会话的宿主能力，通过显式选择设置模型、权限和推理强度。禁止厂商特判、静态名单、预热和观测回写，不改变旧入口。

#### Scenario: 新建会话选择

- **WHEN** 用户选择驱动并提交新会话
- **THEN** MUST 只展示该节点启用驱动的候选，切换驱动或重开清空选择，高危权限显式警示。未选及选择声明默认项不覆写，仅传显式非默认值。

#### Scenario: 已有会话运行配置

- **WHEN** 用户在在线可写、未归档的空闲会话切换模型或权限
- **THEN** MUST 只发送一次 session_config_update，携带会话标识和单个变化字段，切回声明默认值也显式发送。展示宿主观测值，缺少名单时不提供虚假选项。高危权限明确警示。提交期间防重并阻止发送，失权和过期回执不得污染其它会话。失败脱敏且不自动重试。

#### Scenario: 发送时指定推理强度

- **WHEN** 当前会话支持并列出推理强度，用户选择后发送普通消息
- **THEN** MUST 仅在该会话的 session_prompt 携带仍受支持的选择，回到默认或不支持时不覆写。切换会话不串用，不通过配置指令写入强度。

### Requirement: Vue 候选五区布局与协作检查

Vue 候选进入节点管理后 MUST 将真实节点会话和协作区接入五区布局，保留原有连接和输入状态，所有查看操作只读，不引入演示数据。

#### Scenario: 布局与会话导航

- **WHEN** 进入节点、查找和打开会话、拖动分隔条或调整窗口
- **THEN** MUST 复用原型左右分隔条和 809、1140 像素断点。提供节点内标题搜索、运行和待审批状态、明暗与石板主题切换。窄窗可在列表和对话间返回，协作抽屉可关闭。Esc 优先关闭上层交互并还焦。切换不重建连接，不丢草稿。

#### Scenario: 任务、文件变更和子代理

- **WHEN** 打开会话协作区或收到时间线变动
- **THEN** MUST 按当前会话已载入的主时间线展示最近计划与文件差异预览、历史子代理索引，标明截断和缺失状态，不用演示数据补全。普通增量不全量读回。会话切换和换代不得残留上一会话数据。

#### Scenario: 显式检查与返回

- **WHEN** 对主时间线消息使用上下文菜单或键盘操作并选择检查
- **THEN** MUST 在协作区按当前条目展示已投影 JSON 纯文本，禁止 HTML 解释和自动日志，标明缺失的原始字段。返回或 Esc 恢复来源焦点，条目已卸载时回到当前详情。

### Requirement: Vue 候选协作区只读文件审阅

Vue 候选 MUST 在会话协作区承载文件审阅，使用当前连接会话的工作区或已加载历史差异。保留旧生产，审阅只读，不自动发消息。

#### Scenario: 工作区清单和双源加载

- **WHEN** 用户进入文件页、筛选并选择文件或快速切换
- **THEN** MUST 按需请求当前会话的清单与含基线的文件正文，仅接受匹配的会话和路径。按节点分段读取旁路内容并正确处理跨块 UTF-8。二进制、超限、失败和截断明确提示。切换文件、退出、换代、撤权后旧结果不得回填，不得执行不可信内容或记录正文。

#### Scenario: 快照与差异导航

- **WHEN** 从历史变更或实时清单进入审阅
- **THEN** MUST 隔离历史快照与实时工作区。快照只使用对应条目的补丁或旁路补丁，不回退当前文件。提供源码和 Split、变更块导航、未改上下文折叠、换行、文件切换和页内搜索；删除文件引导至旧版差异，不提供写入。

#### Scenario: 新版行号引用和返回

- **WHEN** 在新版行号单选或 Shift 扩选，复制、引用或追问
- **THEN** MUST 只允许新版坐标，规范化引用范围，仅将选择和用户问题写回当前可编辑草稿并聚焦。点击行号引用可定位实时工作区。Esc 从搜索、选区、文件详情逐层返回，关闭协作区时恢复来源焦点。

### Requirement: Vue 候选子代理历史与协作往返

Vue 候选 MUST 从协作区进入当前会话的子代理详情，复用受控消息渲染。保留根会话统一取消、审批裁决和定序，不创建额外子会话控制通道。

#### Scenario: 子历史分页与归属

- **WHEN** 用户选择历史子代理或带可靠子标识的实时委派并加载更早消息
- **THEN** MUST 按根会话、代际与子标识读取和校验子页，不推进根游标，合并已有实时条目，切换、重置、撤权后旧请求不得覆盖当前详情。失败及写入缺口明确提示。

#### Scenario: 子代理查看与消息密度

- **WHEN** 用户浏览委派或使用方括号步进、切换四档展示密度、复制对话
- **THEN** MUST 标识代理和状态，运行中明确随主回合统一取消，无独立停止。复用受控正文，待办保持可见；复制仅包含目标子代理已载入正文，不宣称缺页时内容完整。

#### Scenario: 子代理与关联文件返回

- **WHEN** 从子对话文件变更打开快照并返回
- **THEN** MUST 仅打开该条目的历史文件集，退出搜索与选区后通过返回按钮或 Esc 恢复子对话及触发焦点，再逐层回到子代理列表和会话。窄窗与三主题不溢出。

### Requirement: Vue 候选外部会话浏览与接管

Vue 候选 MUST 沿用当前节点权限与项目目录的外部会话命令，仅在明确登记或继续发送后进入正式会话，不暗改原生驱动配置。

#### Scenario: 按目录和驱动分页浏览

- **WHEN** 用户从活动目录更多或右键菜单浏览外部会话并选择驱动
- **THEN** MUST 只按当前连接、目录与选中驱动按需列举，打开默认选中首个启用驱动，能力标记不阻断尝试，保留分页、去重、已登记条目的标识展示与接管过滤、不支持提示及过期响应隔离，未授权或离线时不可发起。

#### Scenario: 只读预览与隔离

- **WHEN** 用户选择原生会话、查看截断或包含标签的预览并离开
- **THEN** MUST 关闭浏览弹窗，按纯文本显示，预览仅驻留独立内存，不写常规会话。切换目标、退出或撤权后旧响应无效，未发送附件按所属连接清理，Esc 逐层还焦。

#### Scenario: 登记与发送接管

- **WHEN** 有写权限的用户选择仅登记或发送并接管
- **THEN** MUST 仅登记传空正文和空附件，发送接管必须由用户提供非空白正文，禁止自动补文或把限制扩大到普通会话。提交防重入，结果未知不得自动重试，成功后按节点、会话和代际核对再进入主时间线并跟随。

### Requirement: Vue 候选设置导航与系统运维

Vue 候选 MUST 将设置导航分为工作台、运行环境、远程接入和系统四组十二页，继承宿主权限与数据来源，区分本机运维和目标节点的存储账单。

#### Scenario: 设置分组和权限裁剪

- **WHEN** 当前节点以不同权限打开设置、切换页面、切换节点、断连或按 Esc
- **THEN** MUST 按权限展示入口和实际可用状态，本机管理员可在无会话读取权时使用运维。无真实全局用量时明确不可用。切换后旧响应失效，逐层关闭并还焦，不因打开设置预热驱动。

#### Scenario: 存储账单与瘦身

- **WHEN** 本机管理者或远程会话客户端查看存储账单并选择冷态瘦身
- **THEN** MUST 展示真实账单与提示性软水位，远程隐藏物理路径，仅通知角色无存储访问。瘦身先确认目标及影响范围，取消零派发，确认只调用一次并刷新，不能把未知结果当作成功。

#### Scenario: 诊断和备份

- **WHEN** 本机所有者或管理员执行诊断或生成备份
- **THEN** MUST 仅显示脱敏的系统与驱动探测信息。拦截相对路径、波浪号和不合法的输出文件名，成功显示备份路径和指纹及只读终端恢复指引，不能在页面执行恢复。远程不暴露上述能力。

### Requirement: Vue 候选本机智能体驱动设置

Vue 候选 MUST 按现有宿主来源、驱动能力和移除权限管理本机集成，不使用厂商或模型名推断能力。

#### Scenario: 按权限展示集成与目录

- **WHEN** 用户以不同节点授权打开智能体驱动页或切换节点
- **THEN** MUST 仅允许本机所有者和管理员按需查看已集成驱动与可用目录，区分声明式来源，提供只读安装指引，不自动触发变更或预热。远端隐藏管理入口，旧响应不回填。

#### Scenario: 目录添加、自定义和编辑

- **WHEN** 用户添加目录项、自定义集成或编辑已有驱动
- **THEN** MUST 按来源与轨道保留原字段，目录添加省略来源和启动参数，自定义显式声明并逐项保留参数。拦截批处理路径和控制字符。仅展示真实权限选项及风险提示，不回写观测默认和未修改的参数。

#### Scenario: 移除与环境重载

- **WHEN** 用户移除可移除的非内置项，或显式重载环境
- **THEN** MUST 复核移除权限并确认，禁止移除内置项与缺少授权的项。防止重复派发，核对回执后刷新，结果未知或刷新失败明确提示，不回显敏感内容。

### Requirement: Vue 候选本机网关和信任设备管理

Vue 候选 MUST 仅向本机所有者和管理员开放网关和信任设备治理，保持宿主裁决与连接隔离。

#### Scenario: 确认网关和签发短期配对码

- **WHEN** 本机管理员核对地址、TLS 和指纹后切换网关或请求短期配对码
- **THEN** MUST 二次确认开关，按需签发并安全复制，提示有效时间和网络可达性，过期或离开立即清理，远程无入口或管理命令。

#### Scenario: 审批与单向降级

- **WHEN** 本机管理员核对待审角色和分段公钥指纹并批准或拒绝
- **THEN** MUST 刷新待审，复核目标和期限，突出仅通知限制，禁止提级或裁决未知角色，阻止重复提交，核对回执，失联写入结果不明须提示。

#### Scenario: 设备推送与撤销

- **WHEN** 设备查询与推送交错，用户查看绑定并尝试撤销
- **THEN** MUST 以新推送为准，只展示脱敏绑定摘要，按角色确认级联影响，过期目标不派发，失联或离页释放资源。

### Requirement: Vue 候选桌面远程连接管理

Vue 候选 MUST 通过桌面宿主进行配对与节点池管理，不改变权限来源。

#### Scenario: 粘贴与核对

- **WHEN** 用户输入短期配对码
- **THEN** MUST 拦截无效、过期或本机自连输入，提交前展示目标、地址和分组指纹，确保配对令牌不进入可见页面、持久化和日志。

#### Scenario: 待审跟进与批准

- **WHEN** 用户确认目标后提交配对
- **THEN** MUST 防止重复，串行核对待审结果，按宿主批准快照接入目录，区分拒绝、过期、未知及错配，不擅自重试写入。

#### Scenario: 连接操作与恢复

- **WHEN** 用户断开、重连、移除已保存远程项或桌面恢复可用
- **THEN** MUST 核对目标，移除需二次确认，隔离旧事件，区分网络及认证失败，按窗口节流触发连接探活并在释放时清理。

### Requirement: Vue 候选关窗和本机运维

Vue 候选 MUST 使用已有主窗口关窗事件与本机管理接口，维持远程隔离和用户显式控制。

#### Scenario: 活跃关窗

- **WHEN** 壳层通知有活跃运行或待审事项
- **THEN** MUST 弹出唯一受控确认并显示摘要，取消保持打开，仅用户确认后请求关窗，失败可重试，释放监听。

#### Scenario: 本机失联恢复

- **WHEN** 本机失联后用户显式重连
- **THEN** MUST 提示断连，按新握手恢复宿主状态和授权范围内的会话订阅，清除旧状态并拒绝过期响应，不干扰其他远程节点。

#### Scenario: 显式停机

- **WHEN** 用户查看节点连接并请求停止本机宿主
- **THEN** MUST 仅允许本机所有者或管理员核对目标与影响并确认，复核授权，避免重复派发，区分受理和实际断连，远程无入口。

### Requirement: Vue 候选窗口外观与过程密度

候选 MUST 在当前窗口提供三主题、阅读宽度和四档过程密度，仅阅读宽度保存在本机前端，主题和密度为当前窗口临时选择，不修改业务数据。

#### Scenario: 窗口主题一致

- **WHEN** 用户在外观或工作台切换主题、切节点或重开设置
- **THEN** MUST 在当前窗口同步主题，明确临时选择，不读写主题偏好或向宿主保存。

#### Scenario: 阅读列宽与响应式恢复

- **WHEN** 选择 720、780 或 920 像素并缩窄、恢复窗口
- **THEN** MUST 将相同上限应用于主消息和输入区，保留选择与草稿，窄窗不撑宽页面，重开窗口恢复本机有效阅读宽度。

#### Scenario: 主子会话四档密度

- **WHEN** 切换全展开、标准、精简、专注并查看主子会话
- **THEN** MUST 使用共享规则在有限窗口展示过程。保留运行、错误和待决可达性，支持按键定位，不改变原始投影、权限与订阅。

### Requirement: Vue 会话工作台命令中心

候选 MUST 仅在获准管理会话的工作台提供命令中心，沿用当前节点权限与窗口状态。

#### Scenario: 键盘导航与逐层还焦

- **WHEN** 点击顶栏入口或按 Ctrl/⌘+K，使用方向键、Enter 和 Esc
- **THEN** MUST 支持过滤与键盘选择，避免与已有弹窗、输入法合成及 @ 候选冲突，取消后还焦并保留草稿及运行状态。

#### Scenario: 当前节点会话检索与切换

- **WHEN** 按标题、目录或分支查找活动或归档会话并选择
- **THEN** MUST 在同一节点复核目标并切换对应筛选与会话，不采纳过期结果，不修改归档或中止后台回合。

#### Scenario: 工作区与窗口操作直达

- **WHEN** 查找工作区文件、设置页、主题、过程密度、新建或协作区命令
- **THEN** MUST 排除二进制和非法路径，已删除文件直达 Split，普通文件直达源码。仅提供获准操作，沿用窗口选择和既有表单，不直接创建会话。

### Requirement: Vue 会话原生代码审查

Vue 候选 MUST 通过已有 session_review 入口提交结构化内联审查，并保留普通草稿和权限边界。

#### Scenario: 能力和忙闲门控

- **WHEN** 用户打开文件协作区或命令中心
- **THEN** MUST 仅为声明支持、在线可写、未归档普通会话提供入口，运行、排队及待决交互禁用并提示原因，派发前再次检查。

#### Scenario: 四类目标与键盘返回

- **WHEN** 用户选择工作树、基准分支、提交或自定义指令，取消或确认
- **THEN** MUST 支持逐层 Esc 还焦，拦截空白必填项，按协议仅发送目标和会话标识，省略未填标题，保留草稿与附件。

#### Scenario: 原会话跟随与结果隔离

- **WHEN** 宿主确认、拒绝或中断审查请求，或期间切换会话
- **THEN** MUST 对有效确认在原会话承接审查输出和文件变更，异常明确提示且不泄漏正文，不自动重发，不污染其他会话。

### Requirement: Vue 会话派生与受管工作树

候选 MUST 使用目标节点的真实驱动能力、权限及受管工作树元数据，不自行操作 Git 或删除目录。

#### Scenario: 派生路径与回执归属

- **WHEN** 从会话、命令或支持派生的已完成助手消息选择派生
- **THEN** MUST 仅对在线可写未归档普通会话开放，按同驱动与 supportsFork 使用原生派生，否则明确新建独立空白会话。派发前复核，确认后仅进入匹配的新会话，不污染源会话或自动重试。

#### Scenario: 独立分支与新建目录

- **WHEN** 从已有目录或新建表单创建会话，或派生独立会话
- **THEN** MUST 支持预填目录，新建工作树默认关闭、派生强制开启，校验非法与已知重名分支并保持未改配置零覆写。

#### Scenario: 归档和删除工作树的选择

- **WHEN** 归档、恢复或彻底删除会话
- **THEN** MUST 仅在受管且未清理的目标上提供归档或删除清理选项，每次默认关闭，仅明确选择并确认时请求清理，恢复不清理，失效目标不得派发。

### Requirement: Vue 节点会话侧栏导航

Vue 候选 MUST 在获准管理的节点提供目录树、状态优先级与归档视图，普通视图选择保存在本机前端，目录置顶和展开状态仅保留在当前窗口。

#### Scenario: 目录树、置顶与搜索

- **WHEN** 浏览同名目录与超过三条会话的目录
- **THEN** MUST 消歧跨平台目录，默认显示前三条并可展开、收合与置顶，搜索能找到折叠项，保留真实目录操作。

#### Scenario: 状态筛选与会话稳定

- **WHEN** 按状态筛选或切至优先级视图，已选会话状态变化
- **THEN** MUST 根据可用摘要与投影优先显示待介入、运行、已完成分组，不因状态更新切走当前会话，显式切换筛选时才按新条件重选。

#### Scenario: 视图与节点隔离

- **WHEN** 在宽窄窗口切换节点、归档及普通视图或通过命令跳转
- **THEN** MUST 保留普通视图的本机选择，归档不覆盖，目录状态按节点隔离，命令目标可见，受限角色不可访问，不得持久化归档和目录展开状态或额外探测驱动。

### Requirement: Vue 受控工作目录选择

Vue 候选新建会话 MUST 在当前可写节点上复用受控目录浏览和创建能力。

#### Scenario: 跨平台导航与选择

- **WHEN** 在本机或远程新建会话中浏览文件夹
- **THEN** MUST 支持主目录、上级、盘符、面包屑、过滤、Git 标识和不可达回退，回填选中路径并保留表单。

#### Scenario: 创建与错误恢复

- **WHEN** 显式新建文件夹
- **THEN** MUST 校验单段名称、阻止重复提交、脱敏提示错误，创建成功刷新后允许进入或直接选择。

#### Scenario: 嵌套焦点与节点隔离

- **WHEN** 宽窄窗口内逐层退出、重新打开或节点授权变化
- **THEN** MUST 逐层响应 Esc 和还焦，不接受过期回执，不允许通知角色访问。

### Requirement: Vue 消息复制与历史编辑

Vue 候选 MUST 通过现有会话权限和能力提供消息复制、编辑与二次确认重发。

#### Scenario: 正文复制与消息信息

- **WHEN** 查看用户或已完成助手消息并显式复制
- **THEN** MUST 复制原始正文，区分成功和失败，展示可用的本地时间与助手模型，不泄漏正文或编造缺失信息。

#### Scenario: 编辑权限和二次确认

- **WHEN** 用户尝试编辑已派发的历史输入
- **THEN** MUST 限定支持能力的可写主会话，阻止忙碌与失效操作，二次确认明确本轮及后续对话被回退、磁盘保留且仅重发正文。

#### Scenario: 回退换代与重新发送

- **WHEN** 确认重新发送，回退成功、失败、错配或连接变化
- **THEN** MUST 仅在核验回执并重读匹配的新代际后向原会话发送一次新正文，保留既有草稿，失败保留可核对文本，未知结果不自动重试，旧回执不污染其他会话。

### Requirement: Vue 工作台通用设置与可用性

候选工作台 MUST 明确区分窗口临时选择与宿主能力，保留原有权限。

#### Scenario: 工作树偏好与表单隔离

- **WHEN** 在通用页显式修改当前节点的工作树选项并新建会话
- **THEN** MUST 初始关闭，开启后只预勾选本窗口该节点的新建表单，可取消，仍须校验分支并确认，派生和清理规则不变，不持久化。

#### Scenario: 快捷键与面板切换

- **WHEN** 查看快捷键或在会话中切换面板
- **THEN** MUST 按权限列出已实现操作，支持 Ctrl 或 Meta 加 B 切换停靠会话栏、加 J 切换协作区，保留草稿和可用返回路径，弹窗、组合输入与重复按键不误触发。

#### Scenario: 功能可用性与版本摘要

- **WHEN** 查看通用、通知、关于或复制版本信息
- **THEN** MUST 明示无数据或接口的能力不可用，通知角色无会话入口，版本只取真实来源，显式复制不含连接身份与路径，错误脱敏。

### Requirement: Vue 会话上下文与未发送输入

候选工作台 MUST 按节点和会话隔离摘要与输入。

#### Scenario: 原生恢复与风险

- **WHEN** 新建或查看会话、发送失败
- **THEN** MUST 说明临时上下文有效期，仅自身明确支持时显示声明，失败提示脱敏，结果不明先核对历史，保留草稿且不自动重发或探测。

#### Scenario: 静默提醒

- **WHEN** 运行中收到静默警告
- **THEN** MUST 仅按当前会话摘要显示，清零或结束即消退，只允许手动中断且保留输入。

#### Scenario: 顶栏工作区

- **WHEN** 查看工作区详情
- **THEN** MUST 按当前摘要展示路径、分支、工作树与模型，提供受控派生与四档展示，Esc 关闭还焦，窄屏可用。

#### Scenario: 未发送消息

- **WHEN** 重新编辑已取消的排队文本
- **THEN** MUST 仅在可写原会话空草稿中回填正文并聚焦，不覆盖附件，不自动发送或回退。

### Requirement: Vue 主会话用户消息的工作区引用

工作台 MUST 保留原文，不因显示历史自动读取工作区。

#### Scenario: 安全识别前置文件引用

- **WHEN** 主会话用户正文带引用块或连续前置文件引用
- **THEN** MUST 仅为安全的工作区相对路径提供去重定位按钮，规范化行号，保留原文。无效内容与普通用户名不触发读取。

#### Scenario: 显式定位实时工作区

- **WHEN** 用户点击文件引用并返回
- **THEN** MUST 仅在当前授权主会话按实时清单精确读取并定位新版行号，不可用时给出提示。切换隔离旧结果，Esc 逐层返回并恢复焦点，保留草稿。

### Requirement: Vue 主子时间线工具输出

候选工作台 MUST 以纯文本展示工具输出，仅按用户操作读取旁路资源。

#### Scenario: 工具摘要和内联原文

- **WHEN** 主会话或子会话出现工具调用
- **THEN** MUST 显示名称、状态、有界文本预览，支持按需展开内联原文，保留只读分组和密度行为，恶意文本不执行。

#### Scenario: 显式分段与归属隔离

- **WHEN** 点击工具输出中的合法资源及后续分段
- **THEN** MUST 仅从当前授权节点按连续字节读取，单段不超过 64 KiB，页内不超过 256 KiB，正确处理跨段字符、异常和上限，切换后隔离旧结果，错误脱敏。

### Requirement: Vue 时间线与协作区卡片联动

工作台 MUST 保留只读与审批边界，按会话和来源隔离查看目标。

#### Scenario: 任务进度

- **WHEN** 查看主子任务卡与协作区任务页
- **THEN** MUST 按已加载清单显示完成数、总数和中文状态，空清单不虚报完成，保持只读。

#### Scenario: 文件变更定位

- **WHEN** 展开变更并选择文件
- **THEN** MUST 按补丁预览标注增删与截断范围，点击精确审阅该条目的历史快照，不读实时工作区，Esc 返回来源并恢复焦点或可用后备焦点。

#### Scenario: 子代理待办与跳转

- **WHEN** 收到委派、子代理审批或提问并查看来源
- **THEN** MUST 折叠委派显示待审待答与运行提示，复用现有待决投影，主画布可从委派与子代理待办进入对应只读详情，标识不可用时不猜测。切换隔离旧结果，不代替用户裁决。

### Requirement: Vue 前端本机偏好恢复

桌面前端 MUST 仅在当前 WebView 本地存储阅读宽度、普通侧栏视图和可确认为本机的最近目录，不新增宿主接口，不同步远端。

#### Scenario: 兼容旧值与存储失败

- **WHEN** 首次使用、重新加载或存储受限
- **THEN** MUST 对允许持久化的偏好优先恢复有效新记录，新键缺失时读取旧值，损坏时按项降级。保留旧键，恢复不自动写回或派发业务命令。保存失败保留窗口内选择并提示未保存，不泄漏路径或异常正文。

#### Scenario: 按节点选择最近目录

- **WHEN** 在可写节点新建会话并选择目录
- **THEN** MUST 仅提供本节点最多六条去重路径。选择后只回填表单，成功创建且连接仍有效才记录用户提交的路径。取消、失败和旧连接迟到结果不写入，远程路径仅在当前授权连接内存中有效，重载、断连、撤权或连接替换后不可恢复。不得读取或主动删除远端旧记录，不持久化业务配置、草稿、正文和认证信息。
