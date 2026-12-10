# Plan: 解绑历史测试、补齐 D1–D11 全链路集成测试并同步修订 ADR 与长期规格（#428）

## Execution Model

- 执行：主执行者统筹；由不继承编码对话的独立 `tester` 起草 `tests.md` 并过 `verify-suite.mjs`；随后由独立 `reviewer` 执行编码前门禁；通过后主执行者完成 `WP1`（`crates/host/tests/**` 与 `docs/**`）并锁定干净本地集成 `commit SHA`；最后由独立 `tester` 与独立 `reviewer` 并行完成 `WP2` 集成交付门禁并按原子四步归档。
- 隔离：严格禁止修改 `crates/*/src/**`、`clients/apps/**`、`Cargo.toml`、`Cargo.lock`、`package.json`、`README.md` 与 `.agents/**`；严禁 `git push` 或变基改写历史。
- 门禁：两道独立门禁——① 编码前门禁（`verify-suite.mjs --change p3-qa1-harness-alignment-428` 与 `npm run check:spec` 全绿后，独立 `reviewer` 按 `[Lens-Harness]` `[Lens-Governance]` `[Lens-Security]` `[Lens-Contract]` 审阅 6 份产物并标 `passed`）；② 集成交付门禁（锁定单一受测集成 `commit SHA`，独立 `tester` 与独立 `reviewer` 并行验收/靶向检视并完成受控收敛闭环）。

## Parallel Assessment

