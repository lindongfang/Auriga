# Plan

## Execution Model

基线 2ef4e527，独立 tester 编写验收用例。单写者接线。

## Parallel Assessment

输入、租约和发送共享目标模型，串行开发。独立审查与验收并行。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1、SC2、SC3 输入及发送 | none | coder | clients/、docs/plans/frontend-refactor/mapping.md、testing/guides/vue-workbench.md、openspec/changes/send-vue-prompts/ | 单按钮、租约和回归 | PV1、PV2 |
| WP2 | 集成验收和审查 | WP1 | tester、reviewer | testing/runs/send-vue-prompts/ | 独立结论 | PV1、PV2 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 先固定候选 | PV1、PV2 |
| 2 | WP2 | 同提交核验 | PV1 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | 根目录 node testing/suites/verify-suite.mjs --change send-vue-prompts 及 npm run check:spec | 规格和映射通过 |
| PV2 | 根目录 npm run check:web | VPRM-001、VPRM-002、VPRM-003、VPRM-004、VPRM-005、VPRM-006 及旧入口、三构建、双内核回归通过 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Contract] 归属 [Lens-Frontend] 输入 [Lens-Security] 权限 [Lens-Harness] 零覆写 | PV1 通过且高危闭环 | passed | 基线 2ef4e527，六项产物、四项 Lens 与 PV1 通过。R1 无高危，交付复查转向、租约和未知结果。 |
| 集成交付门禁 | 独立 reviewer | [Lens-Contract] 发送 [Lens-Frontend] 双内核 [Lens-Security] 租约 [Lens-Harness] 零预热 | 同提交独立验收且高危闭环 | passed | b127b07fa4adb77b1020ab68b237995913285a6c，R1 销单，R2 clean-pass，独立验收通过 |

## Main E2E

```yaml
mode: required
```

## Risks

注入桥无法证明实机、远端、真实驱动或系统输入法可用。保留旧生产。

## Handoff

开发自验 PV1、PV2 通过。静态 17、单测 293、构建 2、双内核 174。合成桥仅验证客户端，真实设备、宿主、驱动未测。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| VPRM-R1-01 | R1 | major | a4712118 | 成功回执操作错配可能误重发，停止未校验 accepted | b127b07f | closed | VPRM-001、004、005、006。修复前 3 项失败，见 testing/runs/send-vue-prompts/red.log |

## Verification Results

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| VPRM-001 | tester | b127b07fa4adb77b1020ab68b237995913285a6c | passed | 权限、满队、追问与停止回执 |
| VPRM-002 | tester | b127b07fa4adb77b1020ab68b237995913285a6c | passed | 引用及歧义路径 |
| VPRM-003 | tester | b127b07fa4adb77b1020ab68b237995913285a6c | passed | 文件大小、跨连接与租约释放 |
| VPRM-004 | tester | b127b07fa4adb77b1020ab68b237995913285a6c | passed | 同键隔离、迟到与错配回执 |
| VPRM-005 | tester | b127b07fa4adb77b1020ab68b237995913285a6c | passed | 双内核双视口输入与停止 |
| VPRM-006 | tester | b127b07fa4adb77b1020ab68b237995913285a6c | passed | 双内核双视口引用、上传及移除 |

a4712118 独立全量 npm run check:web 通过，静态 17、单测 293、构建检查 2、双内核 174。b127b07f 修正错配回执处理，开发静态检查与 44 项定向单测通过。独立增量复验候选构建、26 项输入单测和 8 项双内核输入用例通过。日志见 testing/runs/send-vue-prompts/。合成桌面桥不覆盖真实宿主、设备、系统输入法、驱动及 macOS、Linux 实机。
