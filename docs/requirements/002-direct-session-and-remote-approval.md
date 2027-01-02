# 002 直接对话与远程多步骤审批（阶段 1 / V0.1）

状态为 Draft。

总纲与三阶段边界见 [000 Auriga 产品总纲与三阶段边界](000-auriga-product-roadmap.md)。

## 目标

用户可以在桌面、Web/PWA 或手机浏览器上同时登记、连接并切换多个 Windows 后台节点，在选定节点与授权工作区内直接与 **Codex CLI** 或 **Pi** 发起、恢复和接管交互式对话；当用户在桌面端发起包含多步骤工具执行的远程长任务并离场后，能够通过局域网或 Tailscale/VPN 在手机端实时查看进度、处理挂起的工具审批与提问、审阅工作区差异与最终结果，并在客户端断线或节点重启后获得一致、诚实的状态恢复。

## 范围

- 多 Windows 节点登记、一次扫码双凭证记住连接（可吊销）、连接状态观测、活动节点切换与每节点数据/缓存严格隔离
- 节点授权工作区白名单管理（以 opaque `workspace_id` 暴露，禁止客户端传任意路径）
- 开放 `DriverId` 驱动发现与三环能力契约（Core 核心 + Standard Slots 统一高频体验 + Open Extension 特色开放），支持在 Auriga 层以统一结构化意图选择 Skill/文件/模型并由驱动原生翻译；首批内置共享低内存的 Codex CLI 与 Pi 双驱动
- 节点内受控会话（`ManagedSession`）全生命周期：新建、发现并接管授权工作区内的已有原生会话（实现原终端 CLI ↔ Auriga 无感切换）、列表、查看详情、发送消息、运行中纠偏（`steer`）、协作式中断（`interrupt`/`abort`）、原生恢复（`resume`）与关闭
- 实时流式事件时间线（内存有界流直推 + 原生历史按需回源，零聊天正文复制）：文本增量、推理摘要、工具调用与输出流、保真扩展事件、工作区 Git diff 摘要、用量与错误事件
- 会话内多步骤远程审批与交互提问：统一的持久化 `ApprovalRequest` 队列（支持驱动自定义决策选项与交互表单），桌面与手机端随时查看、批准、拒绝或回复输入，具备严格幂等性与冲突防重
- 断线重连补帧（短断线走内存有界缓冲，长离线向 Harness 原生历史回源拉齐）；节点崩溃/重启后的诚实中断标记与基于原生会话的续接恢复
- 桌面和手机按同一规则汇总直聊状态。范围包括 Harness 在当前直聊中自行派生且可观察的子 Agent。用户不通过 Auriga 创建或调度子 Agent。

## 非目标

- 多 Harness 委派、有序群聊与多 Agent 并行协作（归属 [003 多 Harness 委派与有序群聊](003-multi-harness-collaboration.md)）
- 结构化工作流模板、DAG、并行 `fan-out/join`、循环与 `ApprovalGate`（归属 [001 流程编排](001-workflow-orchestration.md)）
- Linux / macOS 后台节点
- 公网暴露、NAT 穿透、自建公网 Relay 服务或第三方云同步
- 手机原生 App 壳与基于公网推送服务的系统级 Push 通知（首版手机端以 Web/PWA 接入，打开页面即时同步挂起审批）
- OS 级挂起/恢复单次 LLM 或工具执行进程，以及为 Pi 提供 OS 级强沙箱

## 核心用户旅程

1. **多节点接入与一次扫码记住连接**：用户在 Windows 节点启动服务并授权一个或多个工作区目录，生成短时一次性配对码/二维码；桌面端与手机浏览器经局域网或 Tailscale/VPN 扫码配对一次，获取短期 `access_token` 与长期滚动 `refresh_token`（后续打开自动无感续期、免重扫），并可在节点列表自由切换 Node A 与 Node B。
2. **直接对话与原生无感切换**：用户在桌面端选择 Node A 和授权工作区，选择 Codex CLI 或 Pi 新建 `ManagedSession`（或直接接管该工作区内已在终端 CLI 创建的原生会话），发起多轮交互式开发对话，使用 Auriga 统一的 Skill 胶囊与文件引用选择并由驱动向下原生翻译，通过 Schema 配置面板调节各家原生参数、触发结构化动作或斜杠命令，实时查看流式回复、工具执行输出、文件变更差异和 token/用量信息；随时切回本机终端 CLI 继续同一原生会话亦无割裂。
3. **离场与手机端多步骤审批**：用户下班前在桌面端给远程 Windows 节点上的支持原生审批的 Harness（如 Codex CLI，或配置了交互扩展的 Pi）下达多步骤任务后关闭桌面；后台节点继续推进执行。当 Harness 触发高风险命令执行、文件写改或向用户提问时，节点将请求持久化为挂起 `ApprovalRequest` 并保持等待。用户在手机打开 Web/PWA 连接到该节点，看到挂起审批详情（操作类型、目标命令/文件路径、所属节点与工作区），提交批准、拒绝或补充文本；Harness 收到结果后继续后续步骤直至完成。
4. **中断、纠偏与验收**：运行中用户可在桌面或手机发送 `steer` 纠偏或触发协作式中断（清理子进程树）；任务结束后用户查看摘要、Git diff、完整时间线与产物引用。

