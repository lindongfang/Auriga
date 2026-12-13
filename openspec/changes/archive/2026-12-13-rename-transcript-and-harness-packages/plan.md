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
| 集成交付门禁 | 独立 reviewer | [Lens-Governance] 静态扫描 [Lens-Harness] 参数与覆写 [Lens-Contract] 持久化与协议 [Lens-Security] 数据隔离 | 独立验收和审查通过，阻断项闭环 | passed | 6f1970e0 → 3b227eeb，R1 → R2 (clean-pass)，R1 销单后冷审零新增，独立验收通过 |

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
| RTH-R1-001 | R1 reviewer | major | 6f1970e0 | 旧截断标记漂移使跨重开追加时丢弃计数错误 | 3b227eeb | closed | 独立 tester 复现 120 与修后 74，R1 销单、R2 零发现 |

## Verification Results

独立 tester 与 reviewer 在 Windows 验收 `3b227eebbee60fe8a317db5111520406c0b76717`。历史库切换 2561b8d5，协议切换 6f1970e0，各自独立构建、依赖与治理护栏通过。6f1970e0 的 check:rust、build:rust、check:web（187 单测，114 双内核）、cargo deny check 均退出 0。修复提交的全工作区 Clippy、构建、格式、规格、差异及下述增量回归通过。

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| TRNS-025、TRNS-027 | 独立 tester | 3b227eeb | passed | 38 项存储回归，另 3 项冷恢复、索引和引用检查通过 |
| TRNS-026 | 独立 tester | 3b227eeb | passed | 757d6903 写入的两条历史及 16 字节附件由新实现原位读回 |
| TRNS-028 | 独立 tester | 3b227eeb | passed | 七包依赖与治理护栏 8 + 14，TS 仅注释 |
| ACP-096、ACP-097、ACP-098 | 独立 tester | 3b227eeb | passed | 协议 41 + 14 + 6 + 7，宿主治理 8，模拟进程已回收 |

未验证 macOS、Linux 或真实外部厂商工具。日志在 testing/runs/rename-transcript-and-harness-packages/tester-6f19/。
