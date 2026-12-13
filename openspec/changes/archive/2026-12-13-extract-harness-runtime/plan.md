# Plan

## Execution Model

阶段 4 接口与 protect-harness-config-startup 验收后接线。主执行者按用例对照旧实现并迁移，独立 tester、reviewer 分别验收与检视同一干净提交。

## Parallel Assessment

WP1 和 WP2 共享清单与门禁，串行开发，只有交付门禁并行读同一快照。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1 运行库模型、附件、配置与独立驱动示例 | none | coder | crates/harness-runtime/、crates/harness-api/、crates/host/、Cargo.toml、Cargo.lock | 独立运行库 | PV1 |
| WP2 | SC2、SC3 双轨适配器、注册表与十二包（含提前迁入的客户端）图 | WP1 | coder | crates/harness-runtime/、crates/harness-api/、crates/host/、docs/、testing/、openspec/changes/、README.md、commitlint.config.mjs | 内置与独立驱动接线 | PV2、PV3 |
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
| PV1 | 根目录 cargo test -p auriga-harness-runtime -p auriga-harness-api --locked、外部驱动运行与图片示例 | 开会话、交互回传和关闭 |
| PV2 | 根目录 cargo build -p auriga-host --tests --locked，cargo test -p auriga-host --test mock_acp_harness --test mock_codex_app_server --test driver_isolation_and_concurrency --test driver_conformance --test harness_governance_d1_d11_e2e --test workspace_dependency_rules --test harness_governance_rules --test standard_acp_interop --test codex_app_server_interop --locked | 依赖、参数、轨道、零覆写与交互，见 tests.md |
| PV3 | 根目录 node testing/suites/verify-suite.mjs --change extract-harness-runtime、npm run check:spec、git diff --check、npm run check:rust、npm run build:rust、cargo deny check | 全部用例，既有回归、构建、链接及依赖审计通过 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Harness] 零覆写 [Lens-Governance] 依赖 [Lens-Security] 附件 | 单变更与全仓规格通过且无未决高危 | passed | R1 销单，R2 冷审零新增高危 |
| 集成交付门禁 | 独立 reviewer | [Lens-Harness] 行为与默认拒绝 [Lens-Governance] 依赖 [Lens-Security] 交互和附件 | 独立验收和审查通过，阻断项闭环 | passed | R1 → R2 clean-pass，73cf6fdc 增量验收通过 |

## Main E2E

```yaml
mode: not-applicable
reason: pure-refactor
basis: 仅拆分 Rust 内部实现，未改变用户流程，增量规格只修订结构归属
alternative_checks:
  - PV1 独立示例与依赖图
  - PV2 双轨线缆与宿主集成
  - PV3 全仓 Rust 集成和静态检查
```

## Risks

测试路径误改可能导致空扫描，须核对实际执行数。驱动示例只使用合成数据。真实工具按 testing/guides 单独记录环境与限制。工作树全量检查使用独立构建目录。

## Handoff

按 openspec/config.yaml 交接干净工作树的 git rev-parse HEAD 与上述范围。有效高危按 R1 销单和唯一 R2 冷审收敛。日志限 testing/runs/extract-harness-runtime/。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| RT-PRE-01 | reviewer R1 | major | 编码前 | 配置故障与乱序验收缺失 | ACP-103 已补 | closed | R1 复核 ACP-103 与配置前置变更，R2 通过 |

| RT-R1-01 | reviewer R1 | major | e9eb8e2f | 排队及重试冻结旧配置 | 73cf6fdc | closed | 双轨延迟解析红绿验证，原 R1 复核与 R2 冷审通过 |
| RT-TEST-01 | tester | minor | e9eb8e2f | ACP-021 Windows 回收偶发超时 | 无代码变更 | closed | 全仓及协议 68 项复测通过，保留偶发风险 |

## Verification Results

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| ACP-099–104 | 独立 tester | e9eb8e2f | passed | Windows 独立消费者、分帧、PV1 83、PV2 100 通过 5 忽略。check:rust 标准 1252 含重复及自定义 27 通过，26 忽略。build:rust、deny、规格通过 |
| ACP-103 及回归 | 独立 tester | 73cf6fdc | passed | 宿主与运行库 145、双轨集成 81 通过 5 忽略。临时文件和替换失败均保留原文与内存，恢复连续保存读回最新配置。未注入写入中途磁盘故障。同步换代无异步通知入口。Windows fix-lib、fix-host、rt103 日志 |
| ACP-105 | 主执行者 | e9eb8e2f 提交前 | partial | 隔离 agy 握手和 Codex 生命周期通过，无鉴权回合。独立实机与 macOS、Linux 未运行 |