## 约束

### 1. Windows 节点与共享低内存进程管理约束
- 首版节点仅支持 Windows。
- **Codex 共享守护进程**：`builtin.codex` 通过 AF_UNIX WebSocket 直连本机唯一官方共享 `codex app-server daemon`（未运行时调用 `codex app-server daemon start` 拉起），不每会话单起进程；官方共享 daemon 独立于 `auriga-node` 生命周期，不纳入 Auriga `KILL_ON_JOB_CLOSE` Job Object；单会话取消走原生 `turn/interrupt` 绝不连坐其他会话。空会话在首轮消息前保持 Auriga 草稿态。
- **Pi 共享 SDK 宿主进程**：`builtin.pi` 托管本机唯一 1 个共享 `auriga-pi-host`（直接加载本机 Pi 官方 SDK），按工作区与会话在进程内多路复用，避免每会话单起 Node.js 进程的内存倍增；必须复用 CLI 同源 `createAgentSessionServices` 保持 `systemPrompt + tools` 前缀字节一致；`list_native_sessions` 调用 `SessionManager.list` 后必须按规范化 `cwd` 严格过滤防目录编码碰撞（如 `app-one` 与 `app/one`）；`read_native_history` 纯只读解析 `.jsonl` 不写盘（防 `SessionManager.open` 原地迁移改写 v2 文件，且无需依赖已删 Worktree 目录）；遵循顺次单活跃写入者切换，写前检测 `.jsonl` 变化并 0ms 重载、写后复核尾行父链，检测到并行分叉立即显式告警不静默掩盖。单会话取消走 `session.abort()` + 命令级子进程清理；外层 `auriga-platform` Job Object 负责在 `auriga-node` 退出或崩溃时回收整个 `auriga-pi-host` 防孤儿进程。
- **严格协议帧解析与背压**：任何 stdio JSONL 通道严格按 LF (`\n`) 切帧，禁止使用误切 `U+2028`/`U+2029` 的通用行读取器；持续消费 stdout 防管道阻塞，stderr 仅作诊断日志记录。

### 2. 尊重 Harness 原生行为与安全边界约束
- **Codex CLI**：优先启用 Windows Sandbox（实测本机 `windowsSandbox/readiness` 为 `ready`），将服务端发出的 `item/commandExecution/requestApproval`、`item/fileChange/requestApproval`、`item/permissions/requestApproval` 与 `item/tool/requestUserInput` 映射为节点统一 `ApprovalRequest`。
- **Pi**：
  - **尊重原生无门禁行为**：Pi 默认无内置工具审批与无 OS 沙箱，Auriga **不强行注入工具级拦截保安**；能力声明与 UI 如实标注 `isolation_level = Unisolated`、`approval_mediation = Unsupported`，显式提示用户 Pi 工具以本机账户权限直接执行。
  - **宿主本分底线**：若用户自装 Pi 扩展弹出 `ExtensionUI`（含 `confirm`/`select`/`input`/`editor`），由 `auriga-pi-host` 自建 `ExtensionUIContext` 原样透传至桌面/手机，并统一挂接 `AbortSignal` 与超时计时器，彻底避免 `editor` 弹窗卡死；对不信任工作区强制显式传入 Pi 全局默认会话目录作为 `sessionDir` 覆写项目 `.pi/settings.json`（防路径逃逸且不破坏终端默认存储）并设 `noExtensions: true`。
- **统一意图与缓存保护**：用户在 Auriga 选中的 Skill 胶囊与文件引用以结构化 `TurnInput` 传递，由驱动向下翻译为各家原生方言（如 Codex `$skill`、Pi `/skill:name`）；配置 `Clear` 按字段级 `clearable` 声明不伪造清空语义；平台绝不向 `systemPrompt` 注入隐藏内容。
- **审批默认安全**：任何挂起审批或交互弹窗超时、决策负载无效或租约已过期时，一律按**拒绝/取消**处理，绝不静默放行。

