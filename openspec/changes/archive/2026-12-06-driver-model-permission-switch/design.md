# Design

## Context

`C-01`（`#299` / PR `#317`）已在 `auriga-contract` 冻结 `HarnessPermissionModeWire`、`HarnessCapabilities` 的模型/权限模式字段、`SessionSummary` 生效配置字段及 `session_config_update` 强类型指令，并在 `auriga-control-plane` 预置了 `SessionWriteToken` 鉴权入口、`CommandDurability::Persistent` 持久级映射、`HarnessSessionHandle::set_session_config` 默认返回 `CapabilityUnsupported` 的窄端口方法，以及 `ControlPlaneApp::session_config_update` 占位保护。需求动机与成功判据见 [proposal.md](proposal.md)。

当前工程中：
- `crates/harness-driver` 尚无 Codex `TurnStartParams.approvalPolicy` / `sandboxPolicy` 及 `model/list` 结构，也无 ACP `modes`/`models` 能力提取器与 `session/set_mode` / `session/set_model` 封装；
- `crates/host` 中 `HarnessDriverBackend` 仅提供无参数的 `capabilities(&self)`，`AcpBackend` 无法按具体 `harness_id`（如区分 `agy` 与 `pi`）返回握手/建连阶段探测到的独立能力缓存，且 `PermittedSessionHandle` 未显式转发 `set_session_config`；
- `crates/control-plane` 的 `SessionActor` 尚未持有运行期 `current_model` / `current_permission_mode` 状态及配置同步机制。

## Goals / Non-Goals

**Goals:**
- 按协议轨道权威填充 `codex`、`agy`、`pi` 三类驱动的 `HarnessCapabilities`（零硬编码 CLI 权限标志，零 API Key / Base URL 触碰）。
- 打通 `ControlPlaneApp::session_config_update` -> `SessionHub` -> `SessionActor` -> `HarnessSessionHandle::set_session_config` -> 底层协议透传/回合参数生效 -> `WatchTopic::SessionsSummary` 广播的完整闭环。
- 保持 `crates/harness-driver` 与 `crates/contract` 零耦合（遵守 `workspace_dependency_rules.rs`），并将控制面校验逻辑抽至独立模块 `domain/session_config.rs` 以减小 `session_hub.rs` 合并冲突面。

**Non-Goals:**
- 不修改任何 `clients/*` 文件或 `crates/contract` 类型定义。
- 不修改 `control.db` / `transcript.db` SQLite Schema，也不在 `session_create` 中接管初始 `model` / `permissionMode` / Worktree 参数（留待对应专项单）。
- 不接管 `session_rename`（归属 `#301` `B-01`）。

## Decisions

### 1. 下行驱动协议扩展（`crates/harness-driver`，零 `auriga-contract` 依赖）

1. **Codex App Server 原生轨（`engines/codex_app_server/`）**：
   - 基于实机 `codex-cli 0.172.0` 导出的 JSON Schema，`TurnStartParams` 补充可选字段：
     - `approval_policy: Option<String> = "approvalPolicy"`
     - `sandbox_policy: Option<CodexSandboxPolicy> = "sandboxPolicy"`
   - `CodexSandboxPolicy` 定义为内部标签枚举 `#[serde(tag = "type", rename_all = "camelCase")]`：`ReadOnly`（`{"type":"readOnly"}`）、`WorkspaceWrite`（`{"type":"workspaceWrite"}`）、`DangerFullAccess`（`{"type":"dangerFullAccess"}`），仅覆盖受控三档（保留 `ThreadStartParams` 既有的字符串 `sandbox` 字段兼容既有测试）。
   - `ThreadStartParams` 补充可选 `model: Option<String> = "model"`。
   - 新增 `ModelListParams`、`CodexModelEntry`、`CodexReasoningEffortOption`、`ModelListResult` 与 `CodexAppServerConnection::model_list`，遇 `-32601` 精确映射 `DriverError::CapabilityUnsupported`，且所有模型结构体均容错未知扩展字段。
