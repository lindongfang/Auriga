# Design: 声明式 HarnessDescriptor 接线与运行干预清退 (HA-01)

## Context

动机与成功判据详见 `proposal.md`。目前 `crates/host/src/` 中的多驱动调度机制存在三处历史包袱：
1. `harness_adapter/mod.rs`、`harness_adapter/drivers/acp_backend.rs` 与 `harness_guardrails.rs` 中将 `ConcurrencyCoordinator`、`HarnessConcurrencyGate`、`HarnessCircuitBreaker`、`ExternalReadWarmer`（及单独的 `read_pool.rs`）深度编织在会话启停与只读路径上。
2. `AcpBackend` 内硬编码了 `if harness_id == "agy"`（传参 `["acp"]` 与绕过 `ExternalReadWarmer`）以及 `if harness_id != "codex"`（允许 legacy subagent），并强制实施子代理递归深度上限 `3` 与滑动窗口 `10s/16次` 限流。
3. 范围外尚有 `crates/host/src/bin/auri.rs`、`crates/contract`、`crates/control-plane` 与 Wave 2 范围的 `CodexAppServerBackend` 引用既有公共符号与兼容字段，必须在不动这些外部文件的前提下保证接口无缝对接与 100% 编译/测试通过。

## Goals / Non-Goals

**Goals:**
- 在 `crates/host/src/harness_adapter/descriptor.rs` 建立可复用、声明式的 `HarnessDescriptor` Trait 与 `NativeLifecycle` 枚举，封装默认轨道、原生生命周期、默认参数、`AURIGA_<UPPER>_ACP_CMD`/`ARGS` 推导、`custom_program -> AURIGA_*_CMD -> PATH` 统一解析及 Windows `.cmd`/`.bat` 防遮蔽与硬拦截。
- 移除 `ConcurrencyCoordinator`、`HarnessConcurrencyGate`、`bind_idle_session_evictor`、`HarnessCircuitBreaker` 锁死逻辑、`ExternalReadWarmer`（物理删除 `read_pool.rs`）与 `AcpBackend` 子代理深度/速率限流。
- 将 `HarnessRuntimeStore`（`harness-config.json`）简化为仅持久保存 `{ enabled, customProgram }` 并兼容反序列化历史配置文件。
- 对 `HostHarnessAdapter` 的外部只读列表与预览保留同工作区（先规范化路径）同键 `Singleflight` 并发去重，并在查询完成后由 `AcpBackend` 立即关闭连接回收子进程树。

**Non-Goals:**
- 本次（Wave 1）不修改 `crates/contract`、`crates/control-plane`、`crates/harness-driver` 与 `clients/*`；保留未拆除线上 DTO 的兼容性安全默认值，留待 Wave 3 `#343`（`CLN-01`）统一删字段。
- 本次不修改 `CodexAppServerBackend` 的 `CodexReadWarmer` 与单会话连接拓扑，仅作移除并发许可（`ConcurrencyPermit`、`active_permit`、`acquire_short_lived_permit`）引用的最小编译对齐，留待 Wave 2 `#342`（`HA-02`）迁移至 `SharedServer`。
- 本次不引入 `pi --mode rpc` 等新原生后端实现，仅让 `PiDescriptor` 100% 继承保守默认声明式接口。

## Decisions

### 1. `HarnessDescriptor` 与 `NativeLifecycle` 接口契约（`crates/host/src/harness_adapter/descriptor.rs`）

- **枚举 `NativeLifecycle`**：
  - `#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)] pub enum NativeLifecycle { #[default] SessionProcess, SharedServer }`
  - `SessionProcess` 为保守默认语义：控制面 1 个活跃会话独占 1 个工作区启动的独立受管进程组，闲置时按控制面策略自然卸载回收；`SharedServer` 预留给 Wave 2 `#342` 的工作区共享长驻服务（如 `CodexAppServerBackend`）。
