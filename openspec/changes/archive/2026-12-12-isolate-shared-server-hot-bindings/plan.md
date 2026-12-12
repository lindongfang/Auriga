# Plan — 共享守护热绑定（#534）

## Execution Model

基线 `462626e2`，本地分支 `codex/534-shared-server-hot-bindings`。用户已确认提案中的共享守护订阅语义。主执行者负责设计和开发，独立 tester 编写[验收用例](tests.md)。结构校验与独立审阅通过才进入开发。受测集成提交由独立 tester 和 reviewer 并行核验。

## Parallel Assessment

WP1 与 WP2 共用根执行体和监督表，串行修改。WP3 只修改宿主测试，可按固定的线缆预期与控制面并行编写，统一由主执行者在当前工作区编译集成。验收和交付检视互不继承开发对话。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | SC1 至 SC3，热绑定归属、顺序和退出 | 无 | coder | `crates/control-plane/src/domain/session_hub.rs`、`crates/control-plane/src/domain/session_hub/`、`crates/control-plane/src/tests.rs`、`crates/control-plane/src/m2_tests.rs` 及其子模块、`docs/architecture/modules.md` | 基线失败证据、按绑定登记与回收、异常及并发回归、职责说明 | PV1、PV5，SESS-036、045、047、063、065、066 |
| WP2 | SC1、SC3，最后退订与在途操作 | WP1 | coder | 同 WP1 | 独立限制和回收，断连、重订及输入竞态测试和说明 | PV1、PV5，SESS-063、064 与 WP1 回归 |
| WP3 | SC4，受控宿主集成 | WP1 契约 | coder | `crates/host/tests/harness_governance_d1_d11_e2e.rs`、`crates/host/tests/support/` | 逐阶段线缆与进程断言、夹具边界说明 | PV2 至 PV5，SESS-036、067 |
| WP4 | SC1 至 SC4，独立验收与检视 | WP1、WP2、WP3 | tester、reviewer、主执行者 | 本变更 `plan.md`、`tasks.md`、`testing/runs/isolate-shared-server-hot-bindings/` | 受测提交、验收、检视和销单记录 | PV0 至 PV5 |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 先证实仅订阅就误关原生绑定，再调整登记和回收 | PV1 |
| 2 | WP2、WP3 | 接入只读退出与宿主证据 | PV0 至 PV5 |
| 3 | WP4 | 交接同一干净提交，修复后重新锁定 | 按影响范围增量复验 |

## Project Verify

在仓库根目录运行，过滤测试必须核对命中名与数量。

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV0 | `node testing/suites/verify-suite.mjs --change isolate-shared-server-hot-bindings`、`npm run check:spec` | 产物、稳定编号与覆盖表完整，归档后执行全仓校验 |
| PV1 | `cargo test --locked -p auriga-control-plane -- --test-threads=2` | 覆盖 SESS-036、045、047 与 SESS-063 至 SESS-066，含核心缺陷修复前后对照、单根隔离与四类忙态 |
| PV2 | `cargo test --locked -p auriga-host --test workspace_dependency_rules --test harness_governance_rules`、`cargo test --locked -p auriga-host --lib -- daemon_op_lease in_flight_op_gate` | 模块依赖、驱动管控及操作租约通过 |
| PV3 | `cargo test --locked -p auriga-host --no-run --test mock_acp_harness --test mock_codex_app_server`，再执行 `cargo test --locked -p auriga-host --test harness_governance_d1_d11_e2e -- d1_plugin_routing d2_d3_ d4_d5_d7_ --test-threads=1`、`cargo test --locked -p auriga-host --test standard_acp_interop acp_resume_and_load_refresh_observed_without_loopback_override` | SESS-036、067 核对启动参数、零覆写、原生事件顺序及共享进程存活 |
| PV4 | `cargo test --locked -p auriga-host --test codex_app_server_interop -- acp_051_ acp_052_ acp_055_ --test-threads=1`、`cargo test --locked -p auriga-host --test m2_lifecycle_external_backup -- sess_015_ sess_018_ --test-threads=1`、`cargo test --locked -p auriga-host --test git_worktree_isolation -- --test-threads=1` | 退出、换代、透明恢复、归档和硬删通过，Release 基线按原套件另记 |
| PV5 | `cargo fmt --all --check`、`cargo clippy --locked -p auriga-control-plane --all-targets -- -D warnings`、`git diff --check` | 格式、静态检查通过。工程级入口为 `npm run check` 和 `npm run build:rust`，按实际执行记录 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁 | 独立 reviewer | [Lens-Security] 单根定序、退出与换代。[Lens-Harness] 绑定归属、零覆写、证据有效性 | PV0 通过，六份产物无未关闭高危问题，必要时独立 R2 收敛 | passed | R1 一轮通过，0 项发现。基线 `462626e2`，PV0 两项通过（8 例）。对照六份产物、根监督与句柄安装路径、宿主驱动和既有回归，核对仅共享守护延迟恢复、退订与输入串行复核、绑定身份隔离、四类忙态保护及分段线缆断言。 |
| 集成交付门禁 | 独立 reviewer | [Lens-Security] 输入和订阅竞态、关闭归属。[Lens-Harness] LRU 顺序与保护、原生线缆、守护存活 | 同一干净提交独立验收及检视通过，阻断项闭环 | passed | R1 → R2 (clean-pass)。`e4569c36` 发现 R534-01 和 T534-01，原提出者在 `cb764ad4` 逐项关闭。独立 R2 核对退出裁决、删除通知、接收端及上下游接口，安全和驱动管控均无新增发现。 |