- `WP1` 涉及 `crates/host/tests/**` 与 `docs/**`，集中于本分支工作区由主执行者一次闭环完成全量检查并锁定干净 `commit SHA`；
- `WP2` 在受测 `commit SHA` 锁定后，拆分为独立 `tester` 与独立 `reviewer` 只读并行推进，门禁收敛后在纯文档收尾 commit 中执行归档四步。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | 解绑重命名 `codex_acp_interop.rs` → `standard_acp_interop.rs`、迁移 4 处失效 `AURIGA_CODEX_ACP_CMD` 探针、清理过时注释并补强 4 项审批断言；在 `mock_acp_harness.rs` 与 `harness_governance_d1_d11_e2e.rs` 补齐 D1–D11 全链路集成测试；同步修订 `docs/**` 下 ADR、模块、运维、协议、前端与实机验收文档（零改动业务源码） | none | coder | `crates/host/tests/**`, `docs/**`, `openspec/changes/p3-qa1-harness-alignment-428/tasks.md` | 测试重构、D1–D11 端到端集成测试集与同步更新后的架构运维文档（锁定干净受测 `commit SHA`） | `cargo test -p auriga-host --test standard_acp_interop --locked`、`cargo test -p auriga-host --test harness_governance_d1_d11_e2e --locked`、`cargo test -p auriga-host --test codex_app_server_interop --locked`、`cargo test -p auriga-host --test workspace_dependency_rules --locked`、`npm run check:spec`、`npm run check:web`、`$env:CARGO_BUILD_JOBS="2"; npm run check:rust` |
| WP2 | 针对受测集成 `commit SHA` 由独立 `tester` 执行真实全量回归/断言核验，由独立 `reviewer` 按绑定 `[Lens-*]` 靶向检视并达成收敛闭环，随后在纯文档本地提交中回填摘要并执行 OpenSpec 归档原子四步 | WP1 | tester + reviewer | 只读受测集成快照及被忽略目录 `testing/runs/p3-qa1-harness-alignment-428/`（门禁通过后在纯文档提交更新 `plan.md` / `tasks.md` / `openspec/specs/**` / `testing/suites/**` / `openspec/changes/archive/`） | 门禁全绿报告、精简 `Verification Results` 摘要及归档对齐后的长期规格与验收套件 | `node testing/suites/verify-suite.mjs`、`npm run check:spec` |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 先完成测试重构、D1–D11 集成测试与 `docs/**` 更新并跑通三连检，固定单一受测 `commit SHA` | `npm run check:spec`、`npm run check:web`、`$env:CARGO_BUILD_JOBS="2"; npm run check:rust` |
| 2 | WP2 | 依赖 WP1 干净集成 `commit SHA` 完成独立 `tester` + `reviewer` 双重门禁后再纯文档归档 | `npm run check:spec` |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `node testing/suites/verify-suite.mjs --change p3-qa1-harness-alignment-428` 与 `npm run check:spec`（仓库根目录） | 校验 6 份产物、全部 12 套长期规格与长期套件四列映射 100% 覆盖且 ID 全局唯一，退出码 `0` |
| PV2 | `cargo test -p auriga-host --test standard_acp_interop --locked` 与 `cargo test -p auriga-host --test harness_governance_d1_d11_e2e --locked` 与 `cargo test -p auriga-host --test codex_app_server_interop --locked` 与 `cargo test -p auriga-host --test workspace_dependency_rules --locked`（仓库根目录） | 验证解绑后标准 ACP 互操作（22 用例）、D1–D11 全链路集成测试（覆盖 `ACP-056`、`SESS-036..038`、`DAEM-038` 等）、Codex 原生互操作与依赖规则全绿，且无任何残余双轨/私加参数假设 |
| PV3 | `npm run check:web`（仓库根目录，确认端口 `4173` 空闲） | 校验前端静态检查、Vitest 单测与 Playwright 双内核 E2E 回归（衔接 `WKBN-034`/`039`/`041`/`042`/`046`）零退化且 `clients/apps/**` 零修改 |
| PV4 | `$env:CARGO_BUILD_JOBS="2"; npm run check:rust`（仓库根目录） | `build:web`、`cargo fmt --check`、全工作区 `clippy -D warnings` 与全量 lib/bin/tests/doctests 全绿，且 `crates/*/src/**` 零修改 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁（6 份产物与 D1–D11 方案审阅） | 独立 `reviewer`（不继承起草/编码对话） | `[Lens-Harness]` `[Lens-Governance]` `[Lens-Security]` `[Lens-Contract]`：核查 7 份增量 specs 与 D1–D11/#419/#428 对齐、出站参数/线缆零覆写对照表、`tests.md` 既有修订 ID 主归属准确与无假阳性、`WP1` 写范围零越界 | `verify-suite.mjs --change p3-qa1-harness-alignment-428` 与 `npm run check:spec` 通过且无有效 `blocker`/`major` | passed | `R1 (ccb6e6c7) -> R2 (623114d7, 点状收口 F-PRE-05) passed`：`F-PRE-01..05` 全部核验关闭，0 未关闭高危项 |
| 集成交付门禁（绑定受测集成 Commit SHA） | 独立 `reviewer`（不继承开发对话）与独立 `tester` | `[Lens-Harness]` `[Lens-Governance]` `[Lens-Security]` `[Lens-Contract]`：核查受测 `commit SHA` `git diff`（零改动 `crates/*/src/**` 与 `clients/apps/**`）、测试断言真实性与防假阳性、日志/库扫描零泄漏及 `docs/` 与代码一致性 | 独立 `tester` 必需用例全绿且审查两步收敛 `passed` | passed | `R1 (970bf189 @ 756448c1, changes_requested: F-G2-01..03) -> fix commit af65b686 -> R2 (6c00296a @ af65b686, passed)`；独立 `tester` (`5593a1b0 @ af65b686`) `passed` |

## Main E2E

