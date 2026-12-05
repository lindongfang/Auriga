# Issue #271 Phase 2B-1：超集控制面契约、存储与 Codex 原生高阶能力闭环

## Why

Phase 2A（PR #293）已在现有 `HarnessPort` 边界下完成 `codex app-server` 原生协议无感换芯，但上层契约、控制面定序、持久化存储与驱动适配尚未开放 `codex app-server` 的高阶原生控制与遥测能力（推理强度档位 `effort`、活跃回合插话 `turn/steer`、线程派生 `thread/fork`、历史回退 `thread/revert`、原生代码审查 `review/start`、结构化文件变更 Diff 与 Token/缓存遥测）。本变更落地 Issue #271 Phase 2B-1，在不触动桌面工作台大规模 UI 改版的前提下，先打通跨 `auriga-contract`、`auriga-transcript`、`auriga-harness-driver`、`auriga-control-plane`、`auriga-host` 与 `@auriga/contract-client` 强类型契约的后端超集全链路，并沉淀面向后续 `pi --mode rpc` 等原生驱动的 `HarnessDriverBackend` + `HarnessCapabilities` 接入范式。

## Success Criteria

- **SC1**：遵循用户明确范围边界，仅推进 Issue #271 Phase 2B-1（后端契约、控制面、存储、Codex 原生驱动与 `ts-rs` 契约导出同步），`clients/apps/desktop-workbench` 保持零 UI 与右侧面板布局重构，仅确保 `npm --prefix clients run check` 编译兼容全绿；Phase 2B-2（桌面工作台交互控件与右侧“子 Agent + 文件与 Diff 变更 + 缓存遥测”面板）保留至后续独立变更。
- **SC2**：在 `auriga-contract` 中建立向后兼容的 `HarnessCapabilities` 能力协商契约与五组超集控制原语（`SessionPromptParams.effort` / `ExternalSessionPromptParams.effort`、`session_steer`、`session_fork`、`session_revert`、`session_review`），同步导出 TypeScript 类型至 `clients/packages/contract-client/src/generated/contract.ts` 与 `clients/packages/contract-client/src/index.ts`、同步更新 `crates/contract/tests/fixtures/v1/wire_samples.json` 与正反双向类型测试（含 `// @ts-expect-error`），并保持零新增运行时外部依赖及旧版样本 100% 兼容解码。
- **SC3**：打通 `auriga-harness-driver::engines::codex_app_server`、`CodexAppServerBackend`、`HostHarnessAdapter` 与唯一根 `SessionActor` 的端到端超集控制闭环：精确支持 `effort`、活跃中 `turn/steer`（携 `expectedTurnId`、拒绝错误不破坏活跃回合）、`thread/fork`（建独立逻辑与原生会话）、`thread/revert`（按 `(turn_index -> native_turn_id)` 映射调用，遇 `-32601` 精准报错绝不盲调旧 `thread/rollback`，成功后换代推进 `timeline_generation` 并同步裁剪本地 `transcript.db` 历史而不修改磁盘工作区文件）及 `review/start`（支持四类审查目标并受看门狗统一监管），严守既有 `AccessScope` 权限矩阵（仅 `LocalOwner` 与 `RemoteClient`）与“不支持即明确返回 `CapabilityUnsupported`、绝不静默丢弃或虚报”边界。
- **SC4**：按照 `docs/architecture/protocol.md` 双向大载荷旁路红线，接入 `turn/diff/updated`、`item/fileChange/patchUpdated` 与 `thread/tokenUsage/updated` 实时遥测：控制流只传单文件预览 `<= 16 KiB` / 单帧预览合计 `<= 64 KiB` 的结构化 `FileDiff` 摘要，超限 Unified Diff 在控制面统一通过 `BlobLeasePort` 写入单会话受管只读 Diff Blob（`df-*` 保留前缀），支持桌面 `auriga-blob://` 与远程 `/api/access/v1/blobs/<blob-id>` 按需读取及 `SessionDeleteHard`/`SessionRevert` 清理；`transcript.db` 从 v4 单事务无损迁移至 v5（支持 v1..v4->v5 迁移及高版本只读零字节拒启）。
- **SC5**：保持 7-Crate 工作区单向依赖门禁（`auriga-harness-driver` 零 `auriga-contract`、`auriga-remote-gateway` 传递闭包仅依赖 `auriga-contract`、控制面四层单向约束），沉淀双轨 `DriverRegistry`/`HarnessDriverBackend` + `HarnessCapabilities` 接入范式文档至 `docs/architecture/`，并通过全工作区 `fmt`/`clippy`/测试、Mock 确定性集成测试、本机真实 `codex app-server --stdio` L6 探针、`npm run check:web` 与 `npm run check:spec`。

## What Changes

