# Plan

## Execution Model

- 执行：主执行者统筹，独立 `coder`（不继承起草 `tests.md` 的对话）按 `WP1 → WP2` 串行闭环并自测各子包；集成完成后锁定本地功能分支 `feat/pairing-role-downgrade-b08` 干净 Git `commit SHA`，交由独立 `tester` 与独立 `reviewer`（均不继承 `coder` 开发对话）针对同一 `commit SHA` 并行门禁。
- 隔离：工作区即当前功能分支 `feat/pairing-role-downgrade-b08`（严格基于最新 `origin/main`，禁止修改 `main`、禁止改动 `clients/*` 文件、禁止改动 `crates/contract/*` / `schemas/protocol/v1/*` / `crates/remote-gateway/*` / `Cargo.toml` / `Cargo.lock`、禁止执行 `git push`）。
- 门禁：仅设两道独立门禁——① 编码前门禁（`verify-suite.mjs` 与 `npm run check:spec` 通过后，独立 `reviewer` 按绑定 `[Lens-Security]` `[Lens-Contract]` 审阅 6 份产物并达成收敛 `passed`）；② 集成交付门禁（锁定干净 `commit SHA` 后由独立 `tester` 与 `reviewer` 并行验收与检视）。

## Parallel Assessment

- `WP1`（`crates/control-plane` 信任域裁决函数 `resolve_pairing_granted_role`、`PendingPairingRegistry::finalize_approved_decision` 与 `ControlPlaneApp::pairing_request_decide`）是 `WP2`（`crates/host` 中 `device_cli` 前置拦截、CLI `--request-id --role` 路由与宿主端到端测试）的前置依赖，因此采取 `WP1 → WP2` 串行推进。
- 集成交付门禁阶段 `tester` 与 `reviewer` 针对同一锁定 `commit SHA` 只读/隔离并行执行。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | 在控制面信任域与应用层落地 2A 单向角色降级、轮询角色同步、入口前置失败关闭与越权提级拦截，并更新/新增控制面单元测试（覆盖 `TRST-009` 单测部分与 `PROT-032` 控制面部分） | none | coder | `crates/control-plane/src/domain/trust.rs`, `crates/control-plane/src/app/mod.rs`, `crates/control-plane/src/m4_trust_tests.rs`, `crates/control-plane/src/tests.rs` | `resolve_pairing_granted_role`、`finalize_approved_decision` 签名与写入生效角色、`pairing_request_decide` 移除占位并落地裁决、`trst_009_*` 与更新后 `prot_030_031_032_*` 单测及中文注释 | `cargo test -p auriga-control-plane --all-targets --all-features --locked` |
| WP2 | 在 `auriga-host` 支持 `auri device approve --request-id <ID> [--role client/notifier]` 在线最小权限降级（保持 TTY 强确认），并落地真实宿主 Direct TLS 1.3 WSS 端到端集成测试（覆盖 `TRST-009` CLI 与端到端部分） | WP1 | coder | `crates/host/src/device_cli.rs`, `crates/host/src/bin/auri.rs`, `crates/host/tests/m4_remote_gateway_and_tls.rs` | `approve_pending_with_role_and_terminal`（保留 `approve_pending_with_terminal` 兼容包装）、`auri.rs` 互斥调整与帮助/单测同步、`trst_009_host_e2e_*` 集成测试及中文注释 | `cargo test -p auriga-host --test m4_remote_gateway_and_tls --locked` |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 冻结信任域单向裁决函数、控制面入口语义与 `finalize_approved_decision` 签名 | `cargo test -p auriga-control-plane --all-targets --all-features --locked` 与 `cargo test -p auriga-control-plane --doc --locked` |
| 2 | WP2 | 消费 `WP1` 公开函数完成 CLI 降级交互、宿主端到端验证与全仓检查 | `npm run check:rust` + `npm run check:spec` |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `node testing/suites/verify-suite.mjs --change pairing-role-downgrade-b08` 与 `npm run check:spec`（工作区 `D:\Project\Auriga`） | OpenSpec 六产物结构、映射 100% 覆盖与全仓规范校验退出码 `0` |
| PV2 | `cargo test -p auriga-control-plane --all-targets --all-features --locked` 与 `cargo test -p auriga-control-plane --doc --locked`（工作区 `D:\Project\Auriga`） | 覆盖 `TRST-009` 控制面单测、`TRST-006` 回归、`PROT-032` 控制面测试与 `domain::trust` `compile_fail` doctest 全部通过（退出码 `0`） |
| PV3 | `cargo test -p auriga-host --test m4_remote_gateway_and_tls --locked`、`cargo test -p auriga-host --bin auri --locked` 与 `cargo test -p auriga-host --test workspace_dependency_rules --locked`（工作区 `D:\Project\Auriga`） | 覆盖 `TRST-009` CLI 与真实 Direct TLS 1.3 WSS 握手范围锁定、参数解析单测及工作区单向依赖门禁全部通过（退出码 `0`） |
| PV4 | `npm run check:rust`（工作区 `D:\Project\Auriga`） | 全量 `build:web`、`cargo fmt --check`、`clippy -D warnings`、workspace 全部测试与 `ts_bindings` / `json_schema` 零漂移（覆 `PROT-032`）全部通过（退出码 `0`） |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁（`proposal`/`specs`/`design`/`tests`/`plan`/`tasks`） | 独立 `reviewer`（不继承起草或开发对话） | `[Lens-Security]` `[Lens-Contract]`：单向降级/越权提级闭环、入口前置失败关闭、轮询缓存一致性、`TrustGate` 边界、CLI 防绕过、与 `PROT-032` 冲突消解及零 `clients/*` 改动边界 | `verify-suite.mjs` 与 `npm run check:spec` 通过，且 R1/R2 收敛达成 0 有效 `blocker`/`major` | passed | R1 passed（0 `blocker` / 0 `major`；3 项非阻断 `minor` `R1-M1`..`R1-M3` 已纳入编码指令；`verify-suite.mjs`、`openspec validate --strict` 与长期规格/归档校验退出码 `0`） |
| 集成交付门禁（锁定本地分支干净 Git `commit SHA`） | 独立 `reviewer`（与集成 `tester` 并行且不继承 `coder` 对话） | `[Lens-Security]` `[Lens-Contract]`：实际 `git diff`（确认零 `clients/*`/依赖改动）、`trust_write_lock` 锁顺序与不变量、CLI 交互与脱敏、Red Check 证据、集成测试防假阳性及 `Verification Results` 真实性 | 绑定同一 `commit SHA` 达成 0 有效 `blocker`/`major` | passed | R1 passed（0 `blocker` / 0 `major` / 0 `minor`；绑定受测 `commit SHA` `ebc8ebfc65e6bb7a37d2ab07804d69f0149b6726`，独立 `tester` 实测全绿收敛） |