- **Trait `HarnessDescriptor: Send + Sync`**：
  - 必需方法：`fn harness_id(&self) -> &str;`
  - 保守默认方法：`preferred_track() -> DriverTrack::StandardAcp`、`native_lifecycle() -> NativeLifecycle::SessionProcess`、`default_acp_args() -> Vec::new()`、`default_native_args() -> Vec::new()`、`acp_cmd_env_var() -> format!("AURIGA_{}_ACP_CMD", upper_id)`、`acp_args_env_var() -> format!("AURIGA_{}_ACP_ARGS", upper_id)`、`native_cmd_env_var() -> None`、`native_args_env_var() -> None`、`driver_track_env_var() -> None`、`allows_legacy_acp_subagents() -> true`。
  - 统一默认方法完成命令探测与解析：
    - `detect_binary_in_env(&self, login_env)`：若为包含路径分隔符/多段组件的路径直接校验文件合法性（Windows 下排除 `.cmd`/`.bat`）；若为裸命令名则从 `LoginEnvSnapshot` 获取 `PATH`，在 Windows 仅尝试 `[".exe", ".com", ""]` 并显式过滤 `.cmd`/`.bat`（避免 `PATH` 中靠前的 `.cmd` 遮蔽后续 `.exe`），在 Unix 校验常规文件及 `+x` 权限。
    - `resolve_acp_command` / `detect_acp_command` / `resolve_native_command` / `detect_native_command`：校验 `enabled`（禁用返回 `CapabilityUnsupported`）、显式 `custom_program`（最高优先级）与环境变量注册路径（经 `validate_configured_program_path` 拒绝控制字符及 Windows `.cmd`/`.bat` 返回 `InvalidRequest`），回落至 `LoginEnvSnapshot` `PATH` 探测。
- **内置实现与动态回退**：
  - `CodexDescriptor`：`preferred_track() -> DriverTrack::Native`、`native_lifecycle() -> NativeLifecycle::SharedServer`、`default_native_args() -> ["app-server", "--stdio"]`、`native_cmd_env_var() -> Some("AURIGA_CODEX_APP_SERVER_CMD")`、`native_args_env_var() -> Some("AURIGA_CODEX_APP_SERVER_ARGS")`、`driver_track_env_var() -> Some("AURIGA_CODEX_DRIVER")`、`allows_legacy_acp_subagents() -> false`。
  - `AgyDescriptor`：仅覆盖 `default_acp_args() -> ["acp"]`。
  - `PiDescriptor`：仅实现 `harness_id(&self) -> "pi"`，其余 100% 继承 `HarnessDescriptor` 默认实现。
  - `GenericAcpDescriptor(String)`：用于 `"mock"` 等动态测试或未知第三方驱动，供 `descriptor_for(harness_id: &str) -> Box<dyn HarnessDescriptor>` 返回；`builtin_descriptors()` 供 `HarnessRegistryConfig::from_lookup` 统一驱动。

### 2. 静态选路规则兼容策略（`HostHarnessAdapter::select_backend`）

- 维持 `ACP-038` 与 `ACP-042` 100% 一致：
  1. 若存在 `track_overrides` 或环境变量驱动提示（如 `AURIGA_CODEX_DRIVER`），按显式指定轨道选定；
  2. 在 `DriverTrack::Auto` 下，若 `explicit_native_backends` 含该 ID 且有原生后端，选 `Native`；
  3. 否则若存在已注册原生后端（如 `"codex"` 且 `descriptor.preferred_track() == DriverTrack::Native`）：
     - 若注册表有 `commands.get_native(id)` -> `Native`；
     - 否则若注册表有 `commands.get(id)` -> `StandardAcp`（保护显式用 `register("codex", mock_acp)` 的 `codex_acp_interop` 与 `ACP-038`）；
     - 否则根据 `descriptor.detect_native_command(commands, &env_snap)` 在 `PATH` 命中真实二进制 -> `Native`，未命中则对 `Auto` 回落到 `StandardAcp`（注意冷态 `inspect_capabilities("codex")` 若无显式 ACP 命令但配置或偏好 `Native` 时保持既有矩阵返回：仅当未发现原生命令且也无 ACP 命令时再参考原有分支，确保 `ACP-042` 冷态基线不变——实际上现有 `mod.rs` L1141–L1215 中 `select_backend` 对 `Auto` 在未命中 `resolve_codex_native_command` 时返回 `AcpBackend`；核查发现现有 `ACP-042` 检查的是 `CodexAppServerBackend` 在 `PATH` 命中或注册原生后，而冷态直接返回 `StandardAcp` 或有 `native` 则优先，按现有 `select_backend` 的 exact 条件委托 `descriptor.detect_native_command` 即可实现零行为漂移！）。

