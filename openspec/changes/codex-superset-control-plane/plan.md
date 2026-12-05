# Plan

## Execution Model

- 执行：按 `WP1 -> WP2 -> WP3 -> WP4` 在独立 worktree `D:\Project\Auriga\.worktrees\codex-superset-control-plane`（分支 `feat/codex-superset-control-plane`，基线 `2b686bd6`）串行推进；编码前先完成 6 份产物（其中 `tests.md` 委派独立 `tester` 子会话起草）与独立 `reviewer` 编码前门禁，门禁 `passed` 后再动源码。
- 隔离：`tests.md` 由不继承开发对话的独立 `openspec_tester` 子会话起草；主执行者在获得编码授权后担任 `coder` 按 `WP1..WP4` 推进；编码前与集成交付两道门禁均由独立 `reviewer`/`tester` 子会话审阅验收。
- 门禁：遵守 `openspec/config.yaml` 仅设两道独立门禁——① 编码前门禁；② 集成交付门禁（绑定单一干净 Git `commit SHA`）。

## Parallel Assessment

- `WP1` 定义 `auriga-contract` 共享超集契约与 `auriga-transcript` v5 迁移、Diff Blob 写入与原子回退存储原语，是 `WP2`/`WP3` 的共同编译前置；
- `WP2` 在 `auriga-harness-driver` 扩展 `codex_app_server` 原生超集 RPC 与遥测模型；`WP3` 依赖 `WP1` + `WP2` 导出类型打通控制面 `SessionActor`/`ingress` 与宿主 `CodexAppServerBackend`；
- `WP4` 依赖前三个包闭环后同步 `ts-rs` 契约、补充跨进程 Mock 与本机 L6 探针验收并沉淀架构范式文档。因此按 `WP1 -> WP2 -> WP3 -> WP4` 串行推进最简洁高效。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | 扩展 `auriga-contract`（`HarnessCapabilities`、五组超集指令/响应、`FileDiff`、`TurnUsage`、`wire_samples.json`）与 `auriga-transcript`（v5 单事务迁移、`session_turn_anchors`、`df-` 只读 Diff Blob 与 `revert_session_turns` 原子裁剪） | none | coder | `crates/contract/src/`, `crates/contract/tests/`, `crates/transcript/src/`, `crates/transcript/tests/` | 强类型超集契约、v1 样本更新、v5 存储引擎及单元/集成测试 | `cargo test -p auriga-contract --locked; cargo test -p auriga-transcript --locked` |
| WP2 | 扩展 `auriga-harness-driver::engines::codex_app_server` 支持 `effort`、`turn/steer`、`thread/fork`、`thread/revert`（含 `-32601` 禁止降级 `thread/rollback`）、`review/start`、`error.data` 白名单（`activeTurnNotSteerable`）脱敏透传与 `turn/diff/updated`/`item/fileChange/patchUpdated`/`thread/tokenUsage/updated`/`thread/reverted` 防御性解析及脱敏 | WP1 | coder | `crates/harness-driver/src/engines/codex_app_server/`, `crates/harness-driver/src/error.rs`, `crates/harness-driver/src/transport/router.rs`, `crates/harness-driver/src/lib.rs`, `crates/harness-driver/tests/` | Codex v2 原生超集客户端、白名单错误透传、通知解码器及跨进程驱动测试 | `cargo test -p auriga-harness-driver --locked` |
| WP3 | 扩展 `auriga-control-plane`（`HarnessPort`/`HarnessSessionHandle`/`SnapshotWriteSink`/`BlobLeasePort`、`IndexedStreamCoalescer::clear`、`AnchorMeta` 与 `ReplayRing` 载荷、唯一根 `SessionActor` 锚点映射/超集指令定序/`SessionRevert` 优先热句柄回退换代 `StreamReset`、控制面 `16 KiB`/`64 KiB` Diff 裁剪与 `df-` Blob 旁路、`AccessScope` 权限隔离）与 `auriga-host`（`CodexAppServerBackend`/`AcpBackend`/`HostHarnessAdapter` 能力诚实声明与诊断联动、`blob_bridge` 禁 `df-` 与 `snapshot_adapter` v5 适配） | WP1, WP2 | coder | `crates/control-plane/src/`, `crates/host/src/harness_adapter/`, `crates/host/src/snapshot_adapter.rs`, `crates/host/src/blob_read.rs` | 全链路控制面状态机、宿主双轨后端超集适配与对应单元测试 | `cargo test -p auriga-control-plane --locked; cargo test -p auriga-host --lib --locked` |
| WP4 | 同步生成 `@auriga/contract-client` TypeScript 契约与类型检查、在 `auriga-host/tests/` 落地全链路 Mock 集成测试（`effort`/`steer`/`fork`/`revert`/不改磁盘/Diff Blob 拉取/`Usage`/越权拦截）与本机真实 `codex app-server --stdio` L6 超集探针、补全双轨 `DriverRegistry` 范式文档并跑全量工作区与规范校验 | WP1, WP2, WP3 | coder | `clients/packages/contract-client/`, `clients/tests/`, `clients/apps/desktop-workbench/src/workbench/mock-transport.ts`, `crates/host/tests/`, `docs/architecture/modules.md`, `docs/architecture/protocol.md` | 同步的 `contract.ts`、正负向 TS 类型测试、全栈 Mock + L6 验收套件及架构文档 | `npm run check:web; cargo test -p auriga-host --test workspace_dependency_rules --locked; cargo test --workspace --locked` |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 冻结最底层跨端契约与 `transcript.db` v5 持久化边界 | `cargo test -p auriga-contract --locked; cargo test -p auriga-transcript --locked` |
| 2 | WP2 | 基于稳定契约边界完成 L2 Codex 原生协议超集扩展（保持零依赖 `auriga-contract`） | `cargo test -p auriga-harness-driver --locked` |
| 3 | WP3 | 接入控制面与宿主适配器，打通唯一根串行状态机、Diff Blob 旁路与能力诚实声明 | `cargo test -p auriga-control-plane --locked; cargo test -p auriga-host --lib --locked` |
| 4 | WP4 | 同步 TypeScript 契约、运行端到端 Mock/真实 L6 集成验收、验证工作区单向门禁与前端零报错编译 | `npm run check:spec; npm run check:web; cargo fmt --all -- --check; cargo clippy --workspace --all-targets --all-features --locked -- -D warnings; cargo test --workspace --locked` |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `node testing/suites/verify-suite.mjs --change codex-superset-control-plane` & `npm run check:spec`（worktree 根） | 6 产物结构、四列需求映射 100% 覆盖、ID 唯一性及链接合法性全部通过 |
| PV2 | `cargo test -p auriga-contract --locked; cargo test -p auriga-transcript --locked; cargo test -p auriga-harness-driver --locked`（worktree 根） | 覆盖 `PROT-024..026`、`TRNS-022..023` 与 `ACP-039..040` 协议/存储用例 |
| PV3 | `cargo test -p auriga-control-plane --locked; cargo test -p auriga-host --test workspace_dependency_rules --locked; cargo test -p auriga-host --test codex_acp_interop --locked; cargo test -p auriga-host --test codex_app_server_interop --locked`（worktree 根） | 覆盖 `SESS-020..022`、7-Crate 单向依赖、`auriga-platform` 零非授权侵入、既有 ACP 与 Phase 2A/2B 端到端集成校验 |
| PV4 | `npm run check:web` & `cargo fmt --all -- --check` & `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings` & `cargo test --workspace --locked`（worktree 根） | 覆盖 `PROT-027`（`contract.ts` 零漂移与 TypeScript 严格校验）及全工作区无警告通过 |
| PV5 | `cargo test -p auriga-host --locked --test codex_app_server_interop -- --ignored --test-threads=1`（worktree 根） | 覆盖 `ACP-041` 本机真实 `codex-cli 0.172.0` `codex app-server --stdio` L6 超集探针（缺前提时显式 `panic!` 阻断假阳性并按子探针独立记 `not-run`） |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁（方案与用例靶向审阅） | 独立 `reviewer` 子会话（不继承开发与 `tests.md` 起草对话） | `[Lens-Contract]`（`HarnessCapabilities`、5 组超集指令、`thread/revert` 对齐实机 Schema 绝不盲降级 `thread/rollback`、`ts-rs` 同步）、`[Lens-Platform]`（`transcript.db` v1–v4->v5 单事务升级与高版本零字节拒启、仅删独占 `df-` Blob 零误删共享对象）、`[Lens-Security]`（`AccessScope` 权限隔离、`expectedTurnId` 由服务端权威持握、`df-` 保留前缀防抢占、Diff/路径/提示词零日志泄漏） | `verify-suite.mjs --change codex-superset-control-plane` 与 `npm run check:spec` 通过且无未闭环 `blocker`/`major` | passed | R1 -> R2 (收口通过)：R1 (`6921a5a6`) 检出 3 blocker (`R1-Platform-01..03`)、3 major (`R1-Contract-01..02`, `R1-Security-01`)、3 minor 经修订及 R1 复核全关闭；R2 冷启动 (`79ce7500`) 检出 1 点状 major (`R2-Contract-01`) 并同会话增量核销关闭 |
| 集成交付门禁（绑定受测集成 `commit SHA`） | 独立 `reviewer` 子会话（不继承开发对话） | `[Lens-Contract]`、`[Lens-Platform]`、`[Lens-Security]`，核查最终集成 `diff`、`SessionRevert` 换代与磁盘文件零改写、Diff Blob 阈值分流与鉴权读取、Red Check 证据及新增用例断言防假阳性 | 全部有效高危问题达成两步收敛闭环且 `Verification Results` 与实际产出一致 | pending | 待实施完成后锁定本地集成 `commit SHA` 交付 |

