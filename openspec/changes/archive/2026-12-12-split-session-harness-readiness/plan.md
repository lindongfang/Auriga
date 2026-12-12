# Plan

## Execution Model

基线为远端 `main` 的 `51928363`，实施分支为 `codex/issue-522-session-harness-readiness`。独立 tester 起草[验收用例](tests.md)，独立 reviewer 负责两道门禁的靶向检视。受管对端使用独立数据目录。

## Parallel Assessment

WP1 和 WP2 在纯配置计算契约明确后衔接，测试与实现使用各自文件或串行编辑。WP3 的验收与只读检视可并行。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1、SC2 补丁计划与权威校验 | 无 | coder | `crates/control-plane/src/domain/session_config.rs` | 纯决策及单元测试 | PV2 |
| WP2 | SC1–SC3 就绪、持久回执与 Watch | WP1 | coder | `crates/control-plane/src/domain/session_hub.rs`、`crates/control-plane/src/tests.rs` | Actor 事务顺序、入库回归测试 | PV2、PV3 |
| WP3 | SC1–SC3 同提交验收与检视 | WP1、WP2 | tester、reviewer | `openspec/changes/split-session-harness-readiness/` | 验证证据与归档状态 | PV1–PV4 |

## Merge Order

先覆盖存储写入未确认和确定拒绝时的边界，再接入纯计算，完成编排和线缆回归。以一条干净的本地提交交付独立验收与检视，外部限制单独记录。

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `node testing/suites/verify-suite.mjs --change split-session-harness-readiness` 与 `npm run check:spec` | 变更及全仓规格格式、链接和用例覆盖通过 |
| PV2 | `cargo test --locked -p auriga-control-plane --lib` | SESS-063–SESS-068 验证覆写、局部应用、关闭和 Watch 时序 |
| PV3 | 按 [SESS-064–070](tests.md) 编译两个受管测试对端，再运行所列宿主测试目标 | 两轨实收启动参数、真实报文、观察时序、报文次数与架构边界通过 |
| PV4 | `cargo fmt --all --check`、`cargo clippy --locked -p auriga-control-plane --all-targets -- -D warnings`、`cargo build --locked --workspace`、`npm run check:web`、`git diff --check` | 格式、影响范围内 Rust 目标、工作区构建、双内核及公开生成物检查通过 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Harness] 权威权限、零覆写与局部应用；[Lens-Security] 唯一 Actor 与绑定后提交 | PV1 通过，方案和用例无未决高危问题 | passed | `51928363` 设计工作区，PV1 通过。R1 关闭 R1-522-01、R1-522-02，R1 -> R2 无新增 blocker 或 major。 |
| 集成交付门禁 | 独立 tester 和 reviewer | [Lens-Harness] 真实调用次数与恢复报文；[Lens-Security] 绑定、回收及 Watch 顺序 | 同一干净提交，必需用例通过且问题闭环 | passed | R1 在 `934bf5eb` 复核关闭 R1-522-03。R1 -> R2 无新增问题。tester 和同一 R2 reviewer 核对测试增量及最终干净提交 `d9120cfd`，无待关闭问题。 |

## Main E2E

```yaml
mode: required
```

通过宿主和受管测试对端观察真正的启动参数和 RPC，由控制面栅栏检查存储异常与 Watch 提交顺序。

## Risks

存储桥超时与实际写入提交之间存在竞争。用栅栏确保明确结果到达前 Actor 未挂载句柄或发布成功态。超时仍按回执未知处理。测试替身只控制故障与时序，线缆载荷使用进程级测试核对。

## Handoff

开发任务及入库测试进入同一干净提交，集成任务保留待验收状态。独立 tester 和 reviewer 接收 `git rev-parse HEAD`。原始日志位于 `testing/runs/split-session-harness-readiness/`。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| R1-522-01 | 编码前 R1 | major | `51928363` 设计工作区 | 已开始的存储写入无界等待与 ADR-0012 冲突 | 设计与用例修订 | closed | R1 复核有界回执和明确拒绝、超时未知边界，通过 |
| R1-522-02 | 编码前 R1 | major | `51928363` 设计工作区 | 用例未指定实际核对双轨启动参数的入口 | 用例修订 | closed | R1 复核 `d1_plugin_routing` 和各入口的断言范围，通过 |
| R1-522-03 | 集成 R1 | major | `6360b3cf` | 仅恢复用例不执行真实提示，无法证明首轮提示与绑定提交顺序 | `934bf5eb` | closed | R1 复核正常提示入口的 Watch、绑定和时间线断言，tester 重测通过。最终 `d9120cfd` 的测试增量由独立 tester 和原 R2 reviewer 核验。 |

## Verification Results

2026-12-12，最终受测快照 `d9120cfdccba06527631880c29380e4f524b0691`。Windows 独立 tester 在该提交重跑控制面 146 项和 Clippy，均通过。该提交相对 `934bf5eb` 只有已复验的控制面测试增量。继承独立 tester 在 `934bf5eb` 的公开契约 37 项、宿主定向 36 项、两项规格检查和格式检查。原始独立证据分别位于 `testing/runs/split-session-harness-readiness/independent-tester/934bf5eb/` 和 `testing/runs/split-session-harness-readiness/independent-tester/d9120cfd/`。

- 对排队绑定超时用例临时撤去取消调用，断言观察到一次迟到存储调用，退出 101。恢复取消调用后同一用例通过。原始记录为 `red-queued-bind.log` 和 `green-queued-bind.log`。
- 开发阶段 Windows Rust 工作区构建通过。七个宿主回归目标合计 90 项通过，包括 ACP、Codex 的受管线缆用例和架构门禁。8 项真实厂商探针保持默认忽略，记录为 `host-isolated.log`。使用本工作树的 `target/issue522` 隔离并发工作树的 Cargo 缓存。
- 前端静态边界 12 项、单测 180 项通过。Chromium 和 WebKit 合计 94 项通过，使用既有双内核配置并将被占用的本地端口切换至 45222，记录为 `browsers.log`。

| Case ID | Status | Evidence / Limitations |
| --- | --- | --- |
| SESS-063 | passed | 三个纯决策用例，配合现有配置校验和 ACP 声明隔离，验证优先级、连接证据、默认值与扩展选项。 |
| SESS-064 | passed | 启动已应用、后置应用、动态延后与默认省略均已执行。实收次数由控制面和受管双轨支撑。多扩展键与动态权限的组合没有逐项穷举。 |
| SESS-065 | passed | 覆盖打开后权限拒绝、扩展声明缺失与首次局部下发失败，均回收句柄且无首次绑定或时间线写入。 |
| SESS-066 | passed | 恢复连接能力拒绝、持久局部生效、只在句柄内生效和全失败均已执行，保留原绑定，可按实际未落定项重试。 |
| SESS-067 | passed | 热态局部成功下行与冷态前置拒绝、登记及即时新建/恢复通过。即时操作成功只发布一次配置。 |
| SESS-068 | passed | 五条路径成功与明确拒绝逐组执行。提示入口验证存储和发布顺序；两类超时均无提示或新增时间线，已进入存储的迟到提交结果按回执未知处理。 |
| SESS-069 | passed | 双轨 argv、ACP `resume`/`load`、Codex 默认零回环和仅显式维度的保留重放均由实际受管测试对端验证。 |
| SESS-070 | passed | 根会话定序、别名、架构守卫及公开样本、TypeScript 与 JSON Schema 生成断言通过。 |

macOS、Linux 和真实第三方 Harness 本轮均为 `not-run`。
