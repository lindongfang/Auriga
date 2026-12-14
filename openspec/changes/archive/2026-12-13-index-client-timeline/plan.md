# Plan

## Execution Model

7dd3b8e8 干净分支基线。独立 tester 起草回放及压力用例，单写者串行实施。无真实用户数据。

## Parallel Assessment

合并函数和索引同包串行开发。独立验收及只读审查并行。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1、SC2、SC3 版本投影与性能 | none | coder | clients/、testing/guides/vue-workbench.md、docs/plans/frontend-refactor/mapping.md、openspec/changes/index-client-timeline/ | 索引、差分与压力脚本 | PV1、PV2、PV3 |
| WP2 | 独立验收及交付审查 | WP1 | tester、reviewer | testing/runs/index-client-timeline/ | 证据摘要及问题清单 | PV1、PV2、PV3 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 先固定协议客户端 | PV1、PV2、PV3 |
| 2 | WP2 | 同提交核验 | PV1 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | 根目录 node testing/suites/verify-suite.mjs --change index-client-timeline 及 npm run check:spec | 映射和规格通过 |
| PV2 | 根目录 npm run check:web | CTI-001、CTI-002、CTI-003、CTI-004、CTI-005、CTI-006 差分、引用、回收及双入口回归通过 |
| PV3 | 根目录 npm --prefix clients run bench:timeline | 实际输入、合并次数与通知数一致，普通增量零全量操作 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Contract] 代际与结构语义 [Lens-Frontend] 性能及回放 | PV1 通过且高危闭环 | passed | R1 直通，0 findings。以 7dd3b8e8 为基线审阅本变更六份制品，复跑 PV1 通过。对照现行投影、协议换代规则与 Vue 投影验证指南，核对 CTI-001 至 CTI-006 的逐帧差分、过期隔离、订阅释放和成本阳性对照。 |
| 集成交付门禁 | 独立 reviewer | [Lens-Contract] 主子隔离、计数和去重 [Lens-Frontend] 快照、订阅和性能证据 | 同提交独立验收通过且高危闭环 | passed | d5a2b9e67069b0ddf5b350f07b58efdea9f488d6，R1 -> R2 (clean-pass)，原提出者复核关闭，独立验收通过 |

## Main E2E

```yaml
mode: not-applicable
reason: isolated-internal-module
basis: 本批仅交付协议客户端索引与合成回放，未替换界面。
alternative_checks:
  - 新旧投影逐帧差分
  - Node 多会话压力与工作区回归
```

## Risks

压力结果不外推到真实滚动和渲染。

## Handoff

Windows x64，Node 22.20.0，基线 7dd3b8e8。开发测量每组 3 轮，每轮 1 秒。下表为合并加按键读取的中位数与 P95，单位微秒。冷加载含页面合并及新索引初始化，单位毫秒。

| 会话 × 历史行 | 每种实现的帧数 | 原实现 | 新索引 | 冷加载中位数，原 / 新 |
| --- | --- | --- | --- | --- |
| 1 × 100 | 300 | 13.1 / 34.1 | 12.8 / 46.1 | 0.076 / 0.484 |
| 1 × 1000 | 300 | 59.6 / 94.1 | 12.5 / 25.9 | 0.194 / 0.544 |
| 1 × 10000 | 300 | 362.0 / 578.8 | 11.8 / 28.9 | 2.406 / 1.695 |
| 20 × 10000 | 6000 | 130.7 / 268.7 | 1.4 / 5.4 | 0.589 / 1.019 |

实际每轮耗时 1.005 至 1.019 秒。索引逐帧通知一次，每帧更新一行。热路径全量读取、重建、排序、后缀移动及待决重算各为零。冷加载有额外成本，小历史 P95 未改善。原投影没有订阅机制，测试读者为空回调。未测量 DOM、解析、内存及界面帧率，结果不外推至宿主。开发日志位于 `testing/runs/index-client-timeline/bench.log`。

固定干净提交，提交性能汇总与局限，保留集成交付任务未勾选。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| CTI-R1-01 | reviewer | major | 2e8d9f64 | 轮次改变但顺序未变，尾插仍排序 | d5a2b9e6 | closed | 原审查者回放 10 帧通过，修复前 复现见 `testing/runs/index-client-timeline/ordered-tail-red.log` |

## Verification Results

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| CTI-001 | tester | d5a2b9e67069b0ddf5b350f07b58efdea9f488d6 | passed | 逐帧差分一致 |
| CTI-002 | tester | d5a2b9e67069b0ddf5b350f07b58efdea9f488d6 | passed | 过期与换代隔离通过 |
| CTI-003 | tester | d5a2b9e67069b0ddf5b350f07b58efdea9f488d6 | passed | 主子待决一致 |
| CTI-004 | tester | d5a2b9e67069b0ddf5b350f07b58efdea9f488d6 | passed | 释放及版本通过 |
| CTI-005 | tester | d5a2b9e67069b0ddf5b350f07b58efdea9f488d6 | passed | 有序尾插零排序和重建 |
| CTI-006 | tester | d5a2b9e67069b0ddf5b350f07b58efdea9f488d6 | passed | 每种实现 6900 帧，最终一致，100 行 P95 从 25.8 增至 28.8 微秒 |

独立验收在 2e8d9f64 通过 196 项单测和 136 项双内核回归。在 d5a2b9e6 增量重测 17 项，并穷举 6561 组轮次更新，有序和恢复有序时均无排序或重建，仍有逆序时仅排序一次。未重跑双内核。日志见 testing/runs/index-client-timeline/tester-d5-*.log。仅测 Windows 合成输入，未测真实驱动、原生渲染与其他平台。
