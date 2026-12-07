# Proposal: 建立声明式 HarnessDescriptor 接线接口并清退并发池、熔断器与只读热池 (HA-01)

## Why

当前宿主多驱动适配器将标准 ACP 与特定 CLI 的命令行参数拼装、并发进程池信号量门控与三级驱逐、二态锁死风控熔断器、特定驱动环境变量与子代理限流、以及后台常驻只读连接池 `ExternalReadWarmer` 耦合在一起，不仅给新外部 Harness（`codex`、`pi`、`agy` 及任意新增 ACP CLI）引入多余的状态干预与隐蔽阻断，也阻碍后续 Wave 2/Wave 3 的原生共享服务与契约瘦身落地。现在按 Issue `#340`（`HA-01`，Phase 2C Wave 1）收口声明式 `HarnessDescriptor` 接线接口并清退所有越界运行干预。

## Success Criteria

- `SC1`：在 `crates/host/src/harness_adapter/descriptor.rs` 建立通用声明式 `HarnessDescriptor` Trait 与原生进程生命周期枚举 `NativeLifecycle`（`SessionProcess` / `SharedServer`），保守默认轨道为 `DriverTrack::StandardAcp`、默认生命周期为 `NativeLifecycle::SessionProcess`、默认空参数；`CodexDescriptor`、`AgyDescriptor`、`PiDescriptor`（100% 继承默认实现）及通用默认描述符消除 `HostHarnessAdapter` 与 `AcpBackend` 中散落的 `if harness_id == ...` 硬编码，并保持 `custom_program -> AURIGA_*_CMD -> PATH` 解析与 Windows 无 Shell `.cmd`/`.bat` 硬拦截。
- `SC2`：彻底清退节点级全局并发进程上限门控（`ConcurrencyCoordinator`、`HarnessConcurrencyGate`、`1..=16` 与 `agy <= 3` 硬上限）及三级抢占驱逐（`bind_idle_session_evictor`），并发拉起超过 `8` 个活跃/待审批根会话（含超过 `3` 个 `agy` 根会话）零本地门控拦截；`HarnessRuntimeStore` 仅原子持久化 `{ enabled, customProgram }` 并兼容读取旧版 JSON，禁用开关返回 `CapabilityUnsupported`。
- `SC3`：彻底清退二态锁死风控熔断器（`HarnessCircuitBreaker::open_error` / `HarnessPort::circuit_open_error` 恒返回 `None`），下行返回 `401`/`403 ToS`/`429` 时仅当次脱敏分类为 `HarnessAuthRequired`/`HarnessTosRestricted`/`HarnessQuotaExhausted` 向上透传，绝不跨会话锁死或阻断后续新建/恢复/只读请求。
- `SC4`：清退针对特定驱动的额外环境变量剥离及 `AcpBackend` 中的子代理递归深度上限与滑动窗口速率拦截；除底层受管进程原语统一剥离 Auriga 内部 IPC 线索外，100% 原样透传宿主机 `LoginEnvSnapshot`。
- `SC5`：物理删除 `crates/host/src/harness_adapter/read_pool.rs`，清退 `AcpBackend` 中的 `ExternalReadWarmer` 常驻读池，外部只读列表与预览仅保留同键（含工作区路径规范化）`Singleflight` 并发去重并在单次查询完成后立即关闭子进程且停机进程树归零；保持 `CodexReadWarmer` 与单会话连接拓扑留待 Wave 2 `#342` 改造，且 `crates/harness-driver`、`crates/control-plane`、`crates/contract`、`clients/*` 与非写范围文件零改动。

## What Changes