## Main E2E

```yaml
mode: required
```

- **真实入口**：`HeadlessHost` + `auriga-remote-gateway`（Direct TLS 1.3 WSS + HTTPS 配对端点）+ `auriga_host::device_cli::approve_pending_with_role_and_terminal`（对齐 `auri device approve --request-id <ID> --role notifier`）+ `auriga-control-plane`（`TrustGate`、`PendingPairingRegistry`、`ControlPlaneApp`）。
- **数据隔离与清理验证**：所有宿主集成测试使用随机独立临时 `--data-dir`、`--log-dir` 与短路径 `LocalOwnerEndpoint`，配置 `KeyVaultPolicy { prefer_hardware: false, .. }` 隔离本机密钥环，测试结束调用 `HeadlessHost::shutdown()` 五步停机并清理全部临时目录；原始日志保存于被忽略的 `testing/runs/pairing-role-downgrade-b08/`。

## Risks

- **C-01 占位测试联动失败风险**：`crates/control-plane/src/tests.rs` 原 `prot_030_031_032_c01_control_plane_stubs_durability_and_guards` 断言 `granted_role: Some(Client | Notifier)` 返回 `CapabilityUnsupported`，若未同步更新会失败。已在 `WP1` 显式纳入更新并与 `PROT-032` 长期规格保持一致。
- **跨平台本地环境限制**：当前本地工作环境为 Windows，Linux 与 macOS 实机构建与测试无法在本地直接运行，集成验收阶段按规范记为 `not-run`（由 CI 覆盖）。

## Handoff

- **开发交接（Coding Handoff）**：编码前门禁在 `## Code Review` 标为 `passed` 后，委派不继承 `tests.md` 起草对话的独立 `coder` 在分支 `feat/pairing-role-downgrade-b08` 实施 `WP1 → WP2`；完成 `tasks.md` `1.1`、`1.2` 勾选并运行自测与 Red Check 后，保持 `2.1` 为 `- [ ]`，在本地提交干净 `commit SHA` 停手交接。
- **门禁交接（Integration Gate Handoff）**：待更新 `commit SHA` 后，并行委派独立 `tester` 与独立 `reviewer` 针对同一干净 `commit SHA` 验收与检视。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |

