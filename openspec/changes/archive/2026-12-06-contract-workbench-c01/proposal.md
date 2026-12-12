# Proposal: 扩展会话重命名、模型/权限能力、全局进程池、Worktree 与 2A 降级契约（C-01）

## Why

基于封板桌面工作台原型（`docs/prototypes/auriga_agent.html`），为支持前后端 100% 解耦并行推进后续 `B-01..B-04`/`B-08` 与 `F-02..F-07` 研发任务，需要作为 **Wave 0 契约先行单（1/2，对应 GitHub Issue #299）**，先在 `auriga-contract` 与 `@auriga/contract-client` 冻结会话重命名、模型与权限模式能力描述符、宿主级全局并发进程池（默认 `8`）、Git Worktree 隔离及 2A 待审配对请求最小权限角色降级相关的跨端协议契约，并在 `auriga-control-plane` 一次性预置新增指令的 `CapabilityUnsupported` 占位桩与窄端口默认签名。

## Success Criteria

- **SC1（会话重命名与运行配置动态切换契约）**：在 `auriga-contract` 新增 `SessionRenameParams`（自定义脱敏 `Debug` 不泄露标题原文）、`SessionConfigUpdateParams`、`CommandPayload::SessionRename` / `CommandResponse::SessionRename(SessionSummary)` 及 `CommandPayload::SessionConfigUpdate` / `CommandResponse::SessionConfigUpdate(SessionSummary)`；在 `SessionCreateParams` 与 `SessionSummary` 补齐可选 `model` 与 `permissionMode` 字段；在 `auriga-control-plane` 预置 `SessionWriteToken`、`Persistent` 幂等分类及 `CapabilityUnsupported` 占位桩与 `HarnessSessionHandle::set_session_config` 默认签名。
- **SC2（模型与权限模式动态能力描述符）**：在 `HarnessCapabilities` 上以 `#[serde(default)]` 向后兼容扩展 `models`、`defaultModel`、`permissionModes`（承载 `HarnessPermissionModeWire { id, label, description, dangerous }`）与 `defaultPermissionMode`；省略上述字段的旧版 `v1` JSON 样本 MUST 正常解码为默认空列表与 `None`。
- **SC3（宿主级全局并发进程池向后兼容契约）**：在 `HarnessConfigListResult` 新增 `#[serde(default)]` 向后兼容字段 `globalMaxConcurrentProcesses`（默认 `8`，受控区间 `1..=16`）与 `activeRootProcesses`；新增 `HostConcurrencyUpdateParams`、`HostConcurrencyUpdatedResult` 与 `CommandPayload::HostConcurrencyUpdate` / `CommandResponse::HostConcurrencyUpdate`（控制面强制要求 `LocalAdminToken` 并预置 `HarnessPort` 默认签名与占位桩）；将 `HarnessConfigUpdateParams.maxConcurrentProcesses` 调整为向后兼容可选字段，确保既有 `v1/wire_samples.json` 与 `HarnessRuntimeStore::update` 零破坏兼容。
- **SC4（Git Worktree 隔离生命周期与 2A 角色降级契约及非静默占位保护）**：`SessionCreateParams` 与 `SessionForkParams` 扩展可选 `useWorktree`、`baseBranch`、`newBranch`；`SessionSummary` 扩展 `gitBranch`、`isWorktree`、`worktreePath`、`worktreeCleaned`；`SessionArchiveParams` 与 `SessionDeleteHardParams` 扩展默认 `false` 的可选 `cleanupWorktree`；`PairingRequestDecideParams` 扩展向后兼容可选 `grantedRole: Option<RemotePeerRole>`；在对应后端实现落地前，控制面收到未就绪可选参数时 MUST 明确拒绝（`CapabilityUnsupported` / `InvalidRequest`）而不得静默丢弃或误授高权限。
- **SC5（脱敏、向后兼容与跨端生成零漂移）**：`SessionRenameParams`、`SessionCreateParams` 与 `SessionSummary` 自定义 `Debug` 严守 `AGENTS.md` 脱敏红线（不泄露 `workspacePath`、`worktreePath` 或 `title` 原文）；`crates/contract` 往返编解码与既有/新增 `v1/wire_samples.json` 全量兼容；`clients/packages/contract-client/src/generated/contract.ts`、`schemas/protocol/v1/auriga-protocol.v1.schema.json` 与 `clients/tests/contract-types.test.ts` 正负向类型断言零漂移通过，且 `auriga-contract` 保持零新增运行时依赖、桌面工作台保持零 UI 重构。

## What Changes

