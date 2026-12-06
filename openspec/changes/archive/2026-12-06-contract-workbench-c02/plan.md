# Plan

## Execution Model

- 执行：主执行者统筹，`coder` 按 `WP1 → WP2 → WP3` 串行闭环并自测各子包；集成完成后锁定隔离工作树分支 `feat/contract-workbench-c02` 干净 Git `commit SHA`，交由独立 `tester`（不继承开发对话）与独立 `reviewer`（不继承开发对话）针对同一 `commit SHA` 并行门禁。
- 隔离：工作树位于 `.worktrees/contract-workbench-c02`（分支 `feat/contract-workbench-c02`，基于 `origin/main`），独立构建目录为 `.target-wt/contract-workbench-c02`；严禁触碰主工作区 `D:\Project\Auriga` 中未提交的 `workbench-shell-f01` 改动，严禁修改 `main` 与执行 `git push`。
- 门禁：仅设两道独立门禁——① 编码前门禁（`verify-suite.mjs` 与 `npm run check:spec` 通过后，独立 `reviewer` 按绑定 `[Lens-Contract]` `[Lens-Security]` 审阅 6 份产物并达成收敛 `passed`）；② 集成交付门禁（锁定干净 `commit SHA` 后由独立 `tester` 与 `reviewer` 并行验收与检视）。

## Parallel Assessment

- `WP1`（`crates/contract` 与 TS / JSON Schema 生成产物）定义全部新增跨端类型与常量，是 `WP2`（`crates/control-plane` 占位路由与流合并及全工作区结构体字段对齐）与 `WP3`（前端类型测试与 `mock-transport` 兼容适配）的公共前置依赖，因此采取 `WP1 → WP2 → WP3` 串行推进。
- 集成门禁阶段 `tester` 与 `reviewer` 针对同一锁定 `commit SHA` 只读/隔离并行执行。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | 冻结 `C-02` 跨端协议契约、自定义脱敏 `Debug`、同步生成 `contract.ts` / JSON Schema 及 `v1` 双模式样本回归（覆盖 `PROT-033`、`PROT-034`、`PROT-035` 契约部分） | none | coder | `crates/contract/src/lib.rs`, `crates/contract/tests/fixtures/v1/wire_samples.json`, `clients/packages/contract-client/src/generated/contract.ts`, `schemas/protocol/v1/auriga-protocol.v1.schema.json`, `schemas/protocol/v1/README.md` | 阈值常量、新增/扩展契约类型、`44` 变体 `CommandPayload`/`CommandResponse`、闭合 `ElicitationDecisionInput`、脱敏 `Debug`、Rust 单元测试、导出产物及中文注释 | `cargo test -p auriga-contract --all-targets --all-features --locked` |
| WP2 | 在 `crates/control-plane` 为 3 条新指令设置 `command_durability` 与准入占位路由、在 `ingress/session.rs` 流合并透传 `plan_checklist`/`elicitation_card`，并补齐 `crates/control-plane`/`crates/transcript`/`crates/host` 结构体字段与单测（覆盖 `PROT-033`–`PROT-035` 控制面部分） | WP1 | coder | `crates/control-plane/src/`, `crates/transcript/src/`, `crates/transcript/tests/`, `crates/host/src/`, `crates/host/tests/` | 幂等持久级别、控制面准入/占位分支、增量流合并透传、全仓结构体字面量对齐与控制面单测 | `cargo test -p auriga-control-plane -p auriga-transcript -p auriga-host --all-targets --all-features --locked` |
| WP3 | 补齐前端 `clients/tests/contract-types.test.ts` 正负向类型断言与 `mock-transport.ts` 最小占位分支兼容（覆盖 `PROT-035` 前端部分） | WP1 | coder | `clients/tests/contract-types.test.ts`, `clients/apps/desktop-workbench/src/workbench/mock-transport.ts` | 正负向 `// @ts-expect-error` 类型断言、`mock-transport` 新指令占位响应与前端全量检查（零 UI 重构） | `npm run check:web` |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 冻结 `auriga-contract` 单一真源并导出 `contract.ts` / JSON Schema | `cargo test -p auriga-contract --all-targets --all-features --locked` |
| 2 | WP2 | 消费 `WP1` 契约结构体落实控制面占位桩、流合并透传与全仓编译适配 | `npm run check:rust` |
| 3 | WP3 | 消费 `WP1` 生成的 `contract.ts` 完成类型测试与前端全量回归 | `npm run check:spec` + `npm run check:web` + `npm run check:rust` |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `npm run check:spec`（工作区 `.worktrees/contract-workbench-c02`） | OpenSpec 全部活动/归档规范、`spec-driven` Schema 与 `verify-suite.mjs` 100% 通过（退出码 `0`） |
| PV2 | `npm run check:web`（工作区 `.worktrees/contract-workbench-c02`） | 覆盖 `PROT-035` 前端类型正负向断言、`check:static`、`test:unit`、`vite build` 及既有 Playwright 双内核回归（退出码 `0`） |
| PV3 | `npm run check:rust`（工作区 `.worktrees/contract-workbench-c02`） | 覆盖 `PROT-033`–`PROT-035`（Rust/TS/Schema 零漂移）：`build:web`、`cargo fmt --check`、`clippy -D warnings`、全工作区单测/集成测试含 `workspace_dependency_rules` 与 `doctest` 全绿（退出码 `0`） |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁（`proposal.md`、`specs/`、`design.md`、`tests.md`、`plan.md`、`tasks.md`） | 独立 `reviewer`（不继承开发对话） | `[Lens-Contract]` `[Lens-Security]`：协议向后兼容默认值、闭合安全枚举 `ElicitationDecisionInput` 失败关闭、脱敏 `Debug` 全覆盖、`128 KiB` 内联 + `512 KiB` Blob 旁路设计、控制面 `SessionWriteToken`/`ClientReadToken` 准入与 `ts-rs`/Schema 一致性 | `verify-suite.mjs --change contract-workbench-c02` 与 `npm run check:spec` 通过，且 R1/R2 无未闭环 `blocker`/`major` | passed | `R1 (blocker=0, major=0, minor=3 已吸收) -> passed`：已吸收 `F-MIN-01`（`AnchorMeta` 与 `Replace` 语义）、`F-MIN-02`（`tag = "kind"` 表述）与 `F-MIN-03`（`CommandResponse` 44 分支断言与 `mock-transport` 本地/远程双路由对齐），放行进入编码 |
| 集成交付门禁（受测集成 `commit SHA`） | 独立 `reviewer`（不继承开发对话） | `[Lens-Contract]` `[Lens-Security]`：核查 `origin/main..<tested-sha>` 全量 diff、无 `unwrap`/`expect`、依赖单向门禁、跨端 TS/JSON Schema 零漂移、自定义 `Debug` 脱敏实证、占位路由权限保护及前端正负向类型断言真伪 | 全部有效高危问题达成受控两步收敛闭环 | passed | `R1 (clean-pass on 46c7ab14)`：针对 `origin/main..46c7ab14ed40b7514922ce5e3d85f3fa1ef41a64` 只读检视，**0 `blocker` / 0 `major` / 0 `minor`**，确认脱敏 `Debug` 矩阵、闭合 `ElicitationDecisionInput`、控制面准入与流合并透传全量合规，放行归档 |

