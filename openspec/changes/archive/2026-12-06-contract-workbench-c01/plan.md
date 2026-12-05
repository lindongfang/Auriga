# Plan

## Execution Model

- 执行：主执行者统筹，`coder` 按 `WP1 → WP2 → WP3` 串行闭环并自测各子包；集成完成后锁定本地功能分支 `feat/contract-workbench-c01` 干净 Git `commit SHA`，交由独立 `tester`（不继承开发对话）与独立 `reviewer`（不继承开发对话）针对同一 `commit SHA` 并行门禁。
- 隔离：工作区即当前功能分支 `feat/contract-workbench-c01`（严禁触碰用户无关未提交的 `clients/apps/desktop-workbench/src/styles/` 样式文件，禁止修改 `main` 与执行 `git push`）。
- 门禁：仅设两道独立门禁——① 编码前门禁（`verify-suite.mjs` 与 `npm run check:spec` 通过后，独立 `reviewer` 按绑定 `[Lens-Contract]` `[Lens-Security]` 审阅 6 份产物并达成收敛 `passed`）；② 集成交付门禁（锁定干净 `commit SHA` 后由独立 `tester` 与 `reviewer` 并行验收与检视）。

## Parallel Assessment

- `WP1`（`crates/contract` 与 TS / JSON Schema 生成产物）定义全部新增跨端类型与字段，是 `WP2`（`crates/control-plane`、`crates/host` 适配）与 `WP3`（前端类型测试与 `mock-transport` 兼容适配）的公共前置依赖，因此采取 `WP1 → WP2 → WP3` 串行推进。
- 集成门禁阶段 `tester` 与 `reviewer` 针对同一锁定 `commit SHA` 只读/隔离并行执行。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | 冻结 `C-01` 跨端协议契约、自定义脱敏 `Debug`、同步生成 `contract.ts` / JSON Schema 及 `v1` 样本回归（覆盖 `PROT-030`、`PROT-031`、`PROT-032` 契约部分） | none | coder | `crates/contract/src/lib.rs`, `crates/contract/tests/fixtures/v1/wire_samples.json`, `clients/packages/contract-client/src/generated/contract.ts`, `schemas/protocol/v1/auriga-protocol.v1.schema.json`, `schemas/protocol/v1/README.md` | 常量、新增/扩展契约类型、`41` 变体 `CommandPayload`/`CommandResponse`、脱敏 `Debug`、Rust 单元测试、导出产物及中文注释 | `cargo test -p auriga-contract --all-targets --all-features --locked` |
| WP2 | 在 `crates/control-plane` 预置 `SessionRename` / `SessionConfigUpdate` / `HostConcurrencyUpdate` 占位桩、非静默保护与窄端口默认签名，并完成 `crates/host` 最小适配（覆盖 `PROT-030`、`PROT-031` 控制面部分） | WP1 | coder | `crates/control-plane/src/domain/ops.rs`, `crates/control-plane/src/ports/harness.rs`, `crates/control-plane/src/app/mod.rs`, `crates/control-plane/src/tests.rs`, `crates/control-plane/src/m2_tests.rs`, `crates/control-plane/src/m4_trust_tests.rs`, `crates/host/src/`, `crates/host/tests/` | 幂等持久级别、`HarnessPort` / `HarnessSessionHandle` 默认方法、控制面准入/占位分支、`HarnessRuntimeStore::update` 可选字段适配、控制面单测与全工作区适配 | `cargo test -p auriga-control-plane -p auriga-host --all-targets --all-features --locked` |
| WP3 | 补齐前端 `contract-types.test.ts` 正负向断言与 `mock-transport.ts`、`ops-helpers.ts` 最小兼容适配（覆盖 `PROT-032` 前端部分） | WP1 | coder | `clients/tests/contract-types.test.ts`, `clients/apps/desktop-workbench/src/workbench/mock-transport.ts`, `clients/apps/desktop-workbench/src/workbench/ops-helpers.ts`, `clients/tests/unit/contract-client-transport.test.ts` | 正负向 `// @ts-expect-error` 类型断言、`mock-transport` 兼容字段与占位命令分支、`ops-helpers.ts` 脱敏白名单扩展、前端全量检查（零 UI 布局改动） | `npm run check:web` |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 冻结 `auriga-contract` 单一真源与导出 `contract.ts` / JSON Schema | `cargo test -p auriga-contract --all-targets --all-features --locked` |
| 2 | WP2 | 消费 `WP1` 契约结构体落实控制面占位桩与宿主编译适配 | `npm run check:rust` |
| 3 | WP3 | 消费 `WP1` 生成的 `contract.ts` 完成类型测试与前端全量回归 | `npm run check:spec` + `npm run check:web` + `npm run check:rust` |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `npm run check:spec`（工作区 `D:\Project\Auriga`） | OpenSpec 全部活动/归档规范、`spec-driven` Schema 与 `verify-suite.mjs` 100% 通过（退出码 `0`） |
| PV2 | `npm run check:web`（工作区 `D:\Project\Auriga`） | 覆盖 `PROT-032` 前端类型正负向断言、`check:static`、`test:unit`、`vite build` 及既有 Playwright 双内核回归（退出码 `0`） |
| PV3 | `npm run check:rust`（工作区 `D:\Project\Auriga`） | 覆盖 `PROT-030`、`PROT-031`、`PROT-032`（Rust/TS/Schema 零漂移）：`build:web`、`cargo fmt --check`、`clippy -D warnings`、全工作区单测/集成测试含 `workspace_dependency_rules` 与 `doctest` 全绿（退出码 `0`） |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁（`proposal.md`、`specs/`、`design.md`、`tests.md`、`plan.md`、`tasks.md`） | 独立 `reviewer`（不继承开发对话） | `[Lens-Contract]` `[Lens-Security]`：协议向后兼容默认值（`globalMaxConcurrentProcesses = 8`、`cleanupWorktree = false`、`maxConcurrentProcesses` 可选）、`SessionRenameParams`/`SessionCreateParams`/`SessionSummary` 脱敏 `Debug`、控制面权限裁剪与未实现可选参数非静默拒绝、`ts-rs`/Schema 一致性与测试真伪 | `verify-suite.mjs --change contract-workbench-c01` 与 `npm run check:spec` 通过，且 R1/R2 无未闭环 `blocker`/`major` | passed | `R1 -> R2 (clean-pass)`：R1 `R1-01`–`R1-03` 已修订并由 R1 reviewer 核验关闭；R2 冷启动收敛审 `0 findings / passed`，放行进入编码（`verify-suite.mjs` 与 `npm run check:spec` 全绿） |
| 集成交付门禁（受测集成 `commit SHA`） | 独立 `reviewer`（不继承开发对话） | `[Lens-Contract]` `[Lens-Security]`：核查 `main..<tested-sha>` 全量 diff、无 `unwrap`/`expect`、依赖单向门禁、跨端 TS/JSON Schema 零漂移、自定义 `Debug` 脱敏实证、占位路由权限保护及前端正负向类型断言真伪 | 全部有效高危问题达成受控两步收敛闭环 | passed | `R1 (clean-pass on 4a882e5f)`：针对 `main..4a882e5f2aef11fa972944aabf9e9c4b8d2fc5c0` 只读检视，**0 `blocker` / 0 `major`**，记录 1 项非阻断 `minor`（`C01-REV-01`），建议放行 |

