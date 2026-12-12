# Proposal

## Why

前序 `C-01`（`#299`）已在跨端协议与控制面预置了节点级全局并发进程池契约（`globalMaxConcurrentProcesses` 默认 `8`、受控范围 `1..=16`、`activeRootProcesses` 与 `host_concurrency_update`），但宿主当前仍按单个 `harness_id` 各自独立限流且未在池满时自动回收闲置热进程（`ExternalReadWarmer` / `CodexReadWarmer` / `session_prewarm` 空预热 / 已闲置会话底层进程）。现在推进 Issue `#302`（`B-02`），在宿主与控制面落地统一的节点级全局并发进程池、按根会话树计费、`agy` 隐式防封号硬上限及闲置热进程优先驱逐机制，支撑后续前端设置卡片（`#314` `F-07`）闭环。

## Success Criteria

- **SC1**：落地节点级单一全局并发进程池（`global_max_concurrent_processes` 默认 `8`，合法范围 `1..=16`，`1..=16` 越界通过 `host_concurrency_update` 拒绝返回 `InvalidRequest`，需 `LocalAdminToken` 鉴权并原子持久化于本地 `harness-config.json`）。
- **SC2**：在宿主内部对 `agy` 始终叠加隐式防封号安全上限 `effective_agy_cap = min(global_max_concurrent_processes, 3)`（`AGY_MAX_CONCURRENT = 3`），确保即使全局池调至 `16` 也绝不突破 `agy <= 3` 的单租户合规红线；同时保持开启远程网关时的 `agy` 单租户合规提醒字段与严格二态熔断器（`closed | open`，绝不自动半开，仅允许手动重置）。
- **SC3**：按根会话树计费——`1` 棵活跃根主会话树（含其派生的全部子 Agent 进程或连接内多路线程）统一计作 `1` 个活跃根进程池槽位，禁止将子 Agent 重复累加导致 `activeRootProcesses` 虚高计数。
- **SC4**：并发触顶时优先自动驱逐回收后台闲置热进程（优先级：`ExternalReadWarmer` / `CodexReadWarmer` 闲置只读连接 > `session_prewarm` 空预热进程 > 完成回合后空闲保活的根会话底层进程），被驱逐会话保留 `SessionActor` 与订阅流以便后续透明恢复续接；仅当真实活跃运行中或待审批/排队根会话占满配额时确定性限流拒绝（`InternalUnavailable`），绝不误杀在途工作会话。
- **SC5**：保持 `codex`、`agy`、`pi` 的 `enabled` 开关、宿主机 `PATH` 自动探测回显（`detected_program`）、`custom_program`、无内置第三方 CLI 安装/更新器红线及 Windows 无 Shell 模式下 `.cmd` / `.bat` 硬拦截；严格保持**零 `clients/*` 文件改动**，通过全部后端单测、集成测试与工程门禁检查。

## What Changes

- 将 `crates/host/src/harness_guardrails.rs` 中按 `harness_id` 孤立的信号量重构为单一共享状态驱动的全局并发进程池门控，内置 `agy` 隐式上限双层漏斗（`<= min(global_limit, 3)`）、根会话树按树去重计数与 `ShortLived <-> WarmCache` 许可升降级，并在 `HarnessRuntimeStore` 持久化与校验 `global_max_concurrent_processes`（默认 `8`、`1..=16`）。
- 扩展 `crates/host/src/harness_adapter/read_pool.rs`、`spi.rs`、`drivers/acp_backend.rs` 与 `drivers/codex_app_server_backend.rs`，使 `ExternalReadWarmer` 与 `CodexReadWarmer` 持有并与底层进程生命期绑定 `ConcurrencyPermit`，新增无阻塞 `try_lock` LRU 定向驱逐能力 `evict_one_idle_read_cache`。
- 扩展 `crates/control-plane/src/domain/session_hub.rs` 与 `app/mod.rs`，追踪根会话热进程与忙碌状态并新增受 `SessionActor` 串行队列二次复核保护的 `evict_one_idle_warm_session`（`PrewarmOnly` 优先于空闲 `PromptActive` LRU），同步在控制面入口拦截越界 `host_concurrency_update` 参数。
- 更新 `crates/host/src/harness_adapter/mod.rs` 与 `runtime.rs`，对接 `HostHarnessAdapter` 的 `host_concurrency_status` / `update_host_concurrency` 与统一优先驱逐编排循环，并在宿主装配期通过 `Weak<ControlPlaneApp>` 绑定闲置会话驱逐回调。
- 严格限定零 `clients/*` 文件改动，零 `crates/contract` 结构改动。

## Capabilities

### New Capabilities

无

### Modified Capabilities

- `acp-driver`: 将按 `harness_id` 独立计数的并发上限升级为节点级全局并发进程池（默认 `8`、范围 `1..=16`）、按根会话树计费、`agy` 隐式 `<= 3` 双层防封号上限及触顶时闲置只读/热保活进程优先驱逐。

## Impact

- **受影响模块**：`crates/host/src/harness_guardrails.rs`、`crates/host/src/harness_adapter/{mod.rs,spi.rs,read_pool.rs,drivers/acp_backend.rs,drivers/codex_app_server_backend.rs}`、`crates/host/src/runtime.rs`、`crates/control-plane/src/{app/mod.rs,domain/session_hub.rs}`，以及对应测试 `crates/host/tests/agy_acp_guardrails.rs`、`crates/control-plane/src/tests.rs`。
- **协议与持久化**：复用 `#299`（`C-01`）冻结的 `auriga-contract` 契约，不修改 `crates/contract` 与 `clients/*`；本地 `harness-config.json` 以纯加法向后兼容字段 `globalMaxConcurrentProcesses`（缺省回填 `8`）存储全局上限，`control.db` 与 `transcript.db` Schema 版本零变化。
- **架构依赖**：保持 `crates/host/tests/workspace_dependency_rules.rs` 声明的单向依赖关系（`auriga-control-plane` 不引入任何 `auriga-host` 或新第三方依赖）。

## Exploration

- **用户已确认基线**：用户指定在新分支推进 [Issue #302](https://github.com/lindongfang/Auriga/issues/302)；已核实其前置依赖 `#299`（`C-01`）已通过 PR `#317` 合入 `origin/main`（commit `0d434d0d`），本分支直接基于 `origin/main` 创建。
- **现有架构验证**：`crates/contract` 与 `crates/control-plane` 已具备 `HostConcurrencyUpdate`、`global_max_concurrent_processes`、`active_root_processes` 契约与 `HarnessPort` 窄端口默认签名（详见已归档变更 [2026-12-06-contract-workbench-c01](../2026-12-06-contract-workbench-c01/design.md)）；工作区中 `crates/control-plane/src/tests.rs` 的 `c01_contract_stubs_tests` 测试未注入真实适配器时合法值 `10` 返回 `CapabilityUnsupported`，故控制面入口仅对越界值（`< 1` 或 `> 16`）前置返回 `InvalidRequest`，合法值继续委托 `harness_port`。
- **术语与文档复核**：已核查 [领域术语表](../../../../docs/architecture/glossary.md)、[总体系统架构](../../../../docs/architecture/overview.md) 与 [工作区依赖规则](../../../../crates/host/tests/workspace_dependency_rules.rs)，本次未引入新架构级边界或新第三方依赖，无需新增 ADR。
