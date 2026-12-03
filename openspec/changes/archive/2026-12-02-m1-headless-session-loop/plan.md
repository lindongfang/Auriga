# Plan

## Execution Model

- 执行：主执行者统筹，`coder` 按工作包顺序推进并完成各子包自测与文档同步；集成阶段绑定本地功能分支干净 Git `commit SHA`，由不继承开发对话的独立 `tester` 与独立 `reviewer` 并行验收与检视。
- 隔离：编码前门禁与集成交付门禁的 `tester` / `reviewer` 均使用不继承 `coder` 对话的独立子会话；`WP1`~`WP4` 在本地功能分支 `feat/m1-headless-session-loop` 上串行推进以避免 `Cargo.toml`、`Cargo.lock` 与跨包接口写冲突。
- 门禁：收敛为两道独立门禁——① 编码前门禁（`node testing/suites/verify-suite.mjs --change m1-headless-session-loop` 与 `npm run check:spec` 通过后，独立 `reviewer` 双视角一次性合审 6 份产物并达成受控两步收敛判据，在 `## Code Review` 标为 `passed`）；② 集成交付门禁（绑定受测 `commit SHA`，独立 `tester` 实测验收 + 独立 `reviewer` 双视角交付检视）。

## Parallel Assessment

- `WP1`（`auriga-platform` 超时读、停机唤醒、分离守护启动与进程资源采样）与 `WP2`（`auriga-contract` 补充 `SubscriptionRejected` + `auriga-control-plane` 四层编排）均涉及根 `Cargo.toml`/`Cargo.lock`（`windows-sys` 特性与 `tokio`），且 `WP3`、`WP4` 逐级消费前序接口，因此在单一工作区按 `WP1 → WP2 → WP3 → WP4 → WP5` 串行推进。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | 在 `auriga-platform` 落地 `LocalOwnerStream::read_with_timeout`、`LocalOwnerListener::accept_interruptible` / `wake_for_shutdown`（消除 macOS `O_NONBLOCK` 继承与 Windows 竞态）、`spawn_detached_daemon` 与 `sample_process_metrics`（`PLAT-010`、`PLAT-011`、`PLAT-014`、`SC1`） | none | coder | `Cargo.toml`, `Cargo.lock`, `crates/platform/src/ipc.rs`, `crates/platform/src/process.rs`, `crates/platform/src/lib.rs`, `docs/architecture/platform.md` | 跨平台无死锁超时探测、唤醒停机、非受管分离启动与 RSS/CPU 采样原语及单测 | `cargo test -p auriga-platform --locked` |
| WP2 | 在 `auriga-contract` 新增 `ServerFrame::SubscriptionRejected` 并同步 `wire_samples.json` 与 `contract.ts`；在 `auriga-control-plane` 引入 `tokio`/`tokio-util`、落地 `app/` 并升级四层单向静态门禁，扩展 `ControlStore`/`SnapshotWriteSink`/`HarnessPort`，实现 `SessionActor`（非下溢回放环）与 `ingress`（`PROT-008`、`SESS-001`~`SESS-006`、`SC2`） | none | coder | `Cargo.toml`, `Cargo.lock`, `crates/contract/`, `clients/packages/contract-client/src/generated/contract.ts`, `crates/control-plane/Cargo.toml`, `crates/control-plane/src/`, `docs/dependencies.md` | 单订阅拒绝线协议及 TS 同步、四层控制面运行时、`SessionActor`、有界回放环、`ingress` 限流/超时/令牌鉴权及假 Harness 并发单测 | `cargo test -p auriga-contract --locked`、`npm run check:web`、`cargo test -p auriga-control-plane --locked` 与 `--doc` |
| WP3 | 在 `auriga-host` 落地 `tracing` / `tracing-subscriber (>=0.3.22, std+fmt)` 轮转脱敏日志与 `Redacted<T>`、`HostHarnessAdapter`、FIFO 有序 `SnapshotWriteSink` 适配、`SqliteControlStore::bind_native_session_id`、`HeadlessHost` 五步停机及 `auri` 管理命令（`DAEM-001`~`DAEM-003`、`SC3`、`SC5`） | WP1, WP2 | coder | `Cargo.toml`, `Cargo.lock`, `crates/host/Cargo.toml`, `crates/host/src/`, `docs/dependencies.md` | 完整无头守护宿主运行时、结构化轮转脱敏日志、`auri daemon/status/stop/doctor` 与单测（验证 `Cargo.lock` 零多版本） | `cargo test -p auriga-host --lib --bins --locked` 与 `cargo test -p auriga-host --test workspace_dependency_rules` |
| WP4 | 在 `crates/host/tests/` 落地仅测试编译的 `InProcessProtocolClient`、纯测试自举强杀进程桩、确定性跨进程模拟 ACP 桩、全链路闭环/脏恢复/脱敏测试、独立 Release 性能基线 `DAEM-006` 与 `#[ignore]` 真实 Codex L6 探针（`DAEM-001`~`DAEM-007`、`SC4`、`SC5`） | WP3 | coder | `crates/host/tests/` | 进程内协议测试客户端（不发布、不增 Crate）、全量集成测试、Release 基线基准测试及带缺失 `panic!` 守卫的 L6 探针 | `cargo test -p auriga-host --locked`、Release 基线 `PV7`、`npm run check`、`npm run build:rust` |
| WP5 | 固定本地功能分支干净集成 `commit SHA`，交独立 `tester` 与独立 `reviewer` 并行验收与双视角检视，闭环全部发现并回填摘要收口（`PLAT-010`、`PLAT-011`、`PLAT-014`、`PROT-008`、`SESS-001`~`SESS-006`、`DAEM-001`~`DAEM-007`） | WP1, WP2, WP3, WP4 | tester & reviewer | `openspec/changes/m1-headless-session-loop/plan.md`, `openspec/changes/m1-headless-session-loop/tasks.md` | 绑定受测 `commit SHA` 的 `Verification Results` 摘要（含 Release 实测与 L6/Unix 状态）、问题闭环及集成交付门禁 `passed` | `npm run check:spec`、`npm run check`、`npm run build:rust` 与 `PV7` |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 首先在 `auriga-platform` 交付超时读取、停机唤醒、分离守护启动与进程资源采样原语 | `cargo test -p auriga-platform --locked` |
| 2 | WP2 | 补齐 `SubscriptionRejected` 契约并同步生成 TS 类型，落地控制面四层、端口扩展、`SessionActor` 与 `ingress` | `cargo test -p auriga-contract --locked && npm run check:web && cargo test -p auriga-control-plane --locked && cargo test -p auriga-control-plane --doc --locked` |
| 3 | WP3 | 在 `auriga-host` 引入 `tracing` (`>=0.3.22, std+fmt`) 与 `serde`，装配运行时、`HeadlessHost` 五步停机与 `auri` CLI | `cargo test -p auriga-host --lib --bins --test workspace_dependency_rules --locked` |
| 4 | WP4 | 落地进程内协议测试客户端与全量集成闭环、强杀脏恢复、脱敏断言、Release 基线与 L6 探针 | `npm run check && npm run build:rust` 及 `PV7` |
| 5 | WP5 | 在所有开发与入库验收测试代码提交至单一干净 `commit SHA` 后，交独立 `tester` 与独立 `reviewer` 门禁 | `npm run check:spec && npm run check && npm run build:rust` 及 `PV7` |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `npm run check:spec`（仓库根目录） | OpenSpec 规范、增量格式、四列映射覆盖率、相对链接与计划/任务双向绑定 0 错误通过 |
| PV2 | `cargo test -p auriga-platform --locked`（仓库根目录） | `PLAT-010`、`PLAT-011`、`PLAT-014`（带超时读取、EOF 识别、唤醒退出、分离启动与资源采样）全部通过 |
| PV3 | `cargo test -p auriga-contract --locked && npm run check:web && cargo test -p auriga-control-plane --locked && cargo test -p auriga-control-plane --doc --locked`（仓库根目录） | `PROT-008`、TS 契约零漂移、`SESS-001`~`SESS-006`、四层单向目录静态门禁及全部 `compile_fail` 文档测试通过 |
| PV4 | `cargo test -p auriga-host --locked`（仓库根目录） | `DAEM-001`~`DAEM-005`、`workspace_dependency_rules`、CLI 权限隔离、轮转脱敏及强杀脏恢复测试全部通过（含跳过 `#[ignore]` 的 `DAEM-006`/`DAEM-007`） |
| PV5 | `cargo test -p auriga-host -- --ignored daem_007_real_codex_acp_e2e`（仓库根目录，按环境） | 存在 `AURIGA_CODEX_ACP_CMD` 与本地认证时执行 `DAEM-007`；缺失时前置拦截并如实记 `not-run` |
| PV6 | `npm run check && npm run build:rust`（仓库根目录） | 全仓 `check:spec`、`check:web`、`rustfmt`、`clippy -D warnings`、工作区 Debug 全量单测/文档测试与二进制构建通过（`cargo deny check` 按本机可用性核验并在 CI 执行） |
| PV7 | `cargo build --release -p auriga-host --locked && cargo test --release -p auriga-host -- --ignored daem_006_ --test-threads=1 --nocapture`（仓库根目录） | `DAEM-006` Release 串行实测：启动 ≤ `500 ms`、增量 `p95` ≤ `50 ms`、空闲 RSS ≤ `50 MB`、空闲 CPU `< 1%`、停机 ≤ `5 s` / 强杀 ≤ `10 s` 全部达标 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁（方案与用例靶向审阅） | 独立 reviewer（Tech/Sec `d701473a` + Spec/QA `8dda361b` 双视角 R1 + R2 冷启动 `c224bdbc`） | `[Lens-Platform]` `[Lens-Contract]` `[Lens-Security]` `[Lens-Governance]` Windows `PeekNamedPipe`/哑自连唤醒/Job 分离、Unix `poll` 清除 `O_NONBLOCK`、`SubscriptionRejected` 契约、`tracing-subscriber` 安全与多版本、控制面四层与回放环边界、`DAEM-006` Release 独立性及 `tests.md` 覆盖真伪 | `verify-suite.mjs --change m1-headless-session-loop` 与 `npm run check:spec` 通过且达成受控两步收敛放行判据 | passed | `R1 -> R2 (clean-pass)`: R1 双视角(`8dda361b`, `d701473a`)检出全部已修复并经原 R1 核验关闭；冷启动 R2(`c224bdbc`) 给出出口 ① `0 findings / clean-pass` 放行编码 |
| 集成交付门禁（绑定集成 Commit SHA） | 独立 reviewer（Tech/Sec + Spec/QA 双视角 + 按需 R2） | `[Lens-Platform]` `[Lens-Contract]` `[Lens-Security]` `[Lens-Governance]` 受测 `commit SHA` 全量 `git diff`、五步停机与进程树归零、能力令牌防伪造、脱敏断言、Release 质量基线与 `Verification Results` 真实性 | 全部有效高危问题在新 commit 达成两步收敛闭环 | passed | 受测 SHA `91fa91c05c4f2c39123e93b131ba5aa89ed205f1`：独立 `tester`（`c6dbec3f-a10f-4d15-9442-d18a6d439986`）验证通过；R1 Spec/QA（`df3a2e04`）与 Tech/Sec（`70a4bc06`）6 项发现全闭环；独立冷启动 `R2`（`f5060ee0`）裁定 `0 findings / clean-pass` |

