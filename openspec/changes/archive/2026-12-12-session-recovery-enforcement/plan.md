# Plan

## Execution Model

基线 34671b4c（#534），分支 codex/515-session-recovery，独立工作树内 CARGO_TARGET_DIR 指向 target/issue-515。独立 tester 定义用例，独立 reviewer 审查后 coder 执行，集成时两角色不继承开发对话。

## Parallel Assessment

端口、命令和验收代码依次落地，避免共享类型漂移。独立验收与只读检视可在同一干净提交并行。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC2 恢复证据与原生选路 | 无 | coder | crates/control-plane/src/ports/harness.rs、crates/host/src/harness_adapter/ | 内部结果、桥接及单测 | PV2 |
| WP2 | SC1–SC4 串行唤醒与消息 | WP1 | coder | crates/control-plane/src/domain/session_hub.rs、crates/control-plane/src/app/mod.rs、crates/control-plane/src/m2_tests/ | 命令结果及状态机单测 | PV1 |
| WP3 | SC1–SC4 跨进程验证与交付 | WP2 | coder、tester、reviewer | crates/host/tests/、openspec/changes/enforce-session-recovery/ | 专项回归及门禁证据 | PV1–PV4 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 先固定恢复证据边界 | PV2 |
| 2 | WP2 | 消费详细结果 | PV1、PV2 |
| 3 | WP3 | 串接真实入口 | PV1–PV4 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | 根目录 `cargo test --locked -p auriga-control-plane` | SESS-014、SESS-015、SESS-068、SESS-070、SESS-071 串行复核及失败无副作用 |
| PV2 | 根目录 `cargo test --locked -p auriga-host --test mock_acp_harness --test mock_codex_app_server --test driver_conformance` | SESS-069 公共驱动回归全过，含错误声明负例 |
| PV3 | 根目录 `cargo test --locked -p auriga-host --test harness_governance_d1_d11_e2e --test m2_lifecycle_external_backup --test queued_prompt_lifecycle --test session_recovery -- --test-threads=1` | WP3 新建 session_recovery，覆盖 SESS-036、SESS-068 至 SESS-071，按 tests.md 补齐治理与生命周期回归，核对非零执行及进程回收 |
| PV4 | 根目录 `node testing/suites/verify-suite.mjs --change enforce-session-recovery`、`npm run check:spec`、`cargo fmt --all --check`、`git diff --check` | 全部用例关联完整，规范及格式通过 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Contract] 阶段与旧端兼容 [Lens-Harness] 原连接证据与零覆写 [Lens-Security] 串行复核、脱敏 [Lens-Platform] 回收隔离 | 单变更和全仓规格通过，六产物高危清零，按规则必要时 R2 收敛 | passed | 34671b4c 上六产物 R1 全审及增量核对，0 findings。单变更 7 例及全仓规格通过。对照 ADR-0032、#534 与 ACP 恢复路径核查订阅隔离、热绑定计数、阶段反例、零覆写、四类保护和候选清理，实施与独立验收待执行。 |
| 集成交付门禁 | 独立 reviewer 与 tester | [Lens-Harness] 真实线缆、路由 [Lens-Security] 附件与时序 [Lens-Contract] 命令回执 [Lens-Platform] 进程清理 | 同一干净提交验收与检视通过，高危按两步规则闭环 | passed | `dac583aed82ac1821bb3cc666c167c8776a0bca6` 独立 tester 验收通过，独立 reviewer R1 审查和增量核对无发现，无需 R2。 |

## Main E2E

```yaml
mode: required
```

经 Hello 和受权命令进入 HeadlessHost，隔离临时双库、工作区、受管替身及环境。跨关闭重开检查 ID、水位、下行记录、附件与热绑定。退出后核对进程归零并清理临时目录。

## Risks

沙箱限制进程枚举时需在允许枚举的环境复核。禁止借用真实私人配置。#535 同文件改动需复核兼容调用，避免触及 Fork。

## Handoff

实施变更名为 enforce-session-recovery，归档目录采用 session-recovery-enforcement，保证同日修订的 SESS-036 排在 isolate-shared-server-hot-bindings 之后。以下变更名及命令对应受测提交。

仅交接干净受测 SHA、上述路径、tests.md 与仓库角色规则，独立按 PV1–PV4 检验。原始记录仅存 `testing/runs/enforce-session-recovery/`。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |

## Verification Results

开发自测（Windows x86_64，隔离替身）。修复前 sess_070_no_recovery_after_restart 的恢复类别正确但回执仅为「提交提示词失败」，修复后精确提示、历史水位、附件和调用计数通过。投递边界修复前 SESS-015 在空闲关闭窗口丢失尚未接手的请求，区分接手状态后并发回归及 SESS-071 丢回执反例通过。原始证据见 `testing/runs/enforce-session-recovery/` 内 red、green、pv1、pv1-rerun、wp3-last 日志。PV1、PV2、PV3、SESS-050 配置零回写、Release 内存基线及定向 Clippy 已通过。独立结论另列。

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| SESS-014 | tester | `dac583aed82ac1821bb3cc666c167c8776a0bca6` | passed | 默认、禁用与四类工作保护 |
| SESS-015 | tester | `dac583aed82ac1821bb3cc666c167c8776a0bca6` | passed | 缩时卸载、并发投递和原代际续轮 |
| SESS-036 | tester | `dac583aed82ac1821bb3cc666c167c8776a0bca6` | passed | 共享容量、兄弟路由与只读隔离 |
| SESS-068 | tester | `dac583aed82ac1821bb3cc666c167c8776a0bca6` | passed | 在线复用、冷态核实与驱动归属 |
| SESS-069 | tester | `dac583aed82ac1821bb3cc666c167c8776a0bca6` | passed | 恢复方法、一次发送与零覆写 |
| SESS-070 | tester | `dac583aed82ac1821bb3cc666c167c8776a0bca6` | passed | 故障分类、幂等、附件及外部命令回执 |
| SESS-071 | tester | `dac583aed82ac1821bb3cc666c167c8776a0bca6` | passed | 回执丢失、断流、队列排空、脏水位与清理分层验证 |
| DAEM-012 | tester | `dac583aed82ac1821bb3cc666c167c8776a0bca6` | passed | Release 每会话增加 1,064,140 字节，5 条会话 259 毫秒回收 |

独立验收在 Windows x86_64 以受管替身执行。PV1 178 项、PV2 7 项、PV3 24 项、SESS-050 规则与线缆 23 项、交叉回归 14 项及 Release 1 项，共 247 项通过，0 失败。PV4 通过，以上检查退出码均为 0。日志前缀 `testing/runs/enforce-session-recovery/tester-dac583-`。未穷举全部故障与释放方式组合，macOS、Linux 和真实 Harness 为 not-run。前端不在本次范围。无待关闭问题。
