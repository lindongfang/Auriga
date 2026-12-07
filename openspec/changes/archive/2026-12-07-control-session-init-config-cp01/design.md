# Design

## Context

动机与验收范围见 [proposal.md](proposal.md)。当前基线（`origin/main` `9c13641a`）中：

1. `auriga-contract` 已在 `C-01` 完成 `SessionCreateParams.{model, permission_mode}` 协议字段冻结与脱敏 `Debug`，`B-03` 已落地 `domain::session_config`、`SessionHub.session_configs` 与 `session_config_update` 运行期动态切换；但 `ControlPlaneApp::session_create` 入口（`crates/control-plane/src/app/mod.rs`）仍保留 `if params.model.is_some() || params.permission_mode.is_some() { return Err(ContractErrorCategory::CapabilityUnsupported); }` 的临时占位守卫。
2. `AcpBackend` 在尚未建立过任何 ACP 连接前对 `capabilities(&harness_id)` 返回 `HarnessCapabilities { driver_track: DriverTrackWire::StandardAcp, models: [], permission_modes: [], default_model: None, default_permission_mode: None, .. }`；一旦完成过握手发现（如 `pi` 上报非空 `models` 但 `permission_modes` 为空，或 `agy` 同时上报 `models` 与 `permission_modes`），`capabilities(&harness_id)` 即返回缓存的真实枚举；`Native` 轨道（如 `codex`）在冷态即返回完整静态 `models` 与 `permission_modes`；测试默认窄端口 `HarnessPort::capabilities` 默认返回 `HarnessCapabilities::default()`（`driver_track: DriverTrackWire::Unknown` 且空枚举）。
3. `DEFAULT_IDLE_RECLAIM_SECONDS` 当前为 `3600`（60 分钟），对于采用 `SessionProcess` 生命周期的标准 ACP 进程偏长；而 `ActorContext::is_idle_for_reclaim()` 已聚合检查 `active_run_id.is_none() && pending_approvals.is_empty() && elicitations.is_empty() && queued_prompts.is_empty()`。

## Goals / Non-Goals

**Goals:**
- 在不改变 `ports/harness.rs` 公开 trait 签名、不修改 `auriga-contract` / `clients/*` / SQLite Schema、不在创建期拉起子进程的前提下，打通 `session_create` 初始 `model` 与 `permission_mode` 从前置校验、冷态回显到首轮唤醒同步的全链路闭环。
- 精确区分“已知候选枚举”、“明确不支持空维度”与“尚未握手探测能力的 `StandardAcp` 驱动”，确保首次唤醒复核或 `set_session_config` 失败时原子 `shutdown` 底层句柄且零持久化脏副作用。
- 将默认人工交互空闲静默卸载阈值收敛至 `600` 秒（10 分钟），保持四类活跃/待决屏障保护完好，并同步对齐经用户确认的回归测试断言与运维基线表。

**Non-Goals:**
- 不在 `control.db` `sessions` 表新增列持久化 `model` / `permission_mode`（严格维持零 SQLite Schema 变更红线，配置存储沿用 `SessionHub.session_configs` 内存快照与底层驱动原生会话状态）。
- 不修改 `crates/host` 生产代码、`crates/harness-driver` 或 `clients/*` 工作台 UI。
- 不在本单移除 `session_prewarm`、并发池或风控熔断残余接口（由 Wave 3 #343 `CLN-01` 统一清退）。

## Decisions

### 1. 创建期零子进程三态能力前置校验（`domain/session_config.rs`）

新增面向 `session_create` 的纯函数校验入口 `validate_initial_session_config(model: Option<&str>, permission_mode: Option<&str>, caps: &HarnessCapabilities) -> Result<NormalizedSessionConfigPatch, ContractErrorCategory>`：