2. **标准 ACP 轨（`engines/acp/`）**：
   - 新增 `AcpSessionModeOption` 与 `AcpDiscoveredSessionConfig`，提供只读解析方法 `from_initialize(&InitializeResult)` 与 `from_session_extra(&BTreeMap<String, Box<RawValue>>)`，严格**借用读取** `extra` 中的 `modes`（`currentModeId` / `availableModes`）与 `models`（`currentModelId` / `availableModels`），不移除或改写任何 `extra` 键值，确保既有未知扩展字段与大整数保真不变量 100% 完好；支持 `merge_with` 将会话建连级枚举与握手级枚举合并（非空覆盖）。
   - 新增 `SessionSetModeParams`（`sessionId`、`modeId`）、`SessionSetModeResult`、`SessionSetModelParams`（`sessionId`、`modelId`）、`SessionSetModelResult` 及对应异步方法 `session_set_mode` / `session_set_model`，`-32601` 精确映射 `DriverError::CapabilityUnsupported`。

### 2. 宿主分轨道能力填充与窄端口透传（`crates/control-plane/src/ports/harness.rs` & `crates/host`）

1. **窄端口扩展（`ports/harness.rs`）**：
   - 在 `OpenedHarnessSession` 新增三个可选元数据字段：`session_capabilities: Option<HarnessCapabilities>`、`initial_model: Option<String>`、`initial_permission_mode: Option<String>`。建连或恢复返回时携带最新会话发现能力与服务端实际初始值，供 `SessionActor` 同步。
2. **适配器 SPI 与句柄包装转发（`spi.rs`、`harness_adapter/mod.rs`）**：
   - `HarnessDriverBackend` 新增 `fn capabilities_for(&self, harness_id: &str) -> HarnessCapabilities`（默认委托 `self.capabilities()`），`HostHarnessAdapter::inspect_capabilities` 改调 `backend.capabilities_for(harness_id)`，使同一 `AcpBackend` 实例可按 `harness_id` 分别上报 `agy` 与 `pi` 的独立能力视图。
   - `PermittedSessionHandle` 显式转发 `set_session_config` 至内部 `self.inner`，避免被默认 trait 实现短路为 `CapabilityUnsupported`。
3. **Codex 原生轨后端（`codex_app_server_backend.rs`）**：
   - 权限模式采用集中常量表映射，严格受控三档（无自由拼接 CLI 标志）：
     - `"read-only"` (`dangerous: false`) → `approvalPolicy: "on-request"`, `sandboxPolicy: ReadOnly`
     - `"workspace-write"` (`dangerous: false`, 默认) → `approvalPolicy: "on-request"`, `sandboxPolicy: WorkspaceWrite`
     - `"danger-full-access"` (`dangerous: true`) → `approvalPolicy: "never"`, `sandboxPolicy: DangerFullAccess`
   - 静态默认模型清单提供基线 `["gpt-5.4", "gpt-5.4-mini", "o4-mini"]`（默认 `"gpt-5.4"`）与 `supported_efforts: ["low", "medium", "high", "xhigh"]`；建连成功后非阻断调用 `conn.model_list`（以 `tokio::select!` 同时受 `runtime.shutdown_token.cancelled()` 与短超时 `2s.min(runtime.request_timeout)` 约束，停机取消立即关停连接并返回 `InternalUnavailable`，`-32601` 或非取消失败静默保留基线）刷新 `discovered_models` 缓存；`CodexModelEntry` 对 `model` / `id` 双向兼容并容错未知字段；`bump_harness_generation` 时清除缓存。
   - `CodexHarnessSessionHandle` 与 `CodexSessionPump` 共享 `Arc<Mutex<CodexSessionRuntimeConfig>>`。`set_session_config` 校验非空且权限模式命中上述白名单后原子写入共享配置；`CodexSessionPump::run_turn` 在发送 `TurnStartParams` 时填入最新 `model`、`approval_policy` 与 `sandbox_policy`。
4. **标准 ACP 轨后端（`acp_backend.rs`）**：
   - 维护 `discovered_caps: Arc<RwLock<HashMap<String, HarnessCapabilities>>>` 缓存（按 `harness_id` 隔离，`bump_harness_generation` 时淘汰）。未建连前对未知或无缓存 ACP 驱动返回诚实默认 `HarnessCapabilities { driver_track: DriverTrackWire::StandardAcp, ..Default::default() }`（`supports_effort: false`、`supported_efforts: []`、`models: []`、`permission_modes: []`）。
   - 在 `probe_single_acp_handshake`、`start_session` 与 `resume_session`（`drain_restore_updates` 保留并返回 `SessionResumed`）合并提取 `initialize` + 会话级 `modes` / `models`，写入 `discovered_caps[harness_id]` 并填入 `OpenedHarnessSession`；其中高危模式判定基于 `id` 小写含 `bypass`/`yolo`/`danger`/`full-access`/`full_access` 自动标记 `dangerous: true`，始终保持 `supports_effort: false` 与 `supported_efforts: []`；若对端未提供 `modes`（如 `pi`），`permission_modes` 为空数组且 `default_permission_mode` 为 `None`。
   - `AcpHarnessSessionHandle` 持有 `harness_id: String` 与 `circuit_breaker: Arc<HarnessCircuitBreaker>`，其 `set_session_config` 按需串行调用 `conn.session_set_mode` 与/或 `conn.session_set_model`，并通过 `AcpBackend::map_and_trip_driver_error` 统一映射错误与触发风控熔断（`-32601` 精确返回 `CapabilityUnsupported`）。

