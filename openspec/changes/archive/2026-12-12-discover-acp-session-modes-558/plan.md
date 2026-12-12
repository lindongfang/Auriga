# 会话模式发现交付计划

## Execution Model

主执行者统筹，独立 tester 起草用例。机械校验通过后独立 reviewer 审查，范围确认且编码前门禁通过才能交 coder。集成后独立 tester 与 reviewer 并行复验同一干净提交。

## Parallel Assessment

驱动类型决定宿主接入，串行开发。实机按工具串行隔离，交付检视可与验收并行。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1 来源与冲突 | none | coder | crates/harness-driver/src/engines/acp/ | 只读解析与单测 | PV1 |
| WP2 | SC2–SC4 连接隔离、零覆写 | WP1 | coder | crates/host/src/harness_adapter/drivers/acp/、crates/host/tests/driver_model_permission_switch.rs、crates/host/tests/mock_acp_harness.rs、docs/test/codex-dual-track-verification.md | 宿主快照、实机观测入口与回归说明 | PV2、PV3 |
| WP3 | 独立交付门禁 | WP2 | tester、reviewer | 本变更 plan.md、tasks.md 由主执行者回填 | 同一提交结论 | PV1–PV4 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 固定解析语义 | PV1 |
| 2 | WP2 | 依赖快照 | PV1、PV2 |
| 3 | WP3 | 锁定集成提交 | PV1–PV4 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | 根目录 `cargo test --locked -p auriga-harness-driver --lib` | ACP-090、ACP-091、ACP-092 解析及无损 |
| PV2 | 根目录 `cargo test --locked -p auriga-host --lib` 和 `cargo test --locked -p auriga-host --test driver_model_permission_switch`，并执行 tests.md 中 ACP-094 的跨轨线缆回归命令 | ACP-093、ACP-094 建立与线缆 |
| PV3 | 根目录按 tests.md 执行 ACP-095 三项实机命令 | 逐项对照 design.md 基线并验证关闭 |
| PV4 | 根目录 `node testing/suites/verify-suite.mjs --change discover-acp-session-modes-558` 和 `npm run check:spec` | 全绿 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Contract] 来源与未知项 [Lens-Harness] 无回写 [Lens-Security] 权限隔离 | PV4 通过、范围明确且高危项收敛 | passed | R1 独立 reviewer 审查基线 `34671b4c` 上六份产物，内部只读方案无 blocker、major 或 minor。用户指定按通用 ACP 能力处理。沿用内部只读方案，厂商适配另行处理，增量核对通过，零发现，无需 R2 |
| 集成交付门禁 | 独立 reviewer | [Lens-Harness] 真实帧和回收 [Lens-Contract] 连接权威 [Lens-Security] 无越权及泄露 | 同提交独立验收与检视通过 | passed | 7741df638d7a9fc4041519d5041b76b4f71e13f0 独立 tester 通过，reviewer R1 零发现，无需 R2 |

## Main E2E

```yaml
mode: required
```

ACP-095 经宿主连接实际可执行文件，空白临时环境，禁用登录和模型回合。确认关闭前受管进程存在、退出后归零。不得用模拟替代。

## Risks

双字段计数无法证明优先级，以冲突夹具验证。实机版本不符、环境缺失或不能隔离记 not-run。

## Handoff

以本地分支干净集成提交及本变更六份产物交接，独立执行者不继承开发对话，分别使用隔离 target。不得修改 #559 诊断。保留失败与修复证据于 `testing/runs/discover-acp-session-modes-558/`。发现有效高危按 config.yaml 进行 R1 销单与唯一 R2 收敛。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |

## Verification Results

- Windows 主干采样见 design.md，原有四次测试退出 0，仅作基线。PV4 两项规划校验通过，六例已定义。开发自测在 testing/runs/discover-acp-session-modes-558/ 留存。ACP-090 初次断言空列表失败，补解析后驱动 41、宿主库 148、切换集成 17 项通过。跨轨并发一次 D1 日志非空断言失败，串行复跑 14 项通过。实机两个样本各三项通过，见矩阵说明。

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| ACP-090 至 ACP-092 | 独立 tester | 7741df638d7a9fc4041519d5041b76b4f71e13f0 | passed | 驱动库 41 项通过，逐项核对具体值、来源和扩展 |
| ACP-093 | 独立 tester | 7741df638d7a9fc4041519d5041b76b4f71e13f0 | passed | 宿主库 148 项、切换集成 17 项通过，4 项默认忽略。实际宿主捕获计数及当前值有无，具体值由驱动测试核对 |
| ACP-094 | 独立 tester | 7741df638d7a9fc4041519d5041b76b4f71e13f0 | passed | 跨轨并发 14 项通过，D1 波动未复现 |
| ACP-095 | 独立 tester | 7741df638d7a9fc4041519d5041b76b4f71e13f0 | passed | 两工具各 3 条命令均命中 1 例、退出 0。新建及同 ID 恢复 OpenCode 2 项、agy 4 项，均有当前值，权限分别 0 和 4，关闭后进程归零 |

- Windows 独立复验 PV1–PV4 通过。沙箱限制进程枚举，初轮停滞进程已结束，获准扩大权限后复跑通过。证据在 	esting/runs/discover-acp-session-modes-558/independent/。未运行 macOS、Linux、实机写入、登录及推理，不推断恢复前后具体值相同。

- 问题关闭依据为 none。
