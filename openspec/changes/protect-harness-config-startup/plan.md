# Plan

## Execution Model

独立处理已确认的配置失败行为。主执行者按用例对照旧实现并迁移，独立 tester、reviewer 分别验收与检视同一干净提交。

## Parallel Assessment

WP1 和 WP2 共享清单与门禁，串行开发，只有交付门禁并行读同一快照。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1 加载错误与节点拒启 | none | coder | crates/host/、Cargo.toml、Cargo.lock | 启动失败与重试 | PV1 |
| WP2 | SC2 保存后实例启动失败与旧实例 | WP1 | coder | crates/host/、docs/、testing/、openspec/changes/、README.md、commitlint.config.mjs | 快照与持久化回归 | PV2、PV3 |
| WP3 | SC1–SC2 独立验收与交付 | WP2 | tester、reviewer | testing/runs/、openspec/changes/ | 同一提交验收和审查 | PV1–PV3 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 先验证坏文件拒启 | PV1 |
| 2 | WP2 | 再验证宿主接线和双轨回归 | PV1、PV2、PV3 |
| 3 | WP3 | 固定提交 | PV1–PV3 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | 根目录 cargo test -p auriga-host --lib --locked | 加载、拒启、修复重试 |
| PV2 | 根目录 cargo test -p auriga-host --test harness_governance_d1_d11_e2e --test driver_conformance --test agy_acp_guardrails --test codex_app_server_interop --test harness_governance_rules --test standard_acp_interop --locked | 新旧实例、双轨实收与保存结果，见 tests.md |
| PV3 | 根目录 node testing/suites/verify-suite.mjs --change protect-harness-config-startup、npm run check:spec、git diff --check、npm run check:rust、npm run build:rust、cargo deny check | 全部用例，既有回归、构建、链接及故障传播审计通过 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Harness] 零覆写 [Lens-Governance] 故障传播 [Lens-Security] 配置 | 单变更与全仓规格通过且无未决高危 | passed | ee6f8ef7 前置规划，R1 零发现 |
| 集成交付门禁 | 独立 reviewer | [Lens-Harness] 行为与默认拒绝 [Lens-Governance] 故障传播 [Lens-Security] 交互和配置 | 独立验收和审查通过，阻断项闭环 | pending | 待集成 |

## Main E2E

```yaml
mode: required
```

主链路使用隔离的节点数据目录，观察配置损坏拒启、修复后启动与正常关闭，以及旧会话活跃时变更新驱动程序并触发启动错误，见 tests.md。

## Risks

测试路径误改可能导致空扫描，须核对实际执行数。驱动示例只使用合成数据。工作树全量检查使用独立构建目录。

## Handoff

按 openspec/config.yaml 交接干净工作树的 git rev-parse HEAD 与上述范围。有效高危按 R1 销单和唯一 R2 冷审收敛。日志限 testing/runs/protect-harness-config-startup/。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |

## Verification Results

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| 全部 | 独立 tester | 待交接 | not-run | 尚未实施 |