## Main E2E

```yaml
mode: not-applicable
reason: no-user-surface
basis: "本变更严格限定为 Wave 0 跨端协议契约、控制面占位桩与跨端类型生成，不新增或重构任何用户界面视图与交互流程；Playwright 既有桌面工作台回归仍通过 npm run check:web 执行以确认向后兼容。"
alternative_checks:
  - "cargo test -p auriga-contract --all-targets --all-features --locked（验证全部协议编解码、v1 内联+Blob 双模式样本、脱敏 Debug 及 ts_bindings / json_schema 零漂移）"
  - "npm run check:rust（验证控制面占位路由、权限裁剪、时间线流合并透传、全工作区 clippy 与 workspace_dependency_rules 依赖门禁）"
  - "npm run check:web（验证 @auriga/contract-client 强类型正负向编译断言、静态检查、Vitest 单测及既有桌面端零回归）"
  - "npm run check:spec（验证 OpenSpec 规格与测试覆盖 100% 合规）"
```

## Risks

- 本变更在 `TimelineDelta` 与 `TimelineHistoryItem` 新增 2 个可选字段（`plan_checklist`、`elicitation_card`），需通过全工作区 Rust 编译定位全部结构体字面量构造并同步补齐 `None`；`transcript.db` SQLite 表结构不在本变更改动范围。
- 物理测试环境为 Windows，Linux 与 macOS 平台构建由 GitHub Actions CI 覆盖，本地未执行部分在交付记录中如实标记 `not-run`。

## Handoff

