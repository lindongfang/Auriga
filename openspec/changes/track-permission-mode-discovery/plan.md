# Plan

## Execution Model

基线为刚拉取的 `origin/main`（`acf80f73`），本地分支 `codex/issue-512-permission-discovery` 初始干净。独立 tester 起草验收定义。独立 reviewer 通过编码前门禁后，coder 先复现再实施。按仓库两步收敛规则处理发现。

## Parallel Assessment

控制面和宿主共享同一端口与跨进程断言，按一个开发工作包串行实施。独立验收与检视并行，只读同一受测版本。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1–SC4 权限发现和复核 | none | coder | `crates/control-plane/src/ports/harness.rs`、`crates/control-plane/src/domain/session_config.rs`、`crates/control-plane/src/domain/session_hub.rs` 及其子模块、`crates/control-plane/src/tests.rs`、`crates/host/src/harness_adapter/`、`crates/host/tests/driver_model_permission_switch.rs`、`crates/host/tests/mock_acp_harness.rs` | 接口说明、分代缓存、创建与首次唤醒校验、单测与跨进程复现 | PV1–PV3 |
| WP2 | 集成验收与交付检视 | WP1 | tester、reviewer | `testing/runs/track-permission-mode-discovery/`，主执行者回填计划和任务 | 单一提交的验收与门禁结论 | PV1–PV3 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 按端口契约联调，先复现再修复 | PV1–PV3 |
| 2 | WP2 | 固定本地提交后并行验证 | 受影响项和回归，归档复跑 PV1 的全仓检查 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | 根目录 `node testing/suites/verify-suite.mjs --change track-permission-mode-discovery` 和 `npm run check:spec` | 活动变更、长期规格及用例映射通过 |
| PV2 | 根目录按 [tests.md](tests.md) 执行三个库单测和 `cargo test --locked -p auriga-host --test driver_model_permission_switch -- --test-threads=2` 等定向入口 | SESS-051 至 SESS-056 命中，核对创建、下发、失败回收、范围与双轨回归 |
| PV3 | 根目录 `npm run check` 和 `npm run build:rust` | 全仓格式、编译、Clippy、前端、契约、架构与测试，按平台分别记录 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Harness] 发现阶段与零覆写 [Lens-Contract] 错误与验收真实性 [Lens-Security] 作用域与串行复核 | PV1 通过，六份产物高危项闭环 | passed | R1 一轮收敛，0 findings。基线 `acf80f73` 上的六份产物，PV1 单变更复跑通过（6 例），全仓核对 `spec.log` 通过。对照 SC1–SC4、长期会话与 ACP 规格及端口、会话执行和分代缓存代码，核实 SESS-051–056 覆盖动态与静态声明、连接复核与失败回收、工作区隔离及零覆写。 |
| 集成交付门禁 | 独立 reviewer | [Lens-Harness] 线缆与回收 [Lens-Contract] 快照兼容与错误 [Lens-Security] 迟到结果、失败原子性 | 同一提交独立验收和检视收敛 | blocked | R1 检视 `594b42dc` 提出 INT-R1-01，待复核及 R2 |

## Main E2E

```yaml
mode: required
```

本地所有者经真实宿主控制面接入，使用临时工作区和隔离配置，核对受管 ACP 测试进程实收报文、摘要、请求计数和退出。详见 [验收定义](tests.md)。

## Risks

同名驱动和共享目录可能掩盖误用，用不同工作区相反响应、缺快照、换代迟到反证。未运行的系统或厂商程序单列。

## Handoff

提供干净功能分支提交、[设计](design.md)、[验收定义](tests.md) 及根目录检查命令。两角色不继承开发对话，原始输出放入 `testing/runs/track-permission-mode-discovery/`。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| INT-R1-01 | R1 reviewer | major | `594b42dc` | 动态创建提前剥离历史默认值，保留至本次建连复核 | 待提交 | open | 缺快照时原测试补充用例误接收提示，见 `red-confirmed.log` |

## Verification Results

- 旧实现的 SESS-052 在读出已保存的 `plan` 后，创建返回 `CapabilityUnsupported`（`red-052.log`，退出 101）。相同用例修复后通过，跨进程新增三项通过。
- Windows 本地开发检查通过。共享构建目录曾复用缺少新端口的库，改用本工作树 `target` 从头编译，`npm run check:rust`、`npm run build:rust` 均退出 0（`check-rust-local.log`、`build-rust-local.log`）。覆盖格式、Clippy、全工作区单测、集成、契约漂移、架构与文档测试。
- `npm run check` 首次在 WebKit 4 项超时退出 1。此前规范、前端静态检查、12 项边界、180 项单测和构建通过。原断言与超时下 `npm --prefix clients run test:e2e -- --workers=3` 通过 Chromium + WebKit 94/94，Rust 部分单独通过。日志位于 `testing/runs/track-permission-mode-discovery/`。
- 独立 tester 在 `594b42dc` 上执行 316 项通过，另有 3 项真实对端未运行。审查发现历史默认值分支后补充 SESS-054 五组复核，原实现缺快照误接收提示（退出 101），待增量核验。