### 3. `HarnessRuntimeStore` 瘦身与兼容 JSON 契约

- 新数据结构：
  ```rust
  #[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
  #[serde(rename_all = "camelCase")]
  pub struct HarnessPersistedEntry {
      #[serde(default = "default_true")]
      pub enabled: bool,
      #[serde(default, skip_serializing_if = "Option::is_none")]
      pub custom_program: Option<String>,
  }
  #[derive(Clone, Debug, Serialize, Deserialize)]
  #[serde(rename_all = "camelCase")]
  struct PersistedHarnessConfigFile {
      #[serde(default = "default_config_version")]
      version: u32,
      #[serde(default)]
      entries: BTreeMap<String, HarnessPersistedEntry>,
  }
  ```
- 由于未使用 `deny_unknown_fields`，加载旧版含 `globalMaxConcurrentProcesses`、`maxConcurrentProcesses`、`explicitLimits` 的 `harness-config.json` 时会无报错平滑反序列化出 `{ enabled, customProgram }`，而在下一次原子写入（`update`）后自然清理为干净的 `{ version, entries }` JSON。

### 4. 废弃线上契约字段默认值回填矩阵（留待 Wave 3 `#343` 删除）

| 端口 / DTO 字段 | 本次实现返回值 / 行为 |
| --- | --- |
| `HarnessPort::circuit_open_error` | 恒返回 `None` |
| `HarnessPort::host_concurrency_status` | 恒返回 `(8, 0)`（即 `(DEFAULT_GLOBAL_MAX_CONCURRENT_PROCESSES, 0)`） |
| `HarnessPort::update_host_concurrency` | 校验 `1..=16`（越界返回 `InvalidRequest`），合法返回 `{ global_max_concurrent_processes: requested, active_root_processes: 0 }`（不写盘、不限流） |
| `HarnessPort::reset_harness_circuit` | 校验 `harness_id.trim()` 非空（空串返回 `InvalidRequest`），直接返回当前 `HarnessRuntimeConfigItem`（`circuit_state: Closed`） |
| `HarnessPort::notify_idle_session_reclaimable` | 空操作（no-op） |
| `HarnessRuntimeConfigItem` & `HarnessDoctorEntry` | `max_concurrent_processes: 8`、`min_concurrent_processes: 1`、`max_concurrent_processes_limit: 16`、`active_processes: 0`、`circuit_state: Closed`、`circuit_reason: None`、`circuit_opened_at_ms: None`、`circuit_detail: None`、`deployment_advisory: LocalSingleTenant` |
| `guardrail_notice_for` | 返回基于 `DriverTrack` / 描述符的无 Shell 受管运行安全说明，不含封号/熔断/并发上限说教 |

### 5. `AcpBackend` 即用即关、单次风控映射与门面 `Singleflight` 路径规范化