```yaml
mode: not-applicable
reason: no-user-surface
basis: "本单（#428 / P3-QA1）为 Batch 5 验收测试重构、D1–D11 跨进程后端集成测试与架构/运维/OpenSpec 文档收口，严格禁止修改 clients/apps/** 桌面工作台源码与 crates/*/src/** 业务源码；前端 UI 端到端闭环已在前置 #427（PR #453）与 #458 合入当前分支并由 npm run check:web 回归守护，后端真实跨进程与协议全链路闭环由 cargo test -p auriga-host 集成测试与 npm run check:rust 实测验证。"
alternative_checks:
  - cargo test -p auriga-host --test standard_acp_interop --locked
  - cargo test -p auriga-host --test harness_governance_d1_d11_e2e --locked
  - cargo test -p auriga-host --test codex_app_server_interop --locked
  - cargo test -p auriga-host --test workspace_dependency_rules --locked
  - npm run check:spec
  - npm run check:web
  - $env:CARGO_BUILD_JOBS="2"; npm run check:rust
```

## Risks

- [Windows 并发链接多个 `auriga-host` 集成测试二进制可能触发 `os error 1455` 虚拟内存上限] → 将新增 D1–D11 跨进程测试聚合为单一文件 `harness_governance_d1_d11_e2e.rs`，运行 `npm run check:rust` 时统一设置 `$env:CARGO_BUILD_JOBS="2"`。
- [多能力同步归档时长期套件 `Stable IDs`、主归属能力与 `Source definitions` 日期升序易出错] → 所有长期规格与套件修改严格经过本变更先期 `verify-suite.mjs --change p3-qa1-harness-alignment-428` 校验，再在原子四步归档时严格按主归属能力合入并运行 `npm run check:spec` 复核。
- [真实外部 L6 二进制（真实 `codex` / `agy` / `pi`）在 CI/无凭据环境下需 `#[ignore]` 隔离] → 将 4 处失效 `AURIGA_CODEX_ACP_CMD` 探针迁移至 `AURIGA_CODEX_APP_SERVER_CMD` 并保持 `#[ignore]`，常规全绿回归由可控确定性 `mock_codex_app_server` 与 `mock_acp_harness` 跨进程实测覆盖，真实 L6 环境缺失项在 `Verification Results` 如实记 `not-run`。

## Handoff

