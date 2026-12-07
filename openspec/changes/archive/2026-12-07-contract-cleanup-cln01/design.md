# Design: 物理清退已下线并发池/熔断/预热协议契约并沉淀双轨接入规范（CLN-01）

## Context

动机、成功判据与涉及能力范围见 [proposal.md](proposal.md)。当前基线（`origin/main` `8ca34fd5`）已完成 Wave 1 与 Wave 2 全部前置单（`#338`、`#339`、`#340`、`#341`、`#342`）：

1. 工作台设置中心与输入坞已解除对 `host_concurrency_update`、`harness_circuit_reset` 与 `session_prewarm` 的运行时依赖；宿主侧已落地声明式 `HarnessDescriptor` 与 Codex `SharedServer` 单进程多项目共享守护，并清退了并发信号量、`read_pool.rs` 与二态熔断锁死。
2. 但 `crates/contract`、`schemas/protocol/v1/`、`@auriga/contract-client`、`crates/control-plane`、`crates/host`（含 `probe_harness.rs`、`harness_guardrails.rs`、`bin/auri.rs`、`runtime.rs`）及工作台 `mock-transport.ts`、`SettingsCenterPreview.tsx`、`ComposerPreview.tsx` 仍保留了向后兼容占位结构体、枚举、死分支与读池空签名。
3. 工作台设置中心「会话与权限」标签页维护了 `defaultPermission: DefaultPermissionPreset`（`"plan" | "supervised" | "accept_edits" | "bypass_permissions"`），但 `NewSessionModal.tsx` 与 `DesktopWorkbenchApp.tsx` 在调用 `session_create` 时尚未传出 `model` 与 `permissionMode`。

## Goals / Non-Goals

**Goals:**
- 在不破坏 7-Crate 单向依赖拓扑与 `control-plane` 四层单向分层的前提下，彻底物理清退共享协议契约、控制面、宿主适配器、探针与前端 Mock 中的废弃指令、字段、枚举与死代码，产出零漂移 `contract.ts` 与 `auriga-protocol.v1.schema.json`。
- 保留对存量 `<data_dir>/harness-config.json` 中历史并发字段的宽容反序列化读取（并在下次写入时自动瘦身），确保升级零阻断；保留 `LoginEnvProvider::spawn_prewarm` 后台环境快照预热（非会话预热）。
- 打通工作台 `NewSessionModal` 与默认策略到 `session_create.{model, permissionMode}` 的能力驱动透传，绝不硬编码 CLI 标志，也不向无 `permissionModes` 的驱动发送非法值。
- 在 `docs/architecture/decisions.md` 登记 `ADR-0026` 确立「纯粹对接、零干预原生运行」及「`HarnessDescriptor` + `SharedServer` / `SessionProcess` 双生命周期轨道」标准接入模板，并同步更新架构文档与 `README.md`。

**Non-Goals:**
- 不引入任何新的下行协议（如 `pi --mode rpc` 实现留待后续独立变更，本单只沉淀接入蓝图 `ADR-0026`）。
- 不修改 `control.db` 或 `transcript.db` SQLite Schema 版本。
- 不修改历史归档文件 `openspec/changes/archive/` 或历史原型文件 `docs/prototypes/auriga_agent.html`。
- 不改变 `NewSessionModal` 默认 `useWorktree: false` 初始开关状态，避免破坏既有侧栏/工作台交互语义。

## Decisions

### 1. 共享协议契约物理净身清单（`crates/contract`、`@auriga/contract-client`、JSON Schema）

根据 ADR-0007“首个正式版本发布前允许清理协议，发布后只做加法”的原则，冻结如下精确清理范围：

- **物理移除 `CommandPayload` / `CommandResponse` 变体（共 3 组，判别联合从 `44` 变体收敛为 `41` 变体）**：
  - `SessionPrewarm(SessionPrewarmParams)` / `SessionPrewarm(SessionPrewarmResult)`（`action: "session_prewarm"`）
  - `HostConcurrencyUpdate(HostConcurrencyUpdateParams)` / `HostConcurrencyUpdate(HostConcurrencyUpdatedResult)`（`action: "host_concurrency_update"`）
  - `HarnessCircuitReset(HarnessCircuitResetParams)` / `HarnessCircuitReset(HarnessRuntimeConfigItem)`（`action: "harness_circuit_reset"`）
