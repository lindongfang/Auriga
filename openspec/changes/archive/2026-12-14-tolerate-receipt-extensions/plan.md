# Plan

## Execution Model

基线 ddfb42a8。独立 tester 设计验收，coder 修复，reviewer 审查。skip_specs 已有协议约束，无规格增量。

## Parallel Assessment

协议和存储共享类型，串行开发，固定提交后并行验收与复核。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1 SC2 | 无 | coder | crates/protocol、crates/control-store、schemas | 线上兼容与固定样本 | PV2 |
| WP2 | SC1 SC2 | WP1 | tester、reviewer | testing/runs/tolerate-receipt-extensions、当前变更 | 验收与复核 | PV1 PV2 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 明确解码边界 | PV2 |
| 2 | WP2 | 干净提交 | PV1 PV2 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | 根目录 node testing/suites/verify-suite.mjs --change tolerate-receipt-extensions 与 npm run check:spec | 单变更与全仓规格 |
| PV2 | 根目录 cargo test -p auriga-protocol -p auriga-control-store --locked | 协议生成和数据库回归 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Contract] 收发与 Schema [Lens-Security] 存储严格 [Lens-Governance] 证据 | PV1 通过且无高危 | passed | ddfb42a8，PV1 两项通过，R1 零高危 |
| 集成交付门禁 | 独立 tester 和 reviewer | [Lens-Contract] 类型与样本 [Lens-Security] 未知字段与枚举 [Lens-Governance] 证据 | 独立验收与审查通过 | passed | 34bdbaf62a5478aff2db70b45dcc6524d07a1c6e，R1 零高危，独立验收通过 |

## Main E2E

```yaml
mode: required
```

真实 Rust 响应解码、重新编码与生成 Schema 校验，实际数据库回执编解码测试。无界面路径变化。

## Risks

仅验证已有枚举代表值，不假设将来可随意调整存储编码。

## Handoff

提供分支干净提交与当前变更，日志在 `testing/runs/tolerate-receipt-extensions/`。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |

## Verification Results

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| RXT-001 至 RXT-004 | tester | 34bdbaf62a5478aff2db70b45dcc6524d07a1c6e | passed | Windows 独立复验协议 44 项、控制库 10 项，覆盖生成契约、最小字段与固定历史样本 |
| PV1、PV2 | coder | 34bdbaf62a5478aff2db70b45dcc6524d07a1c6e | passed | 旧代码拒收 revision，新代码通过两包测试和 Clippy。未在本机执行其他平台或外部驱动测试。 |
