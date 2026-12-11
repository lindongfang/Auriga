# 多驱动自描述插件化与三层驱动架构拆分重构

## Why

当前宿主多驱动静态二分选路（`DriverPluginRegistry` 命中走原生协议驱动，未命中恒走通用 `AcpBackend`，零运行期暗中跨轨滑轨）已落地，但 Codex 专属逻辑仍散落在 `blob_bridge.rs`、`runtime.rs`、`storage_ops.rs`、`mod.rs:493`、`descriptor.rs`、`harness_guardrails.rs`、`probe_harness.rs`、`spi.rs` 及 `crates/harness-driver/src/{elicitation.rs,error.rs}` 等共享模块，且 `drivers/codex_app_server_backend.rs`（5550 行）与 `drivers/acp_backend.rs`（3557 行）各自整套复制了会话句柄、消息泵、审批/提问路由与子 Agent 登记骨架。在后续接入 Pi RPC、Claude stream-json 等原生驱动前完成“自描述插件注册表 + 拓扑/方言桥接 + 方言适配器与可组合共享内核构件”三层拆分，可彻底收敛厂商耦合、避免复制骨架，并通过 CI 静态硬护栏固化多驱动扩展边界。

## Success Criteria

原样保留用户诉求、硬约束与非目标：

- **用户原始要求**：基于对当前 ACP 默认引擎兜底与 Codex 原生驱动拆分现状的梳理，按“三层组合（插件注册表唯一事实来源 + 桥接模式拆开进程拓扑与协议方言 + 方言适配器/防腐层加可组合共享内核构件）、明确不采用自动降级/动态库/编译期自动注册、先抽共享构件暂不抽泛型模板”的架构方向创建 OpenSpec 规划文档。
- **硬约束**：
  - 严守 7-Crate 工作区单向依赖门禁（`auriga-harness-driver` 仅依赖 `auriga-platform`、零依赖 `auriga-contract`）；
  - 零新增第三方依赖（不修改 `Cargo.lock`）；
  - 零对外线上协议（`auriga-contract`）、持久化 Schema（`control.db` / `transcript.db` / `harness-config.json`）、环境变量语义与用户可见行为变更；
  - 严格遵守 `docs/architecture/harness.md`（`ADR-0028`）：零运行期暗中跨轨滑轨（原生缺失直接报错、不退回 ACP）、最小协议启动参数零私加、Conventional Turn 零隐式覆写及 `resume`/`load` 恢复不回环。
- **非目标（Non-Goals）**：
  - 遵循“三次法则”，暂不提前抽出泛型模板 `SessionPump<D: DialectAdapter>`，待第三个原生驱动落地后再依据三份实现共性评估；
  - 暂不提前把 `SharedCodexDaemon` 泛型化为通用多驱动 `SharedServerTopology`（仅在 `topology/shared_server.rs` 固化窄契约与空置休眠归一化，待第二个共享守护驱动落地后评估）；
  - `topology/session_process.rs` 不引入大泛型 trait `SessionProcessTopology` / `ProcessTopology`，改为 3 个接收闭包的普通 `pub(crate)` 组合辅助（`resolve_session_launch`、`open_session_or_close`、`run_ephemeral_session_op`）；
  - 不引入动态库（dylib）/ WASM 插件机制，也不引入 `inventory` / `linkme` 编译期自动注册依赖；
  - 暂不拆分 `HarnessDriverBackend` / `HarnessSessionHandle` 可选能力 trait（保留默认返回 `CapabilityUnsupported` 语义）；
  - 不为存量 ACP 会话 ID 强加 `acp:` 前缀，避免破坏既有 `control.db` / `transcript.db` 存量会话恢复兼容性；
  - 本变更不新增 Pi `--mode rpc` 或 Claude `stream-json` 真实协议驱动实现。
