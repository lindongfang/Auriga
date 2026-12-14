# Plan

## Execution Model

基线 9384c3e5。独立 tester 编写验收资产，单写者实施。

## Parallel Assessment

界面偏好、组件和测试共用同一链路，串行实施。集成交付验收与审查并行。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1、SC2、SC3 偏好与隔离 | none | coder | clients/、docs/、testing/、openspec/changes/store-vue-local-preferences/ | 偏好与证据 | PV1、PV2、PV3 |
| WP2 | 集成验收和审查 | WP1 | tester、reviewer | testing/runs/store-vue-local-preferences/ | 独立结论 | PV1、PV2 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 固定修复版本 | PV1、PV2、PV3 |
| 2 | WP2 | 同提交核验 | PV1 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | 根目录 node testing/suites/verify-suite.mjs --change store-vue-local-preferences 及 npm run check:spec | 规格和映射通过 |
| PV2 | 根目录 npm --prefix clients run test:unit -- vue-preferences vue-management vue-appearance vue-sidebar 和 npm --prefix clients run test:e2e -- vue-preferences vue-management vue-appearance vue-sidebar vue-settings | 三入口构建后，双内核与偏好专项通过 |
| PV3 | 根目录 npm run check:web | 完整前端回归，主会话记录 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Frontend] 偏好恢复 [Lens-Security] 节点隔离 | 独立核验与高危闭环 | passed | prefreview R1 零发现，9384c3e5 与六份产物，PV1 通过 |
| 集成交付门禁 | 独立 reviewer | [Lens-Frontend] 偏好恢复 [Lens-Security] 节点隔离 | 独立核验与高危闭环 | passed | prefreview R1 两项 minor 增量复核已关闭，preftest 验收通过，e783b16ad595df582cf31a6954a6022ff74a4e14 |

## Main E2E

```yaml
mode: required
```

## Risks

WebView 同源存储可能不可用。旧键保持原样。

## Handoff

WP1 已完成。配置、协议、权限及正式入口不变。PV1、PV2（27 项单测与 48 项浏览器测试）、PV3（630 项单测与 534 项浏览器测试）通过。Windows WebView2 升级回退四阶段通过，真实宿主与模拟驱动，详见 testing/evidence/vue-cutover.md。独立验收使用同提交构建的三入口产物。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| PREF-R1-01 | prefreview | minor | c6bc6b37894aee3630a66372f57c80105dafe955 | 公共入口暴露可写偏好 | e783b16ad595df582cf31a6954a6022ff74a4e14 | closed | 仅公开查询，返回副本，复审和单测通过 |
| PREF-R1-02 | prefreview | minor | c6bc6b37894aee3630a66372f57c80105dafe955 | 保存失败未断言控制台记录 | e783b16ad595df582cf31a6954a6022ff74a4e14 | closed | 补错误和敏感标记断言，复审和双内核通过 |

## Verification Results

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| VAPP-001、VAPP-002、VAPP-003 | preftest | e783b16ad595df582cf31a6954a6022ff74a4e14 | passed | PV1 及 PV2 通过。双内核主题、宽度和密度，模拟桥。 |
| VSBR-001、VSBR-002、VSBR-003 | preftest | e783b16ad595df582cf31a6954a6022ff74a4e14 | passed | 目录、筛选、普通与归档视图隔离。 |
| VPREF-001、VPREF-002 | preftest | e783b16ad595df582cf31a6954a6022ff74a4e14 | passed | PV2 合计 27 项单测和 48 项浏览器测试，含保存失败与失效回执。首次沙箱无法启动浏览器，复测处理端口占用后两内核各 24 项通过。 |
| PV3 | 主会话 | c6bc6b37894aee3630a66372f57c80105dafe955 | passed | 提交前同源码全套 630 项单测与 534 项浏览器用例。两项轻微修复后重跑静态检查、630 项单测和候选构建，浏览器增量验收见 PV2。 |
| VPREF-001、VPREF-002 | 主会话 | e783b16ad595df582cf31a6954a6022ff74a4e14 | passed | 修复后重新运行 Windows vue-upgrade.ps1，四阶段原生偏好、数据库与备份通过。模拟驱动。候选桌面 SHA-256 633D7A22FAFC5C68F17B9B9BAF228B8903EA3BB1139841A8567938EFDF45C0DE。 |
