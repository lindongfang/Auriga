# Plan

## Execution Model

- 执行：主执行者统筹并兼任 `coder` 实施 `WP1`（`crates/control-plane` 业务实现、单测自测与授权回归对齐）；完成后在本地功能分支 `feat/cp01-session-init-config` 锁定干净 Git `commit SHA`（保持 `tasks.md` `2.1` 为 `- [ ]`），交由不继承开发对话的独立 `tester` 与独立 `reviewer` 针对同一 `commit SHA` 并行执行集成交付门禁（`WP2`）。
- 隔离：当前在独立工作区 `C:/Users/jack/.gemini/antigravity/worktrees/Auriga/issue341_auriga`（分支 `feat/cp01-session-init-config`，基于 `origin/main` `9c13641a`）推进，严格零修改 `crates/host/src/**`、`crates/harness-driver/**`、`crates/contract/**`、`clients/**` 与 SQLite Schema，严禁执行 `git push` 或改写历史。
- 门禁：只设两道独立门禁——① 编码前门禁（`node testing/suites/verify-suite.mjs --change control-session-init-config-cp01` 与 `npm run check:spec` 通过后，独立 `reviewer` 按 `[Lens-Contract]` `[Lens-Security]` 审阅 6 份产物并达成收敛 `passed`）；② 集成交付门禁（锁定受测集成 `commit SHA` 后并行验收与靶向收敛检视）。

## Parallel Assessment

- `WP1` 集中在 `crates/control-plane` 内部紧密耦合的 `domain/session_config.rs`、`domain/session_hub.rs`、`app/mod.rs` 及对应测试文件，并包含 2 处跨包 `3600 -> 600` 回归对齐（`crates/host/tests/m2_lifecycle_external_backup.rs:320` 与 `docs/architecture/operations.md:61`），采用单一 `WP1` 串行闭环，避免无意义的跨工作包合并冲突。
- `WP2` 依赖 `WP1` 完成并提交干净集成 `commit SHA` 后启动，由独立 `tester` 与独立 `reviewer` 并行只读/隔离执行门禁检查。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | 实现 `session_create` 初始 `model`/`permission_mode` 零子进程校验、冷态回显与首次唤醒同步原子回收，收敛 `DEFAULT_IDLE_RECLAIM_SECONDS = 600`，补齐 `CP-01` 与 `elicitation` 防误卸测试并同步对齐 `3600 -> 600` 回归断言及基线表（覆盖 `SESS-033`、`SESS-034`、`SESS-014`、`SESS-019`、`PROT-037`） | none | coder | `crates/control-plane/src/domain/session_config.rs`, `crates/control-plane/src/domain/session_hub.rs`, `crates/control-plane/src/app/mod.rs`, `crates/control-plane/src/tests.rs`, `crates/control-plane/src/m2_tests.rs`, `crates/host/tests/m2_lifecycle_external_backup.rs`, `docs/architecture/operations.md` | `validate_initial_session_config`、`SessionHub::create_session_with_options`、`ensure_harness_ready_with_target_config`、`DEFAULT_IDLE_RECLAIM_SECONDS = 600`、中文文档注释与全矩阵测试 | `cargo test -p auriga-control-plane --locked`、`cargo clippy -p auriga-control-plane --all-targets --all-features --locked -- -D warnings`、`npm run check:rust` |
| WP2 | 针对受测集成 `commit SHA` 执行独立 `tester` 验收与独立 `reviewer` 交付检视，达成双门禁收敛闭环 | WP1 | tester + reviewer | 只读受测集成快照及被忽略日志目录（仅门禁通过后由主执行者在纯文档提交回填 `plan.md` / `tasks.md` 并执行归档四步） | `plan.md` `## Verification Results` 摘要与归档后长期规格/套件同步 | `npm run check:spec`、`npm run check:rust` |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 控制面实现与回归对齐是受测集成快照基础，所有改动在同一本地分支顺序落地 | `cargo test -p auriga-control-plane --locked && cargo clippy -p auriga-control-plane --all-targets --all-features --locked -- -D warnings && npm run check:rust` |
| 2 | WP2 | 依赖 WP1 干净集成 `commit SHA`，完成独立验收与交付检视后方可进行纯文档收尾归档 | `npm run check:spec` |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `node testing/suites/verify-suite.mjs --change control-session-init-config-cp01` 与 `npm run check:spec`（仓库根目录） | 校验 6 份规划产物、长期套件、文档相对链接与映射覆盖率 100%，全部退出码 `0` |
| PV2 | `cargo test -p auriga-control-plane --locked` 与 `cargo clippy -p auriga-control-plane --all-targets --all-features --locked -- -D warnings`（仓库根目录） | 覆盖 `SESS-033`、`SESS-034`、`SESS-014`、`SESS-019`、`PROT-037` 核心控制面单测与集成测试，零警告全绿 |
| PV3 | `npm run check:rust`（仓库根目录） | 覆盖 `build:web`、`cargo fmt --all --check`、全工作区 `clippy -D warnings`、所有 Rust 库/二进制/集成测试/doctests（含 `workspace_dependency_rules` 与 `ts_bindings`/`json_schema` 零漂移），退出码 `0` |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁（方案与用例靶向审阅） | 独立 `reviewer`（不继承规划/起草对话） | `[Lens-Contract]` `[Lens-Security]`：核查三态创建校验（零子进程约束）、`SessionWriteToken` 鉴权与持久幂等、`ensure_harness_ready` 失败原子回收且零 `native_session_id` 脏绑定、`session_config_update` 修复防死锁、`DEFAULT_IDLE_RECLAIM_SECONDS = 600` 保护边界及 `tests.md` 断言完备性 | `verify-suite.mjs --change control-session-init-config-cp01` 与 `npm run check:spec` 通过，且达成 R1 无有效高危或 R2 冷启动收敛审 `passed` | passed | `R1 -> R2 (clean-pass)`：R1 提出 `R1-PRE-01..04` 后均修订并由原 R1 核验关闭，R2 全新冷启动收敛审复核 `verify-suite.mjs` / `check:spec` 与关联源码确认 `0 findings / passed` |
| 集成交付门禁（绑定集成 Commit SHA） | 独立 `reviewer`（不继承开发对话） | `[Lens-Contract]` `[Lens-Security]`：核查受测 `commit SHA` `git diff` 写范围红线（零触及 `crates/host/src`、`crates/contract`、`clients/*`、Schema）、无 `unwrap`/`expect`、失败回收与 Red Check 证据、`tests.md` 真实执行与防假阳性 | 全部有效高危问题达成两步收敛闭环且 `tester` 必需用例全通过 | passed | R1 冷启动独立集成审查针对 `416cd7c352d920c16f81ad6f64898211ca4f943e` 一次性返回 `0 findings / passed`（写范围、原子回收、Watch 脉冲隔离、600s 与四重护栏全通过），独立 `tester` 核验全部场景 `PASSED` |