- **物理移除常量与类型定义**：
  - 常量：`DEFAULT_GLOBAL_MAX_CONCURRENT_PROCESSES`、`MIN_GLOBAL_MAX_CONCURRENT_PROCESSES`、`MAX_GLOBAL_MAX_CONCURRENT_PROCESSES` 及私有默认函数 `default_global_max_concurrent_processes`（同步移除 `ts-rs` 手工导出）。
  - 枚举：`HarnessCircuitStateWire`、`HarnessCircuitReasonWire`、`HarnessDeploymentAdvisoryWire`。
  - 错误分类变体：`ContractErrorCategory::HarnessCircuitOpen`（仅保留真实上游分类 `HarnessAuthRequired`、`HarnessTosRestricted`、`HarnessQuotaExhausted`）。
  - 请求/响应结构体：`SessionPrewarmParams`、`SessionPrewarmResult`、`HostConcurrencyUpdateParams`、`HostConcurrencyUpdatedResult`、`HarnessCircuitResetParams`。
- **精简后的结构体字段契约（`#[serde(rename_all = "camelCase")]`）**：
  - `HarnessConfigUpdateParams`：`{ harness_id: String, enabled: bool, custom_program: Option<String> }`
  - `HarnessConfigListResult`：`{ harnesses: Vec<HarnessRuntimeConfigItem> }`
  - `HarnessRuntimeConfigItem`：`{ harness_id: String, enabled: bool, custom_program: Option<String>, detected_program: Option<String>, capabilities: HarnessCapabilities }`
  - `HarnessDoctorEntry`：`{ harness_id: String, enabled: bool, binary_found: bool, binary_path: Option<String>, acp_probe_ok: Option<bool>, version_summary: Option<String>, capabilities: HarnessCapabilities }`
- **备选方案对比**：曾考虑保留 `HarnessDoctorEntry.guardrail_notice` 静态说明字符串，但 Issue #343 明确要求精简至真实接线与能力字段，且无前端或控制面逻辑依赖该自由文案字段，故统一清退，由前端和 `auri doctor` 按 `harnessId`/`enabled`/`binaryFound`/`capabilities` 直接呈现。

### 2. 控制面与宿主运行时清理及旧配置向后容忍

- **`crates/control-plane`**：
  - `ports/harness.rs`：删除 `circuit_open_error`、`host_concurrency_status`、`update_host_concurrency`、`reset_harness_circuit`、`notify_idle_session_reclaimable`、`evict_read_warmers_for_workspace`。
  - `app/mod.rs`：删除 `session_prewarm`、`host_concurrency_update`、`harness_circuit_reset`、`evict_one_idle_warm_session`、全部 `circuit_open_error` 拦截、`ContractErrorCategory::HarnessCircuitOpen` 映射分支、`evict_read_warmers_for_workspace` 调用与 `prewarm_idle_reclaim_override`；`harness_config_list` 直接构造 `HarnessConfigListResult { harnesses }`。
  - `domain/ops.rs`：移除 `SessionPrewarm`、`HostConcurrencyUpdate`、`HarnessCircuitReset` 的 `CommandDurability` 映射与幂等摘要分支。
  - `domain/session_hub.rs`：物理移除 `ActorCommand::{Prewarm, TryEvictIdleHarness}`、`ActorWarmupPhase`、`WarmSessionEntry`、`warm_states`、`prewarm_session`、`evict_one_idle_warm_session`、`handle_prewarm`、`handle_evict_idle_harness`、`prewarm_actor_closed_retries`、`DEFAULT_PREWARM_IDLE_RECLAIM_SECONDS`、`SessionResourcePolicy.prewarm_idle_reclaim_seconds`、`effective_prewarm_idle_timeout` 与 `prewarm_idle_reclaim_override`；所有空闲会话统一遵循 `idle_reclaim_seconds`（默认 `600s`）。
