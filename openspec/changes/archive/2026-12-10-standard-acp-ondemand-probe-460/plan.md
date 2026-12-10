# Plan: 标准 ACP 驱动按需单飞前置能力探测与缓存（#460）

## Execution Model

- 执行：主执行者统筹；已由不继承编码对话的独立 `tester` 起草 `tests.md`；随后由独立 `reviewer` 执行编码前门禁；通过后委派全新独立 `coder` 完成 `WP1`（后端实现、单元测试、跨进程集成测试及权威文档同步）并锁定干净本地集成 `commit SHA`；最后由独立 `tester` 与独立 `reviewer` 并行完成 `WP2` 集成交付门禁并按原子四步归档。
- 隔离：严禁在同一会话兼做 `tests.md` 起草与业务编码；仅在真正并行写入同一代码树时隔离工作区与 `CARGO_TARGET_DIR`。严格禁止修改 `crates/harness-driver/**`、`crates/control-plane/**`、`clients/**`、`Cargo.toml`、`Cargo.lock`、`package.json`、`README.md` 与 `.agents/**`；严禁 `git push` 或变基改写历史。
- 门禁：两道独立门禁——① 编码前（`verify-suite.mjs --change standard-acp-ondemand-probe-460` 与 `npm run check:spec` 全绿后，独立 `reviewer` 按 `[Lens-Harness]` `[Lens-Platform]` 审阅 6 份产物并标 `passed`）；② 集成交付（锁定单一受测集成 `commit SHA`，独立 `tester` 与独立 `reviewer` 并行验收/靶向检视并完成受控收敛闭环）。

## Parallel Assessment

