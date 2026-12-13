# Plan

## Execution Model

阶段 1 归档后准备。主执行者按用例对照旧实现并迁移，独立 tester、reviewer 分别验收与检视同一干净提交。

## Parallel Assessment

WP1 和 WP2 共享清单与门禁，串行开发，只有交付门禁并行读同一快照。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1 库内记录、校验与单写线程 | none | coder | crates/control-store/、crates/host/、Cargo.toml、Cargo.lock | 独立控制库 | PV1 |
| WP2 | SC2、SC3 事务、宿主适配与九包图 | WP1 | coder | crates/control-store/、crates/host/、crates/transcript-store/tests/、docs/、testing/、openspec/changes/、README.md、commitlint.config.mjs | 仅经新库访问控制库 | PV2、PV3 |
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
| PV1 | 根目录 cargo test -p auriga-control-store --locked、独立消费者访问隔离库、cargo test -p auriga-host --test workspace_dependency_rules --locked | 独立运行、两库隔离和九包图 |
| PV2 | 根目录 cargo test -p auriga-host --locked、cargo test -p auriga-control-plane --locked | 旧库兼容、原子写、备份与恢复，见 tests.md |
| PV3 | 根目录 node testing/suites/verify-suite.mjs --change extract-control-store、npm run check:spec、git diff --check、npm run check:rust、npm run build:rust、cargo deny check | 全部用例，既有回归、构建、链接及依赖审计通过 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Security] 脱敏 [Lens-Governance] 依赖 [Lens-Storage] 回滚 | 单变更与全仓规格通过且无未决高危 | passed | R1 零高危，补充核对受控迁移入口 |
| 集成交付门禁 | 独立 reviewer | [Lens-Storage] 独占及事务 [Lens-Governance] 独立消费 [Lens-Security] 身份 [Lens-Contract] 记录映射 | 独立验收和审查通过，阻断项闭环 | pending | 待集成 |

## Main E2E

```yaml
mode: not-applicable
reason: pure-refactor
basis: 仅拆分 Rust 内部实现，未改变用户流程
alternative_checks:
  - PV1 独立库与依赖图
  - PV2 迁移、备份恢复和宿主集成
  - PV3 全仓 Rust 集成和静态检查
```

## Risks

测试路径误改可能导致空扫描，须核对实际执行数。测试库禁止使用用户数据。工作树全量检查使用独立构建目录。

## Handoff

按 openspec/config.yaml 交接干净工作树的 git rev-parse HEAD 与上述范围。有效高危按 R1 销单和唯一 R2 冷审收敛。日志限 testing/runs/extract-control-store/。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| XCS-PRE-001 | R1 reviewer | minor | 编码前 | 普通业务操作与受控迁移注入的 SQL 边界不清 | 规划修正 | closed | R1 增量复核通过 |

## Verification Results

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| 全部 | 独立 tester | 待交接 | not-run | 尚未实施 |