- 分支：`issue428_implement`（前置基线 `767d1c8d`）；编码前门禁标 `passed` 后推进 `WP1` 并提交受测集成 `commit SHA`，随后交由不继承开发对话的独立 `tester` 与 `reviewer` 并行完成 `WP2` 并按原子四步归档。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| F-PRE-01 | Pre-Code R1 (`ccb6e6c7`) | blocker | pre-code | `harness_config_remove("codex")` 生产源码与前端桩均返回 `Ok({ harness_id: "codex", removed: false })`（仅空白 `harnessId` 返 `InvalidRequest`），增量 specs 与 `tests.md` 误写为返回 `InvalidRequest` | pre-code 产物修正 | closed | R1 (`ccb6e6c7`) 核验已修正 4 份增量 specs、`design.md` 与 `tests.md`（`ACP-056`/`SESS-038`/`PROT-044`），待 R2 收敛审 |
| F-PRE-02 | Pre-Code R1 (`ccb6e6c7`) | major | pre-code | `tests.md` `SESS-033` 错将 `session_config_update` 纳入“等于默认项归一为 `None`”（实际仅 `session_create` 过滤，`session_config_update` 允许从非默认切回默认） | pre-code 产物修正 | closed | R1 (`ccb6e6c7`) 核验已拆分修正 `SESS-033` 与 `design.md`，待 R2 收敛审 |
| F-PRE-03 | Pre-Code R1 (`ccb6e6c7`) | major | pre-code | `tests.md` `WKBN-034`/`042`/`046` 错将未覆盖点挂至 `workbench-settings-command.spec.ts` 而与 `WP1` 写范围冲突（实际已在 `desktop-workbench.spec.ts` L2190–2335、`conversation-timeline.spec.ts` 与 `workbench-settings-command.test.ts` 覆盖） | pre-code 产物修正 | closed | R1 (`ccb6e6c7`) 核验已修正 `design.md` 与 `tests.md` 指向前置 `#427` 已有测试，严守零改 `clients/**`，待 R2 收敛审 |
| F-PRE-04 | Pre-Code R1 (`ccb6e6c7`) | minor | pre-code | `HarnessesTab.tsx` 按钮实际文案为 `「重载环境并平滑重启」`（`data-testid="harness-reload-env-btn"`），`tests.md` 与 `specs/desktop-workbench` 误写为 `「重载本机登录环境」` | pre-code 产物修正 | closed | R1 (`ccb6e6c7`) 核验已统一对齐源码按钮文案，待 R2 收敛审 |
| F-PRE-05 | Pre-Code R2 (`623114d7`) | major | pre-code | `specs/desktop-workbench/spec.md` 第 55 行对 `ComposerDock` 仍写“仅显式切换非默认项时派发 `session_config_update`（选回默认下发 `null`）”，与 `session_config.rs` / `CapabilitySelectors.tsx` 不一致 | pre-code 产物修正 | closed | R2 (`623114d7`) 同会话点状增量核验已关闭 |
| F-G2-01 | Gate 2 R1 (`970bf189`) | major | `756448c1` | `harness_governance_d1_d11_e2e.rs` D11 `host_b` 未装配 `RotatingLogWriter` 导致 `log_b` 扫描为空目录假阳性，且清理延迟调小发生在回合结束之后未实测 `!staged_b2.exists()` 与符号链接诱饵 | `af65b686` | closed | R2 `6c00296a` 审校及 `5593a1b0` 实测均核验关闭 |
| F-G2-02 | Gate 2 R1 (`970bf189`) | major | `756448c1` | `docs/test/codex-dual-track-verification.md:30` 错将 `daem_025_real_agy_acp_e2e` 命令指向 `--test agy_acp_guardrails`（实际位于 `crates/host/tests/headless_session_loop.rs`） | `af65b686` | closed | R2 `6c00296a` 审校与 `tests.md` `DAEM-024` 同步核验关闭 |
| F-G2-03 | Gate 2 R1 (`970bf189`) | minor | `756448c1` | ① `harness_governance_d1_d11_e2e.rs:987` 注释 `150ms/600ms/950ms` 与实设 `250ms/2500ms/350ms` 不一致；② D1 未装配 `RotatingLogWriter` 与 `control.db` 哨兵扫描 | `af65b686` | closed | R2 `6c00296a` 审校及 `5593a1b0` 实测 `7/7` 通过确认关闭 |

## Verification Results

- 受测版本：分支 `issue428_implement`，最终受测集成 commit `af65b68670a0cb2dd9c18c7252b0dc845f77cab9`（基准 `767d1c8d..af65b686`，前序 R1 基线 `756448c1`；纯文档归档后续 commit 相对于 `af65b686` 零产品与测试代码改动）
- 执行者与环境：独立 `tester`（会话 `5593a1b0`）与独立 `reviewer`（会话 `6c00296a`，接力 R1 `970bf189`），Windows 主机工作区；因宿主机 `D:\Application\Rust\target\debug\auri.exe` 被用户运行中进程锁定，全部 Rust Cargo 验证使用隔离环境变量 `$env:CARGO_BUILD_JOBS="2"; $env:CARGO_TARGET_DIR="D:\Application\Rust\target-issue428"`；详细命令日志与 44 条用例对照表落盘于 gitignored 目录 `testing/runs/p3-qa1-harness-alignment-428/report.md`
- 验证命令及退出码：
  - `cargo test -p auriga-host --test harness_governance_d1_d11_e2e --locked`（`@ af65b686`）：退出码 `0`（`7 passed; 0 failed; 0 ignored`）
  - `cargo test -p auriga-host --test standard_acp_interop --locked`（`@ 756448c1` 及 `af65b686` `check:rust` 覆测）：退出码 `0`（`22 passed; 0 failed; 0 ignored`）
  - `cargo test -p auriga-host --test codex_app_server_interop --locked`（`@ 756448c1` 及 `af65b686` `check:rust` 覆测）：退出码 `0`（`12 passed; 0 failed; 5 ignored`）
  - `cargo test -p auriga-host --test workspace_dependency_rules --locked`（`@ 756448c1` 及 `af65b686` `check:rust` 覆测）：退出码 `0`（`8 passed; 0 failed; 0 ignored`）
  - `npm run check:spec`（`@ af65b686`）：退出码 `0`（13 active+specs / 54 archived passed；12 suites / 300 cases / 247/247 scenarios mapped）
  - `npm run check:web`（`@ 756448c1`，`af65b686` 对 `clients/**` 零改沿用；端口 `127.0.0.1:4173` 空闲）：首次 16 workers 时 `check:static`（10/10）、`vitest`（24 文件 173/173）、`vite build` 全部通过，Playwright 16 workers 下 `81 passed / 5 failed`（WebKit 5 例在 30s 超时）；立即降并发执行 `npm --prefix clients run test:e2e -- --workers=4` 退出码 `0`（`86 passed; 0 failed`，Chromium 43/43 + WebKit 43/43 全过）
  - `npm run check:rust`（`@ af65b686`）：退出码 `0`（`build:web`、`cargo fmt --all --check`、`cargo clippy --workspace --all-targets --all-features --locked -- -D warnings`、全工作区 `--lib --bins` 315 passed / 1 ignored、`--tests --all-features --test-threads=2` 全 33 个集成测试二进制 0 failed、`--doc` `auriga_control_plane` 1+13 passed 全部退出码 `0`）