- **两字段均为 `None`**：直接返回空的 `NormalizedSessionConfigPatch { model: None, permission_mode: None }`，不做能力枚举拦截，保持全部既有缺省创建调用 100% 兼容。
- **任一字段为 `Some(raw)`**：
  1. **语法归一化前置**：`raw.trim()` 为空串时直接返回 `Err(ContractErrorCategory::InvalidRequest)`（高于能力不支持判断，防止空白脏输入被掩盖）；非空时保留 `trimmed.to_owned()`。
  2. **判定是否为“尚未探测过能力的 `StandardAcp` 驱动”**：
     ```rust
     pub fn is_unprobed_standard_acp(caps: &HarnessCapabilities) -> bool {
         caps.driver_track == DriverTrackWire::StandardAcp
             && caps.models.is_empty()
             && caps.permission_modes.is_empty()
             && caps.default_model.is_none()
             && caps.default_permission_mode.is_none()
     }
     ```
     - **取舍理由**：
       - 对 `DriverTrackWire::Native`（如 `codex`）及默认窄端口 `DriverTrackWire::Unknown` / `Auto`：`is_unprobed_standard_acp` 为 `false`。若某维度为空则明确返回 `CapabilityUnsupported`，非空则校验候选集合（越界返回 `InvalidRequest`）。
       - 对已完成过握手发现的 `StandardAcp` 驱动（如 `pi` 拥有非空 `models` 但 `permission_modes` 为空）：`is_unprobed_standard_acp` 亦为 `false`。向已发现能力的 `pi` 传越界 `model` 立即在零子进程下返回 `InvalidRequest`，传 `permission_mode: Some(...)` 立即在零子进程下返回 `CapabilityUnsupported`。
       - 仅当 `driver_track == StandardAcp` 且所有模型/权限字段全空（尚未发生过任何 ACP 握手探测）时，在零子进程约束下放行语法合法的归一化值写入会话初始配置，留待首次 `ensure_harness_ready()` 建连握手后对照实际发现的 `session_capabilities` 强制复核。
- **备选方案对比**：曾评估在 `session_create` 遇到未探测 `StandardAcp` 时同步拉起短连接探测能力，但违背 Issue #341 明确规定的“创建期零子进程前置校验（全程零子进程拉起）”硬性要求，故淘汰。

### 2. 创建编排顺序与冷态即时回显（`app/mod.rs`、`domain/session_hub.rs`）

- 保留 `SessionHub::create_session` 与既有 `create_session_with_worktree` 向后兼容委托，新增带初始配置参数的 `SessionHub::create_session_with_options(...)`，由 `ControlPlaneApp::session_create` 直接调用。
- **前置无副作用顺序**：在 `create_session_with_options` 中，仅调用一次 `let capabilities = self.harness_port.capabilities(&harness_id).await;` 并复用于前置校验、`SessionConfigSnapshot` 与返回值 `SessionCreatedResult.capabilities`；当 `model.is_some() || permission_mode.is_some()` 时，在调用 `worktree_port.prepare_worktree` 与 `control_store.create_session` **之前**完成语法与能力校验。一旦返回 `InvalidRequest` 或 `CapabilityUnsupported`，直接中止返回，确保**零磁盘 Worktree 创建、零 `control.db` 写入、零子进程拉起**。
- **冷态快照预注入**：在 `control_store.create_session` 落库成功后、调用 `ensure_actor_for_record` 之前，若 `patch.model.is_some() || patch.permission_mode.is_some()`，立即向 `SessionHub.session_configs` 写入 `SessionConfigSnapshot`：
  - `configured_model = patch.model.clone()`、`display_model = patch.model`；
  - `configured_permission_mode = patch.permission_mode.clone()`、`display_permission_mode = patch.permission_mode`；
  - `capabilities = Some(capabilities.clone())`；
  - 未显式指定的维度保持 `None`，使 `build_session_summary` 对未传维度继续自然回退至 `capabilities.default_model` / `default_permission_mode`，且在首次唤醒时允许 `opened.initial_*` 回填未显式指定的展示值而不覆写用户显式指定的维度。
- 紧接着 `ensure_actor_for_record` 读取 `self.session_configs` 自动填充 `ActorContext` 与 `live_summaries`，并发出 `watch_tx` 修订通知；若后续 `subscribe` 异常触发 `rollback_new_session`，既有的 `delete_active_session` 会自动从 `session_configs` 移除该键，无泄漏风险。

### 3. 首次唤醒能力复核、副作用后置与防死锁覆盖（`domain/session_hub.rs`）

在 `ActorContext::ensure_harness_ready`（及 `handle_update_config` 联动）中建立严格原子边界：

