# Plan

## Execution Model

阶段 7 在工作空间、双轨存储、驱动、控制面与客户端迁移后实施。主执行者按用例对照旧实现并迁移，独立 tester、reviewer 分别验收与检视同一干净提交。

## Parallel Assessment

WP1 和 WP2 共享清单与门禁，串行开发，只有交付门禁并行读同一快照。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1 包名、库与 CLI | none | coder | Cargo.toml、Cargo.lock、crates/、commitlint.config.mjs | 无头节点 | PV1 |
| WP2 | SC2、SC3 桌面、内部测试接线与 SDK | WP1 | coder | crates/、docs/、testing/、openspec/、.github/、.gitignore、.gitleaks.toml、README.md、AGENTS.md、clients/、package.json、Cargo.toml、Cargo.lock | 桌面和节点入口及验收 | PV1、PV2、PV3 |
| WP3 | SC1–SC3 独立验收与交付 | WP2 | tester、reviewer | testing/runs/、openspec/changes/ | 同一提交验收和审查 | PV1–PV3 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 先验证无头命令 | PV1 |
| 2 | WP2 | 再验证附着和 SDK 隔离 | PV1、PV2、PV3 |
| 3 | WP3 | 固定提交 | PV1–PV3 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | 根目录 cargo build -p auriga-node --bin auri --locked、cargo test -p auriga-node --test workspace_dependency_rules --locked、以 crates/node/examples/embedded.rs 为工作区外最小消费者，反向编译内部访问器 | 无头、目录锁、统一准入和公开签名 |
| PV2 | 根目录 npm run build:web 后，先 cargo build -p auriga-node --bin auri --locked 和 cargo test -p auriga-node --test mock_acp_harness --test mock_codex_app_server --no-run --locked，再 cargo build -p auriga-desktop --locked、cargo test -p auriga-desktop --locked 和 cargo test -p auriga-desktop --features in-process --locked | 普通与备选依赖、桌面附着和安全 |
| PV3 | 根目录 node testing/suites/verify-suite.mjs --change separate-node-and-desktop、npm run check:spec、git diff --check、npm run check:rust、npm run build:rust、cargo deny check | 全部用例，既有回归、构建、链接及依赖审计通过 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Governance] 依赖 [Lens-Security] SDK、桌面隔离及准入 | 单变更与全仓规格通过且无未决高危 | passed | 独立 R1 通过，ND-PRE-R1-01 要求从实际构建目录定位产物，单变更与全仓规格通过 |
| 集成交付门禁 | 独立 reviewer | [Lens-Governance] 依赖 [Lens-Security] SDK、桌面隔离及准入 | 独立验收和审查通过，阻断项闭环 | pending | 待集成 |

## Main E2E

```yaml
mode: not-applicable
reason: pure-refactor
basis: 仅拆分 Rust 内部实现，未改变用户流程
alternative_checks:
  - PV1 节点和命令
  - PV2 桌面验收
  - PV3 全仓 Rust 集成和静态检查
```

## Risks

测试路径误改可能导致空扫描，须核对实际执行数。工作树全量检查使用独立构建目录。

## Handoff

按 openspec/config.yaml 交接干净工作树的 git rev-parse HEAD 与上述范围。有效高危按 R1 销单和唯一 R2 冷审收敛。日志限 testing/runs/separate-node-and-desktop/。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |

| ND-PRE-R1-01 | 编码前 reviewer | minor | 编码前 | 固定仓库 target 可能误用旧构建 | WP2 | closed | 改由本轮 CARGO_BIN_EXE_auri-desktop 推导同级及 Release 路径 |

## Verification Results

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| 全部 | 独立 tester | 待交接 | not-run | 尚未实施 |
