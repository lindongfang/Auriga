# Plan

## Execution Model

基线 5f538b0d。独立 tester 编写验收资产，单写者实施。

## Parallel Assessment

工作区配置、入口与测试共用同一构建链路，串行实施。集成交付验收与审查并行。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1、SC2、SC3 切换与回退 | none | coder | clients/、docs/、testing/、openspec/、README.md、AGENTS.md、.github/、.gitleaks.toml、crates/node/tests/、package.json | 回归与证据 | PV1、PV2、PV3 |
| WP2 | 集成验收和审查 | WP1 | tester、reviewer | testing/runs/use-vue-workbench/ | 独立结论 | PV1、PV2、PV3 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 固定修复版本 | PV1、PV2、PV3 |
| 2 | WP2 | 同提交核验 | PV1 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | 根目录 node testing/suites/verify-suite.mjs --change use-vue-workbench 及 npm run check:spec | 规格和映射通过 |
| PV2 | 根目录 npm run check:web | 干净安装、单入口、单测与双内核通过 |
| PV3 | 根目录 node testing/suites/desktop-workbench/vue-startup.mjs 与 Windows vue-upgrade.ps1 -StandaloneDesktopHash 及 PR 三平台 CI | 三平台原生启动与热附着、Windows 同制品回退，记录未覆盖项 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Frontend] 入口与交互 [Lens-Security] 数据边界 [Lens-Spec/QA] 旧断言替代与回退 | 独立核验与高危闭环 | passed | cutreview R1 零发现。主线控制库 v7 与旧基线不兼容，按兼容回退原则选 1e0a75bb。 |
| 集成交付门禁 | 独立 reviewer | [Lens-Frontend] 入口与交互 [Lens-Security] 数据边界 [Lens-Spec/QA] 旧断言替代与回退 | 独立核验与高危闭环 | passed | cutreview R1 销单，cutr2 R2 零新增高危，cutqa 独立复测通过，a4c9f8ea954a8ab5ff1fae98dc759307d0848c22 |

## Main E2E

```yaml
mode: required
```

## Risks

预览夹具渗入生产、旧用例误删与环境差异。切换前核对候选 CI 与 Windows 单入口回退；切换后正式提交执行 PV1–3。

## Handoff

候选 CI 49151187949 六项通过。正式入口 Windows 已通过干净安装、17 项静态检查、495 项单测、2 项构建检查、406 项双内核回归、Release 启动与同制品回退。详见 testing/evidence/vue-cutover.md。旧用例逐项核对并迁移共用断言后删除，testing/archive/desktop-before-vue 保留原提交链接和替代清单。正式 CI 49158178396 六项通过。独立验证范围见下表。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| VPRD-R1-01 | cutreview | blocker | fa0faf59 | 热附着缺少实例连续性证明 | d14218fd | closed | cutreview 与 cutr2 复核通过，cutqa 复测预热和五轮附着、真实退出与替换反例通过 |

## Verification Results

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| VPRD-001、VPRD-002 | cutqa | a4c9f8ea954a8ab5ff1fae98dc759307d0848c22 | passed | PV1、17 静态、495 单测，构建与双内核回归沿用未改动范围，平台样式为模拟。 |
| VPRD-003、VPRD-004、VPRD-005 | cutqa | a4c9f8ea954a8ab5ff1fae98dc759307d0848c22 | passed | 受控桥与单元组合验证，fa0faf59 双内核各 203 项，清理后仅增补共享单测。 |
| VPRD-006 | cutqa 与 CI | a4c9f8ea954a8ab5ff1fae98dc759307d0848c22 | passed | CI 49158178396 三平台构建、原生冷启动与同宿主附着、双内核通过。Windows d14218fd 独立复测，后续无桌面及宿主变化。真实驱动与 Windows 窗口专项沿用历史记录，macOS、Linux 实机完整交互和本轮真实模型复测 not-run。 |
| VPRD-007 | cutqa | a4c9f8ea954a8ab5ff1fae98dc759307d0848c22 | passed | d14218fd Windows 同制品四阶段独立复测，控制 v7、历史 v6、3 条事件、旧身份、备份、偏好均通过。模拟驱动，安装器未启用。 |