## Main E2E

```yaml
mode: not-applicable
reason: no-user-surface
basis: "本变更严格限定为 Wave 0 跨端协议契约、控制面占位桩与跨端类型生成，不新增或重构任何用户界面视图与交互流程；Playwright 既有桌面工作台回归仍通过 npm run check:web 执行以确认向后兼容。"
alternative_checks:
  - "cargo test -p auriga-contract --all-targets --all-features --locked（验证全部协议编解码、v1 样本兼容、脱敏 Debug 及 ts_bindings / json_schema 零漂移）"
  - "npm run check:rust（验证控制面占位路由、权限裁剪、全工作区编译 clippy 与 workspace_dependency_rules 依赖门禁）"
  - "npm run check:web（验证 @auriga/contract-client 强类型正负向编译断言、静态检查、Vitest 单测及既有桌面端零回归）"
  - "npm run check:spec（验证 OpenSpec 规格与测试覆盖 100% 合规）"
```

## Risks

- `ts-rs 12.0.1` 对非 `Option<bool>` 字段应用 `#[ts(optional)]` 时若未生成 `cleanupWorktree?: boolean`，可能导致既有前端调用点编译报错 → 生成 `contract.ts` 后第一时间核验并经 `npm run check:web` 验证；如受工具限制则停手评估改用 `Option<bool>` 或补充适配。
- `SessionCreateParams` 与 `SessionSummary` 改为自定义脱敏 `Debug` 后，若现有单测依赖其 `Debug` 文本包含路径或标题原文会暴露断言失败 → 运行 `npm run check:rust` 全量检验并核查是否仅需同步脱敏预期。
- 工作区存在用户未提交的 `clients/apps/desktop-workbench/src/styles/` 样式文件 → 严格保护不触碰，仅精确暂存本次变更文件。
- 当前物理环境为 Windows，Linux 与 macOS 平台编译由 GitHub Actions CI 覆盖，本地未执行部分在交付记录中如实标记 `not-run`。

## Handoff

