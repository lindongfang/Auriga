# Plan

## Execution Model

- 执行：主执行者统筹，`coder` 按 `WP1 → WP2 → WP3` 串行闭环并自测各子包，集成完成后交由独立 `tester`（不继承开发对话）与独立 `reviewer`（不继承开发对话）针对同一干净本地功能分支 `commit SHA` 并行门禁。
- 隔离：独立 `git worktree` 位于 `D:\Project\Auriga\.worktrees\fix-queued-prompt-lifecycle`（分支 `fix/queued-prompt-lifecycle`，基于 `origin/main`），独立 Cargo 构建目录 `$env:CARGO_TARGET_DIR = 'D:\Project\Auriga\.target-wt\fix-queued-prompt-lifecycle'`，严禁修改主工作区任何文件。
- 门禁：仅设两道独立门禁——① 编码前门禁（`verify-suite.mjs` 与 `npm run check:spec` 通过后，由独立 `reviewer` 按绑定 `[Lens-*]` 靶点审阅 6 份产物并达成收敛 `passed`）；② 集成交付门禁（锁定干净 `commit SHA` 后由独立 `tester` 与 `reviewer` 并行验收与检视）。

## Parallel Assessment

- `WP1`（协议契约与快照读写）定义了 `UserPromptStatus`、`TimelineDelta.prompt_status` 与 `TimelineHistoryItem.prompt_status`，是 `WP2`（控制面终态留痕）与 `WP3`（前端投影与渲染）的公共前置依赖，因此采取 `WP1 → WP2 → WP3` 串行推进。
- 各工作包在同一个隔离 worktree 内按序提交前验证，无并发写冲突；集成门禁阶段 `tester` 与 `reviewer` 针对固定 `commit SHA` 只读/隔离并行执行。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | 扩展 `UserPromptStatus` 协议契约、同步 TS/JSON Schema/`v1` 样本及 `transcript.db` 快照读写透传（覆盖 `PROT-004`、`PROT-005`、`PROT-025`） | none | coder | `crates/contract/src/lib.rs`, `crates/contract/tests/fixtures/v1/wire_samples.json`, `clients/packages/contract-client/src/generated/contract.ts`, `schemas/protocol/v1/auriga-protocol.v1.schema.json`, `crates/transcript/src/store.rs`, `crates/host/src/snapshot_adapter.rs` | `UserPromptStatus` 枚举、可选 `prompt_status` 字段、生成 TS/Schema 与快照透传代码、协议与快照单测及注释同步 | `cargo test -p auriga-contract -p auriga-transcript --all-targets --all-features --locked` |
| WP2 | 收口 `Blob` 认领至 `SessionActor` 并实现取消/失败/派发失败/停机队列排空终态留痕及真库集成验收（覆盖 `SESS-009`、`SESS-010`、`SESS-020`、`SESS-021`） | WP1 | coder | `crates/control-plane/src/app/mod.rs`, `crates/control-plane/src/domain/session_hub.rs`, `crates/control-plane/src/tests.rs`, `crates/host/tests/` | `SessionHub::with_blob_lease`、`claim_prompt_attachments`、`drain_queued_prompts_as_cancelled`、`reserved_turns_after_active` 修复及控制面单测、宿主真库集成测试（含先 Red Check 后绿灯）与实现注释 | `cargo test -p auriga-control-plane -p auriga-host --all-targets --all-features --locked` |
| WP3 | 前端投影器透传 `promptStatus`、桌面端 `MessageCard` 取消排队徽章与样式、`mock-transport` 及双内核 E2E 闭环（覆盖 `PROT-025` 前端类型部分、`WKBN-003`、`WKBN-004`、`WKBN-018`） | WP1 | coder | `clients/packages/contract-client/src/timeline.ts`, `clients/apps/desktop-workbench/src/components/timeline/MessageCard.tsx`, `clients/apps/desktop-workbench/src/styles/tokens.css`, `clients/apps/desktop-workbench/src/workbench/mock-transport.ts`, `clients/tests/` | `ProjectedTimelineItem.promptStatus`、`MessageCard` 零 `innerHTML` 徽章渲染、TS 类型正反断言、Vitest 单测及 Playwright 双内核 E2E 用例 | `npm run check:web` |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 冻结跨端协议 `UserPromptStatus`、TS/JSON Schema 与快照透传契约 | `cargo test -p auriga-contract -p auriga-transcript --locked` |
| 2 | WP2 | 消费 `WP1` `UserPromptStatus` 与快照持久化，落地控制面核心修复及真库集成测试 | `cargo test -p auriga-control-plane -p auriga-host --all-targets --all-features --locked` |
| 3 | WP3 | 消费 `WP1` 生成的 `contract.ts` 与协议语义完成投影与 UI/E2E，最终全量集成验证 | `npm run check:spec` + `npm run check:web` + `npm run check:rust` |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `npm run check:spec`（工作区 `D:\Project\Auriga\.worktrees\fix-queued-prompt-lifecycle`） | OpenSpec 全部活动/归档规范、`spec-driven` Schema 与 `verify-suite.mjs` 100% 通过（退出码 `0`） |
| PV2 | `npm run check:web`（工作区 `D:\Project\Auriga\.worktrees\fix-queued-prompt-lifecycle`） | 覆盖 `PROT-025`（前端类型）、`WKBN-003`、`WKBN-004`、`WKBN-018`：静态检查、`eslint-plugin-solid`、安全/边界测试、Vitest 单测、桌面构建及 Playwright Chromium + WebKit 双内核 E2E 全绿（退出码 `0`） |
| PV3 | `npm run check:rust`（工作区 `D:\Project\Auriga\.worktrees\fix-queued-prompt-lifecycle`，设置隔离 `$env:CARGO_TARGET_DIR`） | 覆盖 `PROT-004`、`PROT-005`、`PROT-025`（Rust/Schema）、`SESS-009`、`SESS-010`、`SESS-020`、`SESS-021`：前端构建、`cargo fmt --check`、`clippy -D warnings`、全工作区单测/集成测试（含 `workspace_dependency_rules`）与 doc-test 全绿（退出码 `0`） |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁（`proposal.md`、`specs/`、`design.md`、`tests.md`、`plan.md`、`tasks.md`） | 独立 `reviewer`（不继承开发对话） | `[Lens-Contract]` `[Lens-Security]` `[Lens-Frontend]`：协议向后兼容与开放枚举、`SessionActor` 串行定序与 `BlobLeasePort` 边界、`turn_index` 与 `reserved_turns_after_active` 状态机不变量、SolidJS 零 `innerHTML` 与测试覆盖真伪 | `verify-suite.mjs --change fix-queued-prompt-lifecycle` 与 `npm run check:spec` 通过，且 R1/R2 无未闭环 `blocker`/`major` | passed | `R1 -> R2 (clean-pass)`：R1 `F-PRE-01`–`F-PRE-04` 已修复并由 R1 销单关闭；R2 冷启动收敛审零新增有效高危，放行进入编码（`verify-suite.mjs` 与 `npm run check:spec` 全绿） |
| 集成交付门禁（受测集成 `commit SHA`） | 独立 `reviewer`（不继承开发对话） | `[Lens-Contract]` `[Lens-Security]` `[Lens-Frontend]`：核查 `origin/main..<tested-sha>` 全量改动、无 `unwrap`/`expect`、依赖单向门禁、跨端 TS/Schema 零漂移、前端防 XSS/双内核边界及测试真实性 | 全部有效高危问题达成受控两步收敛闭环 | pending | 待锁定干净 `commit SHA` 后与独立 `tester` 并行执行 |

