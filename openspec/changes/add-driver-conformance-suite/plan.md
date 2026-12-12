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
| WP3 | 同一提交独立验收和交付检视 | WP1、WP2 | tester、reviewer | `openspec/changes/add-driver-conformance-suite/plan.md`、`openspec/changes/add-driver-conformance-suite/tasks.md` | 测试摘要与审查结论 | PV1–PV4 |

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
| 编码前门禁 | 独立 reviewer | [Lens-Harness] 能力分支、线缆原文与零覆写 [Lens-Platform] 进程隔离回收 [Lens-Governance] CI 与负控可信度 | PV4 通过，方案与用例无有效未关闭高危项，按规则收敛 | passed | R1 单轮通过，0 findings。基线 `462626e2` 上的 `skip_specs` 方案与 DCONF-001 至 007 已对照长期契约、双轨适配器和受管夹具复核。确认恢复负控区分实收拒绝与缺帧、审批原文及取消可观测、进程归属与退出可交叉核验，三平台 CI 入口覆盖。PV4 通过，执行结果待集成验收。 |
| 集成交付门禁 | 独立 tester 与 reviewer | [Lens-Harness] 实收请求及回执 [Lens-Platform] 取消不株连、退出 [Lens-Governance] 增量、报告与扩展边界 | 同一干净提交独立验收与检视通过，高危项闭环 | pending | 待提交 |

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

## Verification Results

Windows 基线 `462626e2` 已通过 PV2 中的 9 项专项和 PV3 的 22 项静态规则。新套件尚未验收。
