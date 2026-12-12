# Design: 驱动能力声明边界、可扩展会话选项模型与连接健康度演进（#498）

## Context

`auriga` 在 Wave A/B 已建立 `Observed vs Override` 物理隔离、`DriverPluginRegistry` 静态绝对二分选路、`auriga-harness-driver` 传输运行时及通用 ACP / Codex 双轨适配，详细基线参见 [proposal.md](proposal.md)、[后端模块职责](../../../../docs/architecture/backend/overview.md) 与 [Harness 管控原则](../../../../docs/architecture/backend/harness.md)。本次推进 Wave C 收口工作（Issue `#498`），重点补齐能力边界矩阵、受控可扩展选项契约、真实句柄健康度与部分成功态对齐、并发进程拉起池及前端去硬编码。

## Goals / Non-Goals

**Goals:**
- 为 `HarnessCapabilities` 补齐 6 项通用交互/模态/外部会话能力位及 `optionDescriptors`，并建立作用域严格隔离（`sessionOptions` vs `turnOptions`）的扩展选项端到端校验与 `Observed vs Override` 传输体系；
- 修复 `HarnessPort::connection_health` 参数错位，下沉为 `HarnessSessionHandle::connection_health(&self)` 直查连接通道与受管主进程存活态；
- 解决 ACP 多步设置（`set_mode` 后接 `set_model`）部分成功导致的前后端状态撕裂；
- 将 `auriga-proc-spawner` 从单线程串行改造为 4 条永不回收 OS 线程的共享有界并发池；
- 收敛 `descriptor.rs` 双表、完成前端能力接入与非图标去 `"codex"` 特判，并补充 `ADR-0030` 与混合配置文件安全读取红线文档。

**Non-Goals:**
- 在缺乏真实驱动需求前，不提前实现 `NativeLifecycle::TurnProcess` 或 HTTP/SSE/WebSocket 具体传输引擎；
- 不为标准 ACP 或 Codex 凭空虚构尚未存在的 CLI 参数或 `optionDescriptors` 选项；
- 不新增顶层 `CommandPayload` 指令变体（保持 `46` 个闭合变体）；
- 不改变既有 `session_create` 零进程唤醒不变量及常规回合 `turn/start` 零覆写守卫。

## Decisions

### D1. `HarnessCapabilities` 6 项新边界位与双向协议对齐

在 `crates/contract/src/lib.rs` 为 `HarnessCapabilities` 增补带 `#[serde(default)]` 的 6 个布尔字段与 `option_descriptors: Vec<SessionOptionDescriptorWire>`：
- `supports_interactive_approval` / `supports_elicitation`：标准 ACP（经初始化探测就绪后）与 Codex 原生均置 `true`，未探测冷态默认 `false`；
- `supports_native_resume`：标准 ACP 按 `negotiated_info.supports_resume_session || negotiated_info.supports_load_session` 映射，Codex 原生置 `true`；
- `supports_external_sessions`：扩展 `crates/harness-driver/src/engines/acp/connection.rs` 的 `SessionCapabilities` 解析 `list` 字段（v2 `capabilities.session.list` / v1 `listSessions`，同时保留 `"session": {}` 时 `load: false` 既有测试语义），暴露至 `AcpNegotiatedInfo::supports_list_sessions`，映射至 ACP `supports_external_sessions`；Codex 原生置 `true`；
- `supports_external_preview`：标准 ACP 映射自 `negotiated_info.supports_load_session`（基于 `session/load` 零写入预览重放）；Codex 原生置 `true`（`thread/read`）；
- `supports_image_attachments`：标准 ACP **严格随握手 `prompt_capabilities.image` 动态对齐**（未声明时准确标 `false`）；Codex 原生置 `true`；
- `ProbeHarnessPort`（`crates/host/src/probe_harness.rs`）与 `AcpBackend::merge_capabilities_preserving_richer` 同步按真实探测逻辑更新上述字段；`crates/contract` 向 `contract.ts` 与 `auriga-protocol.v1.schema.json` 全量零漂移导出。