- **协议契约真源（`crates/contract/src/lib.rs`）**：
  - 新增全局并发池常量（`DEFAULT_GLOBAL_MAX_CONCURRENT_PROCESSES = 8`、`MIN_GLOBAL_MAX_CONCURRENT_PROCESSES = 1`、`MAX_GLOBAL_MAX_CONCURRENT_PROCESSES = 16`）、`HarnessPermissionModeWire`、`SessionRenameParams`、`SessionConfigUpdateParams`、`HostConcurrencyUpdateParams`、`HostConcurrencyUpdatedResult`；
  - 向后兼容扩展 `HarnessCapabilities`、`SessionCreateParams`、`SessionForkParams`、`SessionSummary`、`SessionArchiveParams`、`SessionDeleteHardParams`、`HarnessConfigListResult`、`HarnessConfigUpdateParams`（`max_concurrent_processes` 转为 `Option<u32>`）与 `PairingRequestDecideParams`；
  - 新增 `CommandPayload` 与 `CommandResponse` 变体（`session_rename`、`session_config_update`、`host_concurrency_update`，共 `41` 个强类型指令）；
  - 为 `SessionRenameParams`、`SessionCreateParams`、`SessionSummary` 实现自定义脱敏 `Debug`；同步更新 `ts_bindings`、`json_schema` 与 `v1/wire_samples.json`。
- **控制面占位桩与宿主最小兼容适配（`crates/control-plane`、`crates/host`）**：
  - 在 `domain::ops::command_durability` 为三条新指令分配静态幂等持久级别（`SessionRename` / `SessionConfigUpdate` 为 `Persistent`，`HostConcurrencyUpdate` 为 `Ephemeral`）；
  - 在 `ports::harness` 为 `HarnessSessionHandle` 与 `HarnessPort` 预置窄端口默认签名（返回 `CapabilityUnsupported` 与默认全局池状态 `(8, 0)`）；
  - 在 `app::mod` 一次性注册三条新指令的权限校验与占位分发路由，并在 `session_create`、`session_fork`、`session_archive`、`session_delete_hard` 与 `pairing_request_decide` 增加新增可选能力的非静默拦截保护；
  - 在 `crates/host/src/harness_guardrails.rs` 更新 `HarnessRuntimeStore::update` 支持 `max_concurrent_processes: None` 保留原值，并补齐工作区内构造上述协议结构体的测试与适配器字段。
- **跨端类型生成、Schema 与前端兼容测试（`clients/`、`schemas/protocol/v1/`）**：
  - 重新生成 `contract.ts` 与 `auriga-protocol.v1.schema.json` 并更新 `schemas/protocol/v1/README.md`；
  - 在 `clients/tests/contract-types.test.ts` 补齐正负向编译期类型断言，并同步调整 `mock-transport.ts` 与前端单测中相关字段字面量与占位命令路由（严禁任何 UI 布局或面板重构）。

## Capabilities

### New Capabilities

无

### Modified Capabilities

- `client-protocol`: 扩展 `HarnessCapabilities` 动态模型与权限模式字段，新增 `session_rename`、`session_config_update` 与 `host_concurrency_update` 强类型指令，扩展会话与 Worktree 生命周期字段、全局并发进程池字段及 2A 配对最小权限 `grantedRole` 字段，并同步脱敏 `Debug`、`v1` 样本、TypeScript 契约与 JSON Schema。

## Impact

- 受影响 Rust crate：`crates/contract`、`crates/control-plane`、`crates/host`（仅契约字段补齐与 `HarnessRuntimeStore::update` 可选字段适配）。
- 受影响前端资产：`clients/packages/contract-client/src/generated/contract.ts`、`clients/tests/contract-types.test.ts`、`clients/apps/desktop-workbench/src/workbench/mock-transport.ts`、`clients/tests/unit/contract-client-transport.test.ts`。
- 受影响 Schema 资产：`schemas/protocol/v1/auriga-protocol.v1.schema.json`、`schemas/protocol/v1/README.md`。
- 不修改工作区数据库 Schema 版本，不新增第三方运行或构建依赖，不触碰工作区既有未提交样式文件与桌面 UI 视图结构。

## Exploration

- **外部权威输入依据**：依据 GitHub Issue `#299`（`[C-01]`）规格需求与下游拆分子单 `#301`（`B-01`）、`#302`（`B-02`）、`#303`（`B-03`）、`#304`（`B-04`）、`#315`（`B-08`）及 `#309`–`#314` 对契约字段、默认并发上限 `8`（区间 `1..=16`）和占位路由的明确要求；本变更范围严格限定在契约层、生成产物与控制面占位桩。
- **兼容性与非静默约束核查**：已核查现有代码库中 `DesktopWorkbenchApp.tsx` 与 `contract-types.test.ts` 对 `session_archive` / `session_delete_hard` / `harness_config_update` 的既有调用点；已核查 `openspec/specs/client-protocol/spec.md` 现存 18 条 Requirement 与 `testing/suites/client-protocol/tests.md` 现有 `PROT-001..PROT-029` 用例编号（新增用例从 `PROT-030` 起编）。
- **术语与 ADR 复核**：已复核 [领域术语表](../../../../docs/architecture/glossary.md) 与 [架构决策记录](../../../../docs/architecture/decisions.md)，本变更遵循既有 `auriga-contract` 单一真源（`ADR-0007`、`ADR-0008`、`ADR-0025`）与 `AGENTS.md` 脱敏及未知能力显式拒绝规则，无需新增术语或 ADR。