## Main E2E

```yaml
mode: required
```

- 端到端入口与真实/替身边界：通过 `crates/control-plane` 完整协议入口（`ingress::serve_connection` + `TrustGate` + `TwoTierIdempotencyService` + `ControlPlaneApp` + `SessionHub`）与可控测试桩（`FakeHarnessPort`、`InMemoryControlStore`、`FakeWorktreePort`、`SnapshotWriteSink`）完成 `session_create` → `SessionList` / `WatchTopic::SessionsSummary` → `session_prompt` / `ensure_harness_ready` → `session_config_update` 全链路端到端验证（对应 `SESS-033`、`SESS-034`、`PROT-037`），并经 `crates/host` 既有 `m2_lifecycle_external_backup`（`sess_014`、`sess_019`）在真实 `HeadlessHost` + `SqliteControlStore` + `TranscriptStore` + `mock_acp_harness` 上验证 `600s` 默认空闲卸载策略与端到端回归；严守 Issue #341 写范围边界（零修改 `crates/host/src/**` 与桌面前端 UI），不涉及真实外部模型/凭据 L6 探针。

## Risks

- [未探测 `StandardAcp` 会话在首轮唤醒能力复核或 `set_session_config` 失败时可能遗留脏 `native_session_id` 或半初始化子进程] → 在 `ensure_harness_ready_with_target_config` 中将能力复核与 `set_session_config` 前置于 `bind_native_session_id` 之前，任意失败立即 `await` `opened.handle.shutdown()` 且不置 `is_dirty`，并编写 Red Check 与专项单测直接断言 `shutdown_calls == 1` 与 `native_session_id.is_none()`。
- [未探测 `StandardAcp` 创建了越界初始配置并在首轮唤醒失败后，若再调用 `session_config_update` 可能被旧坏值卡死] → `handle_update_config` 触发的按需建连探测路径以本次待覆盖后的目标配置组合执行建连复核与下发，仅成功后才落入运行态，确保配置修复无死锁且失败零脏写。
- [既有测试或文档硬编码 `3600s` 默认阈值导致 `npm run check:rust` 失败] → 经用户明确授权，同步更新 `crates/control-plane/src/tests.rs:346`、`crates/control-plane/src/m2_tests.rs`、`crates/host/tests/m2_lifecycle_external_backup.rs:320` 与 `docs/architecture/operations.md:61` 为 `600s`，严格保持 `crates/host/src/**` 生产代码零改动。