## Main E2E

```yaml
mode: required
```

- **真实入口**：`auri` 二进制（`daemon start | status | stop`、`doctor`）经本机 Owner 通道（`LocalAdmin`）通信，与测试支撑模块 `InProcessProtocolClient`（`LocalOwner`）驱动 `HeadlessHost` 装配真实 `SqliteControlStore`、`TranscriptStore` 与 `HostHarnessAdapter` 拉起跨进程标准 ACP stdio 子进程完成端到端单会话闭环；`DAEM-006` 在 Release 下串行实测 Milestone 1 指标；`DAEM-007` 提供 `#[ignore]` 真实 Codex ACP 可配置适配器入口。
- **数据隔离与清理验证**：全量测试使用独立随机临时 `--data-dir`、`--log-dir`、独立临时工作区及隔离短路径本机通道端点，绝不触碰用户真实应用数据目录与 `~/.codex` 会话历史；每条用例结束或异常退出时确认受管进程树 PID 归零、SQLite 专用写线程退出、`host.lock` 释放并删除临时目录与套接字。

## Risks

- **Windows 同步命名管道 `PeekNamedPipe` 空转精度**：空闲期间仅在有活动连接时存在短睡探测，且有数据时零等待直读；在 `DAEM-006` Release 下实测验证空闲 CPU `< 1%` 与增量延迟 `p95 <= 50 ms`。
- **`tokio` 与 `tracing` 依赖多版本与安全漏洞红线**：明确选用 `tracing-subscriber >= 0.3.22` 且禁用 `"env-filter"` / `"ansi"`，彻底避免 `RUSTSEC-2025-0055` 与 `regex-automata` / `winapi` 重复版本；WP3 锁入 `Cargo.lock` 时仍须逐项检查是否出现其他新增多版本重复包。
- **本机缺失 `@agentclientprotocol/codex-acp` 与 Unix 环境限制**：Windows 11 本机无法执行 `#[cfg(unix)]` 原生代码路径（Unix `-pgid`、`setsid`、UDS `< 104B`、`poll`、Linux `/proc` 与 macOS `proc_pidinfo`），且若缺失 `@agentclientprotocol/codex-acp` 则 `DAEM-007` 须诚实记 `not-run`，待远端三平台 CI 与适配器就绪后补全。