- **`crates/host`**：
  - `src/harness_guardrails.rs`：移除 `validate_global_concurrency_limit`、`guardrail_notice_for` 与 `build_runtime_config_item` 中的并发/熔断/建议字段。`PersistedHarnessConfigFile` 与 `HarnessPersistedEntry` 保持不加 `deny_unknown_fields`，加载历史 `harness-config.json` 时静默忽略旧版 `maxConcurrentProcesses` / `globalMaxConcurrentProcesses` 字段，并在下次 `update` 写盘时自然重写为纯净的 `{ enabled, customProgram }`。
  - `src/harness_adapter/{mod.rs, spi.rs, drivers/acp_backend.rs, drivers/codex_app_server_backend.rs, descriptor.rs}`：移除 `DEFAULT_EXTERNAL_READ_WARMER_TTL`、`DEFAULT_CODEX_READ_WARMER_TTL`、`external_read_warmer_ttl`、`with_external_read_warmer_ttl`、`cancel_read_warmer_now`、`evict_read_cache`、`evict_read_cache_for_workspace` 与已删除 `HarnessPort` 方法的实现。注：Worktree 清理前对 Codex 共享守护的进程句柄释放在 `HA-02` 中已通过 `SessionActor` 停用触发 `thread/unsubscribe` 完成（无独立 `CodexReadWarmer` 进程），Standard ACP 只读查询在 `HA-01` 已改回即用即关，因此移除空 `evict_read_warmers_for_workspace` 不会遗留 Worktree 占用句柄。
  - `src/runtime.rs`：移除 `HostConfig.prewarm_idle_reclaim_override` 与 `HostConfig.external_read_warmer_ttl` 及停机中的 `cancel_read_warmer_now()`。保留 `LoginEnvProvider::spawn_prewarm`（用于后台非阻塞采样本机 `PATH`）。
  - `src/probe_harness.rs` 与 `src/bin/auri.rs`：同步移除 `codex_max_concurrent`、`reset_harness_circuit` 及 `auri doctor` 中对已删字段的分支与格式化打印。

### 3. 桌面工作台 `NewSessionModal` 与 `session_create.{model, permissionMode}` 能力驱动对接

- **语义默认映射纯函数 `resolveInitialPermissionModeForHarness(defaultPreset: DefaultPermissionPreset, capabilities?: HarnessCapabilities | null): string | null`**（定义于 `src/workbench/settings/settings-helpers.ts` 并导出复用）：
  1. 若 `!capabilities || capabilities.permissionModes.length === 0`，返回 `null`（例如 `pi` 或尚未获取能力的节点），确保绝不向不支持权限模式的驱动提交非空 `permissionMode`。
  2. 否则仅从 `capabilities.permissionModes` 候选集中选择，确保非 `bypass_permissions` 预设绝不回退或误选 `dangerous === true` 高危项：
     - 预先过滤非危险集合 `nonDangerous = capabilities.permissionModes.filter(m => !m.dangerous)` 与非危险默认项 `safeDefault = nonDangerous.find(m => m.id === capabilities.defaultPermissionMode)?.id ?? null`；
     - `bypass_permissions` → 优先选第一个 `m.dangerous === true`；无则回退 `capabilities.defaultPermissionMode ?? capabilities.permissionModes[0]?.id ?? null`；
     - `plan` → 优先从 `nonDangerous` 选 `id` 含 `read-only` 或 `plan`（不区分大小写）；无则回退 `safeDefault ?? nonDangerous[0]?.id ?? null`；
     - `accept_edits` → 优先从 `nonDangerous` 选 `id` 含 `auto-edit`、`accept` 或 `workspace-write`；无则回退 `safeDefault ?? nonDangerous[0]?.id ?? null`；
     - `supervised` → 优先从 `nonDangerous` 选 `id` 含 `ask`、`supervised`、`default` 或 `workspace-write`；无则回退 `safeDefault ?? nonDangerous[0]?.id ?? null`。
- **弹窗组件与装配（`NewSessionModal.tsx`、`DesktopWorkbenchApp.tsx`）**：
  - `NewSessionSubmitParams` 可选扩展 `readonly model?: string | null` 与 `readonly permissionMode?: string | null`；`NewSessionModalProps` 可选扩展 `readonly harnessCapabilitiesById?: Readonly<Record<string, HarnessCapabilities>>` 与 `readonly defaultPermission?: DefaultPermissionPreset`（可选属性保证 `SidebarPreviewApp.tsx` 等现有调用零破坏）。
  - 弹窗内部以当前选中 `selectedNodeId` 的 `harnessCapabilitiesById`（本机由 `harnessConfigs()` 构建，远程或兜底由该节点已登记会话的 `capabilities` 聚合）驱动展示受控 `@kobalte/core/select`：
    - 当 `caps.models.length > 0` 时展示「初始模型」选择器（默认 `caps.defaultModel ?? caps.models[0]`）；
    - 当 `caps.permissionModes.length > 0` 时展示「初始权限模式」选择器（默认 `resolveInitialPermissionModeForHarness(props.defaultPermission ?? "supervised", caps)`）；
    - 某维度为空时隐藏该选择器并提交 `null`；切换 `selectedNodeId` 或 `harnessId` 时实时重算默认选中项。
  - 保持 `useWorktree` 弹窗默认打开态为 `false`（严格兼容现有 E2E 交互）。
  - `DesktopWorkbenchApp.tsx` `handleNewSessionSubmit` 将 `{ model, permissionMode }` 透传至 `session_create` 指令载荷（`model` 缺失或空时传 `null`，`permissionMode` 缺失时回退按 `resolveInitialPermissionModeForHarness` 计算结果或 `null`）。
