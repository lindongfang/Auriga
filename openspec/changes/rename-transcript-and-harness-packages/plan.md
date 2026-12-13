# Plan

## Execution Model

从 757d6903 起步。独立 tester 设计用例，独立 reviewer 审查后 coder 执行。每次更名独立验证和提交，最后在干净工作树固定一个集成提交，由独立 tester、reviewer 并行验收与审查。

## Parallel Assessment

两个包共享根清单、锁、宿主、架构和套件，WP1 与 WP2 串行，禁止在历史兼容失败时切换驱动。WP3 只读同一快照，构建目录隔离。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1 历史与附件兼容 | none | coder | crates/、Cargo.toml、Cargo.lock、clients/、docs/、testing/suites/、openspec/changes/ | 历史库更名提交 | PV1、PV3 |
| WP2 | SC2 下行协议纯更名 | WP1 | coder | crates/、Cargo.toml、Cargo.lock、docs/、testing/、openspec/changes/ | 下行协议更名提交 | PV2、PV3 |
| WP3 | SC3 集成验收和归档 | WP2 | tester、reviewer、主执行者 | testing/runs/、openspec/、testing/suites/、docs/plans/backend-refactor/ | 同一提交的验收和审查结论 | PV1–PV3 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 先排除存储兼容回归 | PV1、PV3 定向 |
| 2 | WP2 | 再验证协议及静态护栏 | PV2、PV3 定向 |
| 3 | WP3 | 两步齐备后独立复验 | PV1–PV3 全量 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | 根目录 cargo test -p auriga-transcript-store --locked 及 tests.md 跨版本读回 | TRNS-025、TRNS-026、TRNS-027 历史、附件与迁移符合预期 |
| PV2 | 根目录 cargo test -p auriga-harness-protocol --locked 及 tests.md 的宿主场景 | ACP-096、ACP-097、ACP-098 下行格式与原生入口不变 |
| PV3 | 根目录 cargo test -p auriga-host --all-features --locked --test workspace_dependency_rules --test harness_governance_rules，node testing/suites/verify-suite.mjs --change rename-transcript-and-harness-packages，npm run check:spec，git diff --check，集成追加 npm run check:rust、npm run check:web、npm run build:rust、cargo deny check | TRNS-028 及其余全部用例，依赖闭包和治理扫描均生效，无新增失败 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Governance] 双库及依赖 [Lens-Harness] 握手身份 [Lens-Contract] 增量与读回 | 单变更与全仓规格通过且无未决高危 | passed | 基准 757d6903，独立 R1 六产物审查零发现，无需 R2 |
| 集成交付门禁 | 独立 reviewer | [Lens-Governance] 静态扫描 [Lens-Harness] 参数与覆写 [Lens-Contract] 持久化与协议 [Lens-Security] 数据隔离 | 独立验收和审查通过，阻断项闭环 | pending | 待集成 |

## Main E2E

```yaml
mode: not-applicable
reason: pure-refactor
basis: 仅切换 Rust 包入口，未改变用户流程
alternative_checks:
  - PV1 旧库与附件读回
  - PV2 受管子进程协议检查
  - PV3 全仓集成与双内核测试
```

## Risks

测试路径误改可能导致空扫描，须核对实际执行数。禁止把模拟子进程结果记为真实模型验收。工作树全量检查使用独立构建目录。

## Handoff

按 openspec/config.yaml 交接干净工作树的 git rev-parse HEAD 与上述范围。有效高危按 R1 销单和唯一 R2 冷审收敛。日志限 testing/runs/rename-transcript-and-harness-packages/。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |

## Verification Results

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| 全部 | 独立 tester | 待交接 | not-run | 尚未实施 |
