# Plan

## Execution Model

从 3150544e 干净分支 codex/acp-auth-summary 出发，单一开发者写代码，独立 tester 设计与验收，reviewer 独立检视。

## Parallel Assessment

调用方及依赖门禁共享，串行开发。集成交付并行只读验证。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1、SC2 提示归属 | none | coder | crates/harness-protocol/、crates/harness-runtime/、docs/architecture/backend/ | 提示转换、回归及设计 | PV1、PV2 |
| WP2 | 集成闭环 | WP1 | tester、reviewer | openspec/changes/move-acp-auth-summary/ | 同 SHA 证据 | PV1、PV2 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 原子迁移调用链 | PV1、PV2 |
| 2 | WP2 | 独立验收 | 规格校验 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | 根目录 cargo check --workspace --all-targets --locked 与 cargo test -p auriga-node --test workspace_dependency_rules --locked | AUTHMSG-001 编译和闭包通过 |
| PV2 | 根目录 cargo test --workspace --lib --all-features --locked 与 tests.md 定向集成命令 | AUTHMSG-002、AUTHMSG-003 逐字提示、路由与授权集成 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | reviewer | [Lens-Contract] 原因码 [Lens-Security] 脱敏 [Lens-Harness] 路由 [Lens-Governance] 依赖 | 单变更与全仓规格通过且无有效高危 | passed | 3150544e 规划快照，单变更及全仓校验通过，独立 R1 零问题 |
| 集成交付门禁 | reviewer + tester | [Lens-Contract] 枚举 [Lens-Security] 脱敏 [Lens-Harness] 主子会话 [Lens-Governance] 证据 | 同 SHA 独立验收与高危闭环 | pending | 开发提交 |

## Main E2E

```yaml
mode: not-applicable
reason: pure-refactor
basis: 无用户流程、传输或协议变化
alternative_checks:
  - 授权拦截和驱动线缆回归
  - 原因码及运行时文案穷举
```

## Risks

报告移除公开方法的源码影响，模拟驱动不替代真实驱动。

## Handoff

仅交接干净本地提交。原始日志置于 `testing/runs/move-acp-auth-summary/`。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |

## Verification Results

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
