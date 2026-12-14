# Plan

## Execution Model

在 codex/desktop-client-node-boundaries 独立工作树以 0f344105 为基线。范围为 Rust 存储适配，独立 tester 起草验收，独立 reviewer 审查，coder 按包顺序实施。保护其他工作树，不推送。

## Parallel Assessment

先建立依赖反例和记录基线，再精简映射。存储测试共用部分装配与故障屏障，按包串行，实例和临时目录独立。集成快照的独立测试与审查并行。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1 | none | coder | crates/node/tests/workspace_dependency_rules.rs、crates/node/tests/node_layer_rules.rs | 共享规则判定与依赖负例 | PV1、PV2 |
| WP2 | SC2 | WP1 | coder | crates/node/src/control_store.rs、crates/node/tests/storage_integration.rs | 先固定方向和替身对照再消除重复 | PV2、PV3 |
| WP3 | SC3 | WP2 | coder | crates/node/src/snapshot_adapter.rs、crates/node/src/snapshot_adapter、crates/node/src/control_store.rs、crates/node/tests、docs/plans/backend-refactor/overview.md | 适配边界测试、真实宿主故障对照和实施状态 | PV1 至 PV4 |
| WP4 | SC1 至 SC3 | WP3 | tester、reviewer、主执行者 | openspec/changes/simplify-node-storage-adapters/plan.md、openspec/changes/simplify-node-storage-adapters/tasks.md | 固定干净提交独立验证 | PV1 至 PV4 |

WP3 对生产路径仅允许测试条件下的受控注入，不改变生产语义。沿用两库存量测试，若需扩大写范围先更新本计划与审查依据。

## Merge Order

WP1 → WP2 → WP3 → WP4。跨包重复触及的适配与集成测试在 WP3 合并后重跑。独立复验沿用同一提交，修复按稳定问题编号另行提交并复核。

## Project Verify

仓库根目录，按 tests.md 的 SC 映射逐例记录命令、实际执行数和结果。必要测试缺失时先入库，禁止以过滤零项、跳过或开发自测代签。

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | node testing/suites/verify-suite.mjs --change simplify-node-storage-adapters、npm run check:spec、git diff --check | 规划、全仓规格与差异检查通过 |
| PV2 | cargo test --locked -p auriga-node --all-features --test workspace_dependency_rules --test node_layer_rules | NSA-001 正例通过，加入平台依赖的负例先红后绿，单向分层完整 |
| PV3 | cargo test --locked -p auriga-control-store -p auriga-transcript-store、cargo test --locked -p auriga-node --all-features --lib --test storage_integration | NSA-002 至 NSA-005 双向逐字段、替身、独立存储及错误分类一致 |
| PV4 | cargo test --locked -p auriga-node --all-features --test m2_lifecycle_external_backup、cargo test --locked -p auriga-node --all-features --test headless_session_loop --test transcript_anti_bloat_host、npm run check、npm run build:rust | NSA-001 至 NSA-007 宿主故障与备份专项、全仓测试和构建通过，按 tests.md 另跑必要专项 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Governance] 分层与依赖 [Lens-Contract] 适配无损 [Lens-Security] 权威、事务与失败证据 | PV1 通过，方案和验收独立审查收敛 | passed | 0f344105 加本变更，storage_pre6 独立 R1 零发现，PV1 复验通过 |
| 集成交付门禁 | 独立 reviewer 和 tester | [Lens-Governance] 反例 [Lens-Contract] 记录和缺口 [Lens-Security] 库隔离及重试 | 同一干净提交独立验收与审查闭环 | pending | 尚未实施 |

## Main E2E

```yaml
mode: required
```

隔离目录运行真实 Node 和双库，经业务入口验证展示失败、后续定序、重启与备份。受控驱动只用于产生确定事件，明确区分真实存储与注入故障。无外部模型调用或 UI 改造。

## Risks

三平台分别记录文件锁、排空、迁移结果，缺环境记 not-run。测试不得读取用户实际数据库，日志仅存 `testing/runs/simplify-node-storage-adapters/`，不输出密钥或敏感正文。

## Handoff

实施提交勾选开发任务，保留 2.1 未勾选。固定本地干净 SHA，交独立角色验收，不推送。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |

## Verification Results

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| SC1 至 SC3 | 独立 tester | 无 | not-run | 待实施 |