- **可验证成功判据**：
  - **SC1（工程编译、Clippy、零新增依赖与工作区单向门禁）**：`cargo fmt --all -- --check`、`cargo clippy --workspace --all-targets -- -D warnings` 与 `cargo test -p auriga-host --test workspace_dependency_rules --locked` 全绿，且 `Cargo.lock` 零变更、7-Crate 单向依赖与 `auriga-harness-driver` 零 `auriga-contract` 依赖门禁通过。
  - **SC2（L2 驱动引擎方言物理隔离）**：`crates/harness-driver/src/elicitation.rs` 仅保留协议中立归一化提问模型与共用 `InvalidElicitationParams`；ACP 提问线结构、编解码及 `PendingReverseKind` 归位 `engines/acp/elicitation.rs`；Codex `item/tool/requestUserInput` 线结构归位 `engines/codex_app_server/elicitation.rs`；Codex `ACTIVE_TURN_NOT_STEERABLE_SAFE_MESSAGE` 与判定辅助 `is_codex_active_turn_not_steerable` 归位 `engines/codex_app_server/error.rs`（`src/error.rs` 不再保留 Codex 专属字面量与固有方法 `DriverError::is_active_turn_not_steerable`，仓内同步迁移为方言函数；`src/lib.rs` 保持既有 `pub use` 兼容导出并重导出新方言辅助函数），`auriga-harness-driver` 全量单测与跨进程集成测试全绿。
  - **SC3（L3 自描述插件注册表唯一事实来源与宿主启动解耦）**：`DriverPluginRegistry` 迁至 `crates/host/src/harness_adapter/registry.rs` 成为原生驱动与目录顺序的唯一事实来源；扩展 `HarnessDriverPlugin` 自描述钩子（`native_session_prefix`、`on_host_start`、`apply_host_options`）与 `HarnessDescriptor::native_storage_dir_spec()` 元数据方法；消除 `mod.rs:493` 硬编码 `"codex"`、`descriptor.rs` 中的 `CodexDescriptor`、`harness_guardrails.rs` 中重复的 `BUILTIN_HARNESS_IDS`、`storage_ops.rs` 中的 `"codex"`/`"pi"`/`"CODEX_HOME"` 硬编码、`runtime.rs` 对 Codex 常量与 `sweep_orphan_codex_attachments` 的直接依赖（`HeadlessHostConfig` 与 `PluginHostOptions` 采用命名三态枚举 `SharedDaemonIdleSleepOverride { Inherit, After(Duration), Disabled }`，默认 `Inherit` 保持 `AURIGA_CODEX_DAEMON_IDLE_SLEEP_SECS` 默认 `1800s` 等价兼容）、`probe_harness.rs` 中的 `hid == "codex"` 插件角色判定（分散离线模拟样本统一收拢至顶部带显式起止标记的夹具常量区块），以及 `spi.rs` 写死的已注册原生前缀（移除旧 2 参数包装并实现覆盖注册保留原前缀的动态跨轨隔离）。
  - **SC4（共享内核构件、拓扑边界、驱动目录拆层与死代码清理）**：删除 `watchdog.rs` 中零调用方的死代码 `TurnIdleWatchdog::timeout_error`；通过组合抽取共享会话内核构件 `crates/host/src/harness_adapter/kernel/{mod.rs,watchdog.rs,approvals.rs,subagents.rs,attachments.rs,lifecycle.rs}` 与进程拓扑边界 `topology/{mod.rs,session_process.rs,shared_server.rs}`（`session_process.rs` 仅含 3 个闭包 helper 与 `ResolvedSessionLaunch`）；将 `drivers/codex_app_server_backend.rs` 拆分为 `drivers/codex/{mod.rs,plugin.rs,descriptor.rs,config_toml.rs,daemon.rs,session.rs,attachments.rs,approvals.rs,preview.rs}`（吸收 `blob_bridge.rs` 的 Codex 专属预算、帧长校验、`localImage` 临时目录与孤儿清扫逻辑及 `CodexDescriptor`，共用校验直接复用 `kernel/attachments.rs`）；将 `drivers/acp_backend.rs` 拆分为 `drivers/acp/{mod.rs,backend.rs,session.rs,dialect.rs,preview.rs,approvals.rs}`；移除旧单文件 `drivers/acp_backend.rs`、`drivers/codex_app_server_backend.rs`、`blob_bridge.rs` 与 `watchdog.rs` 并同步更新仓内引用。
  - **SC5（CI 静态硬护栏固化与架构文档同步）**：在 `crates/host/tests/harness_governance_rules.rs` 新增两条 CI 静态硬护栏（① 零业务模块豁免的原生插件字面量隔离：仅允许 `drivers/<id>/**` 与 `probe_harness.rs` 成对起止标记夹具区块出现已注册原生插件 ID、会话前缀、`AURIGA_<UPPER>_*` 及 `native_storage_dir_spec()` 声明目录/环境变量；② `drivers/<x>/` 之间与 `engines/<x>/` 之间禁止横向互引，覆盖 `mod.rs` 单层 `super::<y>`、子文件 `super::super::<y>`、`drivers::<y>`/`engines::<y>` 与完整 `crate::` 路径），并配齐正负向自检单测；同步更新 `docs/architecture/modules.md` 与 `docs/architecture/decisions.md`（登记 `ADR-0029` 含「新增原生驱动最小触点清单」，并交叉标注 `ADR-0023`、`ADR-0026`、`ADR-0028`）。
  - **SC6（下行运行时行为 100% 回归等价）**：全套下行驱动与治理集成测试（`harness_governance_d1_d11_e2e`、`codex_app_server_interop`、`agy_acp_guardrails`、`driver_model_permission_switch`、`standard_acp_interop`、`elicitation_barrier_e2e`）全绿，验证启动参数纯洁性、静态绝对二分选路（原生缺失直接报错、绝不滑轨 ACP，继续忽略 `AURIGA_CODEX_DRIVER`/`AURIGA_CODEX_ACP_CMD`）、常规回合零隐式覆写（含 Codex `thread/resume` 与标准 ACP `session/resume`/`session/load` 恢复不回环）、跨轨前缀隔离、审批原文词法盲透传及宿主机受管进程树确定性归零。