| Case Scope | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| 39 条确定性 L1–L5 自动化用例（含 `ACP-022/023/027/028/031/032/035/036/037/038(确定性)/040/042/043/046/050/052/056`、`SESS-014/016/020/021/033..038`、`DAEM-024(确定性)/034/038`、`APPR-006`、`PROT-037/043/044`、`WKBN-034/039/041/042/046`） | 独立 `tester`（`5593a1b0`）+ 独立 `reviewer`（`6c00296a`） | `af65b686`（前端沿用 `756448c1` 零改实测） | `passed` | 详见 `testing/runs/p3-qa1-harness-alignment-428/report.md`；其中前端 `WKBN-039/041/046` 所涉 5 例 WebKit 用例在 16 workers 并发下出现 30s 超时抖动，经 `--workers=4` 复测 `86/86` 全绿；`AURIGA_CODEX_ACP_CMD`/`DriverTrack::Auto`/`DEFAULT_CODEX_MODELS`/默认 `-c thread_unload_delay_secs=5`/`read_pool.rs` 零生产残留 |
| 6 项外部真实二进制 / 登录态 L6 `#[ignore]` 探针（`ACP-009`、`ACP-020`、`ACP-053`、`DAEM-007`、`DAEM-025`、`DESK-009` 及 `ACP-038` 2 个真实子探针） | 独立 `tester`（`5593a1b0`） | `af65b686` | `not-run` | 本机未配置 `AURIGA_CODEX_APP_SERVER_CMD`、`AURIGA_PI_ACP_CMD`、`AURIGA_AGY_ACP_CMD` 环境变量；已逐一核实全部函数均带缺失前提显式 `panic!` 防假阳性守卫，不以 mock 替代 |

- 未执行项与已知限制：6 项 L6 外部真实二进制/已认证探针（`ACP-009`、`ACP-020`、`ACP-053`、`DAEM-007`、`DAEM-025`、`DESK-009`）及 `ACP-038` 真实子探针因缺外部 CLI/凭据如实记为 `not-run`；Rust 全量构建隔离于 `D:\Application\Rust\target-issue428` 以避开宿主机运行中 `auri.exe` 文件锁；`#460` 与 `#461` 能力按任务边界未在本单测试或修改源码。
- 问题关闭依据：`F-PRE-01..05` 于编码前门禁关闭；`F-G2-01..03` 于 commit `af65b686` 修复并经 Gate 2 R2 独立审校（`6c00296a`）与独立复测（`5593a1b0`）关闭。
