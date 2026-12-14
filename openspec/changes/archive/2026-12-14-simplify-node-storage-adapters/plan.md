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
| 集成交付门禁 | 独立 reviewer 和 tester | [Lens-Governance] 反例 [Lens-Contract] 记录和缺口 [Lens-Security] 库隔离及重试 | 同一干净提交独立验收与审查闭环 | passed | 审查 passed，R1 -> R2 出口②复核关闭。Windows 七项完成，macOS 与 Linux 待验；用户确认按当前已完成范围先行归档，未运行项保留 not-run 并转后端重构计划持续跟踪 |

## Main E2E

```yaml
mode: required
```

隔离目录运行真实 Node 和双库，经业务入口验证展示失败、后续定序、重启与备份。受控驱动只用于产生确定事件，明确区分真实存储与注入故障。无外部模型调用或 UI 改造。

## Risks

三平台分别记录文件锁、排空、迁移结果，缺环境记 not-run。测试不得读取用户实际数据库，日志仅存 `testing/runs/simplify-node-storage-adapters/`，不输出密钥或敏感正文。

## 开发验证口径

NSA-003 的协议错误由 CommandOutcome::Err 提供分类和消息，无独立重试布尔字段。核查四种分类、同键重放和损坏回执处理，不增加线字段。NSA-004 通过交付屏障取消同键等待者并验证后续读取。NSA-007 单靠事件数无法证明展示库写队列已满，因为 Node 还有独立队列。阻塞写线程后用独立根的有界探针确认实际拒收，再验证目标会话继续定序及取消，解除屏障后核查目标缺口。

### Windows 开发结果

日志位于 `testing/runs/simplify-node-storage-adapters/`。dep-red.log 记录原白名单放行，dep-green.log 记录收紧后依赖 18 和分层 7 项通过。before.log 固定四向与重开基线。pv3.log 包含适配后 Node 单测 270、存储集成 11 与两库测试。failure.log 验证展示失败后同键重放。queue.log 证明只统计突发事件无法证明底层队列满，queue2.log 记录实际拒收后定序和取消。pv4b.log 四组专项 60 项通过、6 忽略。barrier.log 取消等待与交付复验、全仓 Clippy 通过。full.log 规格、Web 单测 206 与双内核 114 项通过后因并发编辑期间格式差异停止，格式化后重跑 npm run check:rust 与 npm run build:rust 均通过，见 rust-final.log。全仓 Rust 总计 1709 次通过、40 次忽略，含重复执行。后续仅补强测试，未重跑整套，受影响范围见下表。

## Handoff

受测干净提交 4d7cb6d6db0f3161e870de1aa130bebb0e8c4005。生产实现固定于 6babf89a，后续只改测试及规划。用户确认按已完成范围先行归档，待 macOS 和 Linux 独立运行 NSA-001 至 NSA-007，尤其验证文件锁、排空和进程回收。未运行项保留 not-run，不推送。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| NSA-R1-01 | reviewer R1 | major | 6babf89a | 缺少派发计数 | fb265020 | closed | gate3.log |
| NSA-T01 | tester | major | 6babf89a | 未断言拆轮完整性与旧位置失效 | fb265020 | closed | gate1.log |
| NSA-T02 | tester | major | 6babf89a | 未排除取消期间重复派发 | fb265020 | closed | gate3.log |
| NSA-T03 | tester | minor | 6babf89a | 迁移失败未对照另一库 | fb265020 | closed | paired.log |
| NSA-T04 | tester | minor | 6babf89a | 内存命中无法证明回执持久化 | fb265020 | closed | gate3.log |
| NSA-R2-01 | reviewer R2 | major | fb265020 | 外层重复取消未纳入计数 | 4d7cb6d6 | closed | gate5.log，独立复验与 R2 原审查人核销 |

## Verification Results

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| NSA-001 至 NSA-003 | 独立 tester | 6babf89a | passed | Windows independent-6babf89.log，分层与依赖 25 项、两库 57 项、Node 单测 270 项、存储集成 11 项。四向字段、内存对照和错误分类通过 |
| NSA-004 至 NSA-007 | 独立 tester | fb265020 | passed | Windows independent-fb265020.log，增量 51 项通过、5 忽略，结合前轮备份验证。双向分页标志、换代拒绝、双向迁移失败、控制重放、取消与缺口均通过 |
| NSA-006、NSA-007 | 独立 tester | 4d7cb6d6 | passed | Windows independent-4d7cb6d6.log、independent-4d7cb6d6-duplicate.log，重编模拟驱动后两项通过，连续两条取消计数为 2。开发 gate5.log 另有宿主与会话恢复 26 项通过、4 忽略及 Clippy 通过 |
| NSA-001 至 NSA-007 | 独立 tester | 4d7cb6d6 | not-run | macOS、Linux 缺运行环境。未执行远程 CI、真实模型、重型性能和独立供应链审计。受控驱动只证明宿主存储场景 |
