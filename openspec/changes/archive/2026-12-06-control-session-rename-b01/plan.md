# Plan

## Execution Model

- 执行：主执行者统筹，在独立于起草 `tests.md` 的会话中由 `coder` 实施 `WP1`（`crates/control-plane` 业务实现与单元测试自测闭环）；随后在 `feat/b01-session-rename` 分支锁定干净 Git `commit SHA`（保持 `tasks.md` `2.1` 为 `- [ ]`），交由不继承开发对话的独立 `tester` 与独立 `reviewer` 针对同一 `commit SHA` 并行执行集成交付门禁。
- 隔离：当前在独立隔离 worktree `d:\Project\Auriga\.worktrees\b01-session-rename`（分支 `feat/b01-session-rename`，基于 `origin/main`）推进，搭配独立构建缓存 `CARGO_TARGET_DIR = d:\Project\Auriga\.target-wt\b01-session-rename`，严格零 `clients/*` 文件改动、零 `crates/contract` / `crates/host` 业务改动，严禁执行 `git push` 或改写历史。
- 门禁：只设两道独立门禁——① 编码前门禁（`node testing/suites/verify-suite.mjs --change control-session-rename-b01` 与 `npm run check:spec` 通过后，独立 `reviewer` 按 `[Lens-Contract]` `[Lens-Security]` 审阅 6 份产物并达成收敛 `passed`）；② 集成交付门禁（锁定受测集成 `commit SHA` 后并行验收与靶向收敛检视）。

## Parallel Assessment

- `WP1` 涉及同一 crate（`crates/control-plane`）内的 `domain/ops.rs`、`domain/session_hub.rs`、`app/mod.rs` 及对应测试文件，内部紧密耦合，采取单一 `WP1` 串行闭环，避免无意义的跨工作包合并冲突。
- `WP2` 依赖 `WP1` 完成并提交干净集成 `commit SHA` 后启动，由独立 `tester` 与独立 `reviewer` 并行只读/隔离执行门禁检查。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | 实现 `session_rename` 标题归一化脱敏、`is_deleting_session` 并发硬删除拦截、`ControlStore::update_session_title` 持久化、`WatchTopic::SessionsSummary` 实时广播及全量单测/`ingress` 联调（覆盖 `SESS-025`、`SESS-026`） | none | coder | `crates/control-plane/src/domain/ops.rs`, `crates/control-plane/src/domain/session_hub.rs`, `crates/control-plane/src/app/mod.rs`, `crates/control-plane/src/tests.rs`, `crates/control-plane/src/m2_tests.rs` | `normalize_session_title`、共享 `build_session_summary`、`ControlPlaneApp::session_rename` 闭环实现、中文文档注释、Red Check 实证与覆盖权限/归一化/零进程/跨连接广播/持久幂等全测 | `cargo test -p auriga-control-plane --locked` 与 `npm run check:rust` |
| WP2 | 锁定干净集成 `commit SHA`，完成独立 `tester` 验收与独立 `reviewer` 交付检视收敛，随后执行纯文档收尾与归档 | WP1 | tester / reviewer | `openspec/changes/control-session-rename-b01/plan.md`, `openspec/changes/control-session-rename-b01/tasks.md`, `openspec/specs/session-execution/spec.md`, `openspec/specs/client-protocol/spec.md`, `testing/suites/session-execution/tests.md`, `testing/suites/client-protocol/tests.md` | 门禁验收证据回填、原子四步归档与零 `clients/*` 改动核验 | `npm run check:spec` 与 `npm run check:rust` |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 完成 `crates/control-plane` 全部业务与测试修改并生成干净受测 `commit SHA` | `cargo test -p auriga-control-plane --locked`、`cargo test -p auriga-host --test storage_integration --locked`、`npm run check:rust`、`npm run check:spec` |
| 2 | WP2 | 基于 `WP1` 受测 `commit SHA` 完成独立门禁并通过纯文档原子归档收尾 | `npm run check:spec` 与 `git diff <tested-sha>..HEAD` 零代码改动核验 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `node testing/suites/verify-suite.mjs --change control-session-rename-b01` 与 `npm run check:spec`（工作区 `D:\Project\Auriga`） | 6 份产物结构、双向绑定、相对链接与增量需求场景覆盖率 100% 通过（退出码 `0`） |
| PV2 | `cargo test -p auriga-control-plane --locked` 与 `cargo test -p auriga-host --test storage_integration --locked`（工作区 `D:\Project\Auriga`） | 覆盖 `SESS-025`、`SESS-026`、`prot_030_031_032` 与 SQLite `update_session_title` 一致性全部通过（退出码 `0`） |
| PV3 | `npm run check:rust`（工作区 `D:\Project\Auriga`） | `build:web`、`cargo fmt --check`、`clippy -D warnings`、工作区单向依赖门禁 `workspace_dependency_rules` 与全部 Rust 测试/文档测试通过（退出码 `0`） |
| PV4 | `git diff --name-only origin/main..HEAD`（工作区 `D:\Project\Auriga`） | 严禁出现任何 `clients/*` 文件变更，`git diff --check` 零空白/格式问题 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁（`proposal.md`、`specs/`、`design.md`、`tests.md`、`plan.md`、`tasks.md`） | 独立 `reviewer`（不继承开发/用例起草对话） | `[Lens-Contract]` `[Lens-Security]`：标题归一化上限与控制字符边界、脱敏无标题原文泄漏、`SessionWriteToken` 隔离、`deleting_sessions` 防竞态、持久幂等指纹冲突与测试防假阳性 | `verify-suite.mjs --change control-session-rename-b01` 与 `npm run check:spec` 通过，且 R1/R2 无未闭环 `blocker`/`major` | passed | `R1 -> R2 (clean-pass)`：R1 `R1-01`/`R1-02` 已修订并由 R1 reviewer 核验关闭；R2 冷启动收敛审 `0 findings / passed`（`verify-suite.mjs` 与 `npm run check:spec` 全绿） |
| 集成交付门禁（受测集成 `commit SHA`） | 独立 `reviewer`（不继承开发对话） | `[Lens-Contract]` `[Lens-Security]`：核查 `origin/main..<tested-sha>` 实际 diff、零 `clients/*` 改动、无 `unwrap`/`expect`、跨连接广播与持久幂等测试真实性、Red Check 证据与脱敏保护 | 全部有效高危问题达成受控两步收敛闭环 | passed | `R1 (clean-pass on 8dc4a00c)`：独立 `reviewer` 针对 `origin/main..8dc4a00ca380ae6b4764fe2c634b669ccef6e7ae` 只读检视给出 `0 findings / passed`；结合独立 `tester` 实机全绿验证闭环放行 |