- **新增声明式描述符层**：新增 `crates/host/src/harness_adapter/descriptor.rs`，定义 `NativeLifecycle` 与 `HarnessDescriptor` Trait（含 `AURIGA_<UPPER>_ACP_CMD`/`ARGS` 默认推导、`custom_program -> AURIGA_*_CMD -> PATH` 统一解析及 Windows `.cmd`/`.bat` 拦截与防遮蔽）。
- **BREAKING（行为简化）——清退并发池与三级驱逐**：移除 `HarnessConcurrencyGate`、`ConcurrencyPermit`、`ConcurrencyCoordinator` 及控制面闲置热会话驱逐绑定；宿主不再限制同时活跃进程数量，也不主动抢占回收闲置只读连接或闲置会话。
- **BREAKING（行为简化）——清退二态风控熔断器**：移除 `HarnessCircuitBreaker` 跨会话 `Open` 状态锁死；`401`/`403 ToS`/`429` 仅映射为当次调用/回合的脱敏错误分类，不再要求管理员手动重置解锁。
- **移除特定驱动环境变量干预与子代理限流**：移除 `AcpBackend` 的 `MAX_SUBAGENT_DELEGATION_DEPTH`（3 层）与 `MAX_SUBAGENT_DELEGATIONS_PER_WINDOW`（10s/16 次）拦截及基于 `harness_id` 的特殊子代理路由硬编码。
- **BREAKING（内部连接策略收口）——清退 `AcpBackend` `ExternalReadWarmer`**：物理删除无引用的 `crates/host/src/harness_adapter/read_pool.rs` 及 `AcpBackend` 常驻只读热连接池；保留门面同键（归一化工作区路径）`Singleflight` 并发去重合并，单次查询结束后立即优雅关闭子进程。
- **兼容性契约收口**：对尚在 Wave 3 `#343` 删除前保留的 `auriga-contract` / `HarnessPort` 字段与方法回填安全默认值（如 `circuit_state: Closed`、`max_concurrent_processes: 8`、`active_processes: 0`）；`CodexAppServerBackend` 仅作移除并发许可引用的最小编译对齐，完整保留 `CodexReadWarmer`。

## Capabilities

### New Capabilities

- 无

### Modified Capabilities

- `acp-driver`：建立声明式 `HarnessDescriptor` 接线与双生命周期轨道模型，清退并发进程上限与三级驱逐、二态锁死风控熔断器、特定环境剥离与子代理深度/速率限流、以及 `AcpBackend` 的 `ExternalReadWarmer` 常驻读池。
- `host-daemon`：收敛 `auri doctor` 与控制面 `host_doctor` 对 `codex`/`pi`/`agy` 三内置驱动的声明式探测、`--probe-acp` 单次即用即关握手及 `harness-config.json` 纯净 `{ enabled, customProgram }` 持久化。

## Impact

- **源码受影响模块**：仅限 `crates/host/src/` 下 `harness_adapter/descriptor.rs`（新建）、`harness_adapter/read_pool.rs`（物理删除）、`harness_guardrails.rs`、`harness_adapter/spi.rs`、`harness_adapter/mod.rs`、`harness_adapter/drivers/acp_backend.rs`、`harness_adapter/drivers/codex_app_server_backend.rs`（最小编译对齐）与 `runtime.rs`。
- **测试受影响文件**：`crates/host/tests/agy_acp_guardrails.rs`、`crates/host/tests/i01_workbench_full_stack_e2e.rs`、`crates/host/tests/m2_lifecycle_external_backup.rs`。
- **外部零触碰边界**：不改动 `crates/contract`、`crates/control-plane`、`crates/harness-driver`、`crates/platform`、`crates/transcript`、`crates/remote-gateway`、`clients/*`、`Cargo.toml`/`Cargo.lock`、`crates/host/src/bin/auri.rs`、`crates/host/src/probe_harness.rs` 及其他不相关能力规格。

## Exploration

- 已核实并由用户明确确认：鉴于 `crates/host/tests/m2_lifecycle_external_backup.rs`（`sess_016` 阶段 B/C 与 `sess_external_preview_frame_budget_truncation_and_warmer_reuse_e2e`）中针对模拟 ACP 驱动存在旧 `ExternalReadWarmer` 常驻热连接复用 PID 断言，已将其纳入本变更写范围同步更新为“单次只读查询后子进程立即退出、同键并发 `Singleflight` 仅拉起 1 次子进程、`PreviewScopeTracker` 跨会话隔离与帧预算截断”语义，并物理删除无引用的 `crates/host/src/harness_adapter/read_pool.rs`。
- 已复核 `crates/host/src/bin/auri.rs` 及范围外测试（`codex_app_server_interop.rs`、`git_worktree_isolation.rs`）：确认保留 `filter_detected_binary_path`、`DEFAULT_EXTERNAL_READ_WARMER_TTL`、`HeadlessHostConfig.external_read_warmer_ttl`、`with_external_read_warmer_ttl`、`cancel_read_warmer_now`、`resolve_codex_native_command` 与 `inspect_harness_doctor_entries` 公开签名可保证范围外文件 100% 零改动通过编译与测试。
- 术语复核：沿用 `docs/glossary.md` 既有术语，无新增跨仓术语或架构决策冲突，不需要在 `docs/` 下新增或改写 ADR 文档。
