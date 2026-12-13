# Plan

## Execution Model

基线 驱动管理归档后，独立 tester 编写验收用例。单写者接线。

## Parallel Assessment

网关与设备共用节点授权，串行开发。独立审查与验收并行。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1、SC2、SC3 网关与设备 | none | coder | clients/、docs/plans/frontend-refactor/mapping.md、testing/guides/vue-workbench.md、openspec/changes/manage-vue-gateway/ | 网关配置与权限和回归 | PV1、PV2 |
| WP2 | 集成验收和审查 | WP1 | tester、reviewer | testing/runs/manage-vue-gateway/ | 独立结论 | PV1、PV2 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 先固定候选 | PV1、PV2 |
| 2 | WP2 | 同提交核验 | PV1 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | 根目录 node testing/suites/verify-suite.mjs --change manage-vue-gateway 及 npm run check:spec | 规格和映射通过 |
| PV2 | 根目录 npm run check:web，端口冲突时在 clients 逐项执行 check 脚本，Playwright 仅调整旧入口端口及配置相对路径 | VGWY-001、VGWY-002、VGWY-003 及旧入口、三构建、双内核回归通过 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Contract] 归属 [Lens-Frontend] 交互 [Lens-Security] 权限与脱敏 | PV1 通过且高危闭环 | passed | 7d5caf5e 与六产物，PV1 通过，独立 R1 无发现 |
| 集成交付门禁 | 独立 reviewer | [Lens-Contract] 回执 [Lens-Frontend] 双内核 [Lens-Security] 参数校验、权限与归属 | 同提交独立验收且高危闭环 | passed | 4fb76abf036228f00baf5dcd0af00557c134eac8，R1 销单，R2 通过，独立验收通过 |

## Main E2E

```yaml
mode: required
```

## Risks

注入桥无法证明实机、远端、真实驱动或系统输入法可用。保留旧生产。

## Handoff

开发自验 PV2 分项通过，旧入口备用 14173，静态 19、单测 470、构建 2、双内核 316。日志位于 `testing/runs/manage-vue-gateway/`。集成提交后交独立验收。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| GW-R1-01 | reviewer | major | 4dc2b16b | 撤销后未验证关联绑定 | 4fb76abf | closed | 原审复核、双内核通过 |
| GW-R1-02 | reviewer | major | 4dc2b16b | IPv4 映射 IPv6 形式未覆盖 | 4fb76abf | closed | 原审复核、双内核通过 |

## Verification Results

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| VGWY-001 | tester | 4fb76abf036228f00baf5dcd0af00557c134eac8 | passed | 网关与短期配对码 |
| VGWY-002 | tester | 4fb76abf036228f00baf5dcd0af00557c134eac8 | passed | 角色裁决 |
| VGWY-003 | tester | 4fb76abf036228f00baf5dcd0af00557c134eac8 | passed | 设备撤销与绑定 |

独立验收 4dc2b16b PV1、PV2 通过（19 边界、470 单测、2 构建、316 双内核），4fb76abf 增量单测 14、双内核 16、补测 24、地址及回执断言 20 通过。见 testing/runs/manage-vue-gateway/tester-*。仅模拟桥，未开启真实网关。