## Main E2E

```yaml
mode: required
```

端到端验收覆盖两层：
1. **自动化端到端（`L5`，Mock 子进程）**：在隔离临时 `--data-dir`、`--log-dir` 与工作区下启动完整 `HeadlessHost` -> `ControlPlaneApp` -> `SessionActor` -> `HostHarnessAdapter` -> `CodexAppServerBackend` -> 真实跨进程 Mock `codex app-server`，端到端验证 `HarnessCapabilities` 宣告、带 `effort` 提示词与拦截、活跃 `steer`（与 `activeTurnNotSteerable` 拒收不破流）、`fork` 派生独立会话、`revert` 跨轮回退换代 `StreamReset` 与磁盘工作区零修改、`review` 内联执行及超限 `FileDiff` 经 `auriga-blob://`/远程 `/blobs/df-*` 按需拉取与 `TurnUsage` 持久恢复；
2. **本机真实端到端探针（`L6`，真实 `codex app-server --stdio`）**：在隔离临时目录下直连本机 `codex-cli 0.172.0` 验证真实原生会话超集能力与停机进程/临时资源归零。

## Risks

- **高频 `turn/diff/updated` 通知造成高频磁盘 I/O 与 Blob 膨胀** → 控制面采用确定性内容哈希 `df-<sha256前32位hex>` 幂等写盘去重，相同补丁不重复写入磁盘，并在 `SessionRevert` 与 `SessionDeleteHard` 时精准引用计数清理独占 Blob。
- **`SessionRevert` 下行成功与本地快照事务失败失步** → 在 `SessionActor` 串行队列内先执行下行 `thread/revert`，确认成功后再排空前序异步写队列执行单一 SQLite 事务回退；若下行失败则立即中止返回错误，保持原代际与历史完全不变；若回退失败则显式报错不伪造新代际。
- **Phase 2B-1 契约扩展意外破坏前端未修改组件编译** → 仅在 `clients/apps/desktop-workbench` 针对新增必填字段做最小兼容赋值（零 UI 结构/交互改动），通过 `npm run check:web` 全量严格编译门禁验证。