- 分支：`feat/contract-workbench-c02`（位于独立工作树 `.worktrees/contract-workbench-c02`，严禁触碰主工作区未提交改动，严禁 `git push`）。
- 受测交接原则：完成 `1.1`–`1.3` 后保持 `tasks.md` `2.1` 为 `- [ ]`，提交干净本地 `commit SHA`，交由独立 `tester` 与 `reviewer` 并行验收/检视；原始日志写入被忽略的 `testing/runs/contract-workbench-c02/`。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| F-MIN-01 | R1 pre-code reviewer | minor | working-tree | `design.md`/`tests.md` 将 `ingress/session.rs` 流合并结构写成 `MergedDeltaMeta`，代码基线实际为 `AnchorMeta`，且须明确 `DeltaMergeMode::Replace` 覆盖语义 | working-tree (pre-code) | closed | 已同步修正 `design.md` 与 `tests.md` 为 `AnchorMeta` 及显式 `Replace` 覆盖语义 |
| F-MIN-02 | R1 pre-code reviewer | minor | working-tree | `design.md` 将 `ElicitationDecisionInput` `tag = "kind"` 与 `PermissionDecisionInput`（`tag = "outcome"`）表述为完全复用同一标签名，易生歧义 | working-tree (pre-code) | closed | 已在 `design.md` 明确“沿用同一内部标签组合风格，差异在于本指令采用 `tag = "kind"`” |
| F-MIN-03 | R1 pre-code reviewer | minor | working-tree | 建议 `json_schema` 同步断言 `CommandResponse` 为 `44` 分支，且 `mock-transport.ts` 需在本地与远程两处 `switch` 对齐占位分支 | working-tree (pre-code) | closed | 已同步写入 `design.md` 并在 `WP1`/`WP3` 全部落实 |

## Verification Results

- 受测版本：`46c7ab14ed40b7514922ce5e3d85f3fa1ef41a64`（分支 `feat/contract-workbench-c02`）
- 执行者与环境：独立 `tester`（Windows 本地环境）
- 验证命令及退出码：
  - `node testing/suites/verify-suite.mjs --change contract-workbench-c02` → 退出码 `0`（`implementation-ready, 3 cases`）
  - `cargo test -p auriga-contract --all-targets --all-features --locked`（未设置 `AURIGA_UPDATE_*`）→ 退出码 `0`（33 passed, 0 failed, 0 ignored）
  - `cargo test -p auriga-control-plane -p auriga-transcript -p auriga-host --all-targets --all-features --locked` → 退出码 `0`（独享复测 28 套件/doc-test：252 passed, 0 failed, 15 ignored；初次与 `check:web` 16 worker 并发抢占 CPU 时曾触发 `m2_lifecycle_external_backup::sess_016` 5s 退出超时，独享复测与后续 `check:rust` 均一次性全绿）
  - `npm run check:spec` → 退出码 `0`（13 specs/changes、25 archived、12 长期套件 229 用例 / 181 场景全映射）
  - `npm run check:web` → 退出码 `0`（静态检查与 10 项边界/安全测试、Vitest 11 files / 47 tests、Vite 构建、Playwright Chromium + WebKit 32 passed）
  - `npm run check:rust` → 退出码 `0`（`build:web`、`cargo fmt --check`、`clippy -D warnings`、workspace 全部 40 套件/doc-test：350 passed, 0 failed, 16 ignored）
  - 原始日志路径：`testing/runs/contract-workbench-c02/`（`00-verify-suite.log` 至 `05-rust.log`）

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| PROT-033 | 独立 `tester` (Windows) | `46c7ab14ed40b7514922ce5e3d85f3fa1ef41a64` | passed | `auriga-contract`（`prot_033_034_035_workbench_c02_contracts_compat_and_redaction` 等 5 项）与 `auriga-control-plane`（`prot_033_034_coalesced_stream_preserves_and_replaces_checklist_and_elicitation`）全绿，验证 `PlanChecklist` 编解码、旧版兼容、脱敏 `Debug` 与流合并透传 |
| PROT-034 | 独立 `tester` (Windows) | `46c7ab14ed40b7514922ce5e3d85f3fa1ef41a64` | passed | `ElicitationCard` 与 `elicitation_respond` 编解码、闭合 `ElicitationDecisionInput` 未知变体失败关闭、全量脱敏 `Debug`、`Persistent` 归类、四类身份鉴权与 `CapabilityUnsupported` 占位保护全绿 |
| PROT-035 | 独立 `tester` (Windows) | `46c7ab14ed40b7514922ce5e3d85f3fa1ef41a64` | passed | 阈值常量 `512 KiB`/`128 KiB`、内联+Blob 双模式 `v1` 样本回归、全量脱敏 `Debug`、`ClientReadToken` 鉴权与 `Ephemeral` 归类、TS/Schema 零漂移（44 变体闭合）、`workspace_dependency_rules` 8/8 与前端正负向断言全绿 |
| Linux / macOS 跨平台验证 | — | `46c7ab14ed40b7514922ce5e3d85f3fa1ef41a64` | not-run | 当前物理环境为 Windows，未在 Linux/macOS 实机执行（由 GitHub Actions CI 覆盖） |

- 未执行项与已知限制：Linux 与 macOS 平台构建与测试在本地为 `not-run`；`cargo test` 默认跳过仓库既有标注 `#[ignore]` 的外部真实探针与性能基线用例；`crates/contract/Cargo.toml` 核查保持零新增生产依赖。
- 问题关闭依据：编码前 R1 `F-MIN-01`–`F-MIN-03` 均已在编码前吸收关闭；集成审查 **0 `blocker` / 0 `major` / 0 `minor`**，全部必检用例全绿放行。
