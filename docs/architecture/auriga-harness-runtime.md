# Harness 运行时、平台边界与三环开放插件模型

状态为 Draft。

本文细化 `auriga-harness` 与 `auriga-platform` 的边界、面向未来自定义插件的**三环通用契约模型**、结构化意图向下原生翻译规则，以及 **Codex CLI**（共享官方 `app-server daemon`）与 **Pi**（共享单进程 `auriga-pi-host` SDK 宿主）的实测适配方案。实测数据来源见 [harness-probe-2027-01-01.md](../verification/harness-probe-2027-01-01.md)。

## 总体分层

```text
auriga-node::kernel::{runtime, session}
  只认识 DriverId、PluginHost、GuardedPlugin 与统一结构化意图（仅 bootstrap/plugins.rs 装配内置插件）
         │
         ▼
auriga-harness (纯安全 Rust 通用插件宿主，#![forbid(unsafe_code)]，零具体品牌逻辑)
├── PluginHost / PluginLifecycleState   # 统一注册与故障隔离（单插件 Degraded 不伤节点）
├── GuardedPlugin                       # 5 条无差别边界守卫（安全姿态/cwd 二次过滤/clearable/不信任策略/超时默认拒绝）
└── external/                           # 外部第三方插件 manifest + SHA-256 信任校验 + 最小环境变量白名单 + stdio JSON-RPC
         │
         ▼ （通过纯安全、零 tokio 的统一契约 auriga-plugin-spi 解耦，内置与外部 100% 同构）
crates/plugins/ (对等独立内置插件 crate，仅依赖 auriga-plugin-spi + auriga-platform)
├── auriga-plugin-codex/ ("builtin.codex")  # ExternalSharedDaemon：AF_UNIX WS 直连官方共享 codex app-server daemon
└── auriga-plugin-pi/    ("builtin.pi")     # NodeManagedSharedHost：托管本 crate 私有自包含 host/auriga-pi-host.mjs
         │
         ▼
auriga-plugin-spi (纯 std 契约单一事实源，零内部依赖，零 tokio，含严格 LF 切帧器)
         │
         ▼
auriga-platform (唯一允许 OS FFI / unsafe)
├── process           # 受管子进程树（Win32 Job Object）与脱离启动（外部共享 daemon）
├── ipc               # Windows AF_UNIX 108 字节 SUN_LEN 路径守卫
├── fs_guard          # 路径规范化、symlink/junction 逃逸防护、规范化 cwd 比对、单实例文件锁
├── paths             # OS 标准应用目录
└── secrets           # OS 密钥存储
```

## 核心设计原则：统一体验 + 尊重原生 + 零缓存破坏

1. **驱动身份开放化**：协议、存储与前端一律使用开放的 `DriverId(String)`（内置驱动 `"builtin.codex"`、`"builtin.pi"`，未来用户插件 `"plugin.<namespace>.<name>"`），严禁在控制面写死封闭品牌枚举。
2. **向上统一结构化意图，向下由插件原生翻译**：
   - 用户在 Auriga UI 中使用统一交互（例如统一的 Skill 胶囊选择器、文件引用补全、模型/思考档位选择与审批卡片），不要求用户记忆各家不同的方言触发符（如 Codex 的 `$skill`、Pi 的 `/skill:name` 或其他 CLI 的 `/skill`）。
   - 前端与节点间传递**结构化 `TurnInput`**（`text`、`skills[]`、`attachments[]`），由各驱动/插件在最后一公里按各自原生规范翻译下发；若用户在正文手写原生文本，驱动原样透传不改写。
3. **尊重 Harness 原生行为，不伪造安全门禁**：
   - 平台绝不替本身没有工具审批或沙箱的 Harness（如 Pi）强行伪造工具级保安钩子，避免猫鼠游戏式绕过与虚假安全感；
   - 平台如实声明每个驱动的隔离姿态与审批能力，只做原生交互透传、入口边界防护与平台级编排审批（阶段 2/3）。