## Handoff

- 分支与工作区：`feat/cp01-session-init-config`（位于 `C:/Users/jack/.gemini/antigravity/worktrees/Auriga/issue341_auriga`，基于 `origin/main` `9c13641a`，禁止 `git push`）。
- 交接流程：`WP1` 完成自测与 Red Check 后，仅勾选 `tasks.md` `1.x`（严格保持 `2.1` 为 `- [ ]`）提交干净 `commit SHA`，交不继承开发对话的独立 `tester` 与 `reviewer` 并行验收与检视；原始日志写入被忽略的 `testing/runs/control-session-init-config-cp01/`。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| R1-PRE-01 | R1 pre-code reviewer | major | working-tree | `tests.md` `SESS-034` 要求在 `crates/host` 真实 `HeadlessHost` 验证初始配置唤醒回收，但 `WP1` 写范围与 `Main E2E` 假定的 `driver_model_permission_switch` 均未覆盖该场景 | working-tree (pre-code) | closed | 已将 `SESS-034` 收敛为 `L4` 控制面验证并修订 `plan.md` `Main E2E`，R1 reviewer 增量核验关闭 |
| R1-PRE-02 | R1 pre-code reviewer | major | working-tree | `tests.md` `SESS-033` 步骤 ③ 未显式要求在失败用例中同时传入 `use_worktree: Some(true)`，存在 `prepare_worktree == 0` 假阳性风险 | working-tree (pre-code) | closed | 独立 `tester` 已在 `SESS-033` 步骤 ③ 补齐 `use_worktree: Some(true)`，R1 reviewer 增量核验关闭 |
| R1-PRE-03 | R1 pre-code reviewer | minor | working-tree | `handle_update_config` 修复建连路径可能重复下发 `set_session_config` 并产生带旧值的中间 Watch 脉冲；`create_session_with_options` 重复读取 `capabilities` | working-tree (pre-code) | closed | 已修订 `design.md` 明确 `capabilities` 单次复用及 `emit_watch_snapshot = false` 跳过重复下发，R1 reviewer 增量核验关闭 |
| R1-PRE-04 | R1 pre-code reviewer | minor | working-tree | `crates/control-plane/src/tests.rs:346` 同样存在 `3600` 硬编码断言未列入同步清单 | working-tree (pre-code) | closed | 已在 `proposal.md`/`design.md`/`plan.md`/`tasks.md` 补列 `tests.rs:346`，R1 reviewer 增量核验关闭 |

## Verification Results