## Handoff

- 仓库与分支：`D:\Project\Auriga\.worktrees\codex-superset-control-plane`（分支 `feat/codex-superset-control-plane`，基线 `2b686bd6`）。
- 关联规则：`AGENTS.md`、`openspec/config.yaml`、`openspec/role/{tester,reviewer}.md`、变更目录 `openspec/changes/codex-superset-control-plane/` 与被 `.gitignore` 忽略的原始日志目录 `testing/runs/codex-superset-control-plane/`。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| R1-Contract-01 | R1 pre-code reviewer (`6921a5a6`) | major | pre-code | `turn/diff/updated` 与 `item/fileChange/patchUpdated` 互斥锚点未定型、缺 `move_path` (`snake_case`)、缺 `cacheWriteInputTokens` 默认与 `u64` 钳位规范 | pre-code | closed | 已修订 `design.md` D1/D2/D3 与 `tests.md` `ACP-039`，经 R1 (`6921a5a6`) 复核关闭 |
| R1-Contract-02 | R1 pre-code reviewer (`6921a5a6`) | major | pre-code | `CodexHarnessSessionHandle::steer` 走 `self.prompts` 阻塞通道死锁，且 `map_codex_driver_error` 将业务拒收统一错判为 `InternalUnavailable` | pre-code | closed | 已在 `design.md` D2/D3 明确直连并发发送与 `-32601`/`activeTurnNotSteerable` 细化映射，经 R1 复核关闭 |
| R1-Platform-01 | R1 pre-code reviewer (`6921a5a6`) | blocker | pre-code | 热会话 `self.harness` 持常驻进程时未在 `HarnessSessionHandle` 暴露 `revert_thread`，另起短连回退导致内存线程失步 | pre-code | closed | 已在 `design.md` D3 及 `specs/session-execution/spec.md`、`tests.md` `SESS-021` 固化热句柄优先+冷回退边界，经 R1 复核关闭 |
| R1-Platform-02 | R1 pre-code reviewer (`6921a5a6`) | blocker | pre-code | `StreamReset` 未清 `IndexedStreamCoalescer`、`AnchorMeta`/`ReplayRing` 漏计 `file_diff`/`turn_usage`、`flush_pending_keep_dirty` 吞错及脏标未清 | pre-code | closed | 已在 `design.md` D3 及 `specs/session-execution/spec.md`、`tests.md` `SESS-021` 补全清空、计费与错误策略，经 R1 复核关闭 |
| R1-Platform-03 | R1 pre-code reviewer (`6921a5a6`) | blocker | pre-code | 共享 CAS `df-` 绑定单会话 `root_session_id` 冲突、`revert_session_turns` 漏保留 `attachment` 附件且未清内存 `gap_sessions` | pre-code | closed | 已在 `design.md` D4 与 `tests.md` `TRNS-023` 修正为 `root_session_id = NULL`、SQL 保留附件与清内存缺口，经 R1 复核关闭 |
| R1-Platform-04 | R1 pre-code reviewer (`6921a5a6`) | minor | pre-code | `storage_stats` 对 `df-` 引用了不存在的统计字段名 | pre-code | closed | 已在 `design.md` D4 与 `tests.md` `TRNS-023` 统一归入既有 `blobs_offloaded_text_bytes`，经 R1 复核关闭 |
| R1-Platform-05 | R1 pre-code reviewer (`6921a5a6`) | minor | pre-code | `HostHarnessAdapter` 诊断与配置快照仅硬编码 `acp_backend` 未联动原生轨能力 | pre-code | closed | 已在 `design.md` D2 第 3 点补明按选轨探测并导出能力，经 R1 复核关闭 |
| R1-Security-01 | R1 pre-code reviewer (`6921a5a6`) | major | pre-code | `blob_bridge` 未拦截 `df-` 附件前缀且 `SessionSteer` 缺权威 `grant.client_id()` 认领绑定断言 | pre-code | closed | 已在 `design.md` D3/D4 与 `tests.md` `SESS-020`/`SESS-022` 补全 `df-` 防线与鉴权绑定断言，经 R1 复核关闭 |
| R1-Security-02 | R1 pre-code reviewer (`6921a5a6`) | minor | pre-code | 权限变体名误写 `RemoteCollaborator`（真实为 `AccessScope::RemoteClient`） | pre-code | closed | 已全仓产物统一更正为 `AccessScope::RemoteClient`，经 R1 复核关闭 |
| R2-Contract-01 | R2 pre-code reviewer (`79ce7500`) | major | pre-code | `connection.rs` 丢弃 `error.data` 且 `sanitize_codex_rpc_error` 覆写非 `-32601`/非风控错误信息，致 `activeTurnNotSteerable` 无法上透至 `map_codex_driver_error` | pre-code | closed | 已修订 `design.md` D2、`plan.md`/`tasks.md` WP2 与 `tests.md` `ACP-039` 明确白名单透传及 `-32000`+`error.data` 验证，经 R2 同会话 (`79ce7500`) 复核关闭 |

## Verification Results

（待编码前门禁通过并完成 `WP1..WP4` 后记录受测 `commit SHA` 及独立验收摘要）