### D2. 可扩展会话选项模型（`SessionOptionPatch` / `TurnPromptOptions` / 安全与能力校验）

1. **协议层契约**：
   - 新增开放枚举 `SessionOptionScopeWire { Session, Turn, #[serde(other)] Unknown }`（注册进 `impl_open_enum_json_schema!`），结构体 `SessionOptionChoiceWire { value, label, description }` 与 `SessionOptionDescriptorWire { key, label, scope, description, choices, default_value }`；
   - 在 `SessionCreateParams`、`SessionConfigUpdateParams`、`SessionSummary` 新增 `session_options: BTreeMap<String, String>`（`#[serde(default, skip_serializing_if = "BTreeMap::is_empty")]`，TS 中通过 `#[cfg_attr(test, ts(type = "Record<string, string>", optional))]` 保持全部已有前端调用向后兼容；选用不带 `| null` 的可选属性以与 Rust `BTreeMap` `#[serde(default)]` 仅缺省容忍及 `schemars` `"type": "object"` 严格对齐，拒绝显式 `null`）；
   - 在 `SessionPromptParams`、`ExternalSessionPromptParams` 新增 `turn_options: BTreeMap<String, String>`（同上，TS 注解为 `#[cfg_attr(test, ts(type = "Record<string, string>", optional))]` 拒绝显式 `null`）；
   - 为相关参数结构体及 `SessionSummary` 补齐/完善自定义 `Debug`，在日志与快照中仅打印扩展选项条目数（如 `"[REDACTED; N entries]"`）而严禁泄露任何自定义值原文。
2. **控制面安全校验与作用域隔离**（`crates/control-plane/src/domain/session_config.rs`）：
   - 物理限制：`SESSION_OPTIONS_MAX_ENTRIES = 32`、`SESSION_OPTION_KEY_MAX_BYTES = 64`、`SESSION_OPTION_VALUE_MAX_BYTES = 512`；
   - 语法校验（拒斥返 `InvalidRequest`）：键仅允许 `[A-Za-z0-9_.-/]` 且首尾非空白、拒绝 `"model"` / `"permissionMode"` / `"permission_mode"` / `"effort"` 四大保留键以防绕过一等字段校验；值不得为空白或包含控制字符；
   - 能力与作用域对齐：键未出现在 `capabilities.option_descriptors` 一律返回 `CapabilityUnsupported`；选项 `scope` 为 `Unknown` 返回 `CapabilityUnsupported`；将 `Turn` 选项放入 `sessionOptions` 或 `Session` 选项放入 `turnOptions` 返回 `InvalidRequest`；若 `choices` 非空且值不在集合内返回 `InvalidRequest`；
   - `Observed vs Override` 与默认值归一：`session_create` 阶段若输入扩展选项值与描述符 `default_value` 相等，则剥离之以保证零隐式覆写；`SessionConfigSnapshot` 新增 `pending_override_session_options` / `observed_session_options` / `effective_session_options`，常规建连及卸载后 `resume` 不得额外下发任何扩展覆写，也不改写 `turn/start` 零覆写语义；当前标准 ACP 与 Codex 的 `optionDescriptors` 均保持空向量，任何未声明的扩展键下发至驱动句柄亦强制拦截返回 `CapabilityUnsupported`。

### D3. 修复 `connection_health` 归属、ACP 多步部分成功反馈与 `auriga-proc-spawner` 常驻池

1. **`HarnessSessionHandle::connection_health`**：
   - 删除 `HarnessPort`、`HarnessDriverBackend` 与 `HostHarnessAdapter` 中以 `connection_id` 误路由 `select_backend` 的错位 `connection_health(&self, connection_id)`；
   - 为 `StdinWriterQueue` 增加 `is_closed()`，为 `StdioPipeRuntime` / `RpcTransport` / `AcpConnection` / `CodexAppServerConnection` 增加非阻塞 `is_alive(&self) -> bool`（综合检查 `cancel_token().is_cancelled()`、写队列关闭态以及由监督等待线程在退出/收割时维护的原子存活态；Unix 侧严禁调用会提前 `wait()` 组长进程的 `ManagedProcessGroup::try_wait()` 以保护 `terminate_inner` PGID 防复用不变量），并为 `CodexThreadRouteHandle` 增加 `is_connection_alive(&self) -> bool`；
   - 在 `HarnessSessionHandle` 增设 `fn connection_health(&self) -> HarnessConnectionHealth`，由 `AcpHarnessSessionHandle` 与 `CodexHarnessSessionHandle`（联合检查句柄关闭标记、`SharedDaemonInstance::is_shutdown_started()` 与 `CodexThreadRouteHandle::is_connection_alive()`）直接基于实例存活态实现（活跃时返回 `Ready`，断连或子进程退出后即时返回 `Disconnected`）。