- `WP1` 涉及 `crates/host/src/harness_guardrails.rs`、`crates/host/src/harness_adapter/{spi.rs, mod.rs, drivers/acp_backend.rs}`、`crates/host/tests/{mock_acp_harness.rs, driver_model_permission_switch.rs}` 与 `docs/architecture/{harness.md, decisions.md}`，由单个独立 `coder` 在当前功能分支工作区顺序闭环并跑通全量检查，锁定单一干净受测集成 `commit SHA`；
- `WP2` 在受测集成 `commit SHA` 锁定后，拆分为独立 `tester` 与独立 `reviewer` 只读并行验收与检视，门禁收敛后在纯文档收尾 commit 中执行归档四步。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | 在 `AcpBackend` 与 `HarnessRuntimeStore` 落地按需单飞前置 `initialize` 探测缓存、`<data_dir>/runtime/acp-probe-cwd` 中立空目录、30s 失败冷却、停机取消即时回收、白名单世代失效与同世代非降级合并；扩充 `mock_acp_harness.rs` 并在 `driver_model_permission_switch.rs` 新增 `ACP-057`/`ACP-058`；同步更新 `docs/architecture/{harness.md, decisions.md}` | none | coder | `crates/host/src/harness_guardrails.rs`, `crates/host/src/harness_adapter/spi.rs`, `crates/host/src/harness_adapter/mod.rs`, `crates/host/src/harness_adapter/drivers/acp_backend.rs`, `crates/host/tests/mock_acp_harness.rs`, `crates/host/tests/driver_model_permission_switch.rs`, `crates/host/tests/codex_app_server_interop.rs`, `docs/architecture/harness.md`, `docs/architecture/decisions.md`, `openspec/changes/standard-acp-ondemand-probe-460/tasks.md` | 实现代码、单元测试、跨进程集成测试、同步后的权威文档及锁定受测集成 `commit SHA` | `cargo test -p auriga-host --lib acp_backend --locked`、`cargo test -p auriga-host --test driver_model_permission_switch --locked`、`cargo test -p auriga-host --test harness_governance_rules --locked`、`cargo test -p auriga-host --test workspace_dependency_rules --locked`、`npm run check:spec`、`npm run check:web`、`$env:CARGO_BUILD_JOBS="2"; npm run check:rust` |
| WP2 | 针对受测集成 `commit SHA` 由独立 `tester` 执行 `ACP-057`/`ACP-058` 及全仓门禁实测，由独立 `reviewer` 按 `[Lens-Harness]` `[Lens-Platform]` 靶向检视并完成收敛闭环，随后在纯文档本地提交中回填摘要、勾选 `2.1` 并执行原子四步归档 | WP1 | tester + reviewer | 只读受测集成快照及被忽略目录 `testing/runs/standard-acp-ondemand-probe-460/`（门禁通过后在纯文档提交更新 `plan.md` / `tasks.md` / `openspec/specs/acp-driver/spec.md` / `testing/suites/acp-driver/tests.md` / `openspec/changes/archive/`） | 独立门禁报告、精简 `Verification Results` 摘要及归档对齐后的长期规格与验收套件 | `node testing/suites/verify-suite.mjs`、`npm run check:spec` |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 完成核心实现、跨进程测试与架构文档同步并跑通全量检查，锁定受测集成 `commit SHA` | `cargo test -p auriga-host --test driver_model_permission_switch --locked`、`npm run check:spec`、`npm run check:web`、`$env:CARGO_BUILD_JOBS="2"; npm run check:rust` |
| 2 | WP2 | 依赖 WP1 干净集成 `commit SHA` 完成独立 `tester` + `reviewer` 双重门禁后再执行纯文档归档 | `npm run check:spec` |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `node testing/suites/verify-suite.mjs --change standard-acp-ondemand-probe-460` 与 `npm run check:spec`（仓库根目录） | 校验 6 份产物、全部长期规格与验收套件四列映射 100% 覆盖且 ID 全局唯一，退出码 `0` |
| PV2 | `cargo test -p auriga-host --lib acp_backend --locked` 与 `cargo test -p auriga-host --test driver_model_permission_switch --locked`（仓库根目录） | 覆盖 `ACP-057`、`ACP-058` 全部单元测试与跨进程端到端场景（单飞合并、中立空目录、冷却、白名单失效、停机回收、0 Token 建连同步、非降级合并、线缆零覆写），全部 passed |
| PV3 | `cargo test -p auriga-host --test harness_governance_rules --locked` 与 `cargo test -p auriga-host --test workspace_dependency_rules --locked`（仓库根目录） | 确认生产源码无私加标志、纯冷态无静态假模型名单、静态绝对二分选路与工作区单向依赖门禁全绿 |
| PV4 | `npm run check:web` 与 `$env:CARGO_BUILD_JOBS="2"; npm run check:rust`（仓库根目录，确认端口 `4173` 空闲） | 验证桌面前端（含 `clients/**` 零修改）及全工作区 `fmt`/`clippy -D warnings`/全量 lib/bin/tests/doctests 全绿 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁（6 份产物与方案用例审阅） | 独立 `reviewer`（不继承起草/编码对话） | `[Lens-Harness]` `[Lens-Platform]`：核查增量规格、出站参数与线缆零覆写对照表、单飞与世代锁并发语义、`<data_dir>/runtime/acp-probe-cwd` 跨平台空目录清理、停机取消进程组回收、`ACP-057`/`ACP-058` 断言真实性与无假阳性 | `verify-suite.mjs --change standard-acp-ondemand-probe-460` 与 `npm run check:spec` 通过且无有效 `blocker`/`major` | passed | `R1 (e11734f0) 0 findings / approved`：已对照 `mod.rs`、`session_hub.rs`、`connection.rs`、`process.rs` 核验放行 |
| 集成交付门禁（绑定受测集成 Commit SHA） | 独立 `reviewer`（不继承开发对话）与独立 `tester` | `[Lens-Harness]` `[Lens-Platform]`：核查受测 `commit SHA` `git diff`（仅改写范围内文件）、并发锁序与取消回收、中立空目录与非降级合并、Red Check 与 `ACP-057`/`ACP-058` 实测证据真实性 | 独立 `tester` 必需用例全绿且审查两步收敛 `passed` | passed | `R1 (097ef1f4 @ 9f879dd6) 0 findings / approved`；独立 `tester` (`180d65e0 @ 9f879dd6`) `PASS` |

## Main E2E

```yaml
mode: not-applicable
reason: no-user-surface
basis: "本单（#460 / P3-ACP1）仅在 Rust 宿主后端 AcpBackend 落地标准 ACP 按需单飞前置 initialize 能力探测缓存、受控中立空目录隔离及 0 Token 建连同步衔接，并补充跨进程后端集成测试与架构/长期规格文档，零修改 clients/** 桌面工作台前端代码与客户端协议 DTO；前端能力渲染与底栏选择消费已由前置回归覆盖并由 npm run check:web 回归守护，后端真实跨进程与线缆零覆写闭环由 driver_model_permission_switch（ACP-057、ACP-058）与 npm run check:rust 实测验证。"
alternative_checks:
  - cargo test -p auriga-host --lib acp_backend --locked
  - cargo test -p auriga-host --test driver_model_permission_switch --locked
  - cargo test -p auriga-host --test harness_governance_rules --locked
  - cargo test -p auriga-host --test workspace_dependency_rules --locked
  - npm run check:spec
  - npm run check:web
  - $env:CARGO_BUILD_JOBS="2"; npm run check:rust
```