## What Changes

- **L2 多方言驱动引擎（`crates/harness-driver`）**：
  - 保留 `src/elicitation.rs` 的协议中立归一化类型 `DriverElicitation*` 与共用 `InvalidElicitationParams`；将 ACP 线结构、解析/构包及 `PendingReverseKind` 迁入 `engines/acp/elicitation.rs`，将 Codex `requestUserInput` 线结构与解析/构包迁入 `engines/codex_app_server/elicitation.rs`。
  - 将 `ACTIVE_TURN_NOT_STEERABLE_SAFE_MESSAGE` 与 `is_codex_active_turn_not_steerable(&DriverError) -> bool` 迁入 `engines/codex_app_server/error.rs`，清除 `src/error.rs` 中的 Codex 字面量与固有方法 `DriverError::is_active_turn_not_steerable`（该固有方法移除为仓内唯一调用点同步替换例外，由 `src/lib.rs` 重导出新函数并保持其余既有 `pub use` 清单兼容）。
- **L3 宿主插件 SPI 与注册表唯一事实来源（`crates/host`）**：
  - 在 `spi.rs` 定义 `HostStartContext`、`SharedDaemonIdleSleepOverride`（`Inherit` / `After(Duration)` / `Disabled`）与 `PluginHostOptions`，为 `HarnessDriverPlugin` 补充 `native_session_prefix()`、`on_host_start()` 与 `apply_host_options()` 默认方法；移除旧 2 参数 `validate_native_session_track_isolation`，原地替换为接收动态已注册前缀的 `validate_native_session_track_isolation_with_prefixes`。
  - 在 `descriptor.rs` 为 `HarnessDescriptor` 新增纯元数据默认方法 `native_storage_dir_spec(&self) -> Option<(&'static str, &'static str)> { None }`，供 `storage_ops.rs` 无硬编码采集已知原生目录体积。
  - 新增 `registry.rs` 集中管理 `DriverPluginRegistry`，提供 `unique_plugins()`、`registered_native_prefixes()` 供门面与动态跨轨隔离消费；清理 `mod.rs:493` 的 `"codex"` 硬编码、`harness_guardrails.rs` 的 `BUILTIN_HARNESS_IDS` 重复清单、`storage_ops.rs` 的原生目录硬编码，以及 `probe_harness.rs` 的 `hid == "codex"` 插件角色硬编码（分散模拟样本收拢至顶部显式标记区块）。
  - `runtime.rs` 移除对 `codex_app_server_backend` 常量与 `sweep_orphan_codex_attachments` 的直接调用，改为在持有 `DirectoryLock`（`host.lock`）且构造 `HostHarnessAdapter` 后通过 `notify_host_started` 与 `apply_plugin_host_options` 统一下发；`HeadlessHostConfig` 内部公开字段 `codex_daemon_idle_sleep_timeout: Option<Duration>` 替换为通用三态 `shared_daemon_idle_sleep_timeout: SharedDaemonIdleSleepOverride`（仓内同步重构，不涉及对外线上协议或配置文件 **BREAKING** 变更）。
