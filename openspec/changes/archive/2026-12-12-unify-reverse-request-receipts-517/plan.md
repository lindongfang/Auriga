# Plan

## Execution Model

从已同步的 `origin/main`（`acf80f73`）创建本地分支 `codex/issue-517-reverse-receipts`。初始工作区干净。主执行者负责实现，独立 tester 维护验收定义并执行验收，独立 reviewer 审阅，二者均不继承开发对话。

## Parallel Assessment

回执与四条接入路径必须一起切换。先在原代码上复现取消等待问题，再接入共享逻辑和测试。此工作树使用自身 `target` 目录，防止其他工作树覆盖测试可执行文件。集成时并行开展独立测试与只读检视。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1–SC3 回执、委派发布与会话收尾 | 无 | coder | `crates/host/src/harness_adapter/kernel/approvals.rs`、`crates/host/src/harness_adapter/drivers/`、`crates/host/tests/`、`openspec/changes/unify-reverse-request-receipts-517/` | 共享桥接、双驱动适配、回归及设计依据 | PV1–PV3 |
| WP2 | 交付验收与检视 | WP1 | tester、reviewer | `openspec/changes/unify-reverse-request-receipts-517/plan.md`、`openspec/changes/unify-reverse-request-receipts-517/tasks.md` | 受测提交的结论与证据 | PV1–PV3 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 真实路由回归和实现共同提交 | PV1–PV3 |
| 2 | WP2 | 同一干净提交验收 | 独立复验 ACP-073 至 ACP-077，收尾复跑 PV1 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | 根目录 `node testing/suites/verify-suite.mjs --change unify-reverse-request-receipts-517`、`npm run check:spec` | 增量覆盖完整，全仓规范通过 |
| PV2 | 根目录 `cargo test -p auriga-host --lib --locked reverse_receipt`，跨进程用例先执行 `cargo test -p auriga-host --locked --test mock_acp_harness --test mock_codex_app_server --no-run`，再执行 [用例](tests.md) 中的驱动与宿主命令 | ACP-073 至 ACP-077 均实际命中，核对提交、取消次数、任务排空与原生报文 |
| PV3 | 根目录 `npm run check`、`npm run build:rust`、`git diff --check` | 工程门禁和构建通过，单列环境限制 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Harness] 发布与取消竞态、共享守护隔离 [Lens-Contract] 提交时序、原文 [Lens-Security] 唯一裁决和脱敏 | PV1 通过且六份产物无未关闭高危问题 | passed | R1 一轮通过，0 findings。基线 `acf80f73`，PV1 已通过。对照六份产物、ACP 连接与 Codex 多路路由、四条宿主回调、会话泵及 SessionActor，核对回执先于补偿、委派发布与停机排空、原生决策及脱敏边界，复核 ACP-073 至 ACP-077 的断言与现有进程用例。 |
| 集成交付门禁 | 独立 reviewer | [Lens-Harness] 真实回调、待决归零与排空、恢复零覆写 [Lens-Security] 来源与脱敏 [Lens-Contract] 唯一补偿与原始决策回写 | 同一干净提交独立验收和检视通过，阻断问题闭环 | passed | `7ff6f6f09625551d896669afaec595f75fd42ab3`，R1 一轮通过，0 findings。核对四路提交判据、补偿次数、来源隔离、原文保真、计时与排空及红绿测试证据。独立 tester 42/42 通过。 |

## Main E2E

```yaml
mode: required
```

由本机协议客户端经宿主、会话串行裁决和真实驱动连接受管 ACP 与 Codex 测试进程。隔离工作区、数据和日志，结束时关闭宿主并核验进程回收。对端为模拟进程，不调用在线模型。

## Risks

客户端看到卡片消失无法证明补偿次数。回调级测试须独立控制提交结果，检查原 ID、事件数量和队列阻塞时的顺序。进程级验收复核控制面行为与线缆。

## Handoff

开发任务和自动化代码一起提交，受测快照中任务 2.1 保持未勾选。独立验收和检视均以同一干净提交为准，日志放在 `testing/runs/unify-reverse-request-receipts-517/`。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |

## Verification Results

- Windows 本地，产品基线 `acf80f73`。Red Check 在满队列后取消，`reverse_receipt_cancel_while_waiting_for_queue_capacity` 命中 1 项，旧回调超时，退出 101。接入共享桥接后原断言通过。回执定向单测 5/5，覆盖四路各 10 种根请求、6 种子代理时序、未登记拒绝及队列边界。宿主受管进程定向回归 18/18。见 `red.log`、`matrix.log`、`wire.log`。
- `npm run check` 在默认 16 并发下有 10 项 WebKit 超时，退出 1。此前规范、前端静态检查、12 项边界与 180 项单测通过。4 并发复跑遇预览服务断连和默认 4173 端口占用。沿用原配置改用独占 45173 端口和隔离输出目录，原超时、零重试，Chromium 与 WebKit 共 94/94 通过。见 `check.log` 和 `browser-isolated.log`，本地运行配置仅存于忽略目录。
- 初次沙箱内基线检查无法确认共享守护进程存活，沙箱外相同驱动测试通过 14 + 6 项。跨进程验证使用隔离目录与受管模拟进程。未运行 macOS、Linux、真实模型及默认忽略的专项探针。
- Windows `npm run build:rust` 退出 0。`npm run check:rust` 首次在 DAEM-033 建会话前读取配置超时，单独串行 2/2 通过，按原并发重跑完整 `npm run check:rust` 退出 0，覆盖格式、Clippy、宿主 134 项单测、跨进程集成、架构门禁及文档测试。原始记录见 `rust.log` 和 `rust-recheck.log`。

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| ACP-073 | 独立 tester | `7ff6f6f0` | passed | 四路各 10 种根请求，核对响应与回执分离、原始值和补偿 ID。 |
| ACP-074 | 独立 tester | `7ff6f6f0` | passed | 四路各 6 种子代理时序，未登记及带空格的子 ID 被拒绝。 |
| ACP-075 | 独立 tester | `7ff6f6f0` | passed | 满队列取消、释放容量后补偿、失联与停机、成功优先。前三例共用 5 项单测。 |
| ACP-076 | 独立 tester | `7ff6f6f0` | passed | 驱动 20 项、看门狗 3 项、宿主 6 项，计数、静默窗口和隔离通过。 |
| ACP-077 | 独立 tester | `7ff6f6f0` | passed | 宿主 8 项，实收参数、常规回合、恢复、原生决策和脱敏通过。 |

独立验收在 Windows 执行，受管对端为模拟进程。验收前后工作树干净，日志见 `tester-*.log`。无待关闭问题。