### 3. 控制面配置校验、状态维护与广播（`crates/control-plane`）

1. **独立校验模块（`domain/session_config.rs`）**：
   - 抽离 `validate_session_config_update(&SessionConfigUpdateParams, &HarnessCapabilities) -> Result<NormalizedSessionConfigPatch, ContractErrorCategory>`：
     - `session_id` 空白或 `model` 与 `permission_mode` 同为 `None` → `InvalidRequest`；
     - `model = Some(m)`：若 `m.trim().is_empty()` → `InvalidRequest`；若 `caps.models.is_empty()` → `CapabilityUnsupported`；若 `!caps.models.iter().any(|x| x == m.trim())` → `InvalidRequest`；
     - `permission_mode = Some(p)`：若 `p.trim().is_empty()` → `InvalidRequest`；若 `caps.permission_modes.is_empty()` → `CapabilityUnsupported`；若 `!caps.permission_modes.iter().any(|x| x.id == p.trim())` → `InvalidRequest`。
2. **`SessionHub` 跨卸载配置记忆表与 `SessionActor` 状态机不变量（`domain/session_hub.rs`）**：
   - `SessionLiveSummary` 改为 `Clone`，扩展 `model: Option<String>`、`permission_mode: Option<String>`、`capabilities: Option<HarnessCapabilities>`。
   - **区分展示用初始值与用户显式配置（防误发 `set_session_config`）**：在 `SessionConfigSnapshot` 与 `ActorContext` 中显式区分「展示用生效值（`display_model` / `display_permission_mode`，对应原 `current_*`）」与「用户显式配置覆盖值（`configured_model: Option<String>` / `configured_permission_mode: Option<String>`）」，后者仅在 `session_config_update` 成功或冷态校验通过时写入对应维度。
   - **跨空闲卸载/重启前配置保留（`SessionHub` 内存态配置表）**：为兼顾零 SQLite Schema 改动约束与空闲卸载（`TryIdleShutdown` / `unload_session`）后配置不丢失，`SessionHub` 额外维护 `session_configs: Arc<Mutex<HashMap<String, SessionConfigSnapshot>>>`（保存 `session_id` 的 `display_model`、`display_permission_mode`、`configured_model`、`configured_permission_mode` 与已发现 `capabilities`，全程不跨 `.await` 持锁）：
     - `ActorContext` 在配置更新或建连成功提交后同步刷新 `session_configs`；
     - `ensure_actor_for_record` 重建 `SessionActor` 时优先从 `session_configs` 恢复 `display_*`、`configured_*` 与 `capabilities`，并同步回填至新建 `SessionLiveSummary`；
     - 仅在 `delete_active_session`、`rollback_new_session` 与 `shutdown_all` 时移除 `session_configs` 对应条目，**空闲卸载（`TryIdleShutdown` / `unload_session`）及连接异常重试绝不清除**；
   - **`ensure_harness_ready()` 优先级、同步范围与失败原子清理不变量**：
     1. 建连或恢复返回 `opened` 后，若返回了 `new_native_id`，先执行 `bind_native_session_id`（含超时/JoinError/存储错误时均确定性调用 `let _ = opened.handle.shutdown().await;` 回收进程）；
     2. **仅对用户显式配置过的维度同步**：在将 `opened.handle` 赋给 `self.harness` 之前，仅当 `self.configured_model.is_some()` 或 `self.configured_permission_mode.is_some()` 时，才调用 `opened.handle.set_session_config(self.configured_model.as_deref(), self.configured_permission_mode.as_deref()).await`；**绝不对纯 `opened.initial_*` 回填值自动下发 `set_session_config`**，避免对只读返回初始值但返回 `-32601` 的 ACP 服务端误杀或波及单维度切换；若同步返回 `Err(err)`，立即调用 `let _ = opened.handle.shutdown().await;` 回收刚拉起的受管进程组并返回 `Err(err)`，不留存句柄且不脏写 `ActorContext` / `session_configs`；
     3. **后提交与不覆写已选配置**：仅在绑定与必要的 `set_session_config` 均成功后，再更新 `self.capabilities`（取 `opened.session_capabilities`）、以 `opened.initial_model` / `opened.initial_permission_mode` 仅在 `display_model` / `display_permission_mode` 为 `None` 时回填展示值（绝不覆写已选配置）、同步写入 `session_configs` 并挂入 `self.harness` / `self.harness_events`；
   - `SessionHub::update_session_config` 先校验 `session_id` 非空与非删除中；加载会话记录核验存在且 `archived == false`（否则返回 `InvalidRequest`）后入队 `ActorCommand::UpdateConfig` 交 `SessionActor` 串行执行：
     - 先做快速参数合法性检查（空白 ID/空载荷/空白字段值直接返 `InvalidRequest`，避免误拉起子进程）；
     - 若 `self.harness.is_none()` 且所需维度的 `self.capabilities` 仍为空列表（如尚未建连探测过的标准 ACP 驱动），先尝试刷新 `self.harness_port.capabilities(&self.harness_id)`；若仍为空且该驱动在标准 ACP 轨，再调用 `ensure_harness_ready().await?` 以建连获取真实会话级 `modes` / `models`（若已拥有非空枚举如 Codex 静态基线且传参越界，直接拦截而不拉起任何子进程！）；
     - 运行 `validate_session_config_update`；
     - 若 `self.harness` 在线：先调 `handle.set_session_config(patch.model.as_deref(), patch.permission_mode.as_deref()).await?`，**仅成功后**将非 `None` 维度分别写入 `configured_*` 与 `display_*` 并刷新 `session_configs`；若冷态且校验通过（如 Codex），直接记录非 `None` 维度至 `configured_*`、`display_*` 与 `session_configs`，待后续 `ensure_harness_ready()` 建连或空闲卸载重连时自动同步至底层连接；
     - 成功后调用 `touch_activity()` 与 `sync_live_state_and_bump_watch()` 触发 `WatchTopic::SessionsSummary` 广播。