4. **严格保护模型 Prompt Cache 与本地缓存**：
   - 平台绝不向 `systemPrompt` 注入隐藏指令，绝不改写工具声明或历史消息前缀；
   - 驱动装配必须与原生 CLI 保持前缀字节一致，且保持共享宿主进程与活跃会话常驻，避免无意义重建与定时探测。

### 状态观察与缓存保护

三个阶段都遵循同一条边界。节点从现有原生事件提取状态。只有在确认读取不会改变原生会话、上下文或缓存时，才能按需补读。子 Agent 的创建、调度和重试仍由所属 Harness 管理。

- 跟踪状态不得新增模型请求、定时探测、进度汇报工具或隐藏消息。系统提示、工具声明与历史消息前缀保持字节一致。
- 不得为观察额外启动宿主、创建或恢复会话、写入原生会话文件。例如，不能为跟踪每个子 Agent 逐个调用 Codex `thread/resume`，也不能为查看进度调用 Pi `SessionManager.open()`。
- 节点只汇总能确认归属的事件。未获授权的工作区或其他会话的事件不得混入。缺少信息时缩小展示范围，不根据聊天文本或静默时长猜测。展示状态不改变主回合终态、命令准入或审批权限。

## 面向插件的“三环通用契约模型”

未来任何自定义 Harness 插件按渐进式三环接入：只实现**内环**即可跑通基础对话，按需填充**中环**融入 Auriga 统一工作台体验，按需声明**外环**释放自家独门能力。

### 第 1 环：Core 核心契约（必填）

- **会话与回合控制**：新建/打开/恢复/中止会话、提交基础 `TurnInput`、流式事件（文本增量、思考增量、工具执行起止与结果、回合终态、用量事实）。
- **诚实能力三态**：`resume` / `fork` / `steer` / `follow_up` / `interrupt` 各自声明 `Supported | Degraded(reason) | Unsupported`。实测 Codex 与 Pi 均无 OS 冻结式 `pause`，平台不声明伪冻结能力。
- **真实安全姿态声明**：
  - `isolation_level`：`OsEnforcedSandbox` | `ProcessPolicyGate` | `Unisolated`
  - `approval_mediation`：`NativeCallback` | `UserExtensionPassthrough` | `Unsupported`
  - `security_notes`：驱动实时返回的健康检查与风险提示（如 Codex `windowsSandbox/readiness` 状态、Pi 原生无门禁无沙箱提示）。

### 第 2 环：Standard Slots 标准槽位（选填，填了即享平台统一体验）

| 标准槽位 | Auriga 统一体验 | 驱动/插件原生翻译示例 |
| --- | --- | --- |
| **Skills** | 统一 Skill 发现列表、统一选择器与输入框 Skill 胶囊 | Codex 发现 `skills/list` 并在发送时译为 `$skill`；Pi 发现 `source=skill` 并在发送时译为 `/skill:name` |
| **Files / Attachments** | 统一 `@` 文件补全、图片附件与工作区路径校验 | 按各家原生附件/文件引用格式下发 |
| **Models & Effort** | 统一模型选择器与思考档位切换 | Codex 映射 `model` + `effort`；Pi 映射 `provider/modelId` + `thinkingLevel` |
| **Approvals / Interactive Prompts** | 统一桌面与手机端审批/提问卡片（支持驱动自定义多选项与表单） | Codex 透传服务端审批与 `requestUserInput` 回调；Pi 仅原样透传用户自装扩展触发的 `ExtensionUI` 对话框 |
| **Native Sessions** | 统一历史会话列表、按需原生历史回源与终端顺次无感切换 | Codex 经共享 daemon 实时同步 + `thread/list`/`thread/read`；Pi 经 SDK `SessionManager.list`（按规范化 `cwd` 过滤）+ 纯只读 `.jsonl` 历史解析（仅续接写入时按会话 `open`） |

某家 Harness 不具备某个标准槽位时，直接声明未提供，前端自动隐藏对应控件。

### 第 3 环：Open Extension 开放扩展面（选填，保留每家独有灵魂）