- **共享契约层（`auriga-contract` + `clients/packages/contract-client`）**：新增 `HarnessCapabilities`（含 `driverTrack`、`supportsEffort`、`supportedEfforts`、`supportsSteer`、`supportsFork`、`supportsRevert`、`supportsReview`、`supportsStructuredDiff`、`supportsUsageTelemetry`）、`FileDiffPayload` / `FileDiffEntry` / `FileDiffChangeKind`、`TurnUsagePayload` / `TokenUsageBreakdownWire`、`ReviewTargetWire` 与五组强类型会话超集指令及响应；向后兼容扩展 `HarnessDoctorEntry`、`HarnessRuntimeConfigItem`、`SessionSummary`、`SessionCreatedResult`、`TimelineItemKind`（`FileDiff`、`TurnUsage`）、`TimelineDelta` 与 `TimelineHistoryItem`；同步 `ts-rs` 契约与 `wire_samples.json`。
- **快照存储层（`auriga-transcript`）**：`transcript.db` 升级至 Schema v5，新增 `session_turn_anchors` 表，在 `transcript_events` 新增 `file_diff_json` 与 `usage_json` 列，新增保留前缀 `df-` 受管只读 Diff Blob（`storage_kind = "diff"`）写入与级联清理，并提供单事务 `revert_session_turns` 与 `record_turn_anchor`。
- **协议驱动层（`auriga-harness-driver`）**：`engines::codex_app_server` 新增 `effort`、`turn/steer`、`thread/fork`、`thread/revert`、`review/start` 请求与响应模型及 `turn/diff/updated`、`item/fileChange/patchUpdated`、`thread/tokenUsage/updated`、`thread/reverted` 防御性通知解析。
- **控制面与宿主装配层（`auriga-control-plane` + `auriga-host`）**：扩展 `HarnessPort`、`HarnessSessionHandle`、`HarnessStreamEvent`、`SnapshotWriteSink`、`SnapshotReadSource` 与 `BlobLeasePort`，在 `SessionActor`、`ingress`、`HostHarnessAdapter` 与 `CodexAppServerBackend` 中实现全链路定序、权限鉴权、Diff 阈值裁剪与 Blob 旁路外置、`revert` 换代同步与 `StreamReset` 下发。
- **工程与架构文档（`docs/architecture/`）**：补充超集控制指令协议与双轨驱动接入范式。

## Capabilities

### New Capabilities

（无）

### Modified Capabilities

- `client-protocol`：新增 `HarnessCapabilities` 能力协商契约、五组会话超集控制指令（`effort` / `steer` / `fork` / `revert` / `review`）、结构化 `FileDiff`（带受管 Blob 引用）与 `TurnUsage` 遥测载体及 TypeScript 双向同步。
- `acp-driver`：扩展 `codex app-server` 原生驱动与 `HostHarnessAdapter` 双轨能力矩阵，落地 `effort`、`turn/steer`、`thread/fork`、`thread/revert`、`review/start`、结构化 Diff/Usage 事件翻译及双轨接入范式沉淀。
- `session-execution`：扩展 `HarnessPort`/`HarnessSessionHandle` 与唯一根 `SessionActor` 串行状态机，实现超集写指令 `AccessScope` 鉴权、`(turn_index <-> native_turn_id)` 锚点跟踪、`SessionRevert` 换代与 `StreamReset` 广播及控制面 Diff Blob 阈值分流。
- `session-transcript`：将 `transcript.db` 从 v4 单事务迁移至 v5，支持 `session_turn_anchors`、事件 Diff/Usage 元数据持久化、`df-` 只读 Diff Blob 管理与 `revert_session_turns` 原子换代裁剪。

## Impact

- Rust crates：`crates/contract`、`crates/transcript`、`crates/harness-driver`、`crates/control-plane`、`crates/host`（及其集成测试）。`auriga-platform` 与 `auriga-remote-gateway` 保持零改动（`auriga-remote-gateway` 对控制流新帧与 `/blobs/df-*` 读取天然透明兼容）。
- TypeScript 客户端：`clients/packages/contract-client` 同步生成契约与导出；`clients/tests` 扩充契约类型检验；`clients/apps/desktop-workbench` 仅确保已有渲染/传输代码在新类型下编译无误（如 `mock-transport.ts` 补全新增必填元字段默认值），不开展 UI 改版。
- 文档：`docs/architecture/modules.md`、`docs/architecture/protocol.md`。

## Exploration

- **实机 Schema 对齐（`codex-cli 0.172.0`）**：已在本地执行 `codex app-server generate-json-schema` 核实真实 v2 方法与结构——回滚方法精确为 `thread/revert`（`{ threadId, beforeTurnId }`，明确不撤销磁盘文件）而非 `thread/rollback`；`turn/steer` 需要 `expectedTurnId` 且活跃回合不可插话时报错 `activeTurnNotSteerable`；`review/start` 接受 `delivery: "inline"` 与四类 `ReviewTarget`；`turn/diff/updated`、`item/fileChange/patchUpdated` 与 `thread/tokenUsage/updated` 提供聚合 Diff、单文件变更与含 `cachedInputTokens` 的明细。
- **用户已确认关键决策**：① 仅推进 Phase 2B-1（后端契约/控制面/驱动/Blob 旁路 + `ts-rs` 同步），暂不修改桌面工作台 UI；② 同时交付 `thread/fork` 与 `thread/revert`，回退时在本地 `transcript.db` 推进新 `timeline_generation` 并同步裁剪历史且明确不撤销磁盘文件；③ 长文件 Diff 采用“控制流 ≤ 16 KiB/文件（总计 ≤ 64 KiB）预览 + 超限写入只读受管 `df-` Blob 经 `auriga-blob` 按需拉取”；④ 基于最新 `origin/main`（`2b686bd6`）独立 worktree 实施，已合入的旧 worktree `codex-app-server-driver` 已清理。
- **术语与 ADR 核查**：`docs/glossary.md` 既有“展示快照库”“时间线代际（Generation）”“混合双轨控制面”“Blob 租约旁路”概念已覆盖核心术语；本次为 Issue #271 既有双轨路线下的正常演进，无新增违背现有 ADR 的拓扑变化。