## Handoff

- **功能分支**：`feat/m1-headless-session-loop`（基线自 `main`）。
- **权威输入**：`AGENTS.md`、`openspec/config.yaml`、`docs/architecture/{overview,modules,platform,protocol,security,operations,decisions}.md`、`docs/dependencies.md`、`openspec/changes/m1-headless-session-loop/{proposal,design,tests,plan,tasks}.md` 及 `specs/`。
- **交接要求**：编码前门禁在 `## Code Review` 标 `passed` 后方允许启动编码；`coder` 完成 `WP1`~`WP4` 并勾选 `1.x`~`4.x` 任务后，提交干净受测集成 `commit SHA`（保持 `5.1 WP5` 为 `- [ ]`），随即将同一 `commit SHA` 交接给不继承开发对话的独立 `tester` 与独立 `reviewer` 并行执行集成交付门禁。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| R1-QA-01 | 独立 R1 Spec/QA（`8dda361b`） | blocker | pre-code | `ServerFrame` 缺少单订阅拒绝响应变体且未将 `crates/contract/` 纳入写范围，无法满足 `SESS-002`/`SESS-004`/`DAEM-002` | pre-code（新增 `ServerFrame::SubscriptionRejected`、增量 `specs/client-protocol/spec.md` 并纳入 `WP2` 写范围） | closed | 原 R1 Spec/QA(`8dda361b`) 复核关闭 |
| R1-QA-02 | 独立 R1 Spec/QA（`8dda361b`） | blocker | pre-code | `auri daemon start` 含草稿推演、Windows Job Object 误杀后台与 `Stdio::null()` 遗漏，`WP1` 写范围遗漏 `process.rs` | pre-code（新增 `auriga-platform::process::spawn_detached_daemon`、补充 `WP1` 写范围与修正 `design.md`/`specs/host-daemon/spec.md`） | closed | 原 R1 Spec/QA(`8dda361b`) 复核关闭 |
| R1-QA-03 | 独立 R1 Spec/QA（`8dda361b`） | blocker | pre-code | `DAEM-006` Release 基准混入 Debug 并行 `PV4`/`PV6` 且缺少跨平台 RSS/CPU 采样路径 | pre-code（独立 `PV7` Release 串行执行 `DAEM-006`，在 `WP1` 增加 `sample_process_metrics`） | closed | 原 R1 Spec/QA(`8dda361b`) 复核关闭 |
| R1-TS-01 | 独立 R1 Tech/Sec（`d701473a`） | blocker | pre-code | `tracing-subscriber 0.3.19` 受 `RUSTSEC-2025-0055` 影响，且 `"env-filter"`/`"ansi"` 触发 `regex-automata` 多版本与 `winapi` 冲突 | pre-code（升至 `>= 0.3.22` 并仅启用 `["std", "fmt"]` + `Targets` 过滤且关闭 ANSI） | closed | 原 R1 Tech/Sec(`d701473a`) 复核关闭 |
| R1-TS-02 | 独立 R1 Tech/Sec（`d701473a`） | major | pre-code | Unix `bind()` 设 `nonblocking` 会破坏同步 `accept()` 并在 macOS 继承 `O_NONBLOCK` 损坏 `read_with_timeout` | pre-code（`bind()` 保持阻塞、`accept_interruptible` 用 `poll` 且受理后显式 `stream.set_nonblocking(false)`） | closed | 原 R1 Tech/Sec(`d701473a`) 复核关闭 |
| R1-TS-03 | 独立 R1 Tech/Sec（`d701473a`） | major | pre-code | `SessionActor` 回放环 `ring_floor_seq - 1` 存在空环 `u64` 下溢与干净重启漏发 `StreamLagged` 缺陷 | pre-code（改用 `replay_ring.front().map_or(current_seq, ...)` 三态裁决并配套 `SubscriptionClosed(Lagged)`） | closed | 原 R1 Tech/Sec(`d701473a`) 复核关闭 |
| R1-QA-04 | 独立 R1 Spec/QA（`8dda361b`） | major | pre-code | `DAEM-005` “控制面测试钩子”措辞存在绕过 `TrustGate`/`LocalAdmin` 边界的歧义 | pre-code（冻结为 `crates/host/tests/` 纯测试自举子进程桩，严禁生产后门） | closed | 原 R1 Spec/QA(`8dda361b`) 复核关闭 |
| R1-QA-05 | 独立 R1 Spec/QA（`8dda361b`） | major | pre-code | `SnapshotWriteSink` 存在 `mark_session_active`/`flush_session_clean` 并发乱序风险与调用时机缺失 | pre-code（在 `design.md` 明确单 FIFO 有界队列序列化及 `SessionActor` 调用时机） | closed | 原 R1 Spec/QA(`8dda361b`) 复核关闭 |
| R1-QA-06 | 独立 R1 Spec/QA（`8dda361b`） | major | pre-code | `SESS-005` 慢写入断言缺真阻塞风险、`auri doctor --json` 与 `HostDoctorSummary` 缺字段对齐及 `DAEM-007` 缺失败守卫 | pre-code（同步修订 `design.md` §3.5 Schema 及 `tests.md` 真阻塞与 `panic!` 守卫） | closed | 原 R1 Spec/QA(`8dda361b`) 复核关闭 |
| R1-TS-04 | 独立 R1 Tech/Sec（`d701473a`） | minor | pre-code | Windows `accept_interruptible` `next_pipe` 补建竞态与哑唤醒触发 `ERROR_NO_DATA` | pre-code（吸收进 `design.md` §1.1 先补实例再查 `stop` 且 `ConnectNamedPipe` 后先判 `stop`） | closed | 原 R1 Tech/Sec(`d701473a`) 复核关闭 |
| R1-TS-05 | 独立 R1 Tech/Sec（`d701473a`） | minor | pre-code | `crates/host/Cargo.toml` 缺失 `serde`/`serde_json` 正式依赖与 `auri doctor --json` 包装定义 | pre-code（补入 `WP3` 写范围及 `design.md` §3.5） | closed | 原 R1 Tech/Sec(`d701473a`) 复核关闭 |
| R1-TS-06 | 独立 R1 Tech/Sec（`d701473a`） | minor | pre-code | `SnapshotWriteSink` 需保证活跃与清理调用顺序（与 `R1-QA-05` 同根收敛） | pre-code（纳入 `design.md` §2.3 & §2.4 单 FIFO 队列序列化） | closed | 原 R1 Tech/Sec(`d701473a`) 复核关闭 |
| R1-QA-M01~03 | 独立 R1 Spec/QA（`8dda361b`） | minor | pre-code | 补充 `RemoteNotifier` `WatchTopic` 断言、本机伪报 `LocalWorkbench` 拦截断言、限流错误分类与 `PLAT-014` 窗口放宽 | pre-code（吸收进 `design.md` §2.5 及 `tests.md`） | closed | 原 R1 Spec/QA(`8dda361b`) 复核关闭 |
| R1-QA-M1 | 独立 R1 Spec/QA（`df3a2e04`） | major | 9483104 | `HostSnapshotWriteAdapter` 满队静默丢弃 `mark_session_active`/`flush_session_clean` 及 `daem_004` 停机后断言掩盖脏标问题 | 91fa91c0（无丢弃 FIFO 队列 `Mutex + Condvar` + 停机前显式 `unload_session`） | closed | 原 R1 Spec/QA(`df3a2e04`) 核销关闭；冷启动 R2(`f5060ee0`) `clean-pass` |
| R1-QA-M2 | 独立 R1 Spec/QA（`df3a2e04`） | major | 9483104 | 停机广播与本机通道 `Goodbye`/最后一个 `CommandResult` 竞争丢帧 | 91fa91c0（`serve_connection` 先非阻塞排空 `cmd_done_rx` + `run_until_shutdown` `15ms` 让渡 + `pump_local_owner_stream` `500ms` 兜底） | closed | 原 R1 Spec/QA(`df3a2e04`) 核销关闭；冷启动 R2(`f5060ee0`) `clean-pass` |
| R1-QA-M3 | 独立 R1 Spec/QA（`df3a2e04`） | major | 9483104 | 本机通道自报伪装 `LocalWorkbench` 与并发写 `control.db`/冷重启空环低游标测试覆盖不足 | 91fa91c0（补齐 `sess_002`~`sess_006`、`DAEM-001` 与 `DAEM-002` 断言） | closed | 原 R1 Spec/QA(`df3a2e04`) 核销关闭；冷启动 R2(`f5060ee0`) `clean-pass` |
| R1-TS-M01 | 独立 R1 Tech/Sec（`70a4bc06`） | major | 9483104 | `HostShutdown` 竞态下 `CommandResult` 与 `Goodbye` 帧乱序或提前断流（与 `R1-QA-M2` 同根收敛） | 91fa91c0（收敛 `ingress/session.rs` 与 `runtime.rs`） | closed | 原 R1 Tech/Sec(`70a4bc06`) 核销关闭；冷启动 R2(`f5060ee0`) `clean-pass` |
| R1-QA-m1 | 独立 R1 Spec/QA（`df3a2e04`） | minor | 9483104 | `auri doctor --help` 缺少 `--harness` 参数帮助说明 | 91fa91c0（补齐 `crates/host/src/bin/auri.rs` 帮助文本） | closed | 原 R1 Spec/QA(`df3a2e04`) 核销关闭；冷启动 R2(`f5060ee0`) `clean-pass` |
| R1-QA-m2 | 独立 R1 Spec/QA（`df3a2e04`） | minor | 9483104 | `DAEM-007` 缺失前置条件守卫与边界用例细节加固 | 91fa91c0（补齐显式 `panic!` 守卫与边界验证） | closed | 原 R1 Spec/QA(`df3a2e04`) 核销关闭；冷启动 R2(`f5060ee0`) `clean-pass` |

