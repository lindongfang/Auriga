# Plan

## Execution Model

本地功能分支来自 `origin/main` 的 `51928363`。独立 tester 起草[用例](tests.md)，独立 reviewer 检视设计与用例。开发提交固定后，由独立 tester 和 reviewer 针对同一干净 Git 提交分头验收与检视。

## Parallel Assessment

内核接口和两个调用点在同一工作包校验。独立交付验收和源码审查可并行。共享临时端口和进程资源的测试分批运行。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1–SC4 两轨复用与定序回归 | 编码前门禁 | coder | `crates/host/src/harness_adapter/`、`crates/host/tests/`、`docs/architecture/decisions.md` | 内核构件、两轨调用点、回归用例和抽取边界 | PV2–PV4 |
| WP2 | SC1–SC4 独立验收和归档准备 | WP1 | tester、reviewer | `openspec/changes/share-active-turn-control/` | 固定提交的结果与门禁结论 | PV1–PV4 |

## Merge Order

先完成方案、用例和编码前检视。再提交共用构件、原调用点、验收测试和 ADR 说明。集成门禁通过后以纯文档提交回填和归档。

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `node testing/suites/verify-suite.mjs --change share-active-turn-control`、`npm run check:spec` | 覆盖全部成功判据，单变更和全仓规范检查通过 |
| PV2 | `cargo test --locked -p auriga-host --lib harness_adapter` | 可控时钟、发布确认以及实际内核和驱动单元回归通过 |
| PV3 | 先构建 `cargo test --locked -p auriga-host --test mock_acp_harness --test mock_codex_app_server --no-run`，再执行 `cargo test --locked -p auriga-host --test standard_acp_interop --test codex_app_server_interop --test elicitation_barrier_e2e --test harness_governance_d1_d11_e2e --test harness_governance_rules --test workspace_dependency_rules -- --test-threads=2` | 两轨受管线缆、进程边界、静默、发布与恢复回归通过 |
| PV4 | `npm run check`、`npm run build:rust`、`git diff --check` | 适用构建与全仓门禁通过，环境限制另行记录 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Harness] 长静默、取消隔离和零覆写。[Lens-Contract] 现有分支顺序与委派发布屏障 | PV1 通过，方案与用例无未决高危问题 | passed | 基线 `51928363`，R1 无有效 blocker 或 major。PV1 两项通过。核对 ACP 排空与活跃回合分支、Codex 停止优先与单路由注销、委派入队后发布，以及同轮就绪测试与受管进程验收的覆盖。 |
| 集成交付门禁 | 独立 tester、reviewer | [Lens-Harness] 回合与进程隔离受控用例。[Lens-Contract] 两轨调用点、顺序与终态去重 | 同一干净提交，必需用例通过，问题闭环 | passed | R1 检视 `b92e2329`，登记 1 项 major、2 项 minor。原 reviewer 核验修复，独立 tester 在干净的 `2f99b45e` 复验通过。R2 对同一提交收敛审，零新增 blocker 或 major。 |

## Main E2E

```yaml
mode: required
```

通过宿主启动的两个受管协议夹具发送实际请求，使用隔离临时目录和日志验证取消、进程状态、线缆顺序及恢复。夹具结束后回收其进程和临时目录。

## Risks

终态与超期的优先级存在驱动差异。共享守护注销范围与独占进程回收范围也不同。使用共用构件的可控时钟检查及实际驱动的隔离与定序回归交叉验证。

## Handoff

开发任务随实现提交，集成任务保持未勾选，交接 `git rev-parse HEAD` 和干净状态。详细日志存于 `testing/runs/share-active-turn-control/`。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| ATC-R1-001 | R1 reviewer | major | `b92e2329` | 原夹具未发送超期会话的迟到帧，健康会话仅校验首尾增量 | `2f99b45e` | closed | 独立 tester 验证迟到帧隔离、完整输出、唯一终态及同 PID，R1 复核和 R2 收敛审通过 |
| ATC-R1-002 | R1 reviewer | minor | `b92e2329` | 取消宽限计算只验证截止下界 | `2f99b45e` | closed | 独立 tester 验证首个截止的上下界以及重复取消不续期，R1/R2 核对 |
| ATC-R1-003 | R1 reviewer | minor | `b92e2329` | ACP 发布单测缺少接收端先关闭时的发布屏障反例 | `2f99b45e` | closed | 独立 tester 复验实际发送入口在通道关闭时不发布、成功时晚订阅可见，R1/R2 核对 |

## Verification Results

2026-12-12 在 Windows x64 上执行。独立初验基线为 `b92e2329816cec73a4cf0bcdb81463845ab67989`，独立修复复验与 R2 共用干净提交 `2f99b45ef40850695e472cced6726c3f493915b2`。执行记录位于 `testing/runs/share-active-turn-control/`。

- PV1 单变更和全仓 OpenSpec 校验通过，5 个用例覆盖全部 4 条成功判据。
- PV2/PV3 初验加定向复跑覆盖 95 项适配器单测和 76 项集成、协议与架构门禁。初验中的 #461 恢复回归和 D9 环境换代回归各失败一次，同一二进制隔离复跑与修复提交串行复验均通过。修复提交重新构建两套夹具，独立复跑 95 项适配器单测和 9 项受影响的跨进程用例，全部通过。
- 分支定序反证见 `red-order.log`。临时颠倒两条驱动的竞争优先级后，两个对应断言均失败。恢复顺序后，6 项新增单元用例全部通过。
- PV4 Windows 全仓 Rust 门禁通过，合计 1104 通过、21 忽略。工作区构建成功。修复提交复跑全仓全特性 Clippy 通过。前端静态门禁 12 项、单测 180 项通过，Chromium 与 WebKit 在独立端口和 3 个工作进程下 94 项全部通过。默认并发的首次浏览器运行有 4 个 WebKit 用例超时，内置重试均通过，独立端口复跑关闭了重试。

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| ATC-001 | 独立 tester | `b92e2329`、`2f99b45e` | passed | 虚拟时间、暂停与清除、ACP 前台排空、ACP/Codex 待决交互和重订阅零落库通过 |
| ATC-002 | 独立 tester | `2f99b45e` | passed | 独占进程树回收。共享守护超期后，迟到帧隔离，健康会话顺序、终态和 PID 均符合判据 |
| ATC-003 | 独立 tester | `b92e2329`、`2f99b45e` | passed | 同轮竞争、ACP 取消与插入回执两侧次序、Codex 暂扣响应后单次补偿中断及同会话续跑通过 |
| ATC-004 | 独立 tester | `b92e2329`、`2f99b45e` | passed | 两轨委派、晚订阅、通道关闭和有界队列停机通过 |
| ATC-005 | 独立 tester、reviewer | `b92e2329`、`2f99b45e` | passed | 两轨实际调用和协议隔离已检视。启动、恢复与常规回合的实收参数及零覆写断言通过 |

macOS、Linux 和默认忽略的真实 Harness 探针未执行。依赖及锁文件未改，本次未单跑供应链审计。三项 R1 发现均经独立复验与检视关闭。