### 3. 零正文复制、断线回源与节点重启诚实语义
- **会话正文权威留在 Harness**：完整对话历史、Prompt、上下文与原生缓存归 Harness 原生存储管理，节点 `node.db` **不复制持久化聊天正文与逐字 delta**，仅串行持久化 5 类最小必要控制元数据、审批审计与控制面事件 journal（生成节点单调递增的 `node_sequence`）。
- **客户端断线与复合游标回源**：客户端断开不影响节点与 Harness 进程继续运行；高频流式 delta 经节点内存有界环形缓冲做 20–50ms 微批合并推送 WebSocket 事件流。游标采用复合 **`(node_boot_id, node_sequence)`**（节点每次启动生成新 `node_boot_id`）：短断线且 `boot_id` 未变、未超内存窗口时按序号无缝补齐并去重；节点重启（`boot_id` 变化）或长离线超窗时，节点返回显式 **`RESET_REQUIRED`** 信号触发客户端拉取最新控制快照并按需向 Harness 原生历史回源拉齐。Codex 经共享官方 daemon 实时广播原终端续聊；Pi 对前端当前打开订阅的 `.jsonl` 文件提供按需轻量文件监听（变更时推送 `session_external_updated`）并辅以打开/重连 `stat(mtime, size)` 兜底校验。
- **命令与审批幂等**：所有发送消息、中断和审批提交命令必须携带 `idempotency_key` 与目标 `approval_id`/`lease_epoch`；同一审批只允许被决断一次，重复或并发冲突提交必须返回确定性结果且不重复投递给 Harness。
- **节点进程重启/崩溃**：Windows 节点进程重启后，内存中的 Harness 子进程已不可续传。节点启动恢复循环必须将遗留的 `running` / `waiting_approval` / `waiting_input` 回合诚实标记为 `interrupted`，令旧 `lease_epoch` 对应的未决审批失效，随后允许用户基于 Harness 原生 `resume` 恢复历史上下文发起新回合。