## Verification Results

- 受测版本：`91fa91c05c4f2c39123e93b131ba5aa89ed205f1`（分支 `feat/m1-headless-session-loop`）
- 执行者与环境：独立 `openspec-tester`（`c6dbec3f-a10f-4d15-9442-d18a6d439986`），Windows 11 本地实测；详细运行日志位于 `testing/runs/m1-headless-session-loop/`
- 验证命令及退出码：
  - `npm run check:spec`（`0`）：6 specs + 2 archived + 5 durable suites（35 cases, 34/34 scenarios）；`node testing/suites/verify-suite.mjs --change m1-headless-session-loop`（`0`，19 cases）
  - `npm run check:web`（`0`）：`tsc --build` + `tsc --noEmit -p tests/tsconfig.json` + 8/8 测试通过
  - `npm run check`（`0`）：全仓 `rustfmt`、`clippy -D warnings`、`cargo test --workspace --all-targets --locked` 与 `--doc --locked`（含 13 `compile_fail` doctests）全绿
  - `npm run build:rust`（`0`）：前端与 Rust 全工作区构建通过
  - `PV7` Release 串行基准（`cargo build --release -p auriga-host --locked` + `cargo test --release -p auriga-host -- --ignored daem_006_ --test-threads=1 --nocapture`，退出码 `0`）：`PV7_STARTUP_MS=138.48 ms`（≤ 500 ms）、`PV7_IDLE_RSS_MB=9.60 MB`（≤ 50 MB）、`PV7_IDLE_CPU_PCT=0.000 %`（< 1%）、`PV7_CLEAN_STOP_MS=98.48 ms`（≤ 5 s）、`PV7_STREAM_P95_MS=0.12 ms`（≤ 50 ms）、`PV7_KILL_REAP_MS=519.66 ms`（≤ 10 s）
  - `cargo deny --version`（`101`）：本机未安装 `cargo-deny`，`cargo deny check` 记为 `not-run`

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| PROT-001 | openspec-tester (`c6dbec3f`) | 91fa91c0 | passed | `crates/contract` 单元测试与 `npm run check` 全绿 |
| PROT-002 | openspec-tester (`c6dbec3f`) | 91fa91c0 | passed | `crates/contract` `codec` 长度头越界拦截全绿 |
| PROT-008 | openspec-tester (`c6dbec3f`) | 91fa91c0 | passed | `SubscriptionRejected` 编解码、`wire_samples.json` 与 `ts_bindings` / `check:web` 全绿 |
| PLAT-010 | openspec-tester (`c6dbec3f`) | 91fa91c0 | passed (Win11) / not-run (Unix) | Windows 11 深层路径管道收发全绿；`#[cfg(unix)]` `< 104B` 路径待 Linux/macOS CI |
| PLAT-011 | openspec-tester (`c6dbec3f`) | 91fa91c0 | passed (Win11) / not-run (Unix) | Windows 11 拒绝受管子/孙进程与非同用户全绿；`#[cfg(unix)]` 待 Linux/macOS CI |
| PLAT-014 | openspec-tester (`c6dbec3f`) | 91fa91c0 | passed (Win11) / not-run (Unix) | Windows 11 超时读/停机唤醒/`spawn_detached_daemon`/`sample_process_metrics` 全绿；`#[cfg(unix)]` 待 Linux/macOS CI |
| SESS-001 | openspec-tester (`c6dbec3f`) | 91fa91c0 | passed | 控制面四层单向静态检查与 `workspace_dependency_rules` 全绿 |
| SESS-002 | openspec-tester (`c6dbec3f`) | 91fa91c0 | passed | `LocalAdmin`/`RemoteNotifier` 越权拒绝与 `LocalOwner` / 幂等校验全绿 |
| SESS-003 | openspec-tester (`c6dbec3f`) | 91fa91c0 | passed | 5 秒握手超时、非 `Hello`、`ProtocolIncompatible` 与 `ClientKind::Unknown` 拒连全绿 |
| SESS-004 | openspec-tester (`c6dbec3f`) | 91fa91c0 | passed | `256 KiB` 帧上限、16 并发订阅与 16 在途命令限流全绿 |
| SESS-005 | openspec-tester (`c6dbec3f`) | 91fa91c0 | passed | `SessionActor` 非阻塞串行定序、写入阻塞门闩、回放环无缝续传与无下溢 `StreamLagged` / `StreamReset` 全绿 |
| SESS-006 | openspec-tester (`c6dbec3f`) | 91fa91c0 | passed | 慢连接 `StreamLagged` 隔离、`SessionCancel` 与 `HostShutdown` `Goodbye` 全绿 |
| DAEM-001 | openspec-tester (`c6dbec3f`) | 91fa91c0 | passed (Win11) / not-run (Unix) | Windows 11 选主互斥、外部 `control.db` 写拒绝与五步停机进程树归零全绿；`#[cfg(unix)]` 待 CI |
| DAEM-002 | openspec-tester (`c6dbec3f`) | 91fa91c0 | passed (Win11) / not-run (Unix) | `auri daemon/status/stop/doctor` 闭环与伪装 `LocalWorkbench` 拦截全绿；`#[cfg(unix)]` 待 CI |
| DAEM-003 | openspec-tester (`c6dbec3f`) | 91fa91c0 | passed (Win11) | 轮转日志文件、`stderr`、`doctor --json` 与错误输出预设敏感样本零泄漏全绿 |
| DAEM-004 | openspec-tester (`c6dbec3f`) | 91fa91c0 | passed (Win11) | `InProcessProtocolClient` 单会话流式闭环、取消、队列降级清理与正常重启保代续接全绿 |
| DAEM-005 | openspec-tester (`c6dbec3f`) | 91fa91c0 | passed (Win11) / not-run (Unix) | 超 `120B` 路径自举强杀后脏会话换代 `StreamReset` 与冷会话保代全绿；`#[cfg(unix)]` 待 CI |
| DAEM-006 | openspec-tester (`c6dbec3f`) | 91fa91c0 | passed (Win11 Release) | `PV7` 串行实测全部 6 项指标大幅优于 Milestone 1 阈值；详细数据存于 `testing/runs/m1-headless-session-loop/` |
| DAEM-007 | openspec-tester (`c6dbec3f`) | 91fa91c0 | not-run | 本机未配置 `AURIGA_CODEX_ACP_CMD`（`~/.codex/auth.json` 存在）；源码含显式 `panic!` 守卫防假阳性 |

