# Plan

## Execution Model

本地分支 `codex/issue-507-native-prefix-ownership` 从干净的 `origin/main`（`acf80f73`）建立。独立 tester 负责[用例](tests.md)，独立 reviewer 负责两道门禁的靶向检视。主执行者在编码前门禁通过后实现与自测。按[仓库流程](../../config.yaml)保留两阶段任务状态。

## Parallel Assessment

WP1 的装配清单会影响 WP2 的真实源码扫描，两包在同一工作树串行实现。WP3 并行开展只读检视和独立验收，避免多个进程测试同时争抢资源。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1、SC3 保留与认领 | 无 | coder | `crates/host/src/harness_adapter/spi.rs`、`crates/host/src/harness_adapter/drivers/mod.rs` | 归属判断、装配说明与单测 | PV2 |
| WP2 | SC2、SC3 原生专属规则 | WP1 | coder | `crates/host/tests/harness_governance_rules.rs` | 轨道过滤、边界说明与正反自检 | PV3 |
| WP3 | SC1–SC3 集成验证 | WP1、WP2 | tester、reviewer，主执行者回填 | `openspec/changes/isolate-native-prefix-ownership/` | 干净提交的判据与结论 | PV1–PV4 |

## Merge Order

先在旧逻辑上复现保留值被目标参数冒领及未来插件规则误报共享文件，再实现 WP1、WP2。合并验证五个入口、真实源码扫描与协议回归后交 WP3。修复须单独提交并由原提出者复核，首轮出现有效高危问题时追加唯一一次独立 R2 收敛审。

## Project Verify

均从仓库根目录执行。每项测试核对实际运行数量和断言。

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `node testing/suites/verify-suite.mjs --change isolate-native-prefix-ownership`、`npm run check:spec` | NPO-001 至 NPO-004 覆盖 SC1–SC3，结构与全仓校验通过 |
| PV2 | `cargo test --locked -p auriga-host --lib harness_adapter`，先编译 `cargo test --locked -p auriga-host --test mock_acp_harness --test mock_codex_app_server --no-run` 再执行 `cargo test --locked -p auriga-host --test driver_isolation_and_concurrency -- --test-threads=2` | NPO-001、NPO-002 保留拒绝、认领、最长匹配及转发计数符合预期 |
| PV3 | `cargo test --locked -p auriga-host --test harness_governance_rules --test workspace_dependency_rules` 及 [NPO-004](tests.md) 指定受控进程用例 | NPO-003、NPO-004 正负样本和生产扫描符合边界，两轨实收参数与恢复报文无回写 |
| PV4 | `npm run check`、`npm run build:rust`、`git diff --check`、`git status --short` | 全仓编译、静态检查与回归，单列环境限制和未执行项 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Harness] 保留与认领、最长匹配、错轨拒绝和零覆写。[Lens-Governance] 轨道筛选、负向注入、无新增豁免 | PV1 通过且方案与用例无未决高危问题 | passed | R1 对照基线 `acf80f73`、PV1 两份通过日志、`acp-driver` 长期规格及 ADR-0029，核对 SC1–SC3、NPO-001 至 NPO-004 与现有五入口和双轨报文断言。装配迁出与保留拒绝互斥，混合目录测试保留越界反例，未新增豁免。增量复核无发现，直接通过。 |
| 集成交付门禁 | 独立 tester 和 reviewer | [Lens-Harness] 真实目录、五入口与实收报文。[Lens-Governance] 生产扫描范围、原断言和失败证据 | 同一干净提交的必需用例通过，问题闭环 | pending | 待交接 |

## Main E2E

```yaml
mode: required
```

NPO-004 使用隔离目录、宿主与受管测试对端，核对真实出站参数、新建与恢复后报文及关闭清理。未接入的原生插件只在本地夹具中模拟。

## Risks

生产清单和测试模拟可能脱节。对已知值检查保留与登记互斥，以真实共享源码、混合轨道的正负对照和真实注册冲突交叉验证。

## Handoff

提交开发任务和入库测试，集成任务留空。向不继承开发对话的独立执行者交接 `git rev-parse HEAD` 和干净状态。原始日志存于 `testing/runs/isolate-native-prefix-ownership/`。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |

## Verification Results

待独立验收。