| 开放槽位 | 契约机制 | Codex CLI 落位示例 | Pi 落位示例 |
| --- | --- | --- | --- |
| **`config_schema` + 字段级 Patch** | 运行时返回参数 JSON Schema；默认支持 `Unset`（不传保默认与缓存）与 `Set(value)`；**`Clear` 改为字段级显式声明 `clearable: true \| false`**，并标明生效时机 `scope: session_create \| next_turn` | `sandbox` / `sandboxPolicy`、`effort`、`summary`、`serviceTier`（按真实粘性语义声明 `clearable: false`） | `thinkingLevel`、`steeringMode`、`followUpMode`、`autoCompaction` |
| **`actions` 动态动作（两类并存）** | 支持两类形态，不强迫编造假 Schema 与假风险标：<br>1. `structured`：带精确 `input_schema` 与风险级别（`ReadOnly \| Mutating \| Destructive`）<br>2. `slash_command`：自由文本参数 `raw_args`，风险诚实标为 `Unspecified`，UI 做成 `/` 补全菜单 | `structured`：`review/start`、`thread/revert`、`thread/compact/start` | `structured`：`compact`、`get_tree`；`slash_command`：动态发现的 extension/prompt/skill 斜杠命令 |
| **`features` 开放命名空间** | `Map<String, JsonValue>`（如 `codex.*`、`pi.*`、`plugin.*`） | `codex.plan_stream`、`codex.guardian_review` | `pi.session_tree`、`pi.dual_queue_modes` |
| **`ExtensionEvent` 保真透传** | 未归入 Core 的原生事件带 `namespace`、`event_type`、`summary`、`payload` 与轻量 `display_hint` 完整透传 | `turn/plan/updated`、`item/autoApprovalReview/started`、`item/autoApprovalReview/completed`、`autoApprovalReview/strictReviewRequired` | `setStatus`、`setWidget`、`compaction_end` |

## 传输可序列化与存储零复制纪律

```rust
// 示意边界签名（纯 SPI 契约定义于 `auriga-plugin-spi`，完整实现见各 crate 源码）
pub trait HarnessPlugin: Send + Sync {
    fn manifest(&self) -> &PluginManifest;
    fn probe(&self, workspace: &WorkspaceSecurityContext) -> Result<DriverCapabilities, PluginError>;
    fn list_native_sessions(
        &self,
        workspace: &WorkspaceSecurityContext,
    ) -> Result<Vec<NativeSessionSummary>, PluginError>;
    fn translate_skill_intent(&self, skill_name: &str) -> String;
}
```

- **传输层**：全部跨边界请求、响应、实时事件（`PluginSessionEvent::EphemeralStream` / `ControlState` 双轨分型）与原生历史投影均为纯可序列化值类型，确保未来外部子进程插件通过 stdio JSON-RPC（复用 `auriga-plugin-spi::framing::LfFrameDecoder`）无缝挂入 `auriga-harness::PluginHost` 并经过统一 `GuardedPlugin` 守卫（插件受 manifest 校验、Windows 大小写不敏感环境变量白名单与 Job Object 约束，严禁访问节点数据库或 `gateway`）。
- **存储层**：会话正文权威留在 Harness 原生存储中，`auriga-node::kernel::store` 严禁复制持久化聊天正文与逐字 delta。

## 本期内置双驱动实测适配架构（共享低内存 + 对称演进）

