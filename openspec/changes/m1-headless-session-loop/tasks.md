# Tasks

## 1. 平台本机通道、分离启动与资源采样（WP1）

- [x] 1.1 WP1 在 `crates/platform/src/ipc.rs` 实现 `LocalOwnerStream::read_with_timeout`（Windows `PeekNamedPipe` 非阻塞探测与轮询、Unix `UnixStream` 读超时）及 `LocalOwnerListener::accept_interruptible` / `wake_for_shutdown`（Unix `libc::poll` 且显式 `stream.set_nonblocking(false)` 防 macOS `O_NONBLOCK` 继承；Windows 先补建实例再判 `stop` 并处理 `ERROR_NO_DATA`）；完成判据：保持 `auriga-platform` 零 `tokio` 依赖，支持超时返回 `Ok(None)`、EOF 识别与 `< 500 ms` 停机退出
- [x] 1.2 WP1 在 `Cargo.toml`、`Cargo.lock`（为 `windows-sys` 追加 `Win32_System_ProcessStatus`）、`crates/platform/src/process.rs` 与 `lib.rs` 实现纯分离守护启动 `spawn_detached_daemon`（不进 `ManagedProcessRegistry`、不绑 `KILL_ON_JOB_CLOSE`、`Stdio::null()`）与跨平台 `sample_process_metrics`（RSS 与 CPU 时间），补充集成单测并同步 `docs/architecture/platform.md`；完成判据：`cargo test -p auriga-platform --locked` 全绿通过（对应 `PLAT-010`、`PLAT-011`、`PLAT-014`）

## 2. 单订阅拒绝契约与控制面四层编排（WP2）

- [x] 2.1 WP2 在 `crates/contract/src/lib.rs` 为 `ServerFrame` 新增 `SubscriptionRejected { subscription_id, category, message }`，更新 `crates/contract/tests/fixtures/v1/wire_samples.json` 并重新生成 `clients/packages/contract-client/src/generated/contract.ts`；完成判据：`cargo test -p auriga-contract --locked`（含无更新变量漂移检查）与 `npm run check:web` 全部通过（对应 `PROT-008`）
- [x] 2.2 WP2 在 `Cargo.toml`、`Cargo.lock` 与 `crates/control-plane/Cargo.toml` 引入 `tokio` / `tokio-util`，新建 `crates/control-plane/src/app/` 用例编排层并升级 `crates/control-plane/src/tests.rs` 四层单向目录静态门禁（`ingress → app → domain → ports`）；完成判据：`control_plane_internal_directories_enforce_one_way_layering` 与 `workspace_dependency_rules` 通过（对应 `SESS-001`）
- [x] 2.3 WP2 扩展 `ports::control_store::ControlStore`（`bind_native_session_id` 及 `InMemoryControlStore` 实现）、`ports::snapshot::SnapshotWriteSink` 与 `ports::harness`（异步 `HarnessPort`、`HarnessSessionHandle`、`HarnessStreamEvent`）；完成判据：控制面零 SQLite/进程 I/O 耦合且类型边界通过编译与文档测试
- [x] 2.4 WP2 在 `domain::session_hub` 与 `app` 落地单根会话 `SessionActor`（顺序无重入控制执行、`spawn_blocking` 异步桥接 `ControlStore`、独占定序器、FIFO 有序 `SnapshotWriteSink` 调用与非下溢有界内存回放环优先续传）及严格能力令牌鉴权；在 `crates/control-plane/src/ingress/` 落地 `ConnectionRegistry` 与 `serve_connection`（5s 握手超时、`16` 订阅/在途限流、单订阅拒绝 `SubscriptionRejected`、`IndexedStreamCoalescer`、慢流 `StreamLagged`+`SubscriptionClosed(Lagged)` 与停机 `Goodbye`）；完成判据：`cargo test -p auriga-control-plane --locked` 与 `--doc` 全部通过（对应 `SESS-002`~`SESS-006`）

## 3. 无头宿主运行时、脱敏日志与 `auri` CLI（WP3）

