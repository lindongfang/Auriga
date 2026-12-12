# Plan

## Execution Model

从 `462626e2` 的干净工作树创建本地分支 `codex/528-driver-conformance`。仅改宿主测试与说明，`skip_specs: true`。独立 tester 先设计用例，编码前由独立 reviewer 核对，开发与定向自测后由两者基于同一干净提交分别验收、检视。

## Parallel Assessment

两个方言的调研可并行。公共断言、适配夹具与结果格式共享测试入口，串行落地，避免重复实现与共享编译目录争用。验收和只读审查并行。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1、SC2，公共操作与偏差判定 | 无 | coder | `crates/host/tests/driver_conformance.rs`、`crates/host/tests/driver_conformance/`、`crates/host/tests/support/mod.rs`、`crates/host/tests/codex_app_server_interop.rs`、`crates/host/tests/mock_acp_harness.rs` | 双轨受管夹具与共用断言、虚报负例、测试模块说明 | PV1、PV2 |
| WP2 | SC3、SC4，三平台结果与扩展指引 | WP1 | coder | `crates/host/tests/driver_conformance.rs`、`docs/test/driver-conformance.md`、`docs/test/codex-dual-track-verification.md` | 默认 CI 可见的结果、接入与复验步骤 | PV1、PV3、PV4 |
| WP3 | 同一提交独立验收和交付检视 | WP1、WP2 | tester、reviewer | `openspec/changes/archive/2026-12-12-add-driver-conformance-suite/plan.md`、`openspec/changes/archive/2026-12-12-add-driver-conformance-suite/tasks.md` | 测试摘要与审查结论 | PV1–PV4 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 确立可失败的公共断言 | 双轨夹具、既有专项 |
| 2 | WP2 | 以实际执行分支输出结果 | 默认捕获下的报告、静态门禁和文档 |
| 3 | WP3 | 在干净提交判定验收结果 | 受影响用例与两道门禁 |

## Project Verify

所有命令从仓库根目录执行。以 [独立用例](tests.md) 中的实收断言和非零用例数为准。

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `cargo test -p auriga-host --locked --test mock_acp_harness --test mock_codex_app_server --test driver_conformance -- --test-threads=2` | DCONF-001 至 DCONF-006，双轨执行，虚报被精准拒绝，报告区分支持、拒绝与未执行；对照三平台 CI 的工作区集成测试入口 |
| PV2 | `cargo test -p auriga-host --locked --test mock_acp_harness --test mock_codex_app_server --test standard_acp_interop --test codex_app_server_interop --test driver_model_permission_switch --test driver_isolation_and_concurrency --test harness_governance_d1_d11_e2e -- acp_038_dual_track acp_061_ acp_resume_and_load issue_426_codex cross_native_plugin d2_d3 --test-threads=2` | DCONF-001、002、004 的既有控制面和方言专项回归 |
| PV3 | `cargo test -p auriga-host --locked --test workspace_dependency_rules --test harness_governance_rules`，`cargo fmt --all --check`，`cargo clippy -p auriga-host --tests --locked -- -D warnings` | DCONF-007，依赖与治理门禁、格式、静态检查通过 |
| PV4 | `node testing/suites/verify-suite.mjs --change add-driver-conformance-suite`，`npm run check:spec`，`git diff --check` | 结构、用例映射、说明及变更格式通过 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Harness] 能力分支、线缆原文与零覆写 [Lens-Platform] 进程隔离回收 [Lens-Governance] CI 与负控可信度 | PV4 通过，方案与用例无有效未关闭高危项，按规则收敛 | passed | R1 单轮通过，0 findings。基线 `462626e2` 上的 `skip_specs` 方案与 DCONF-001 至 007 已对照长期契约、双轨适配器和受管夹具复核。确认恢复负控区分实收拒绝与缺帧、审批原文及取消可观测、进程归属与退出可交叉核验，三平台 CI 入口覆盖。PV4 通过。 |
| 集成交付门禁 | 独立 tester 与 reviewer | [Lens-Harness] 实收请求及回执 [Lens-Platform] 取消不株连、退出 [Lens-Governance] 增量、报告与扩展边界 | 同一干净提交独立验收与检视通过，高危项闭环 | passed | `c057d8642ecde9e5dd28c1b3b8b8b58b3eda78cb`。R1 reviewer 0 findings，tester 提出的 DCONF-T01 已在 `4946ad3b` 经原提出者复核关闭。reviewer 核对文档增量后维持通过 |