### 4. 网络与记住连接授权约束
- 首版仅支持局域网与 Tailscale/VPN 接入（HTTPS JSON 强幂等控制命令 + WebSocket `cursor` 事件流；完整日志/大 diff 走独立 HTTP GET）。
- WebSocket 建连前通过受认证的 `POST /api/v1/auth/ws-ticket` 换取单次短时票据（30–60 秒有效），桌面端与跨站/同源 Web 端走统一建连鉴权，服务端严格校验 `Origin` 白名单；短期 `access_token` 到期前经 WS `auth.renew` 原地无断流续期。`apps/web` 的 PWA Service Worker 第一行直接放行 `/api/` 与非 GET 请求。
- 认证采用一次性短时配对码/二维码签发设备绑定双凭证（短期 `access_token` + 长期滚动 `refresh_token`，数据库仅存哈希）：同源 Tailscale HTTPS Web/PWA 存持久化 `HttpOnly/Secure/SameSite=Strict` Cookie（仅信本机 `127.0.0.1` 的 `X-Forwarded-Proto`）；桌面端存 OS 密钥环、跨站多节点及局域网明文 HTTP 降级端走受控 CORS 的 JSON Body 续期（局域网明文 HTTP 诚实降级为非 PWA 普通网页并显式提示风险）。多标签页续期按特征检测区分：安全上下文用 `navigator.locks` + `BroadcastChannel` 互斥刷新，局域网明文 HTTP 非安全上下文不调用 `navigator.locks`（防 `TypeError`），降级走 `BroadcastChannel` 协调刷新状态并由服务端 10–15s 并发宽限期兜底防误杀；超窗重放触发自动吊销熔断，节点侧支持按设备一键吊销并即时断开活跃 WebSocket。
- 节点拒绝任何未认证或已吊销设备请求，拒绝任何未注册 `workspace_id`、裸 `..` 路径穿越或盘符外非法 `:`（Windows NTFS ADS）请求；节点自身文件读写优先走 `cap-std` 目录句柄防 Junction/TOCTOU，跨进程路径采用 `soft-canonicalize` + `dunce::simplified()` 防 `\\?\` 破坏外部 CLI。

### 5. 前向兼容约束
- `ManagedSession` 必须包含 `node_id`、`owner_kind`（阶段 1 为 `direct`）、`owner_id`、`workspace_ref`、`driver_id`（开放驱动标识，非封闭品牌枚举）、`native_session_ref` 与双层能力快照字段，供阶段 2、阶段 3 及未来自定义插件直接复用。
- `ApprovalRequest` 必须包含 `scope` 字段（阶段 1 使用 `tool_call`、`user_input`）与开放选项负载，供阶段 2 与阶段 3 扩展。

### 6. 直聊状态与回合结果

会话列表只显示一个当前状态。按下表从上到下匹配，处理一项请求后重新判断。待审批和待回复必须有尚未失效且用户能处理的原生请求。

| 状态 | 判定条件 |
| --- | --- |
| 待审批 | 有待用户授权的工具操作。 |
| 待回复 | 有待用户填写、选择或确认的交互，包括 Pi 的确认弹窗。 |
| 运行中 | 主回合仍在执行或等待子 Agent，或主回合已经结束但仍有子 Agent 在运行。 |
| 空闲 | 已确认当前可见范围内没有活动任务或未决请求。 |

子 Agent 失败后，主 Agent 仍在重试或接手处理时保持**运行中**。失败本身不触发人工请求。成功、失败、取消和意外中断作为回合结果单独展示。关闭会话沿用原有生命周期规则。

驱动只能观察主回合时，明确标明**仅主回合**。断线、事件缺失或已知子任务失去跟踪时，单独提示同步情况。没有可靠依据时暂不显示当前状态，不能把缺失的结束事件当成空闲。遵守[状态观察与缓存保护](../architecture/auriga-harness-runtime.md#状态观察与缓存保护)。

## 验收表

| 验收项 | 类型 | 结果标准 |
| --- | --- | --- |
| 多节点登记与隔离 | 正向 + 负向 | 客户端可登记并切换 Node A 与 Node B；Node A 的会话、审批、事件和工作区状态不写入、不泄漏至 Node B |
| 双 Harness 能力发现与直聊 | 正向 | 在 Node A 同一授权工作区内，分别发现 Codex 与 Pi 的真实模型/Skill 列表并建立直聊会话；流式文本、工具调用和用量事实实时呈现且关闭重开后历史完整 |
| 手机端远程多步骤审批与扩展交互透传 | 正向 | 桌面发起 Codex 需执行命令和改文件的任务后离线；手机打开 Web/PWA 收到挂起审批，提交“拒绝”时 Codex 原生阻断且文件未变动，提交“批准”后任务继续并可查看 Git diff 与摘要；Pi 场景如实展示 `Unisolated/Unsupported` 风险提示，且当用户自装 Pi 扩展弹出 `confirm`/`editor` 等交互框时手机端可正常提交、超时自动取消且 `abort` 不死锁 |
| 审批幂等与并发防重 | 故障/负向 | 桌面与手机同时提交对同一审批的不同决策，或同一客户端重放相同 `idempotency_key`，节点仅生效首个决策并记录唯一审计事件，后续请求返回已决/冲突结果且不向 Harness 重复发送响应 |
| 审批超时默认拒绝 | 故障/负向 | 模拟挂起审批超过配置时限未收到人工响应，节点自动以拒绝结果回复 Harness 并记录超时事件，不静默放行危险工具 |
| 断线补帧、复合游标重启回源与无感切换 | 正向 + 故障 | 断网期间节点产生大量流式事件（含 `U+2028`/`U+2029` 字符与大段工具输出），短断线按 `(node_boot_id, node_sequence)` 从内存缓冲补齐无重复无乱序；节点重启后 `node_boot_id` 变化触发 `RESET_REQUIRED` 拉齐快照与原生历史不静默丢流；终端续聊时 Codex 实时广播，Pi 在顺次切换下通过活跃 `.jsonl` 监听与 `stat` 重载自动刷新、写后父链检测并行分叉必显式告警，且纯只读历史回看不改写 v2 源文件、`list_native_sessions` 按规范化 `cwd` 过滤不混入碰撞目录会话、`node.db` 不囤积聊天正文 |
| 一次扫码记住连接、多标签页与设备吊销 | 正向 + 负向 | 桌面端与手机浏览器扫码一次后（Tailscale HTTPS 满血 PWA 与局域网明文 HTTP 降级页）重启应用/浏览器可自动静默续期免重扫；安全上下文（`navigator.locks` + `BroadcastChannel`）与局域网明文 HTTP（特征检测降级 `BroadcastChannel` + 服务端宽限期，不抛 `TypeError`）下同源多标签页并发触发续期均不会误杀合法设备；长任务跨过短期 `access_token` TTL 时经 WS `auth.renew` 原地无断流续期；在节点侧吊销该设备后，活跃 WebSocket 即时断开且后续请求与旧 `refresh_token` 均被拒绝；超宽限期重放已轮换旧 `refresh_token` 触发自动吊销熔断 |
| 单会话协作式中断与隔离不连坐 | 故障 | 节点同时运行 2 个 Codex 会话或 2 个 Pi 会话时，对会话 A 执行中断/取消，会话 A 的在途回合与命令子进程在超时内终止并转为 `cancelled`，**同共享 daemon / 同 `auriga-pi-host` 内正常运行的会话 B 丝毫不受影响**；节点退出时 `auriga-pi-host` 子进程树无孤儿残留 |
| 统一 Skill 意图与 Pi 缓存一致性 | 正向 | 在 Auriga UI 用同一套 Skill 胶囊分别向 Codex 与 Pi 发起调用，驱动分别正确翻译为原生格式执行；`auriga-pi-host` 装配出的 `systemPrompt + tools` 与原生 Pi CLI 的 SHA-256 逐字节一致 |
| 节点崩溃重启诚实恢复 | 故障 | 在会话 `running` 与 `waiting_approval` 状态下强杀并重启节点进程，重启后原回合准确转为 `interrupted`，旧审批无法再提交，用户可通过原生 `resume` 恢复会话上下文并开启新回合 |
| 设备鉴权与工作区路径防逃逸 | 负向 | 未配对或已吊销 token 请求返回 `401/403`；伪造 `workspace_id`、裸 `..`、非管理员 NTFS Junction 指向工作区外（含尚不存在的新建文件）以及非法 NTFS ADS 路径均被节点拦截；传给 Pi/Codex/Git 的工作区路径经 `dunce` 简化不含触发崩溃的 `\\?\` 前缀；Pi 在不信任工作区下强制使用受控全局默认 `sessionDir` 且不加载项目扩展 |
| 直聊状态与子 Agent | 正向 + 故障 | 桌面和手机对相同事件显示一致。主回合等待子任务、失败后重试、主回合先结束但子任务仍在运行，均显示运行中。审批和提问并存时先显示待审批，审批处理后显示待回复。可见范围内所有任务结束且无待办才显示空闲。断线或事件缺失时不误报空闲，重连后按可验证的信息恢复。 |
| 状态跟踪不干扰缓存 | 对照 | 对 Codex 和 Pi 分别比较启用与停用跟踪的相同操作。系统提示、工具声明和历史消息前缀逐字节一致。跟踪不增加模型请求、宿主启动、会话创建或恢复、原生会话文件写入，也不定时探测。 |

## 垂直切片

先完成单台 Windows 节点的端到端最小闭环（再加第二台或第二个隔离节点实例验证切换与隔离）：
1. Windows 节点最小控制入口 + 一次扫码双凭证/一次性 `ws-ticket` 鉴权 + 受控 CORS 与授权工作区白名单；
2. 节点单写入者持久化与单调 `node_sequence` 事件流 + `cursor` 订阅；
3. `builtin.codex`（直连官方共享 `codex app-server daemon`）与 `builtin.pi`（共享单进程 `auriga-pi-host` Pi SDK 宿主 + CLI 前缀一致性断言）；
4. 桌面/浏览器/手机 PWA 共享的节点切换、实时直聊、审批卡片与 Git diff 视图；
5. 全套黑盒故障验证（双节点隔离、手机审批批准与拒绝、并发审批幂等、断线补帧、进程树强杀清理、节点重启恢复）。
6. 核对双驱动能提供的原生事件，验证直聊状态汇总、信息缺失时的展示和缓存保护。

## 验证计划

- **实测探针基线**：以 [harness-probe-2027-01-01.md](../verification/harness-probe-2027-01-01.md) 为起点，在阶段 1 实现期补充 `auriga-pi-host` 与原生 Pi CLI 前缀字节一致性回归测试、单会话隔离中断不连坐测试和手机真机局域网/Tailscale 接入测试。
- **自动化测试**：Fake Harness 契约测试（覆盖审批并发、超时默认拒绝、断线补帧、`U+2028`/`U+2029` 帧切分、节点强杀重启恢复）+ 真实 Codex CLI 与 Pi 冒烟集成测试 + 越权与路径穿越负向测试。
- 固定驱动版本、配置、初始历史、用户操作和模型响应。分别记录两组模型请求的前缀摘要和调用次数，核对宿主、会话操作和文件写入。覆盖打开列表、切换详情、双端查看和断线重连。服务端缓存命中率仅供参考。记录各驱动可见的事件范围，无法验证的子任务场景单列为未验证。
- **验证留痕**：所有执行命令、实测输出与未执行项风险记录到 `docs/verification/`。