- 分支：`feat/contract-workbench-c01`（基于 `main`；仅提交本次变更文件，严禁触碰工作区既有未提交 `styles/` 修改，严禁 `git push`）。
- 受测交接原则：完成 `1.1`–`1.3` 后保持 `tasks.md` `2.1` 为 `- [ ]`，提交干净本地 `commit SHA`，交由独立 `tester` 与 `reviewer` 并行验收/检视；原始日志写入被忽略的 `testing/runs/contract-workbench-c01/`。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| R1-01 | R1 pre-code reviewer | major | working-tree | `HarnessConfigUpdateParams.maxConcurrentProcesses` 转为可选后，`clients/tests/contract-types.test.ts` L609 原 `PROT-021` `// @ts-expect-error`（缺 `maxConcurrentProcesses`）将触发 `TS2578` 且与长期套件描述冲突 | working-tree (pre-code) | closed | 已同步更新 `design.md`/`tasks.md`/`tests.md`，R1 reviewer 复核销单 |
| R1-02 | R1 pre-code reviewer | major | working-tree | `design.md` §3.2 `HarnessSessionHandle::set_session_config` 缺少统一 `'a` 生命周期参数，与同 trait 其余方法不一致 | working-tree (pre-code) | closed | 已在 `design.md` §3.2 修正为统一 `'a` 生命周期，R1 reviewer 复核销单 |
| R1-03 | R1 pre-code reviewer | minor | working-tree | `design.md` §3.3 需明确将未实现可选参数及 `RemotePeerRole::Unknown` 检查置于入口最前（取锁/守卫/查库之前） | working-tree (pre-code) | closed | 已在 `design.md` §3.3 与 `tests.md` 明确前置校验，R1 reviewer 复核销单 |
| C01-REV-01 | R1 integration reviewer | minor | 4a882e5f2aef11fa972944aabf9e9c4b8d2fc5c0 | `clients/tests/unit/contract-client-transport.test.ts:243-253` `sampleSummary` 夹具缺少 `capabilities`（既有）及 `isWorktree` / `worktreeCleaned` 字段（当前 `tests/tsconfig.json` 不含 `tests/unit/*.ts`，Vitest 运行不受影响） | deferred (non-blocking) | open | 非阻断 `minor`：保持受测提交后纯文档归档边界，留待后续顺手补齐 |

## Verification Results

- 受测版本：`4a882e5f2aef11fa972944aabf9e9c4b8d2fc5c0`（分支 `feat/contract-workbench-c01`）
- 执行者与环境：独立 `tester`（Windows 本地环境）
- 验证命令及退出码：
  - `node testing/suites/verify-suite.mjs --change contract-workbench-c01` → 退出码 `0`（`implementation-ready, 3 cases`）
  - `cargo test -p auriga-contract --all-targets --all-features --locked`（未设置 `AURIGA_UPDATE_*`）→ 退出码 `0`（32 passed, 0 failed）
  - `cargo test -p auriga-control-plane -p auriga-host --all-targets --all-features --locked` → 退出码 `0`（含 `auriga-control-plane` 64 passed、`workspace_dependency_rules` 8 passed、`harness_guardrails`）
  - `npm run check:spec` → 退出码 `0`
  - `npm run check:web` → 退出码 `0`（静态与边界检查 10 passed、`vitest` 12 files / 55 tests、`vite build`、Playwright Chromium + WebKit 38 passed）
  - `npm run check:rust` → 退出码 `0`（`build:web`、`cargo fmt --check`、`clippy -D warnings`、workspace 全部测试与 doctests 1+13 passed）
  - 原始日志路径：`testing/runs/contract-workbench-c01/`（`00-verify-suite.log` 至 `06-check-rust.log`）

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| PROT-030 | 独立 `tester` (Windows) | `4a882e5f2aef11fa972944aabf9e9c4b8d2fc5c0` | passed | `auriga-contract`（`prot_030_031_032_workbench_c01_contracts_compat_and_redaction`）与 `auriga-control-plane`（`prot_030_031_032_c01_control_plane_stubs_durability_and_guards`）全绿，脱敏 `Debug`、持久级别与 `SessionWriteToken` 占位拒绝验证通过 |
| PROT-031 | 独立 `tester` (Windows) | `4a882e5f2aef11fa972944aabf9e9c4b8d2fc5c0` | passed | 全局并发池常量 `8`/`1..=16`、旧版 `HarnessConfigListResult` 回填 `(8, 0)`、`HarnessConfigUpdateParams` 可选化、`LocalAdminToken` 门禁与 `HarnessRuntimeStore::update` 保留原值全绿 |
| PROT-032 | 独立 `tester` (Windows) | `4a882e5f2aef11fa972944aabf9e9c4b8d2fc5c0` | passed | Worktree 与 `grantedRole` 编解码、脱敏 `Debug`、入口最前非静默拒收（`InvalidRequest`/`CapabilityUnsupported`）、TS/Schema 零漂移（41 变体闭合）、`wire_samples.json` 全量回归与 `npm run check:web` 正负向断言全部通过 |
| Linux / macOS 跨平台验证 | — | `4a882e5f2aef11fa972944aabf9e9c4b8d2fc5c0` | not-run | 当前物理环境为 Windows，未在 Linux/macOS 实机执行（由 GitHub Actions CI 覆盖） |

- 未执行项与已知限制：Linux 与 macOS 平台构建与测试在本地为 `not-run`；`cargo test` 默认跳过仓库既有标注 `#[ignore]` 的 L6 外部真实探针与 Release 性能基线用例；`crates/contract/Cargo.toml` 核查保持零新增运行时依赖。
- 问题关闭依据：R1 编码前问题 `R1-01`–`R1-03` 均已在编码前闭环；集成审查 **0 `blocker` / 0 `major`**，`C01-REV-01` 为非阻断 `minor`。
