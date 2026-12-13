# Plan

## Execution Model

阶段 5 在驱动运行库稳定后开始。主执行者按用例对照旧实现并迁移，独立 tester、reviewer 分别验收与检视同一干净提交。

## Parallel Assessment

WP1 和 WP2 共享清单与门禁，串行开发，只有交付门禁并行读同一快照。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1 按应用用例拆模块 | none | coder | crates/control-plane/src/app/ | 用例模块 | PV1 |
| WP2 | SC2、SC3 会话分工和目录门禁 | WP1 | coder | crates/control-plane/、crates/host/tests/、docs/architecture/backend/ | 执行体拆分与说明 | PV1、PV2、PV3 |
| WP3 | SC1–SC3 独立验收与交付 | WP2 | tester、reviewer | testing/runs/、openspec/changes/ | 同一提交验收和审查 | PV1–PV3 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 先验证应用用例 | PV1 |
| 2 | WP2 | 再验证同根会话及目录依赖 | PV1、PV2、PV3 |
| 3 | WP3 | 固定提交 | PV1–PV3 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | 根目录 cargo test -p auriga-control-plane --locked | 用例及会话行为回归 |
| PV2 | 根目录 cargo test -p auriga-host --test workspace_dependency_rules --locked | 内部单向目录门禁 |
| PV3 | 根目录 node testing/suites/verify-suite.mjs --change split-control-plane-use-cases、npm run check:spec、git diff --check、npm run check:rust、npm run build:rust、cargo deny check | 全部用例，既有回归、构建、链接及依赖审计通过 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Governance] 依赖 [Lens-Security] 信任签发及同根唯一执行体 | 单变更与全仓规格通过且无未决高危 | passed | 独立 R1 无问题，单变更和全仓规格通过 |
| 集成交付门禁 | 独立 reviewer | [Lens-Governance] 依赖 [Lens-Security] 信任签发及同根唯一执行体 | 独立验收和审查通过，阻断项闭环 | passed | R1 → R2 clean-pass，独立验收 e59c0d0c 通过 |

## Main E2E

```yaml
mode: not-applicable
reason: pure-refactor
basis: 仅拆分 Rust 内部实现，未改变用户流程
alternative_checks:
  - PV1 应用与执行体测试
  - PV2 依赖门禁
  - PV3 全仓 Rust 集成和静态检查
```

## Risks

测试路径误改可能导致空扫描，须核对实际执行数。工作树全量检查使用独立构建目录。

## Handoff

按 openspec/config.yaml 交接干净工作树的 git rev-parse HEAD 与上述范围。有效高危按 R1 销单和唯一 R2 冷审收敛。日志限 testing/runs/split-control-plane-use-cases/。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |

| CPS-R1-001 | reviewer R1 | blocker | 8cfd2561 | 回放缺帧可能误判通过 | e59c0d0c | closed | 等待回合结束并严格核对末五帧，原 R1 复核、R2 冷审通过 |
| CPS-T01 | tester | minor | 8cfd2561 | sess_027 请求超时 | 无代码变更 | closed | 单线程 3 项与原双线程全仓通过，根因未定 |

## Verification Results

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| CPS-001–007 | 独立 tester | e59c0d0c | passed | Windows PV1 164+1+13、PV2 12、PV3 check:rust 1254 次通过含重复，26 次默认忽略。build:rust 和 deny 采用仅测试和文档差异前 8cfd2561 证据。macOS、Linux、真实驱动、硬件和性能探针未执行 |