- [x] 3.1 WP3 在 `Cargo.toml`、`Cargo.lock`、`crates/host/Cargo.toml` 登记 `tracing`、`tracing-subscriber >= 0.3.22`（仅 `["std", "fmt"]`，禁 `"env-filter"`/`"ansi"`）、`serde`、`serde_json` 与 `tokio` 特性并同步 `docs/dependencies.md`（核对无跨版本重复包与漏洞），落地 `crates/host/src/logging.rs`（纯 `std::fs` 轮转 `MakeWriter` + `Targets` 过滤 + `stderr` 双写 + `Redacted<T>`）；完成判据：轮转日志单测与脱敏样本零出现断言通过（对应 `DAEM-003`）
- [x] 3.2 WP3 落地 `crates/host/src/harness_adapter.rs`（`HostHarnessAdapter` 桥接 `auriga-harness-driver`、注入 `LoginEnvSnapshot` 与支持可配置标准 ACP 命令）、更新 `crates/host/src/control_store.rs`（实现 `bind_native_session_id`）及 `crates/host/src/snapshot_adapter.rs`（实现单一 FIFO 有界队列保序的 `SnapshotWriteSink`）；完成判据：适配器单测与 `workspace_dependency_rules` 门禁通过
- [x] 3.3 WP3 落地 `crates/host/src/runtime.rs`（`HeadlessHost` 结构化任务树、`host.lock` 选主、本机通道受理桥接与确定性五步停机）并实装 `crates/host/src/bin/auri.rs`（`daemon start [--foreground]` 经 `spawn_detached_daemon` + `try_wait` + 通道就绪探测、`daemon status`/`status`、`daemon stop`/`stop`、`doctor [--json]` 按冻结 Schema 汇总，物理不含会话交互命令）；完成判据：`cargo test -p auriga-host --lib --bins --locked` 通过（对应 `DAEM-001`、`DAEM-002`）

## 4. 进程内闭环、崩溃恢复、Release 基线与全仓门禁（WP4）

- [x] 4.1 WP4 在 `crates/host/tests/` 建立仅测试编译的 `InProcessProtocolClient`（不新增工作区成员、完整经过 `auriga-contract::codec`）、纯测试自举强杀进程桩与确定性跨进程模拟 ACP 桩（支持流式输出、挂起取消与 `hang_with_grandchild` 强杀回收）；完成判据：`DAEM-001`~`DAEM-004` 集成测试全通过
- [x] 4.2 WP4 落地强杀重启脏会话换代/干净冷会话保代与超 `120` 字节深层路径闭环测试（`DAEM-005`）、独立 `#[ignore]` Release 串行性能与资源基线基准用例（`DAEM-006`）及带缺失 `panic!` 守卫的真实 Codex ACP 探针（`DAEM-007`）；完成判据：`npm run check`、`npm run build:rust` 与 `PV7` Release 基线全绿通过

## 5. 集成验收与独立交付检视（WP5）

- [ ] 5.1 WP5 锁定本地功能分支干净集成 `commit SHA`（保持本任务在受测集成提交时为 `- [ ]`），交独立 `tester` 与独立 `reviewer` 并行验收与双视角靶向收敛检视；完成判据：全部必需用例通过、L6/Unix/本机缺失工具如实记 `not-run`、阻断问题闭环且摘要回填 `plan.md`

## Workflow follow-up

- 按 `openspec/config.yaml` 归档原子四步在同一本地提交内完成收尾（本节保持普通列表，严禁使用 `- [ ]` 或 `- [x]`）：① 同步增量规范至 `openspec/specs/{client-protocol,host-platform,session-execution,host-daemon}/spec.md` → ② 移动变更目录至 `openspec/changes/archive/YYYY-MM-DD-m1-headless-session-loop/` 并修正相对链接层级与 `README.md`/`docs/roadmap.md` 引用 → ③ 合并新增/修订用例至主归属 `testing/suites/{client-protocol,host-platform,session-execution,host-daemon}/tests.md` 并更新四列 `## 需求关联` 表 → ④ 运行 `npm run check:spec` 与适用检查确保全绿。