2. **`SessionOptionPatch`、`TurnPromptOptions` 与 `SessionConfigApplyError`**：
   - `crates/control-plane/src/ports/harness.rs` 以 `SessionOptionPatch { model, permission_mode, session_options }` 作为统一下发补丁（并 `pub type HarnessInitialSessionConfig = SessionOptionPatch;` 维持语义统一），定义 `TurnPromptOptions { effort, turn_options }` 与 `SessionConfigApplyError { category, applied_patch }`；
   - `HarnessSessionHandle::set_session_config(&self, patch: &SessionOptionPatch) -> BoxFuture<'_, Result<(), SessionConfigApplyError>>`，并新增 `prompt_with_options(&self, text, attachments, options: &TurnPromptOptions)`（默认委派 `prompt_with_effort`，非空 `turn_options` 未被真实驱动消费时拒收返 `CapabilityUnsupported`）；
   - `AcpHarnessSessionHandle::set_session_config` 若 `session/set_mode` 成功而 `session/set_model` 失败，在返回 `Err(SessionConfigApplyError)` 时于 `applied_patch` 准确填充 `permission_mode: Some(mode_id)`；`SessionHub` 在错误分支检查 `!err.applied_patch.is_empty()` 后同步推进已生效维度的内存快照、控制库摘要与 `SessionsSummary` Watch 广播，消除前后端撕裂。
3. **`auriga-proc-spawner` 常驻并发池**：
   - 将 `crates/harness-driver/src/transport/spawner.rs` 演进为 `OnceLock` 初始化的 **4 条永不回收常驻 OS 线程**（`auriga-proc-spawner-0..3`），共享 `Arc<(Mutex<VecDeque<SpawnCommand>>, Condvar)>` 有界等待队列并结合异步 `tokio::sync::Semaphore(64)` 背压；池线程在进程生命周期内永不自然退出，既避免单线程 `fork + exec` 队头阻塞，又保障 Linux 下继承或绑定的 `PR_SET_PDEATHSIG(SIGTERM)` 语义安全。

### D4. 声明式注册收敛、桌面前端能力消费/去特判与文档沉淀

- `crates/host/src/harness_adapter/descriptor.rs` 抽出单一数组 `static BUILTIN_DECLARATIVE_DESCRIPTORS: [&dyn HarnessDescriptor; 2] = [&PI_DESCRIPTOR, &AGY_DESCRIPTOR];`，同时驱动 `declarative_builtin_descriptors()` 与 `declarative_descriptor_for()`，彻底消除两处枚举漂移隐患；
- 前端 `@auriga/desktop-workbench`：更新 `FALLBACK_HARNESS_CAPABILITIES`（全 `false` 保守默认）与测试 Mock；`ComposerDock` 接入 `supportsImageAttachments`（仅在驱动明确允许或按规则禁用时在文件选择与粘贴阶段前置拦截图片并放行非图片文本/文档附件）；外部会话入口接入能力状态标记并继续兼容 `WKBN-029` 切换测试；抽出通用 Harness 标签解析与首项默认值助手，清除 `external-preview-model.ts`、`timeline/helpers.ts`、`composer-model.ts`、`InspectorPanel.tsx`、`inspector-model.ts`、`DesktopWorkbenchApp.tsx`、`NewSessionModal.tsx`、`session-modals-model.ts`、`ForkSessionModal.tsx`、`HarnessesTab.tsx`、`WorkbenchSidebar.tsx`、`sidebar-model.ts` 中所有非图标 `"codex"` 硬编码分支；
- 更新 `docs/architecture/decisions.md`（登记 `ADR-0030` 规范 `TurnProcess` 与非 stdio 服务传输的按需演进门禁）及 `docs/architecture/harness.md`（新增混合本地配置文件窄白名单只读与零凭据触碰红线）。