### 1. `builtin.codex`（Codex CLI `0.180.0`：直连官方共享 `app-server daemon`）
- **连接架构**：放弃每会话私启 `codex app-server --stdio`（既存在进程级排他 `active writer` 锁阻断原终端，又导致单活跃进程 ~92.5 MB 私有内存倍增）。节点启动或首次使用 Codex 时检查 `$CODEX_HOME/app-server-control/app-server-control.sock`（未运行则调 `codex app-server daemon start` 拉起），由 Rust 直接经 **AF_UNIX + WebSocket** 连入该本机唯一共享官方守护进程（注意遵守 Windows AF_UNIX `SUN_LEN` 108 字节路径上限）。
- **真·实时双端无感同步**：官方 Desktop App、交互式终端 `codex` / `codex resume`（默认接入共享 daemon）与 Auriga 共享同一进程，实测多客户端同时 attach 同一 `threadId` 零锁冲突且实时广播全部事件；仅当终端刻意传入 `--no-daemon` 或不带 `--remote` 运行 `codex exec` 时才可能撞 `-32600` 进程写锁，驱动需捕获并返回明确提示。
- **审批与沙箱**：优先检查 `windowsSandbox/readiness`（实测 `ready`），原样透传 `item/commandExecution/requestApproval`、`item/fileChange/requestApproval`、`item/permissions/requestApproval` 与 `item/tool/requestUserInput` 回调。
- **空会话与中止边界**：
  - 首轮消息发出前，新会话维持 Auriga 草稿态（不落空 thread，避免节点重启对空 thread 调 `thread/resume` 报 `no rollout found`）；
  - **进程所有权分离**：官方共享 daemon 生命周期独立于 `auriga-node`，**不纳入 Auriga 的 `KILL_ON_JOB_CLOSE` Job Object**（避免关闭 Auriga 误杀终端正在运行的 Codex）；单会话中止统一调用 `turn/interrupt`（独立命令走 `command/exec/terminate`），绝不连坐其他活跃会话；若极端情况下 `turn/interrupt` 超时，向用户显式告警并由用户决策是否重启 daemon。

