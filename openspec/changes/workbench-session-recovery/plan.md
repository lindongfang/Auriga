# Plan

## Execution Model

基线 04e5d6d1，独立工作树 codex/520-session-recovery-ui。coder 实施，独立 tester 定义用例并验收，独立 reviewer 审阅。构建仅用本树 clients，Rust 如需使用独立 target。

## Parallel Assessment

输入与状态共用工作台，串行开发。交付验收与只读审查并行。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1–SC3 风险说明、草稿与反馈隔离 | none | coder | clients/apps/desktop-workbench/src/、clients/tests/ | UI、单测和浏览器回归 | PV1、PV2 |
| WP2 | 固定版本验收 | WP1 | tester、reviewer | openspec/changes/workbench-session-recovery/ | 独立结论 | PV1、PV2、PV3 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 统一接线 | PV1、PV2 |
| 2 | WP2 | 固定提交 | PV1–PV3 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | 根目录 `npm run check:static --prefix clients`、`npm run test:unit --prefix clients` | WKBN-051、WKBN-052 能力和草稿断言通过 |
| PV2 | 根目录 `npm run build --prefix clients`、`npm run test:e2e --prefix clients -- workbench-session-recovery` | WKBN-053、WKBN-054 双内核宽窄屏通过 |
| PV3 | 根目录 `node testing/suites/verify-suite.mjs --change workbench-session-recovery`、`npm run check:spec` | WKBN-051 至 WKBN-054 映射完整 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Frontend] 草稿竞态 [Lens-Contract] 缺字段与错误阶段 [Lens-Security] 只读边界 | PV3 通过且高危收敛 | passed | 基线 04e5d6d1 六产物，PV3 通过，独立 reviewer R1 无发现 |
| 集成交付门禁 | 独立 reviewer | [Lens-Frontend] 双核实操与重连 [Lens-Contract] 零自动发送 [Lens-Security] 错误文本与租约 | 独立验收及高危收敛 | blocked | 06d693ce R1 两项 major 待复核 |

## Main E2E

```yaml
mode: required
```

本树 Vite preview 根入口，独占空闲端口，模拟宿主、独立浏览器上下文，退出关闭服务并验证端口释放。

## Risks

缺少恢复阶段字段，仅展示宿主结果。浏览器替身无法证明真实进程行为。

## Handoff

本地干净集成提交按同一 SHA 交独立角色复核工作包及 tests.md，日志置于 `testing/runs/workbench-session-recovery/`。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| R1-01 | R1 reviewer | major | 06d693ce | 发送未决时审阅可改写草稿 | 待提交 | open | 待增量复核 |
| R1-02 | R1 reviewer | major | 06d693ce | 缺失能力对象和重连订阅缺少负向验证 | 待提交 | open | 待增量复核 |

## Verification Results

06d693ce 独立 PV1–3 命令通过，集成评审发现两项遗漏，待修复版本复验。
