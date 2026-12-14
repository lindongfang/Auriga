# Plan

## Execution Model

基线 4db1fd49。独立 tester 起草，独立 Rust reviewer 检视，coder 实施。

## Parallel Assessment

共享工作区路径和构建产物，编码串行，集成并行验收与检视。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1 | none | coder | Cargo.toml、Cargo.lock、crates/desktop、crates/node/tests、clients、.gitignore、.gitleaks.toml、.github、docs、testing（受控脚本与文档）、openspec/changes/archive（仅校验要求的对应来源和断链） | 路径迁移与引用同步 | PV1、PV2 |
| WP2 | SC2、SC3 | WP1 | coder | clients、crates/node/tests、testing | 监听隔离、桌面构建与附着回归 | PV2、PV3 |
| WP3 | SC1 至 SC3 | WP2 | reviewer、tester、主执行者 | openspec/changes/relocate-desktop-shell/plan.md、tasks.md | 集成交付记录 | PV1 至 PV3 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 同步入口 | 双工作区、锁文件和资源 |
| 2 | WP2 | 生命周期 | 原生壳与工作台 |
| 3 | WP3 | 固定提交 | 独立验收 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | node testing/suites/verify-suite.mjs --change relocate-desktop-shell、npm run check:spec | 结构与套件一致 |
| PV2 | npm run build:web、npm run check:web，按 tests.md 验证路径及监听 | 命中非零且断言通过 |
| PV3 | cargo fmt --all --check、cargo build --locked -p auriga-node --bin auri、cargo build --locked -p auriga-desktop、cargo clippy -p auriga-desktop --all-targets --all-features --locked -- -D warnings、cargo test --locked -p auriga-desktop --all-features -- --test-threads=2、git diff --check | 桌面回归通过 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Governance] 范围与规格 [Lens-Platform] 启停 | PV1 与契约核验通过 | passed | 4db1fd49 加规划，PV1 通过，R1 零发现。技能原文保留 |
| 集成交付门禁 | 独立 reviewer 与 tester | [Lens-Security] CSP、窗口和附件隔离 [Lens-Platform] 冷启动、附着与路径 [Lens-Contract] 协议保持 | 用例通过且问题闭环 | pending | 待实施 |

## Main E2E

```yaml
mode: required
```

仓库根目录执行 tests.md。使用隔离目录、测试设备、回环监听和本地模拟服务。保留原工作台，排除 Vue 切换与功能重构。

## Risks

三平台分别记录，缺环境记 not-run，日志存入 `testing/runs/relocate-desktop-shell/`。

## Handoff

干净本地提交交独立验收和审查，不推送。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |

## Verification Results

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| SC1 至 SC3 | 独立 tester | 无 | not-run | 待实施 |