- `AcpBackend::list_external_sessions` 与 `AcpBackend::preview_external_session` 对所有标准 ACP Harness 一律直连启动子进程、执行单次 `session/list` 或 `run_preview_load_loop`（内置 `PreviewScopeTracker` 跨会话隔离、`drain_update_rx` 并发排空与 `ExternalPreviewBudget` 截断），完成后无论成功或失败均立刻调用 `close_connection(&conn).await` 优雅关闭并整树回收子进程，不再组合 `ExternalReadWarmer`；物理删除 `read_pool.rs`。
- 门面 `HostHarnessAdapter` 在 `list_external_sessions` 与 `preview_external_session` 进入 `SingleflightGroup` 前，先以 `canonicalize_workspace_path(Path::new(&spec.workspace_path))`（失败则回退 `spec.workspace_path.trim()`）计算 `workspace_key` 组装去重键，确保同一物理工作区的等效路径写法并发调用同样合并为 1 次底层拉起；在入口检查 `enabled == false` 时直接返回 `CapabilityUnsupported`，不再做任何并发门控或熔断检查。
- `map_acp_driver_error` 在遇到 `AcpDriverError::risk_signal()` 时，通过 `map_risk_signal_to_category` 返回 `HarnessAuthRequired` / `HarnessTosRestricted` / `HarnessQuotaExhausted`（不写状态表、不阻断后续调用）；正常日志与错误文本脱敏不变。
- `NativeSessionRoute` 移除 `depth` 校验与 `delegation_timestamps` 滑动窗口速率限制，仅保留 `accepts_delegation` 合法父子拓扑检验与 `published` 发布屏障，确保深度 `> 3` 与突发 `> 16` 的合法子代理事件及审批 100% 透传。

### 6. 向后兼容外部调用点保护（保证范围外文件零改动）

- `harness_guardrails::filter_detected_binary_path` 保持公开（`crates/host/src/bin/auri.rs` 直接调用）。
- `harness_adapter::{DEFAULT_EXTERNAL_READ_WARMER_TTL, HostHarnessAdapter::with_external_read_warmer_ttl, external_read_warmer_ttl, cancel_read_warmer_now}` 与 `HeadlessHostConfig.external_read_warmer_ttl` 保持公开（服务未改造的 `codex_app_server_interop.rs`、`git_worktree_isolation.rs` 与 `CodexReadWarmer`）。
- `CodexAppServerBackend` 仅移除 `ConcurrencyPermit`、`active_permit`、`acquire_short_lived_permit`、`manages_read_warmer_permit`、`evict_one_idle_read_cache`，保留 `CodexReadWarmer` 与 `resolve_codex_native_command` 公开签名（内部委托 `CodexDescriptor`）。

## Risks / Trade-offs

- **风险 1：`CodexReadWarmer` 与 `AcpBackend` 的 TTL 设置路径混用造成回归** → 缓解措施：`HostHarnessAdapter::with_external_read_warmer_ttl` 将 TTL 转发给 `CodexAppServerBackend` 并记录为返回值，`AcpBackend` 则忽略常驻 TTL 坚持单次即用即关，既不破坏 `codex_app_server_interop.rs` 与 `git_worktree_isolation.rs` 对 `CodexReadWarmer` 的实测，又确保标准 ACP 外部查询零后台驻留。
- **风险 2：移除 `HarnessConcurrencyGate` 后高并发测试产生瞬时大量 Mock 子进程导致收尾清理延迟或残留** → 缓解措施：依赖现有 `ManagedProcessRegistry` 进程组强杀回收与 `HeadlessHost::shutdown()` Step 3 确定性停机路径，并在 `agy_acp_guardrails.rs`、`i01_workbench_full_stack_e2e.rs` 与 `m2_lifecycle_external_backup.rs` 中全部追加 OS 进程表 PID 归零校验。
- **风险 3：Windows `PATH` 下存在前置 `.cmd` 包装脚本（如 npm 全局 shim）时误报找不到同路径/后序 `.exe`** → 缓解措施：`HarnessDescriptor::detect_binary_in_env` 在 Windows 下仅检索 `[".exe", ".com", ""]` 后缀并显式过滤 `.cmd`/`.bat`，且在单元测试与集成测试直接构造前置 `.cmd` 遮蔽案例验证跳过并准确找到 `.exe`。

## Migration Plan

- 本地已有 `data_dir/harness-config.json` 的用户节点无需手工迁移：启动加载时自动忽略历史并发字段（`globalMaxConcurrentProcesses`、`maxConcurrentProcesses`、`explicitLimits`），仅保留 `enabled` 与 `customProgram`；下次执行配置变更时原子写回瘦身后格式。
- 若本分支需要回退，直接回退相关 commit 即可（无数据库 Schema 变更或不可逆落盘格式破坏）。