## Main E2E

```yaml
mode: required
```

本地客户端经首帧握手接入真实无头宿主、隔离控制库与快照库、受管模拟协议进程。逐段核对输入、注销、恢复和健康路由，停机确认进程退出并释放临时目录。分别报告受控协议与真实服务覆盖。

## Risks

在途请求与退出通知交错可能误关新实例。以身份、驱动计数和顺序屏障交叉验证。进程查询权限受限时标明环境限制，不删除存活断言。

## Handoff

开发与入库测试同一提交，集成任务保持未勾选。交付当前目录六份产物、[流程](../../../config.yaml)、干净状态与 `git rev-parse HEAD`。原始记录只存 `testing/runs/isolate-shared-server-hot-bindings/`，问题由原提出者核销。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| R534-01 | reviewer R1 | major | `e4569c36` | 硬删守卫生效后普通回收可能抢先关闭并漏发删除通知 | `cb764ad4` | closed | 原 reviewer 销单，tester 复验容量和定时卸载分别与删除成功、取消交错均通过 |
| T534-01 | tester | major | `e4569c36` | 外部已预留退出时，最后退订使执行体反复自查 | `cb764ad4` | closed | 原 tester 复跑独立诊断并销单，另一个根正常进退期间自查仅一次 |

## Verification Results

受测平台为 Windows x86_64。独立 tester 和 reviewer 首次交接 `e4569c361f55cd3ea0e2f738ca0e389bc0e17fc1`，复验和 R2 使用干净提交 `cb764ad4c10935700ec8e0a0c34fc4e604d0dccc`。两项发现由原提出者核销。详细日志在本地 `testing/runs/isolate-shared-server-hot-bindings/`。

| 范围 | 结果与证据 |
| --- | --- |
| PV0 | 单变更结构校验 8 例和全仓规格校验通过。归档合入 3 项修订和 5 项新增用例。 |
| PV1 | 独立首验 160 项单元及 14 项文档测试通过。修复后新增两项先失败后通过，控制面 162 项单元及 14 项文档测试通过，tester 独立增量复验 30 项通过。 |
| PV2 | 驱动治理 14 项、工作区依赖 8 项及操作租约 2 项通过。短租约可阻止提前休眠，结束后唤醒等待者，不参与热绑定计数。 |
| PV3 | 独立复跑宿主 D1、D2/D3、D4/D5/D7 共 3 项及标准 ACP 恢复 1 项通过。真实无头宿主、协议客户端、隔离双库和生产驱动对接受管模拟子进程。逐阶段检查报文和进程存活。 |
| PV4 | 独立复跑生命周期 8 项、Codex 互操作 3 项、工作树 3 项通过。另执行 Release 的 DAEM-012，修复后 5 个活跃主会话平均增量 1,019,904 字节，低于 5,242,880 字节上限，缩时后 258 毫秒全部回收。 |
| PV5 | 格式、差异检查、Clippy 和 `npm run build:rust` 通过。两次 `npm run check` 均在 16 路并行的 WebKit 阶段出现 2 项超时，前端静态检查和 180 项单元测试通过。保持断言和超时不变，`npm --prefix clients run test:e2e -- --workers=2` 两个内核共 94 项通过。另行执行 `npm run check:rust` 通过，包含全工作区所有特性的静态检查、单元、集成和文档测试，按项目配置跳过的测试不计为通过。 |

| 用例 | 验收结论 |
| --- | --- |
| SESS-036 | 通过。忙会话加 7 条空闲绑定满额，接下来两次建连及一次恢复依次只注销 s1、s2、s3。缩时组独立进程先退出，共享线程随后注销，进程按空置阈值退出。 |
| SESS-045 | 通过。创建和派生的排他预留、取消补偿、发布与迟到收尾均不覆盖新实例。 |
| SESS-047 | 通过。旧快照、卸载和重建隔离，保留原代际和干净水位，归档清除覆写。 |
| SESS-063 | 通过。修复前 8 个绑定时仅订阅即误关 a，修复后反复浏览、退订保持 8 开 0 关。首次输入成功恢复后回收 a，热顺序未因浏览改变。 |
| SESS-064 | 通过。第 17 个订阅在读快照前拒绝，释放后可重试。最后退订、取消、接管和跨实例延迟均可收尾。外部已预留关闭时自查由 513 次降至 1 次。独立诊断在 350 毫秒窗口内测得退订后线程忙碌时间从 331.64 毫秒降至 94.8 微秒。 |
| SESS-065 | 通过。安装失败、断线、重连、归档、硬删和停机按绑定归属清理。定时和容量回收分别与删除成功和取消交错，四种情况均保留正确终态且只关闭一次。 |
| SESS-066 | 通过。活跃回合、排队、审批、提问分别受保护，忙态解除后自动复核。并发超限不重复注销，不跨驱动淘汰。 |
| SESS-067 | 受控通过。仅浏览和退订无原生请求，续聊按原线程恢复，未改配置零覆写，健康路由、短期租约和进程存活分别核验。 |
| 既有回归 | SESS-004、014、015、018、035、042 至 044、046、048 至 050 及 DAEM-012 均通过。 |

真实厂商服务、真实模型缓存命中率、macOS 和 Linux 为 `not-run`。本次未变更依赖、客户端协议或独立进程的恢复策略。