## Main E2E

```yaml
mode: required
```

- 真实入口：`clients/` 下 Playwright 驱动桌面工作台（`@auriga/desktop-workbench`），在 `chromium`（Blink）与 `webkit`（WebKit）双内核、标准与 `390×600` 窄视口运行 `npm --prefix clients run test:e2e`（覆盖 `desktop-workbench.spec.ts` 与 `desktop-smoke.spec.ts`）；后端真库端到端链路通过 `crates/host/tests/` 真实 `HeadlessHost` + `TranscriptStore`（`transcript.db` v4 + `blobs/`）+ `mock_acp_harness` 验证。
- 数据隔离与清理：Playwright E2E 仅运行于内存浏览器隔离上下文并自动清理浏览器页面；Rust 真库集成测试使用独立临时 `TempDir`（隔离 `control.db`、`transcript.db`、`blobs/`），测试收尾确定性调用 `HeadlessHost::shutdown()` 并核对子进程退出。

## Risks

- `handle_cancel` 立即将队列项写入时间线后，前序运行回合的 `TurnFinished` 滞后到达时可能产生 `turn_index` 冲突 → 通过 `ActorContext::reserved_turns_after_active` 记录已预占轮次数，在 `advance_turn_past_active()` 时一次性越过已占轮次。
- 出队派发时若再次调用 `claim_for_session` 会因附件已在入队时转正（`is_ephemeral = 0`）而报错 → 仅在入队和直发时传入 `claim_owner: Some(&submitted_by)` 认领，出队派发传入 `None` 跳过二次认领。
- 物理主机仅 Windows，Linux/macOS 三平台编译及双内核矩阵需由 GitHub Actions CI 覆盖 → 本地全量执行 Windows Rust + Chromium/WebKit 检查，未执行的 Linux/macOS 平台实测项在交付结果中如实标记 `not-run`。

