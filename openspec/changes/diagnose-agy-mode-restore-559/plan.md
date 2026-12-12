# Plan

## Execution Model

基线 `34671b4c8b24383504e404dffba9f200f09dc4d8`，独立分支 `codex/559-agy-mode-restore`，本树 target 独占。独立 tester 编写用例，独立 reviewer 审查后才能编码。仅诊断，按 skip_specs 跳过增量规格。

## Parallel Assessment

准备受控帧和阅读实机指南可并行。按样本串行运行，避免进程观测干扰。集成审查与独立复验并行，证据统一回填。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1–SC3 隔离诊断与受控回归 | 无 | coder | `crates/host/tests/agy_mode_restore.rs`、`crates/host/tests/agy_mode_restore/` | 受管夹具、判定与实机入口 | PV1 |
| WP2 | SC1–SC3 实机证据及归因 | WP1 | coder | `docs/test/codex-dual-track-verification.md` | 版本矩阵及 #558 复验说明 | PV2、PV3 |
| WP3 | 独立验收与检视 | WP2 | tester、reviewer | `openspec/changes/diagnose-agy-mode-restore-559/` | 同一提交的门禁记录 | PV1–PV3 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 先验证诊断器 | 异常清理和零覆写 |
| 2 | WP2 | 按实测写结论 | 分路径核对输出和限制 |
| 3 | WP3 | 锁定集成提交 | 独立重跑和检查差异 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | 根目录 `cargo fmt --all --check`、`cargo clippy -p auriga-host --locked --test agy_mode_restore -- -D warnings`、按 [AGYMR-001](tests.md) 运行测试 | 命中受控正反例，默认不启实机，静态检查通过 |
| PV2 | 根目录按 AGYMR-002、AGYMR-003 运行 agy_empty、agy_history 和原矩阵 | 逐路径检查帧、退出、差异和凭据缺口，不按退出码推断模式相同 |
| PV3 | 根目录 `node testing/suites/verify-suite.mjs --change diagnose-agy-mode-restore-559`、`npm run check:spec`、`git diff --check` | AGYMR-004 证据脱敏、范围和规范通过 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Harness] [Lens-Platform] [Lens-Security] [Lens-Contract] [Lens-Governance] 转发、身份、取证与清理 | 两项规范检查通过且高危收敛 | passed | R1 直通，0 findings。基线 `34671b4c` 与本变更规划快照（skip_specs），两项规范校验据主执行者已通过。对照 acp-driver、backend.rs、connection.rs、protocol.rs、平台受管进程与 #529，核对 AGYMR-001–004 区分实际回退、响应 ID 缺省、双字段与通知，覆盖零覆写、隔离脱敏及异常回收。仅放行诊断编码。 |
| 集成交付门禁 | 独立 reviewer、tester | [Lens-Harness] [Lens-Platform] [Lens-Security] [Lens-Contract] [Lens-Governance] 实收、隔离及归因 | 同一干净提交验收并收敛高危 | pending | 待集成提交 |

## Main E2E

```yaml
mode: required
```

真实 agy 分别直连和经宿主恢复。独立账号不可用时仅测空会话，历史项逐路径标记 not-run。

## Risks

同版本、同入口、同环境才能比较。#558 若改动实机指南，合并时按章节核对并重跑双字段样本。共享的 real_acp_matrix.rs、protocol.rs 与长期套件本变更只读。

## Handoff

开发勾选后固定本地干净提交，保留 2.1 未勾选，交独立 tester 与 reviewer。脱敏记录仅存 `testing/runs/diagnose-agy-mode-restore-559/`。禁止推送。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |

## Verification Results

以下仅为编码前基线，不代签集成验收。

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| #529 宿主空组 | 规划者 | `34671b4c` | passed | Windows agy 1.5.25，按 #559 原命令两次均复现不匹配。V1，握手 0，建会话 4，plan 获成功回执，列表未命中、预览空，宿主报告同 ID、4 项且与请求不同。三阶段各 1→0。外部判定检出差异。 |
| #529 直接新建 | 规划者 | `34671b4c` | passed | real_acp_new_fields 1 例，modes 解析 4，configOptions 模式 4 且有当前值。声明 resume 和 load。未测字段相等性、设置后通知及实际恢复方法。 |
| ACPMAT-003 | 规划者 | `34671b4c` | passed | 沙箱进程枚举受限，外部并发运行 d1_plugin 日志为空，改用 --test-threads=1 后 17 项通过。仅受控对照。 |
| AGYMR-003 | 规划者 | `34671b4c` | not-run | 无独立凭据，直连 resume、直连 load、宿主均未运行。macOS 与 Linux 无实机。 |
