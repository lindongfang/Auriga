# Plan

## Execution Model

基于独立工作树 64eef8e6，独立 tester 起草用例，Rust reviewer 审前置与集成，coder 编码。

## Parallel Assessment

工作包顺序实施，集成验收与检视并行。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC2、SC3 | none | coder | crates/node/tests、crates/node/Cargo.toml、Cargo.lock、docs/architecture/dependencies.md | 生产测试分层检查、反例及准入文档 | PV1、PV2 |
| WP2 | SC1、SC3 | WP1 | coder | crates/node/src、crates/node/tests、docs/architecture/backend/overview.md、docs/architecture/security.md | 分离传输与适配器，编译可见性和回归 | PV2、PV3 |
| WP3 | SC1 至 SC3 | WP2 | reviewer、tester、主执行者 | openspec/changes/isolate-node-layers/plan.md、openspec/changes/isolate-node-layers/tasks.md | 独立复核和问题闭环 | PV1 至 PV3 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 保持包级检查并建立模块检查 | 正反例 |
| 2 | WP2 | 接入实际新路径 | 复跑全部门禁与握手 |
| 3 | WP3 | 固定干净提交 | 全部用例 |

## Project Verify

从仓库根运行，按 [tests.md](tests.md) 核对命中数和语义，零命中不算通过。

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `node testing/suites/verify-suite.mjs --change isolate-node-layers`、`npm run check:spec` | NLI-001 至 NLI-005 结构完整 |
| PV2 | `cargo test --locked -p auriga-node --test node_layer_rules --test workspace_dependency_rules`、`cargo test --locked -p auriga-node -p auriga-control-plane --doc` 及 tests.md 的构建与特性检查 | NLI-001、003、004、005，生产、测试、编译负例通过 |
| PV3 | `npm run build:rust`、`npm run check`、`git diff --check`、tests.md 的定向握手命令 | NLI-001 至 NLI-005，三平台分别记录 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Governance] 规则可执行 [Lens-Security] 迁入边界 | PV1 通过且问题闭环 | passed | 64eef8e6 加变更，PV1 通过，独立 R1 零发现 |
| 集成交付门禁 | 独立 tester 与 reviewer | [Lens-Security] 依赖路径和授权 [Lens-Contract] 握手 [Lens-Platform] 特性隔离 | 必需用例通过且问题闭环 | passed | 818a8562 原审查者和 tester 增量复核通过，R1 仅 minor，无需 R2。Linux、macOS 待验；用户确认按当前已完成范围先行归档，未运行项保留 not-run 并转后端重构计划持续跟踪 |

## Main E2E

```yaml
mode: required
```

真实嵌入、CLI 与本机 IPC 回归。

## Risks

宏与间接能力仍需人工复核。平台缺失记 not-run。

## Handoff

独立验收同一干净提交，记录保存在 `testing/runs/isolate-node-layers/`。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| NLI-R1-01 | reviewer | minor | b8a3359f | 声明检查遗漏默认特性转发 | 818a8562 | closed | 生产依赖实际特性树及三组违规样例已由原审查者和 tester 核实 |

## Verification Results

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| NLI-001 至 NLI-005 | 独立 tester | b8a3359f | passed | Windows 五项通过，见 tester-001 至 tester-005 系列日志。其他平台 not-run |
| NLI-003、004 增量 | 独立 tester | 818a8562 | passed | Windows 分层规则扩至 7 项，含 test-support 复跑和生产特性树检查。见 tester-r1-*.log。其他平台 not-run |

开发自测已在 Windows 通过。early2.log 记录库与 auri 构建、3 项嵌入生命周期、3 项本机启动信任及 1 项握手拒绝。pv2.log 记录分层检查 6 项（含 test-support 重跑）、工作区依赖 17 项、Node 编译反例 7 项、控制面文档测试 14 项及生产特性树。full.log 记录离线 cargo deny、构建和全仓 Rust 检查。工程检查分组件执行。未执行 Linux、macOS、真实驱动及硬件探针。