## Verification Results

- 受测版本：`ebc8ebfc65e6bb7a37d2ab07804d69f0149b6726`（分支 `feat/pairing-role-downgrade-b08`）
- 执行者与环境：独立 `tester` 与独立 `reviewer`（Windows 11 本地隔离工作树 `D:\Project\Auriga\.worktrees\pairing-role-downgrade-b08`）
- 验证命令及退出码：
  - `node testing/suites/verify-suite.mjs --change pairing-role-downgrade-b08` → 退出码 `0`（`implementation-ready, 2 cases`）
  - `npm run check:spec` → 退出码 `0`（13 active + 25 archived + 12 suites / 229 cases / 181/181 scenarios mapped）
  - `cargo test -p auriga-contract --all-targets --all-features --locked` → 退出码 `0`（32 passed, 0 failed；未设置 `AURIGA_UPDATE_*`）
  - `cargo test -p auriga-control-plane --all-targets --all-features --locked` → 退出码 `0`（65 passed, 0 failed）
  - `cargo test -p auriga-control-plane --doc --locked` → 退出码 `0`（1+13 passed, 0 failed）
  - `cargo test -p auriga-host --test m4_remote_gateway_and_tls --locked` → 退出码 `0`（8 passed, 0 failed）
  - `cargo test -p auriga-host --bin auri --locked` → 退出码 `0`（5 passed, 0 failed）
  - `cargo test -p auriga-host --test workspace_dependency_rules --locked` → 退出码 `0`（8 passed, 0 failed）
  - `npm run check:rust` → 退出码 `0`（`build:web` + `cargo fmt --check` + `clippy -D warnings` + workspace 全量 349 标准用例 + 14 集成用例 + doc tests 全绿，16 项既有外部硬件/真机探针 `ignored`）
  - `npm run check:web` → 退出码 `0`（`check:static` 10 passed、`vitest` 11 files / 47 passed、`vite build`、Playwright 32 passed）
  - 原始执行日志：`testing/runs/pairing-role-downgrade-b08/`（`00-verify-suite.log` 至 `09-check-web.log`）

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| TRST-009 | 独立 `tester` (Windows) | `ebc8ebfc65e6bb7a37d2ab07804d69f0149b6726` | passed | `trst_009_pairing_role_downgrade_matrix_and_escalation_guard` 与 `trst_009_host_e2e_pairing_role_downgrade_cli_and_welcome_scope_lock`（含真实 `HeadlessHost` + Direct TLS 1.3 WSS 握手 `WelcomeFrame.grantedScope == RemoteNotifier` 与会话读写拦截、CLI 交互与防绕过、日志脱敏）全绿通过 |
| PROT-032 | 独立 `tester` (Windows) | `ebc8ebfc65e6bb7a37d2ab07804d69f0149b6726` | passed | `auriga-contract` 32/32、`prot_030_031_032_c01_control_plane_stubs_durability_and_guards` 入口前置失败关闭与 Worktree 保护、`workspace_dependency_rules` 8/8 及 `npm run check:web` 全部通过 |
| TRST-006（回归） | 独立 `tester` (Windows) | `ebc8ebfc65e6bb7a37d2ab07804d69f0149b6726` | passed | `trst_006_*` 与 `rmtg_004_*` 回归全部通过 |
| Linux / macOS 跨平台验证 | — | `ebc8ebfc65e6bb7a37d2ab07804d69f0149b6726` | not-run | 当前本地物理环境为 Windows，Linux/macOS 实机构建与测试未执行（由 CI 覆盖） |

- 未执行项与已知限制：Linux 与 macOS 实机构建与测试在本地为 `not-run`；`npm run check:rust` 中 16 项既有的外部真实 Harness / Release 性能 / 物理 TPM 2.0 `#[ignore]` 探针保持跳过；工作区零 `clients/*`、`crates/contract/*`、`schemas/protocol/v1/*`、`crates/remote-gateway/*` 与 `Cargo.*` 改动。
- 问题关闭依据：none（集成交付门禁 `reviewer` R1 为 0 `blocker` / 0 `major` / 0 `minor`）