## Main E2E

```yaml
mode: not-applicable
reason: no-user-surface
basis: 仅新增测试准入与接入说明，无用户入口或产品行为变更。
alternative_checks:
  - 经实际宿主适配器与受管进程标准输入输出核对双轨交互和进程退出
  - 复跑现有控制面恢复及握手能力隔离专项
```

## Risks

本机仅能执行 Windows。未实际运行的 macOS、Linux 和真实工具分别记录原因。原始数据仅保留在本地隔离目录，报告不回显线缆正文。

## Handoff

本地开发提交包含自动化测试、文档和开发勾选。交接时保留 WP3 未勾选，提供干净提交 SHA 与 PV1–PV4。原始日志限 `testing/runs/add-driver-conformance-suite/`。仅新增测试脚手架，负控由真实对端拒绝触发，无产品改动需要人工退化。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| DCONF-T01 | R1 tester | minor | `c057d864` | 接入说明中 ACP-077、ACP-085 与定向过滤词对应错误 | `4946ad3b` | closed | 原 tester 对照长期套件核实编号、注册步骤与 8 组过滤词，记录于 `testing/runs/add-driver-conformance-suite/tester-doc-recheck.log` |

## Verification Results

- 受测提交 `c057d8642ecde9e5dd28c1b3b8b8b58b3eda78cb`，本地 Windows，Rust 1.98.1。独立 tester 和 reviewer 以同一干净提交验收和检视。仅在说明修正 `4946ad3b` 后复核受影响的文档。
- 受管测试使用工作树内 `--target-dir target` 隔离共享编译目录。PV1、PV2、PV3、PV4 均退出 0。独立执行日志见 `testing/runs/add-driver-conformance-suite/tester-pv*.log`。

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| DCONF-001、DCONF-002 | tester | `c057d864` | passed | 轨道隔离、ACP 两种恢复及明确拒绝、Codex 原线程恢复、参数和恢复前后请求均符合预期 |
| DCONF-003 | tester | `c057d864` | passed | 受控对端声明支持，实收两次不同的恢复请求，公共比较器识别出声明与拒绝的偏差 |
| DCONF-004、DCONF-005 | tester | `c057d864` | passed | 数字与未知决策原文、回执、显式取消、会话隔离通过。每轮 7 项中逐个核对 14 个进程均已退出且不再受管 |
| DCONF-006 Windows | tester、主执行者 | `c057d864` | passed | 受控套件在默认与全特性下均为 7/7，默认捕获下可见 7 条报告。工作区全特性首次链接遇到 LNK1104，重试通过 |
| DCONF-006 macOS、Linux | tester | `c057d864` | not-run | 已核对三平台 CI 自动发现路径。本机只有 Windows，未推送触发远端运行 |
| DCONF-006 真实 CLI | tester | `c057d864` | not-run | 本单仅运行受控夹具。实机按 ACP-044、ACP-086 和 #529 独立留证 |
| DCONF-007 | tester | `c057d864`、`4946ad3b` | passed | 治理 14 项、依赖 8 项、格式与 Clippy 通过，接入说明经增量复核 |

另有 PV2 既有专项 11 项和审批专项 3 项通过。主执行者构建桌面资源后运行 `cargo test --workspace --tests --all-features --locked --target-dir target -- --test-threads=2`，43 组共 683 项通过、0 项失败、20 项按配置忽略，退出 0。详见 `testing/runs/add-driver-conformance-suite/windows-workspace-retry.log`。以上定向结果包含在工作区测试中，不重复累加。