## Handoff

- 开发工作区路径：`D:\Project\Auriga\.worktrees\fix-queued-prompt-lifecycle`（分支 `fix/queued-prompt-lifecycle`，严禁修改主工作区 `D:\Project\Auriga`）。
- 隔离构建目录：`$env:CARGO_TARGET_DIR = 'D:\Project\Auriga\.target-wt\fix-queued-prompt-lifecycle'`。
- 受测交接原则：完成 `1.1`–`1.3` 后保持 `tasks.md` `2.1` 为 `- [ ]`，提交干净本地 `commit SHA`，交由独立 `tester` 与 `reviewer` 并行验收/检视；原始日志写入被忽略的 `testing/runs/fix-queued-prompt-lifecycle/`。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| F-PRE-01 | R1 pre-code reviewer | major | working-tree | `design.md` 为 `UserPromptStatus` 同时指定了 `derive(schemars::JsonSchema)` 与 `impl_open_enum_json_schema!`，会引起 `JsonSchema` 重复实现编译失败 | working-tree (pre-code) | closed | R1 reviewer 复核通过并销单 |
| F-PRE-02 | R1 pre-code reviewer | major | working-tree | `tests.md` `SESS-020` 预期结果 ④ 中 `payload_json` 字段名误写为 snake_case `"prompt_status"`，实际 `TimelineDelta` 为 camelCase `"promptStatus"` | working-tree (pre-code) | closed | R1 reviewer 复核通过并销单 |
| F-PRE-03 | R1 pre-code reviewer | minor | working-tree | `design.md` 未明确 `mock-transport.ts` 在 `wasRunning === true` 时应压入模拟排队缓冲而不提前 `emitStreamDelta` | working-tree (pre-code) | closed | R1 reviewer 复核通过并销单 |
| F-PRE-04 | R1 pre-code reviewer | minor | working-tree | `design.md` Decision 2 需补全 `merge_into_batch` 与 `resolve_merged_anchor_payload` 对 `prompt_status` 的透传合并规则 | working-tree (pre-code) | closed | R1 reviewer 复核通过并销单 |

## Verification Results

- 受测版本：待锁定受测集成 `commit SHA`
- 执行者与环境：待执行（Windows 11 / PowerShell 5.1）
- 验证命令及退出码：待执行

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| PROT-004 | - | - | not-run | 待执行 |
| PROT-005 | - | - | not-run | 待执行 |
| PROT-025 | - | - | not-run | 待执行 |
| SESS-009 | - | - | not-run | 待执行 |
| SESS-010 | - | - | not-run | 待执行 |
| SESS-020 | - | - | not-run | 待执行 |
| SESS-021 | - | - | not-run | 待执行 |
| WKBN-003 | - | - | not-run | 待执行 |
| WKBN-004 | - | - | not-run | 待执行 |
| WKBN-018 | - | - | not-run | 待执行 |

- 未执行项与已知限制：待执行
- 问题关闭依据：none