- 受测版本：分支 `feat/cp01-session-init-config`，受测集成 `commit SHA`: `416cd7c352d920c16f81ad6f64898211ca4f943e`（基于 `origin/main` `9c13641a`）
- 执行者与环境：WP1 主执行者（Windows）；WP2 独立 `openspec-tester` 与独立 `openspec-reviewer` 并行核验（不继承开发对话）
- 验证命令及退出码：
  - Red Check（临时注释 `session_hub.rs` L1258/1267 失败分支 `shutdown().await`）：`cargo test -p auriga-control-plane sess_034 --locked` -> `exit code 101`（精确命中 `tests.rs:11947` `shutdown_calls` `left: 0, right: 1`，恢复后转绿）；日志 `testing/runs/control-session-init-config-cp01/red-check-sess-034.log`
  - WP1 全量控制面单测：`cargo test -p auriga-control-plane --locked` -> `exit code 0`（91 passed; 0 failed + 14 doctests passed）；日志 `testing/runs/control-session-init-config-cp01/wp1-control-plane-test.log`
  - WP1 控制面严格静态检查：`cargo clippy -p auriga-control-plane --all-targets --all-features --locked -- -D warnings` -> `exit code 0`；日志 `testing/runs/control-session-init-config-cp01/wp1-control-plane-clippy.log`
  - WP1 全工作区检查（`CARGO_BUILD_JOBS=2` 规避本机页面文件上限）：`npm run check:rust` -> `exit code 0`（含 `build:web`、`cargo fmt --check`、全仓 `clippy -D warnings`、全库/二进制/集成测试与 doctests）；日志 `testing/runs/control-session-init-config-cp01/wp1-check-rust.log`
  - WP2 独立验收与规格/前端/契约全量复测：
    - `cargo test -p auriga-control-plane --locked` -> `exit code 0`（91 unit + 1 doc + 13 compile-fail）；日志 `testing/runs/control-session-init-config-cp01/wp2-control-plane-test.log`
    - `cargo test -p auriga-host --test m2_lifecycle_external_backup --locked` -> `exit code 0`（9 passed; 0 failed; 1 ignored 既有 Release 基准）；日志 `testing/runs/control-session-init-config-cp01/wp2-host-m2-lifecycle.log`
    - `cargo test -p auriga-host --test workspace_dependency_rules --locked` -> `exit code 0`（8 passed）；日志 `testing/runs/control-session-init-config-cp01/wp2-workspace-deps.log`
    - `cargo test -p auriga-contract --all-targets --all-features --locked` -> `exit code 0`（33 passed，`ts_bindings` 与 `json_schema` 零漂移）；日志 `testing/runs/control-session-init-config-cp01/wp2-contract.log`
    - `npm run check:web` -> `exit code 0`（10 边界测试 + 119 单测 + `vite build` + 44 双内核 E2E）；日志 `testing/runs/control-session-init-config-cp01/wp2-check-web.log`
    - `node testing/suites/verify-suite.mjs --change control-session-init-config-cp01` 与 `npm run check:spec` -> `exit code 0`（`42 archived, 12 durable suites, 280 cases, 235/235 scenarios mapped`）；日志 `testing/runs/control-session-init-config-cp01/wp2-verify-suite.log`、`testing/runs/control-session-init-config-cp01/wp2-check-spec.log`

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| SESS-033 | 独立 WP2 tester | `416cd7c352d920c16f81ad6f64898211ca4f943e` | passed | 覆盖 `session_config` 与 `tests.rs::sess_033_*` 权鉴、含 `use_worktree: Some(true)` 零进程/零落库/零 Worktree、冷态及卸载后回显与跨实例幂等 |
| SESS-034 | 独立 WP2 tester | `416cd7c352d920c16f81ad6f64898211ca4f943e` | passed | 覆盖 Red Check 与 `tests.rs::sess_034_*` 首轮下发、未探测 ACP 复核/失败 `shutdown` 原子回收、零脏绑及 `session_config_update` 无坏脉冲修复 |
| SESS-014 | 独立 WP2 tester | `416cd7c352d920c16f81ad6f64898211ca4f943e` | passed | `DEFAULT_IDLE_RECLAIM_SECONDS == 600`、基线表 `600 s` 对齐、`m2_tests.rs::sess_014_*` 未决 `elicitation` 独立防误卸与 `m2_lifecycle_external_backup` 全绿 |
| SESS-019 | 独立 WP2 tester | `416cd7c352d920c16f81ad6f64898211ca4f943e` | passed | `m2_tests.rs::sess_019_*`、`m2_lifecycle_external_backup::sess_019_*` 与 `workspace_dependency_rules` 验证 `180s` 短 TTL 与回退 `600s` 标准阈值全绿 |
| PROT-037 | 独立 WP2 tester | `416cd7c352d920c16f81ad6f64898211ca4f943e` | passed | `auriga-contract`（33 passed）、`npm run check:web`（全绿）与 `tests.rs::prot_037_*` 验证占位移除、授权校验及默认窄端口兜底全绿 |

- 未执行项与已知限制：`DAEM-012` 既有 `#[ignore]` Release 内存采样基准本次未重新运行；macOS / Linux 实机运行在当前 Windows 开发机未执行（跨平台工作区单向依赖与协议契约已全绿）。
- 问题关闭依据：R1 编码前审查 `R1-PRE-01..04` 均经修订由原 R1 关闭并通过 R2 clean-pass；WP2 独立集成审查一次性达成 `0 findings / passed`。
