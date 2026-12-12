# Proposal: 标准 ACP 驱动按需单飞前置能力探测与缓存（#460）

## Why

围绕 [Harness 管控原则](../../../../docs/architecture/backend/harness.md) 第 2、5 条，软件冷启动禁止全量并发拉起风暴且浏览历史保持零进程唤醒，但在打开「新建会话」或「设置 → Harness」时需按需探测目标驱动真实模型与权限模式枚举并缓存复用。当前 `CodexAppServerBackend` 已实现 `refresh_capabilities`，但通用 `AcpBackend` 仍继承空操作默认实现，导致内置 `agy`/`pi` 与用户声明式外部 ACP CLI 在建会话前 `models` 与 `permissionModes` 恒为空列表。

## Success Criteria

- **SC1（按需单飞零落盘探测与缓存）**：针对 `enabled == true` 且可执行文件就绪、当前世代尚未探测且不在失败冷却窗内的标准 ACP 驱动，`harness_config_list` 触发 `AcpBackend::refresh_capabilities`：按 `(harness_id, generation)` 施加 `Singleflight` 互斥合并与 `30s`（可配缩时）失败冷却，单次探测超时受限于 `min(request_timeout, 5s)`，探针 `cwd` 固定绑定宿主机受控中立空目录 `<data_dir>/runtime/acp-probe-cwd`（纯内存兜底时于析构清理），仅执行 `initialize` 握手提取 `AcpDiscoveredSessionConfig` 并立即优雅回收进程组，严禁在探测阶段调用 `session/new`；停机取消时立即中断并回收进程组。
- **SC2（白名单精准失效与零重启边界）**：复用 `bump_harness_generation` 白名单机制——`customProgram`、`customArgs`、停用/移除或 `harness_reload_env` 立即驱逐对应世代缓存与失败冷却记录，使下一次刷新重新探测；仅修改 `displayName` / `defaultPermissionMode` 等非白名单字段时保持缓存与零探测。
- **SC3（仅 `session/new` 返回候选集的驱动衔接与非降级合并）**：对 `initialize` 未声明候选集、仅在 `session/new` `extra` 返回 `models`/`modes` 的标准 ACP 驱动，在会话建立完成（0 轮 `session/prompt`、0 模型 Token 消耗）后立即向控制面与实时 `Watch` 同步 `capabilities` 与只读观测态 `initial_model` / `initial_permission_mode`；首轮发送前不转化任何下行覆写，同世代后续空 `initialize` 探针不得覆盖已由 `session/new` 发现的非空能力。
- **SC4（文档、长期规格与全量检查全绿）**：同步更新 [Harness 管控原则](../../../../docs/architecture/backend/harness.md)、[ADR-0028](../../../../docs/architecture/decisions.md#adr-0028-harness-管控六大核心理念五条防跑偏原则与-lens-harness-审查靶点) 与 `acp-driver` 长期规格及验收套件；交付时 `npm run check:spec`、`npm run check:web` 与 `$env:CARGO_BUILD_JOBS="2"; npm run check:rust` 全绿。
- **Non-Goals**：不在宿主冷启动阶段主动并发探测未打开/未选中的驱动；不内置任何静态模型回退假名单；不触碰任何 CLI 认证凭据目录；不修改 `session_create` 零子进程不变量（不在 `session_create` 内隐式拉起 `session/new`）。

## What Changes

- **宿主机通用标准 ACP 后端按需探测与缓存（`crates/host`）**：
  - 在 `HarnessRuntimeStore` 暴露只读 `data_dir()` 供受控中立空目录解析；
  - 在 `AcpBackend` 引入按 `harness_id` 索引的世代隔离探测状态 `AcpHarnessProbeState`、同键 `(harness_id, generation)` `SingleflightGroup`、`30s` 世代隔离失败冷却窗口（支持测试缩时）、`<data_dir>/runtime/acp-probe-cwd` 中立空目录解析（带纯内存临时目录兜底及 `Drop` 清理）、同世代非降级能力合并以及 `refresh_capabilities` 实现；
  - `probe_single_acp_handshake`（`auri doctor --probe-acp`）同步改用受控中立空目录并响应 `shutdown_token` 取消，并按同世代非降级语义更新缓存。
- **跨进程测试桩与集成验收（`crates/host/tests/`）**：
  - 扩充 `mock_acp_harness.rs` 支持探针事件日志（记录 `spawn` `cwd` 与 RPC 方法）、`initialize` 延迟/失败注入与动态模型文件读取；
  - 在 `driver_model_permission_switch.rs` 新增 `ACP-057` 与 `ACP-058` 跨进程集成测试。
- **架构文档与长期规格同步**：
  - 收口 `docs/architecture/harness.md` 第 2、5 条与 `docs/architecture/decisions.md` `ADR-0028` 中标准 ACP 前置探测条款；
  - 新增 `acp-driver` 长期规格需求与验收映射。

## Capabilities

### New Capabilities
无

### Modified Capabilities
- `acp-driver`: 新增标准 ACP 按需单飞前置 `initialize` 能力探测缓存、受控中立空目录、失败冷却、白名单失效、零 `session/new` 落盘与同世代非降级合并契约。

## Impact

- 受影响 Rust 模块：`crates/host/src/harness_guardrails.rs`、`crates/host/src/harness_adapter/{spi.rs, mod.rs, drivers/acp_backend.rs}`。
- 受影响测试资产：`crates/host/tests/{mock_acp_harness.rs, driver_model_permission_switch.rs, codex_app_server_interop.rs}`。
- 受影响文档与规格：`docs/architecture/{harness.md, decisions.md}`、`openspec/specs/acp-driver/spec.md`、`testing/suites/acp-driver/tests.md`。
- 零修改范围：`crates/harness-driver/**`、`crates/control-plane/**`、`clients/**`、`Cargo.toml`、`Cargo.lock`、`package.json`、`README.md` 与 `.agents/**` 保持零改动。

## Exploration

- **权威输入依据**：依据 GitHub Issue `#460`（`[Follow-up][P3-ACP1]`）及主线 `#419`、`docs/architecture/harness.md` 与 `ADR-0028`；代码实核确认 `HostHarnessAdapter::snapshot_runtime_configs`（`crates/host/src/harness_adapter/mod.rs`）已为 `enabled == true` 且二进制已解析的条目调用 `backend.refresh_capabilities(&id, &runtime).await`，但 `AcpBackend` 尚未覆写该方法。
- **关键架构边界核验**：
  - `openspec/specs/session-execution/spec.md` 明确要求 `session_create` 在不拉起子进程前提下执行，因此仅在 `session/new` 返回候选集的 ACP 驱动在建立底层会话（`session/resume` / `ensure_session_ready` 等 0 Token 建连阶段）后通过 `OpenedHarnessSession::session_capabilities` / `initial_model` / `initial_permission_mode` 立即同步至控制面与 `SessionsSummary` Watch，不破坏 `session_create` 零进程约束；
  - `HostHarnessAdapter::snapshot_runtime_configs` 先判定 `enabled` 与二进制存在性后才调用 `refresh_capabilities`，同时 `AcpBackend::refresh_capabilities` 自身在单飞入口内通过 `build_short_lived_launch_config` 解析并尊重 `runtime.shutdown_token`，避免停机期与失败冷却期内反复唤醒子进程。
- **术语与 ADR 复核**：已复核 [领域术语表](../../../../docs/architecture/glossary.md) 与 [架构决策记录](../../../../docs/architecture/decisions.md)，本变更同步更新 `ADR-0028` 修订记录，不新增额外 ADR 文件。