## Risks

- `[现有标准 ACP 集成测试在 harness_config_list 阶段可能触发预期外探测]` → `AcpBackend::refresh_capabilities` 仅在 `enabled == true` 且二进制已就绪时单飞探测，遇失败立即进入按世代隔离的 `30s` 冷却窗口且探测耗时上限 `min(request_timeout, 5s)`，同时严禁在 `harness_config_list` 上抛出探测异常中断列表返回；若实测发现存量测试冲突则按 Re-plan 规则回退重审。
- `[停机取消时 connect_acp 内部短异步窗口残留子进程]` → `connect_acp` 返回前若 Future 在 `tokio::select!` 被丢弃，同步依赖 `ConnectionIo::drop` 与 `ManagedProcessGroup::drop` 强杀进程组，需在实现后经 `ACP-057` 实测 OS PID 归零验证。
- `[Windows 下并发链接多个 auriga-host 集成测试二进制触发虚拟内存上限]` → 复用已有测试文件 `crates/host/tests/driver_model_permission_switch.rs`，运行 `npm run check:rust` 严格设置 `$env:CARGO_BUILD_JOBS="2"`。

## Handoff

- 分支：`issue460_implementation`；待编码前门禁标 `passed` 后，委派全新独立 `coder` 执行 `WP1`，完成自测与文档同步后勾选 `1.x`（保持 `2.1` 为 `- [ ]`）并提交干净本地集成 `commit SHA` 交接给独立 `tester` 与 `reviewer`。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |

## Verification Results

- 受测版本：`9f879dd674eba9339edf071ad82bc7752594ff75`（分支 `issue460_implementation`）
- 执行者与环境：独立 `tester`（`180d65e0`）与独立 `reviewer`（`097ef1f4`）；Windows（`$env:CARGO_BUILD_JOBS="2"; $env:CARGO_TARGET_DIR="D:\Application\Rust\target-issue460"`）；原始日志存 `testing/runs/standard-acp-ondemand-probe-460/`
- 验证命令及退出码：`acp_backend` lib（10 passed, exit 0）、`driver_model_permission_switch`（7 passed / 3 ignored L6, exit 0）、`codex_app_server_interop` `acp_040`（1 passed, exit 0）、`harness_governance_rules`（7 passed, exit 0）、`workspace_dependency_rules`（8 passed, exit 0）、`verify-suite.mjs --change standard-acp-ondemand-probe-460`（exit 0）、`npm run check:spec`（exit 0）、`npm run check:web`（12+173+86 passed, exit 0）、`npm run check:rust`（fmt/clippy/lib/bins/tests/doctests 全绿, exit 0）

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| ACP-057 | 独立 `tester` (`180d65e0`) | `9f879dd674eba9339edf071ad82bc7752594ff75` | passed | `acp_backend` 单测 2 条 + `driver_model_permission_switch::acp_057_*` 跨进程全过：并发单飞 1 次 `initialize`、`<data_dir>/runtime/acp-probe-cwd` 及纯内存 `Drop` 清理、冷却与白名单换代失效、停机取消即时归零、首轮线缆零覆写、零凭据泄漏 |
| ACP-058 | 独立 `tester` (`180d65e0`) | `9f879dd674eba9339edf071ad82bc7752594ff75` | passed | `driver_model_permission_switch::acp_058_*` 跨进程全过：前两次 `harness_config_list` 零 `session/new`、0 Token `resume_session_only` 立即同步 `SessionsSummary` Watch、未改零覆写与单维切换、同世代空 `initialize` 非降级合并、停机 PID 归零 |

- 未执行项与已知限制：`driver_model_permission_switch` 中既有 3 条需本机真实外部 CLI 与登录态的 `acp_044_real_*` L6 探针在默认测试集中按 `#[ignore]` 跳过（未改动且与本次 Mock 跨进程验收正交）
- 问题关闭依据：none（Gate 1 与 Gate 2 均 R1 `0 findings / approved`）