- **共享内核构件、进程拓扑边界与双驱动目录拆层（`crates/host/src/harness_adapter`）**：
  - 删除 `watchdog.rs` 中未使用的 `TurnIdleWatchdog::timeout_error`。
  - 抽取 `kernel/{mod.rs,watchdog.rs,approvals.rs,subagents.rs,attachments.rs,lifecycle.rs}` 与 `topology/{mod.rs,session_process.rs,shared_server.rs}`（其中 `session_process.rs` 提供 3 个闭包 helper 消除建连取消/关闭胶水）。
  - 将 5550 行 `drivers/codex_app_server_backend.rs`、3557 行 `drivers/acp_backend.rs`、1492 行 `blob_bridge.rs` 与 `descriptor.rs` 中 Codex 专属实现按方言目录拆分为 `drivers/codex/*` 与 `drivers/acp/*`，并同步更新仓内测试导入路径与补充 ACP 恢复零回环断言。
- **CI 静态硬护栏与架构文档**：
  - 在 `crates/host/tests/harness_governance_rules.rs` 新增“原生插件字面量隔离（零业务模块豁免）”和“同层 `drivers/` 与 `engines/` 禁止横向互引”两条静态硬护栏及正负向自检。
  - 更新 `docs/architecture/modules.md` 与 `docs/architecture/decisions.md`（登记 `ADR-0029` 含新增驱动最小触点清单，并交叉标注 `ADR-0023`、`ADR-0026`、`ADR-0028`）。

## Capabilities

### New Capabilities

无（本变更为纯内部多驱动架构拆分重构，零对外产品行为、协议或持久化契约增改，`.openspec.yaml` 已设置 `skip_specs: true`）。

### Modified Capabilities

无（既有长期规格行为 100% 保持不变，由既有集成回归用例与 `design.md` 出站启动参数及线缆 JSON 对照表核验）。

## Impact

- **受影响代码模块**：
  - `crates/harness-driver/src/{lib.rs,elicitation.rs,error.rs}` 与 `crates/harness-driver/src/engines/{acp,codex_app_server}/`
  - `crates/host/src/{lib.rs,runtime.rs,harness_guardrails.rs,probe_harness.rs,storage_ops.rs}`
  - `crates/host/src/harness_adapter/`（拆分重构 `mod.rs`、`spi.rs`、`descriptor.rs`，新增 `registry.rs`、`kernel/`、`topology/`、`drivers/acp/`、`drivers/codex/`，移除旧 `drivers/acp_backend.rs`、`drivers/codex_app_server_backend.rs`、`blob_bridge.rs`、`watchdog.rs`）
  - `crates/host/tests/`（`harness_governance_rules.rs` 新增护栏，受模块路径调整影响的集成测试同步更新导入路径）
- **受影响架构文档**：`docs/architecture/modules.md`、`docs/architecture/decisions.md`。
- **零改动边界**：`crates/contract`、`crates/control-plane`、`crates/platform`、`crates/transcript`、`crates/remote-gateway`、`clients/*`、`Cargo.lock` 与 `openspec/specs/` 全部保持零改动。

## Exploration

