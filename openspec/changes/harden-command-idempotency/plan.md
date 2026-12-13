# Plan

## Execution Model

基线 64f99e18，coder 顺序实施，独立 tester 编制 tests.md，reviewer 独立审查，集成绑定干净本地提交。

## Parallel Assessment

生产代码与集成用例有耦合，串行开发，固定提交后并行独立检视和验收。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1 重启与新意图 | none | coder | clients、docs | 随机请求号与桌面回归 | PV3 |
| WP2 | SC2 语义损坏 | WP1 | coder | crates/control-plane、crates/control-store、crates/node、docs | 关联校验与负例 | PV2 |
| WP3 | SC3 跨类别冲突 | WP2 | coder | crates/control-plane、crates/control-store、crates/node、docs | 只读键索引、双向及并发回归 | PV2 |
| WP4 | SC1 至 SC3 | WP3 | tester、reviewer | testing/runs/harden-command-idempotency、openspec/changes/harden-command-idempotency | 独立验收和问题闭环 | PV1 PV2 PV3 PV4 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 客户端入口 | PV3 |
| 2 | WP2 | 重放边界 | PV2 |
| 3 | WP3 | 两级冲突 | PV2 |
| 4 | WP4 | 干净提交 | PV1 至 PV4 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | 根目录 node testing/suites/verify-suite.mjs --change harden-command-idempotency 和 npm run check:spec | 变更及全仓规格通过 |
| PV2 | 根目录 cargo test -p auriga-control-plane -p auriga-control-store -p auriga-node --locked | 复现错配、双向冲突、重启、过期、容量及无写锁 |
| PV3 | 根目录 npm run check:web | 生产入口、类型、双内核重启 |
| PV4 | 根目录 npm run check 和 npm run build:rust | 全仓回归及构建，按平台记录缺口 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 Tech/Sec 与 Spec/QA reviewer | [Lens-Contract] 参数与结果 [Lens-Frontend] 重启 [Lens-Platform] 写锁 [Lens-Security] 主体 [Lens-Governance] 证据 | PV1 和六产物无高危 | passed | 64f99e18 上六份产物，PV1 通过，R1 QA-01 已闭环，R1 -> R2 (clean-pass) 零新增高危 |
| 集成交付门禁 | 独立 Tech/Sec 与 Spec/QA reviewer 和 tester | [Lens-Contract] 同键冲突 [Lens-Frontend] 新意图 [Lens-Platform] 事务索引 [Lens-Security] 授权和脱敏 [Lens-Governance] 证据 | 独立验收与审查通过 | pending | 待锁定 |

## Main E2E

```yaml
mode: required
```

工作台真实入口与可控传输验证请求标识。真实控制面、临时 SQLite 和内存实现验证冲突与回执拒绝，不操作实际用户数据。

## Risks

误拒绝合法历史回执、遗漏淘汰或扩展事务，依测试矩阵核验。

## Handoff

提供分支提交、AGENTS.md、openspec/config.yaml、角色文件和本变更六份产物。验收日志限 testing/runs/harden-command-idempotency/。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| QA-01 | R1 Spec/QA | major | 64f99e18 规划 | 待补写审批分支缺损坏负例 | 规划修订 | closed | 原审查者已核验 CSTR-017，R2 通过 |
| TS-01 | 集成 R1 Tech/Sec | major | 95de5554 | 规范化目标误拒 | 待绑定 | open | 待复审 |
| TS-02 | 集成 R1 Tech/Sec | major | 95de5554 | 扩展计数组合缺校验 | 待绑定 | open | 待复审 |
| IQA-01 | 集成 R1 Spec/QA | major | 95de5554 | 创建结果未知和禁止自动补发缺验证 | 待绑定 | open | 待复审 |
| IQA-02 | 集成 R1 Spec/QA | major | 95de5554 | 跨窗口与宿主重启缺集成验证 | 待绑定 | open | 待复审 |

## Verification Results

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| 全部 | tester | 待锁定 | not-run | 尚未进入集成门禁 |