3. **`ControlPlaneApp::session_config_update` 与 `SessionSummary` 聚合（`app/mod.rs`）**：
   - `session_config_update` 保持 `SessionWriteToken` 授权守卫（外层 `dispatch_session_write_command` 已校验）并调用 `session_hub.update_session_config(params)`，随后返回最新组装的 `SessionSummary`。
   - `load_session_summaries` 对每条会话优先合并 `live_summaries`、其次合并已卸载会话在 `session_hub.session_configs()` 中的内存配置快照（`capabilities`、`display_model`、`display_permission_mode`），当会话尚无运行态或快照覆盖值时再从 `capabilities.default_model` / `capabilities.default_permission_mode` 缺省回填（无默认能力声明的测试桩保持 `None`，完全向后兼容）。

## Risks / Trade-offs

- [部分标准 ACP 服务端在 `initialize` 阶段不返回 `modes`/`models`，仅在 `session/new` 返回，导致尚未创建过任何连接时 `capabilities` 为空] → 在 `SessionActor` 处理冷会话 `session_config_update` 时，仅当请求维度在当前已知 `capabilities` 中为空且驱动可能支持运行时发现时，按需触发一次 `ensure_harness_ready()` 建连探测；若探测后依然为空（如 Pi 无 `permissionModes`），精确返回 `CapabilityUnsupported`；而若维度已有非空静态枚举（如 Codex）且传值越界，直接在零进程开销下返回 `InvalidRequest`。
- [`OpenedHarnessSession` 增加公开字段需补齐现有单测与集成测试字面量] → 仅涉及 `crates/control-plane` 与 `crates/host` 内部测试构造点，补充 `Default` 或默认 `None` 字段即可一次性编译通过，不破坏任何外部公共协议契约。
- [Codex 原生轨 `set_session_config` 时同时传入 `model` 和 `permission_mode`，若 `ACP` 轨其中一项失败导致半更新] → 在 `AcpHarnessSessionHandle::set_session_config` 中，若用户同时传两项且 `session/set_mode` 与 `session/set_model` 存在不支持，返回明确错误后由 `SessionActor` 保持原运行态不更新（`SessionSummary` 不发生脏偏移）。
