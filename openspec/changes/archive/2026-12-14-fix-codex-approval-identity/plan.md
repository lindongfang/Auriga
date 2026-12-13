# Plan

## Execution Model

基线 46b8c1a7。独立 tester 编写验收资产，单写者实施。

## Parallel Assessment

审批生成、模拟回归和复验共用同一链路，串行实施。集成交付验收与审查并行。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1 重启后独立审批 | none | coder | crates/host/、testing/、docs/plans/frontend-refactor/mapping.md、openspec/changes/fix-codex-approval-identity/ | 宿主、回归及复验 | PV1、PV2、PV3 |
| WP2 | 集成验收和审查 | WP1 | tester、reviewer | testing/runs/fix-codex-approval-identity/ | 独立结论 | PV1、PV2 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 固定修复版本 | PV1、PV2、PV3 |
| 2 | WP2 | 同提交核验 | PV1 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | 根目录 node testing/suites/verify-suite.mjs --change fix-codex-approval-identity 及 npm run check:spec | 规格和映射通过 |
| PV2 | 根目录 cargo build -p auriga-host --locked --test mock_codex_app_server --test mock_acp_harness 后 cargo test -p auriga-host --locked --test codex_app_server_interop -- codex_approval_restart | DAEM-041 跨进程回归通过，可共用 testing/runs/vue-native-loop/target |
| PV3 | 根目录 pwsh -NoProfile -File testing/suites/desktop-workbench/vue-upgrade.ps1 -RealCodex -Model gpt-6.2-sol -Interaction RestartApproval 及无参数升级对照 | 主会话独立记录原生实测，限定测试环境，不代替 PV2 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Harness] 裁决 [Lens-Security] 审计 [Lens-Platform] 随机源 | PV1 通过且高危闭环 | passed | approvalreview R1，46b8c1a7 上六产物，零发现，approvaltest PV1 通过 |
| 集成交付门禁 | 独立 reviewer | [Lens-Harness] 恢复 [Lens-Security] 旧决定隔离 [Lens-Platform] 兼容 | 同提交独立验收且高危闭环 | passed | approvalreview R1 零发现，approvaltest 独立验收通过，542b6be99646ddb014079ee40a7deacaa20d1c4b |

## Main E2E

```yaml
mode: required
```

## Risks

实机与模拟验证分开记录。真实测试仅使用授权模型及隔离目录。

## Handoff

基线 46b8c1a7 添加 DAEM-041 后第二进程报 reused approval after restart，新旧均为 appr_codex_1。修复后 PV2、acp_036、issue_426 均通过。格式与 Clippy 通过，驱动治理及依赖检查 22 项通过。日志位于 testing/runs/fix-codex-approval-identity/。

PV3 Windows 实机首轮等待控件超时，延长等待后完成三次独立审批并核对原生结果。固定旧宿主与当前 Vue 四阶段升级回退通过。详见 testing/evidence/harness-verification.md 与 testing/evidence/vue-cutover.md。macOS、Linux 和发布安装包未测。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |

## Verification Results

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| DAEM-041 | approvaltest | 542b6be99646ddb014079ee40a7deacaa20d1c4b | passed | PV1、PV2、issue_426、acp_050，见 testing/runs/fix-codex-approval-identity/tester-*.log。未逐项检查启动参数白名单。 |
| PV3 | 主会话 | 542b6be99646ddb014079ee40a7deacaa20d1c4b | passed | Windows 真实审批及模拟驱动升级回退，独立测试未重复调用真实模型。 |