## 出站启动参数与线缆 JSON 对照表

| 交互阶段 | 出站启动参数 / 线缆 JSON 载荷 | Observed / Override 隔离与零隐式覆写核验 |
|---|---|---|
| 按需探测与进程拉起（`auriga-proc-spawner` / ACP `initialize`） | 仍严格仅传最小入口命令与受控空 `cwd`；经 4 线程常驻池并发调度；读取握手 `capabilities.promptCapabilities.image`、`capabilities.session.list`、`loadSession` 与 `resumeSession` | 严禁注入额外 CLI 选项（不改变参数拼装边界）；零凭据文件读取；探测零调用 `session/new` 与 `session/prompt` |
| 会话新建与常规回合（`session_create` -> 首轮 `prompt`） | 未传入非默认设置时，下发 `SessionOptionPatch` 全空（`session_options` 为空），Codex `turn/start` 未改维度保持 `null`/省略，ACP 零发送 `session/set_mode`/`session/set_model`；单轮 `turnOptions` 仅声明受支持且显式传入时透传（当前均为空） | 默认值严格归一清除；未声明扩展选项在控制面与句柄双层拦截返 `CapabilityUnsupported`，绝不以未知扩展参数污染线缆 JSON |
| 运行期多维配置局部失败（ACP `set_session_config`） | 依次下发 `session/set_mode` 与 `session/set_model`（均仅针对用户显式传入的非空维度）；若前者成功后者失败，不再重发未改字段，经内部 `SessionConfigApplyError.applied_patch` 上报真实已变更项 | 已成功维度如实推进至 `SessionSummary` 与 Watch 广播，失败维度维持原值；卸载恢复后不产生回环重传 |

## Risks / Trade-offs

- `[Rust 契约结构体字面量测试波及面]` → 在 `SessionCreateParams`/`SessionConfigUpdateParams`/`SessionPromptParams`/`ExternalSessionPromptParams` 增补字段涉及现有单测多处构造，将全量测试构造显式补充 `Default::default()` / `BTreeMap::new()`（不弱化类型完整性），并在 TS 生成类型采用可选字段保证前端调用零破坏。
- `[前端不支持图像附件检测误伤标准 ACP 冷态]` → 当目标驱动尚未建立或完成能力探测时（如某些仅在 `session/new` 才返回能力的 ACP 驱动），只在当前连接/驱动明确处于已解析能力态且 `supportsImageAttachments === false`（或热态绑定后实测不支持图片）时前置拦截？经明确需求确认：若遵循保守安全策略，未明确声明 `supportsImageAttachments: true` 前禁传图片，且在 Mock/E2E 中为可传图驱动与不可传图驱动均配备清晰测试用例验证（注意保护已有纯文本/文档附件与 `WKBN` 回归场景不被非预期阻塞）。
- `[Windows 下 4 线程常驻池与进程退出感知延迟]` → `ManagedProcessGroup` 基于进程组持有，`StdioPipeRuntime` 等待/IO 退出即置原子状态位并取消 `cancel_token`，配合 `StdinWriterQueue::is_closed()`，可亚毫秒级感知通道退出而不阻塞读事件循环。

## Migration Plan

1. 同步更新 `crates/contract` 结构与样本，重新生成 `contract.ts` 与 `auriga-protocol.v1.schema.json`；
2. 逐层推进 `auriga-harness-driver`、`auriga-control-plane`、`auriga-host` 实现及对应单元/集成测试；
3. 更新桌面前端能力默认/消费逻辑并彻底消除非图标 `"codex"` 硬编码分支，补齐 Vitest 与 Playwright 双内核 E2E；
4. 更新架构文档 `ADR-0030` 与 `harness.md`，跑通全仓基线后按独立门禁流归档合入。