- **用户已确认方向（全部阻断性未知已消除）**：
  1. 总体按“三层组合（自描述插件注册表唯一事实来源 + 桥接模式拆开进程拓扑与协议方言 + 方言适配器/防腐层加可组合共享内核构件）、明确不采用自动降级/动态库/编译期自动注册、先抽组合式共享构件暂不急于抽出泛型 `SessionPump<D>`”方向落地；
  2. `SharedCodexDaemon` 暂不泛型化（留驻 `drivers/codex/daemon.rs`），仅在 `topology/shared_server.rs` 沉淀共享守护窄契约与空置休眠归一化；
  3. `topology/session_process.rs` 不采用大泛型 trait `SessionProcessTopology` / `ProcessTopology`，改为 3 个接收闭包的普通 `pub(crate)` 组合辅助函数（`resolve_session_launch`、`open_session_or_close`、`run_ephemeral_session_op`）与 `ResolvedSessionLaunch`；
  4. 在 `docs/architecture/decisions.md` 新增 `ADR-0029`（附「新增原生驱动最小触点清单」），并交叉互链 `ADR-0023`、`ADR-0026`、`ADR-0028`；
  5. `HeadlessHostConfig` 与 `PluginHostOptions` 统一使用命名三态枚举 `SharedDaemonIdleSleepOverride { Inherit, After(Duration), Disabled }`（`#[default] Inherit`），同时保持 `AURIGA_CODEX_DAEMON_IDLE_SLEEP_SECS` 默认 `1800s` 解析语义与测试无竞态构造器 `CodexDriverPlugin::from_env_lookup`；
  6. `crates/host/src/storage_ops.rs` 原生目录采集彻底接入 `HarnessDescriptor::native_storage_dir_spec()`（零生产白名单豁免），`probe_harness.rs` 分散模拟样本收敛至顶部显式起止标记夹具区块，静态护栏零放行任何业务模块；
  7. 回归验证完整纳入 `standard_acp_interop` 与 `elicitation_barrier_e2e`，并补充基于 `mock_acp_harness` 的标准 ACP `session/resume` / `session/load` 恢复后次轮 `session/prompt` 零回环覆写跨进程断言。
- **基线代码库只读核验事实（`acp_codex_driver_split` @ `de199de8`）**：
  - `drivers/codex_app_server_backend.rs` 约 5550 行、`drivers/acp_backend.rs` 约 3557 行、`blob_bridge.rs` 约 1492 行（含 `CODEX_DEFAULT`、`CodexAttachmentTempDir`、`sweep_orphan_codex_attachments` 等 Codex 专属逻辑）、`mod.rs` 约 2055 行；
  - `watchdog.rs:232-243` 的 `TurnIdleWatchdog::timeout_error` 在全仓已无任何调用方；
  - `runtime.rs:963` 在 `init_host_persistence` 取得 `DirectoryLock` 后直接调用 `sweep_orphan_codex_attachments`，`runtime.rs:310` 紧接着构造 `HostHarnessAdapter` 并随后才启动控制面会话装配，将 `notify_host_started` 放在 `build_harness_and_env` 返回后、控制面装配前同样满足“持 `host.lock` 且零活跃会话”的安全前置；
  - `storage_ops.rs:394-402` 直接硬编码 `("codex", "CODEX_HOME", ".codex")` 与 `("pi", "PI_CODING_AGENT_DIR", ".pi")` 只读参考体积扫描，且 `harness_adapter` 零依赖 `storage_ops`；
  - `spi.rs:39-45` 硬编码 `NATIVE_TRACK_PREFIXES`，`acp_backend` 签发的原生 ID 不带 `acp:` 前缀以兼容存量持久化记录；
  - `harness_governance_rules.rs:666` 的 `production_driver_sources_contain_no_unsolicited_tuning_flags` 已递归扫描 `crates/host/src/harness_adapter` 与 `crates/harness-driver/src`。
- **术语表与 ADR 复核**：已核对 `docs/glossary.md`（Harness、标准 ACP、原生轨道、SessionProcess、SharedServer 等既有术语完全覆盖本次范围，无需新增外部术语）；`ADR-0023`、`ADR-0026` 与 `ADR-0028` 仍保持核心约束有效，本变更推进 `ADR-0029` 细化 L3 目录、插件 SPI 与组合架构。