- **前端模拟桩与预览同步清理**：
  - `mock-transport.ts` 彻底移除 `session_prewarm`、`host_concurrency_update`、`harness_circuit_reset`、`globalMaxConcurrentProcesses`、`setHarnessCircuitOpen`、`toAdvisory`、预热延迟/失败模拟与熔断状态字段。
  - `SettingsCenterPreview.tsx` 移除 `handleInjectCircuitOpen` 与 `preview-inject-circuit-codex-btn`，`WKBN-034` 改为直接核验设置中心四要素卡片、零并发/熔断 DOM 与零派发废弃指令；`ComposerPreview.tsx` 移除 `session_prewarm` 计数；`ops-helpers.ts` 精简 `ALLOWED_HARNESS_DOCTOR_KEYS`。

### 4. 双轨接入规范 `ADR-0026` 与架构文档同步

- 在 `docs/architecture/decisions.md` 新增 **`## ADR-0026 纯粹对接原则与双生命周期 HarnessDescriptor 标准接入规范`**（状态标为规范取值 `已实现`）：
  - 确立「纯粹对接、零干预原生运行」边界：宿主不设本地并发进程池上限、不设跨会话风控熔断器、不主动触发会话预热、不维护后台常驻读池、不篡改原生登录认证环境；
  - 冻结 **`HarnessDescriptor` + `NativeLifecycle::{SessionProcess, SharedServer}`** 双轨接入模板（作为后续低成本扩展 `pi --mode rpc`、`claude stream-json` 等新驱动的权威蓝图），明确 `DriverTrack` 静态定轨、无 Shell 进程组隔离、单进程多会话 `CodexMultiplexClient` 路由、`thread/unsubscribe` 解锁、双代平滑换血与单向依赖边界；
  - 按 `decisions.md` 约定在 `ADR-0023` 顶部追加 `- **修订**：...` 指向 `ADR-0026`，保持 `ADR-0023` 原正文不变。
- 同步更新 `docs/architecture/{overview.md, modules.md, frontend.md, protocol.md}` 与 `README.md`，消除 1 小时默认卸载（对齐 `600s`）、`SessionPrewarm`/`HarnessCircuitReset`、`topBanner 熔断`、`Harness 全局并发池`、44 指令数等过期描述，并指向 `ADR-0026`。

## Risks / Trade-offs

- **[风险] 物理移除 `evict_read_warmers_for_workspace` 后，Windows 下并发 Worktree 归档/删除可能遇到目录句柄占用** → 前置 `HA-01` 已取消 Standard ACP 后台读池（改为即用即关），`HA-02` 已将 Codex 全部读写收敛至节点级共享守护并由 `SessionActor` 停用触发 `thread/unsubscribe` 与临时目录清理；将在步骤 4 运行 `git_worktree_isolation` 全量集成测试真实验证，若出现 Windows 占锁则触发 Re-plan。
- **[风险] `NewSessionModal` 新增受控模型/权限选择器后，在 `390x600` 窄视口下弹窗内容高度增加** → 弹窗正文区已有 `.aw-modal-body.scroll-region` 纵向滚动容器，复用现有 `.aw-scope-select-*` 样式控件并将全流程纳入 Playwright `chromium` + `webkit` 双内核 `1280x800` 与 `390x600` 溢出检查。
- **[风险] 生成 TS/JSON Schema 后忘记清除环境变量导致漂移门禁失效** → 严格按先设置 `AURIGA_UPDATE_TS_BINDINGS=1` + `AURIGA_UPDATE_JSON_SCHEMA=1` 生成，再清除变量执行 `cargo test -p auriga-contract` 与 `npm run check:rust` 独立验证。

## Migration Plan

1. 线上契约变更处于首个正式版本发布前（依据 `ADR-0007`），`PROTOCOL_VERSION` 保持 `1`，同步更新 Rust 真源、`contract.ts`、`auriga-protocol.v1.schema.json` 与 `wire_samples.json` 确保前后端完全一致。
2. 本地配置 `<data_dir>/harness-config.json` 保持宽容反序列化，老用户配置中的 `maxConcurrentProcesses` / `globalMaxConcurrentProcesses` 字段在加载时自动忽略并在后续更新时无缝净化。
