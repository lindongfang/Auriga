# Plan

## Execution Model

阶段 3 接线后准备。主执行者按用例对照旧实现并迁移，独立 tester、reviewer 分别验收与检视同一干净提交。

## Parallel Assessment

WP1 和 WP2 共享清单与门禁，串行开发，只有交付门禁并行读同一快照。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1 驱动开发接口与外部示例 | none | coder | crates/harness-api/、crates/host/、Cargo.toml、Cargo.lock | 独立驱动接口 | PV1 |
| WP2 | SC2、SC3 默认拒绝和宿主类型复用、十包图 | WP1 | coder | crates/harness-api/、crates/host/、docs/、testing/、openspec/changes/、README.md、commitlint.config.mjs | 共用轨道与生命周期类型 | PV2、PV3 |
| WP3 | SC1–SC3 独立验收与交付 | WP2 | tester、reviewer | testing/runs/、openspec/changes/ | 同一提交验收和审查 | PV1–PV3 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 先验证独立消费者与依赖范围 | PV1 |
| 2 | WP2 | 再验证宿主接线和双轨回归 | PV1、PV2、PV3 |
| 3 | WP3 | 固定提交 | PV1–PV3 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | 根目录 cargo test -p auriga-harness-api --locked、工作区外仅依赖接口的独立驱动示例 | 开会话、交互回传和关闭 |
| PV2 | 根目录 cargo build -p auriga-host --tests --locked，cargo test -p auriga-host --test driver_conformance --test harness_governance_d1_d11_e2e --test workspace_dependency_rules --test harness_governance_rules --test standard_acp_interop --test codex_app_server_interop --locked | 依赖、参数、轨道、零覆写与交互，见 tests.md |
| PV3 | 根目录 node testing/suites/verify-suite.mjs --change extract-harness-api、npm run check:spec、git diff --check、npm run check:rust、npm run build:rust、cargo deny check | 全部用例，既有回归、构建、链接及依赖审计通过 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Harness] 零覆写 [Lens-Governance] 依赖 [Lens-Security] 附件 | 单变更与全仓规格通过且无未决高危 | passed | 387575eb 上的规划，独立 R1 零发现 |
| 集成交付门禁 | 独立 reviewer | [Lens-Harness] 行为与默认拒绝 [Lens-Governance] 依赖 [Lens-Security] 交互和附件 | 独立验收和审查通过，阻断项闭环 | passed | 3f135a5d915c13e3457abd1f888404a7471e188b，独立 R1 零发现，独立验收通过 |

## Main E2E

```yaml
mode: not-applicable
reason: pure-refactor
basis: 仅拆分 Rust 内部实现，未改变用户流程
alternative_checks:
  - PV1 独立示例与依赖图
  - PV2 双轨线缆与宿主集成
  - PV3 全仓 Rust 集成和静态检查
```

## Risks

测试路径误改可能导致空扫描，须核对实际执行数。驱动示例只使用合成数据。工作树全量检查使用独立构建目录。

## Handoff

按 openspec/config.yaml 交接干净工作树的 git rev-parse HEAD 与上述范围。有效高危按 R1 销单和唯一 R2 冷审收敛。日志限 testing/runs/extract-harness-api/。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |

## Verification Results

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| HAPI-001–003 | 独立 tester | 3f135a5d | passed | 外部独立示例、附加测试 2、交互 1，Tokio 只启用 sync |
| HAPI-004–005 | 独立 tester | 3f135a5d | passed | 双轨与依赖六套 92 通过、5 个实机探针忽略 |
| PV3 | 独立 tester | 3f135a5d | passed | Windows 规格、deny、差异、构建与 Rust 检查通过，含重复 1230 次通过、26 次忽略，自定义 27 通过 |
| 跨平台与实机 | 独立 tester | 3f135a5d | not-run | 未测 macOS、Linux、真实服务和缓存命中率 |