- 合并后在 `main` 提交 `e403976c`，Linux/macOS 的 `PLAT-010`、`PLAT-011`、`PLAT-014`、`DAEM-001`、`DAEM-002`、`DAEM-005` 和 `cargo deny check` 均通过。Windows 真实模型 `DAEM-007` / `ACP-020` 复测通过，确认 ACP v2、严格定序的 `OK`、唯一 `end_turn`、进程树回收与日志脱敏。[主线 CI](https://github.com/lindongfang/Auriga/actions/runs/47046058736)
- 同一提交的 Windows Release `DAEM-006` 以临时探针和带发送端时间戳的 ACP 测试夹具补跑完整采样。5 轮冷启为 `146.77–163.56 ms`，110 条从 ACP 发出到客户端收到的增量延迟 p95 为 `2.99 ms`。空闲 3 秒后采集的 3 次 RSS 均为 `10842112` 字节（约 `10.34 MiB`），5 秒空闲 CPU 为 `0.00%`。5 轮正常停机并重获 `host.lock` 耗时 `87.13–107.65 ms`，3 轮挂起主/孙进程都在 `518.36–524.75 ms` 内完成停机回收，随后由操作系统进程列表确认退出。全部指标通过，原始样本与机器配置见 `testing/runs/m1-m2-main-e403976c/`。
- `DAEM-006` 的完整采样与 `SESS-013`、`DAEM-012` 一同接入 Linux/macOS Release CI。PR 提交 `5e5d806a` 三项均通过。Ubuntu/macOS 最慢冷启分别为 `288.52 ms` / `296.08 ms`，单向流式增量 p95 分别为 `0.802 ms` / `1.138 ms`。`DAEM-007` 的 Linux/macOS 真实模型回合仍为 `not-run`。[补验 CI](https://github.com/lindongfang/Auriga/actions/runs/47051532462)
- 问题关闭依据：R1 Spec/QA（`df3a2e04`）与 Tech/Sec（`70a4bc06`）共 6 项发现已在 `91fa91c0` 全部核销关闭；全新冷启动 `R2`（`f5060ee0`）复审全部产物后给出 `0 findings / clean-pass` 结论。
