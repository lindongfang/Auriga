# Plan

## Execution Model

阶段 1 归档后开始。主执行者按用例对照旧实现并迁移，独立 tester、reviewer 分别验收与检视同一干净提交。

## Parallel Assessment

WP1 和 WP2 共享清单与门禁，串行开发，只有交付门禁并行读同一快照。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1 仓库探测与受管工作树 | none | coder | crates/platform/、crates/workspace/、crates/host/、Cargo.toml、Cargo.lock | Git 语义与平台分离 | PV1 |
| WP2 | SC2、SC3 文件能力、宿主适配与八包图 | WP1 | coder | crates/workspace/、crates/host/、docs/、testing/、openspec/changes/、README.md、commitlint.config.mjs | 独立文件操作与依赖门禁 | PV2、PV3 |
| WP3 | SC1–SC3 独立验收与交付 | WP2 | tester、reviewer | testing/runs/、openspec/changes/ | 同一提交验收和审查 | PV1–PV3 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 先对照探测再迁移创建与清理 | PV1 |
| 2 | WP2 | 共用平台调用与宿主装配 | PV1、PV2、PV3 |
| 3 | WP3 | 固定提交 | PV1–PV3 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | 根目录 cargo test -p auriga-workspace --locked，cargo test -p auriga-host --test git_worktree_isolation --locked | WSPACE-001 及 tests.md 工作树用例，探测、冲突和生命周期符合基线 |
| PV2 | 根目录 cargo test -p auriga-host --lib --locked，cargo test -p auriga-host --test workspace_dependency_rules --locked 及工作区外消费者 | tests.md 的文件与独立消费场景，越界和依赖检查生效 |
| PV3 | 根目录 node testing/suites/verify-suite.mjs --change extract-workspace-operations、npm run check:spec、git diff --check、npm run check:rust、npm run build:rust、cargo deny check | 全部用例，既有回归、构建、链接及依赖审计通过 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Security] 越界 [Lens-Platform] 生命周期 [Lens-Governance] 依赖 | 单变更与全仓规格通过且无未决高危 | passed | 3b227eeb 上的规划快照，R1 零高危，WSPACE-PRE-001 纳入设计和实现验证 |
| 集成交付门禁 | 独立 reviewer | [Lens-Platform] 跨平台路径与进程 [Lens-Governance] 独立消费 [Lens-Security] 清理授权 [Lens-Contract] 帧预算 | 独立验收和审查通过，阻断项闭环 | pending | 待集成 |

## Main E2E

```yaml
mode: not-applicable
reason: pure-refactor
basis: 仅拆分 Rust 内部实现，未改变用户流程
alternative_checks:
  - PV1 Git 仓库与清理
  - PV2 受限文件访问和既有宿主集成
  - PV3 全仓 Rust 集成和静态检查
```

## Risks

测试路径误改可能导致空扫描，须核对实际执行数。临时仓库禁止使用用户数据。工作树全量检查使用独立构建目录。

## Handoff

按 openspec/config.yaml 交接干净工作树的 git rev-parse HEAD 与上述范围。有效高危按 R1 销单和唯一 R2 冷审收敛。日志限 testing/runs/extract-workspace-operations/。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| WSPACE-PRE-001 | R1 reviewer | minor | 编码前 | 残留管道持有者可能阻塞 join | 待实施 | open | 独立超时验收 |

## Verification Results

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| 全部 | 独立 tester | 待交接 | not-run | 尚未实施 |