## Main E2E

```yaml
mode: required
```

- 真实入口与边界：经控制面统一通信入口 `auriga_control_plane::ingress::open_in_process_channel` / `serve_connection` 发起端到端交互（包含跨连接 `WatchTopic::SessionsSummary` 实时推送与持久幂等跨实例重建验证），结合 `auriga-host` 的 `storage_integration` 核验 `SqliteControlStore::update_session_title` 真实落库，全程不拉起任何外部 Harness 子进程且严禁触碰 `clients/*`。
- 数据隔离与清理：所有测试使用临时内存通道或 `tempfile` 隔离目录，完成后清理临时资源与任务句柄，零影响用户本地数据库与配置。

## Risks

- [并发执行 `session_rename` 与 `session_delete_hard` 竞态] → 在写库前校验 `is_deleting_session` 拦截，删库后即使存在交错窗口，`notify_watch_updated` 也会基于最新 `control.db` 快照屏蔽幽灵会话。
- [既有 `C-01` 占位测试 `prot_030_031_032_c01_control_plane_stubs_durability_and_guards` 断言 `session_rename` 返回 `CapabilityUnsupported`] → 在 `WP1` 中同步更新该断言以反映 `session_rename` 已落地而 `session_config_update` 保持占位，避免假失败或语义脱节。
- [无意修改 `clients/*` 触发与 Track F 并行冲突] → 所有实现与测试严格收口在 `crates/control-plane`，交付前显式检查 `git diff --name-only origin/main..HEAD`。

## Handoff