### 2. `builtin.pi`（Pi `1.12.0`：单进程共享 `auriga-pi-host` SDK 宿主）
- **连接架构**：放弃每会话一个 `pi --mode rpc` 进程（单进程即占 ~124 MB 私有内存，且 `rpc` 缺乏会话列表、内存只读快照易分叉、`editor` 弹窗漏超时）。改为 `auriga-node` 托管**本机唯一 1 个轻量 Node.js 进程 `auriga-pi-host`**，按本机 `current-version` 动态加载官方 `@earendil-works/pi-coding-agent` SDK（源码确认零 `process.chdir`），进程内以 `Map<SessionId, AgentSession>` 并发托管多工作区会话（实测 5 并发会话仅比 1 会话多 ~1.4 MB 私有内存，约 0.35–0.5 MB/会话）。启动握手时校验 Pi SDK 版本与导出签名兼容性。
- **缓存与原生 CLI 字节一致性红线**：`auriga-pi-host` 必须直接复用与 Pi 原生 CLI 相同的 **`createAgentSessionServices` + `createAgentSessionFromServices`** 装配管线，**严禁注册改写 `systemPrompt` / `tools` / `context` 的扩展钩子**，并将“与原生 Pi CLI 产出的 `systemPrompt + tools` 声明 SHA-256 逐字节一致”列为阶段 1 自动化回归测试。常驻复用进程级 `ModelRuntime` 与 `AuthStorage`。
- **纯只读回看、防目录碰撞与顺次单活跃写入者切换**：
  - **列会话防目录编码碰撞**：Pi 默认会话目录会将路径中的 `/`、`\`、`:` 均替换为 `-`（如 `app-one` 与 `app/one` 会落入同一默认目录）。`list_native_sessions(workspace_root)` 调用 `SessionManager.list(...)` 后，**必须按规范化 `cwd` 逐条严格过滤**，仅返回属于当前授权 `workspace_root`（及其托管 Worktree）的会话，防止跨工作区串单。
  - **真正只读的历史回看**：由于实测 `SessionManager.open()` 载入旧版 v2 文件时会原地迁移重写源文件，**`read_native_history` 严禁通过 `SessionManager.open()` 改写磁盘**，而是以纯只读方式直接解析 `.jsonl` 文本行投影历史（即使阶段 2/3 已清理临时 Git Worktree 目录亦可无副作用回看历史，彻底消除 `MissingSessionCwdError`）；仅在用户真正要打开会话继续发消息时才调用 `SessionManager.open()`。禁用 `switch_session` 防跨工作区 `cwd` 篡改。
  - **单活跃写入者边界与并发分叉显式告警**：Pi 原生无跨进程文件锁，因此仅承诺**顺次无感切换**（一端写完空闲后再由另一端续接），不承诺“终端与 Auriga 同时开着交互交替敲字绝不分叉”。每次发新消息前及打开/重连同步时，核对磁盘 `.jsonl` 的 `stat(mtime, size)`；对**当前被前端打开订阅查看的** Pi `.jsonl` 挂载按需轻量文件监听（变更时推送 `session_external_updated`），检测到外部改动即执行毫秒级（实测 `0 ms`）会话对象 `dispose()` + `SessionManager.open()` 重载。**写入完成后复核 `.jsonl` 尾行父链**：若检测到因毫秒级并发窗口或原终端未关闭继续写入造成的分支分叉，立即向用户显式告警并展示会话树供查看/处置，绝不静默掩盖。
- **尊重 Pi 原生无门禁行为 + 3 条宿主本分底线**：
  1. **不伪造工具审批**：不在 `auriga-pi-host` 中向 Pi 注入拦截 `bash`/`powershell`/`write`/`edit`/`read` 的工具保安；在能力声明与 UI 如实标注 `isolation_level = Unisolated`、`approval_mediation = Unsupported`。
  2. **原生扩展弹窗防死锁**：若用户自装 Pi 扩展触发 `ExtensionUI`（含 `confirm`/`select`/`input`/`editor`），由 `auriga-pi-host` 自建的 `ExtensionUIContext` 原样透传至桌面/手机，并统一挂接 `AbortSignal` 与超时计时器，彻底解决官方 RPC 模式 `editor` 永久卡死问题。
  3. **不信任工作区入口隔离**：对不信任工作区显式传入 Pi 全局默认会话目录（`~/.pi/agent/sessions/--<cwd-slug>--/`）作为 `sessionDir` 覆写项目 `.pi/settings.json`（防路径逃逸且不破坏终端默认存储无感切换），并强制 `noExtensions: true` 与显式信任标记。
- **中止与进程清理边界**：单会话取消走 `session.abort()` + 命令级子进程清理（不连坐宿主内其他 Pi 会话）；外层 `auriga-platform` Job Object 负责在 `auriga-node` 退出或崩溃时兜底回收 `auriga-pi-host` 进程树，避免孤儿进程。

## `auriga-platform` 跨平台演进纪律

- **本期（Windows）**：
  - `process`：Win32 `CreateJobObjectW` + `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` + `AssignProcessToJobObject`，用于管理 Auriga 独占子进程（`auriga-pi-host`、未来非共享型外部插件、节点自身 Git/工具子进程）。
  - `fs_guard`：采用 Rust/Tauri 业界标准路径防逃逸组合——入口直接拒绝裸 `..` 与盘符外非法 `:`（NTFS ADS）；节点自身读写授权工作区/产物文件优先通过 **`cap-std`** 目录句柄相对操作（根治非管理员 NTFS Junction/Symlink 与 TOCTOU 竞态）；跨进程校验并下发给 Codex/Pi/Git 的路径统一用 **`soft-canonicalize`**（兼容不存在的新建目标路径、解析已存在祖先的 Junction/Symlink、处理 8.3 短名与 ADS）确认落在授权根目录内，再经 **`dunce::simplified()`** 转为干净 CLI 兼容路径（严禁手写 `strip_prefix(r"\\?\")` 与朴素 `Path::starts_with` 校验）。
  - `secrets`：封装 Windows Credential Manager / DPAPI。
- **后续（Linux / macOS）**：
  - 在 `auriga-platform` 内新增 `#[cfg(unix)]` 模块（Linux `setsid` + `killpg` / `PR_SET_PDEATHSIG` + Secret Service；macOS `setpgid` + `killpg` + Keychain），对外保持一致的安全 Rust 签名，上层 `auriga-harness` 与 `auriga-node` 零修改。
