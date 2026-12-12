# Plan

## Execution Model

本地分支 `codex/issue-507-native-prefix-ownership` 从干净的 `origin/main`（`acf80f73`）建立。独立 tester 负责[用例](tests.md)，独立 reviewer 负责两道门禁的靶向检视。主执行者在编码前门禁通过后实现与自测。按[仓库流程](../../../config.yaml)保留两阶段任务状态。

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
| 集成交付门禁 | 独立 tester 和 reviewer | [Lens-Harness] 真实目录、五入口与实收报文。[Lens-Governance] 生产扫描范围、原断言和失败证据 | 同一干净提交的必需用例通过，问题闭环 | passed | 独立 tester 复跑 117 项通过。R1 reviewer 核对 `1fb6fe30` 相对 `acf80f73` 的差异、旧版失败证据、五入口计数、混合轨道和实收报文，确认未新增豁免或占位插件。0 findings，无需 R2。 |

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

2026-12-12，Windows 10.0.26300，Rust 1.98.1、Node 22.20.0。独立 tester 和 reviewer 均针对干净提交 `1fb6fe30cb5267a6e3d0bc36dee0e8a422a78825` 验证。证据位于 `testing/runs/isolate-native-prefix-ownership/`。

- PV1 单变更与全仓校验均退出 0，4 个用例覆盖 3 条判据。
- 修复前执行 `cargo test --locked -p auriga-host --no-fail-fast --lib --test harness_governance_rules prefix_ownership` 退出 101。仅传目标前缀错误返回成功，模拟认领扫描在共享模块命中两个厂商前缀。见 `red.log`。修复后相同场景均通过。
- PV2、PV3 独立复跑全部退出 0，117 通过、0 失败、0 忽略，见 `tester-acceptance.log`。
- PV4 首次 `CI=1` 执行 `npm run check` 通过规格、前端静态检查、12 项边界检查、180 项单测和前端构建，Playwright 因 4173 端口已占用退出 1。保留原测试配置和用例，以本地临时配置改用 45073 端口和 3 个工作进程，Chromium、WebKit 各 47 项全部通过。单独执行 `npm run check:rust` 和 `npm run build:rust` 均退出 0。见 `gate-check.log`、`gate-browsers.log`、`gate-rust.log` 与 `gate-build.log`。工作树和差异格式检查通过。

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| NPO-001 | 独立 tester | `1fb6fe30` | passed | 84 项适配器单测。模拟同一前缀保留和实际目录登记，目标参数不能冒领，只有所有者和别名通过。 |
| NPO-002 | 独立 tester | `1fb6fe30` | passed | 6 项隔离与并发回归。正反顺序最长匹配、五入口调用计数、ACP 有效进程对照与取消通过。 |
| NPO-003 | 独立 tester | `1fb6fe30` | passed | 14 项治理和 8 项依赖检查。实际源码、混合目录、嵌套命中、同串独立泄漏和横向导入反例均符合预期。 |
| NPO-004 | 独立 tester | `1fb6fe30` | passed | 5 项受控进程测试。核对两轨实收参数、建会话、恢复和下一轮 JSON，无隐式覆写。别名缓存另由 NPO-002 覆盖。 |

macOS、Linux、真实厂商程序、模型及缓存命中率未验证。工作区默认忽略的实机、性能与硬件探针未启用。无待关闭问题。