1. **先复核与下发配置，再提交 `bind_native_session_id` 持久副作用**：
   - 将配置复核与 `opened.handle.set_session_config` 前置于 `store.bind_native_session_id` 之前（遵循 `docs/governance/pitfalls.md` 持久副作用后置原则）：
     1. `start_session` / `resume_session` 返回 `opened`；
     2. 解析握手后有效能力 `effective_caps`：优先取 `opened.session_capabilities.clone()`；若为 `None` 且当前 `is_unprobed_standard_acp(&self.capabilities)`，调用一次 `self.harness_port.capabilities(&self.harness_id).await` 刷新，仍无则回退 `&self.capabilities`；
     3. 若待生效的 `target_model.is_some() || target_permission_mode.is_some()`：
        - 当会话处于未探测 `StandardAcp` 待复核状态（或 `opened.session_capabilities.is_some()` 上报了握手真实能力）时，调用 `validate_configured_against_capabilities(target_model, target_permission_mode, &effective_caps)` 复核：空维度返回 `CapabilityUnsupported`，越界返回 `InvalidRequest`；复核失败时立即 `let _ = opened.handle.shutdown().await; return Err(err);`；
        - 复核通过后调用 `opened.handle.set_session_config(target_model, target_permission_mode).await`；失败时同样立即 `let _ = opened.handle.shutdown().await; return Err(err);`；
     4. 配置复核与下发全部成功后，再执行 `store.bind_native_session_id`（若写库失败，同样 `let _ = opened.handle.shutdown().await;` 并返回存储错误）；
     5. 最后提交内存状态更新（`self.native_session_id`、`self.capabilities`、`display_*`、`self.harness`、`self.harness_events`），并在 `emit_watch_snapshot == true` 时调用 `persist_session_config_snapshot()`、`sync_live_state_and_bump_watch()` 与 `sync_warm_state()`。
2. **修复覆盖无死锁与单次下发（`handle_update_config` 协同）**：
   - 若用户对未探测 `StandardAcp` 创建了带越界初始 `model` 的冷会话，首轮唤醒报错回收后，用户调用 `session_config_update` 传入合法新值修复时：在 `handle_update_config` 按需建连探测能力路径中，以“本次 `syntax` 待覆盖后的目标配置组合”调用 `ensure_harness_ready_with_target_config(eff_model, eff_mode, /* emit_watch_snapshot */ false)`（避免先向 `SessionsSummary` 发出仍带旧越界 `display_*` 的中间修订脉冲）；
   - 建连成功并已将合并配置下发至驱动后，直接使用新 `self.capabilities` 校验 `params`，跳过重复的 `handle.set_session_config` 调用，随后原子提交更新后的 `self.configured_*` / `self.display_*` 并由 `handle_update_config` 统一调用 `persist_session_config_snapshot()` 与 `sync_live_state_and_bump_watch()`；若中间校验失败则仅在首次成功下发前阻断（无脏写）。

### 4. 自然空闲静默卸载阈值收敛至 `600s`（`domain/session_hub.rs`）

- 将常量 `DEFAULT_IDLE_RECLAIM_SECONDS` 由 `60 * 60`（`3600`）修改为 `10 * 60`（`600`），更新文档注释。
- `DEFAULT_PREWARM_IDLE_RECLAIM_SECONDS` 保持 `180` 秒（`180 < 600`，`effective_prewarm_idle_timeout` 在禁用空预热短 TTL 时自动回退至新的 `600s` 标准阈值）。
- 保持 `ActorContext::is_idle_for_reclaim()` 与 `can_idle_shutdown_now()` 严格检查 `active_run_id.is_none() && pending_approvals.is_empty() && elicitations.is_empty() && queued_prompts.is_empty()`，补充单测显式验证未决 `elicitation` 阻塞空闲卸载并在回答/取消完成且满空闲阈值后正常卸载。

## Risks / Trade-offs

- **[风险] 未探测 `StandardAcp` 会话在首次唤醒校验失败时遗留孤儿进程或脏 `native_session_id`** → 将能力复核与 `set_session_config` 前置于 `bind_native_session_id` 与 `mark_session_active` 之前，任一失败分支均显式 `await` `opened.handle.shutdown()`，并在单测中直接断言 `shutdown_calls == 1`、`store.get_session().native_session_id.is_none()` 与 `!snapshot.is_dirty()`。
- **[风险] 默认阈值从 `3600s` 改为 `600s` 导致既有硬编码断言失败** → 经用户明确确认，仅精准更新 `crates/control-plane/src/tests.rs:346`、`crates/control-plane/src/m2_tests.rs`、`crates/host/tests/m2_lifecycle_external_backup.rs:320` 与 `docs/architecture/operations.md:61` 的默认值断言/表格项，不触碰任何同波次并发工作包文件。
- **[权衡] 创建期初始配置保存在 `SessionHub.session_configs` 内存表而非新增 SQLite 列** → 严格遵守 Issue #341“零 SQLite Schema 变更”边界红线；单次宿主生命周期内跨空闲卸载 `100%` 保持，唤醒建连后已同步至原生会话运行态。