- 分支与隔离工作区：`feat/b01-session-rename`（隔离 worktree `d:\Project\Auriga\.worktrees\b01-session-rename`，`CARGO_TARGET_DIR = d:\Project\Auriga\.target-wt\b01-session-rename`，基于 `origin/main`，禁止触碰 `clients/*`，禁止 `git push`）。
- 交接流程：`WP1` 完成并通过自测后，仅勾选 `tasks.md` `1.x`（保持 `2.1` 为 `- [ ]`）提交干净 `commit SHA`，交独立 `tester` 与 `reviewer` 并行验收与检视；运行日志写入被忽略的 `testing/runs/control-session-rename-b01/`。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| R1-01 | R1 pre-code reviewer | blocker | working-tree | `MAX_SESSION_TITLE_CHARS = 200`（UTF-8 至多 800 字节）导致 `tests.md` SESS-025 要求的 `1024` 字节合法边界及 `<= 200` 字符但 `> 1024` 字节用例在数学上不可达 | working-tree (pre-code) | closed | 已按方案 A 修订 `design.md`、`tests.md`、`tasks.md`，R1 reviewer 增量核验关闭 |
| R1-02 | R1 pre-code reviewer | minor | working-tree | `specs/session-execution/spec.md` 与 `tests.md` 误引用不存在的 `HarnessPort::open_session`，应为 `start_session` 与 `resume_session` | working-tree (pre-code) | closed | 已统一更正为 `start_session` 与 `resume_session`，R1 reviewer 增量核验关闭 |

## Verification Results

- 受测版本：`8dc4a00ca380ae6b4764fe2c634b669ccef6e7ae`（分支 `feat/b01-session-rename`，隔离 worktree `d:\Project\Auriga\.worktrees\b01-session-rename`）
- 执行者与环境：独立 `tester` 与独立 `reviewer`（Windows 本地环境）
- 验证命令及退出码：
  - `cargo test -p auriga-contract --locked` → 退出码 `0`（32 passed, 0 failed）
  - `cargo test -p auriga-contract ts_bindings --locked`（未设置 `AURIGA_UPDATE_TS_BINDINGS`）→ 退出码 `0`（1 passed）
  - `cargo test -p auriga-control-plane --locked` → 退出码 `0`（67 passed + doctests 1+13 passed）
  - `cargo test -p auriga-host --test storage_integration --locked` → 退出码 `0`（6 passed）
  - `cargo test -p auriga-host --test workspace_dependency_rules --locked` → 退出码 `0`（8 passed）
  - `npm run check:rust` → 退出码 `0`（`build:web` + `cargo fmt --check` + `clippy -D warnings` + workspace 全套单测/集成测试与 doctests 全绿）
  - `npm run check:spec` → 退出码 `0`（13 active/specs passed, 25 archived passed, 12 durable suites / 229 cases / 181/181 scenarios mapped）
  - `git diff --name-only origin/main..8dc4a00ca380ae6b4764fe2c634b669ccef6e7ae` → 仅 13 个控制面与 OpenSpec 文件，零 `clients/*` 及零 `crates/contract` / `crates/host` 业务代码改动
  - 原始日志路径：`testing/runs/control-session-rename-b01/`（`cargo-test-*.log`、`npm-run-check-*.log`）

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| SESS-025 | 独立 `tester` (Windows) | `8dc4a00ca380ae6b4764fe2c634b669ccef6e7ae` | passed | 覆盖 `normalize_session_title` 全边界（`None`/空白/裁剪/200 多字节/201 字符/>1024 字节/控制字符）、四角色 `SessionWriteToken` 矩阵、并发硬删除拦截、冷/热/已归档会话、脱敏断言、探针零进程调用及 `auriga-contract` / `workspace_dependency_rules` 全绿 |
| SESS-026 | 独立 `tester` (Windows) | `8dc4a00ca380ae6b4764fe2c634b669ccef6e7ae` | passed | 覆盖真实 `ingress` 跨连接 `WatchTopic::SessionsSummary` 递增实时推送、已归档防冗余帧、同实例与跨重启持久幂等重放（写库计数不增）、同键异参冲突及 SQLite `storage_integration` 一致性全绿 |
| Linux / macOS 跨平台验证 | — | `8dc4a00ca380ae6b4764fe2c634b669ccef6e7ae` | not-run | 当前物理环境为 Windows，未在 Linux/macOS 实机执行（由 GitHub Actions CI 覆盖） |

- 未执行项与已知限制：Windows 本地未执行 macOS/Linux 实机验证；workspace 测试中 16 项默认 `#[ignore]` 外部真实 CLI / Release 性能 / TPM 探针未执行；本单零 `clients/*` 改动，未执行前端运行时 Playwright E2E（由下游 `F-03` 独立验收）。
- 问题关闭依据：`R1-01`、`R1-02` 已在编码前收敛关闭；集成交付门禁 `tester` 与 `reviewer` 均为 `0 findings / passed`。
