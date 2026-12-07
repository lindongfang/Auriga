# Codex App Server 节点级单进程共享守护与双代平滑换血（HA-02）

## Why

当前 `CodexAppServerBackend` 在每个活跃会话启动时各自拉起独立的 `codex app-server` 进程，并额外维护一组按工作区缓存短连接进程的 `CodexReadWarmer` 只读池。这种多进程拓扑在多项目/多 Git Worktree 并发使用时带来重复冷启动延迟、高内存开销与跨平台工作区目录句柄锁死风险。

依托已合入的 `#338`（`HD-01`：`CodexMultiplexClient` 单连接按 `threadId` 多路复用分流器与 `thread/unsubscribe` 协议原语）与 `#340`（`HA-01`：`HarnessDescriptor` 声明式接口与 `NativeLifecycle::SharedServer` 底座），现按 Issue `#342`（Refs `#271`）推进 Wave 2，将 `CodexAppServerBackend` 迁移为节点级唯一共享 `codex app-server` 守护进程架构。

## Success Criteria

- `SC1`（节点级唯一共享守护与零目录锁）：`CodexAppServerBackend` 按需经内部 Singleflight 合并并发首次建连，全节点仅启动唯一 1 个受管 `codex app-server --stdio` 守护进程组（默认参数未显式覆盖时附带 `-c thread_unload_delay_secs=5`），其操作系统 `cwd` 固定绑定宿主机中立空目录，零持有任何业务仓库或 Git Worktree 目录句柄；跨多工作区并发运行会话（含四态审批、多题提问与 `collabAgentToolCall` 子智能体）保持唯一 OS PID 且事件流零串台。
- `SC2`（移除 `CodexReadWarmer` 与一元 RPC 全复用）：物理移除 `CodexReadWarmer` 及其连接池状态，`list_external_sessions`、`preview_external_session`、`delete_native_session`、`fork_thread`、`revert_thread` 与 `model/list` 全部复用共享守护连接执行一元 RPC（未启动时按需懒启动同一共享实例），并保持原有对外配置兼容接口零破坏编译。
- `SC3`（`thread/unsubscribe` 原生解锁与 Worktree 秒删）：`CodexHarnessSessionHandle::shutdown()` 按“注销本地路由 -> 有界超时发送 `thread/unsubscribe { threadId }`（`-32601` 或断连安全忽略）-> 清理会话独占只读临时附件目录”顺序执行，**绝不关闭共享守护进程**；在共享守护继续存活的前提下，Worktree 会话归档（`cleanup_worktree: true`）、硬删除或空闲卸载后，Windows / Unix 均可无句柄冲突秒删目标 Git Worktree 目录。
- `SC4`（双代平滑换血与单回合取消隔离）：`set_native_command` / `custom_program` 变更递增命令世代时将旧代标为 `Draining`（只出不进，在途活跃路由归零后自动销毁进程组），新请求立即拉起新代 PID；单会话 `cancel()` 跨越 `soft_cancel_grace_timeout` 未收敛时将当前代标为 `Draining`、剥离故障路由并上报 `Failed`，仅在无其他健康活跃路由时立即强杀，有并发健康会话时绝不误伤并待健康路由归零后自动强杀回收。
- `SC5`（崩溃自愈与五步停机归零）：共享守护意外崩溃退出时，活跃回合收敛 `Failed`，处于空闲阅读态的会话仅关闭事件流保持静默无感、下次发消息自动在新拉起的共享守护上通过 `thread/resume` 透明恢复；`HeadlessHost::shutdown()` Step 3 确定性关闭全部活跃与 `Draining` 代实例，停机后全部受管子孙进程 100% 归零。
- `SC6`（边界红线与实机验证）：严格遵守写范围红线——零修改 `crates/control-plane`、`crates/contract`、`crates/harness-driver` 与 `clients/*`；全工作区 `cargo test --workspace --locked`、`cargo clippy --workspace --all-targets -- -D warnings`、`npm run check:spec` 全绿，并在本机具备真实 `codex` 环境时完成 L6 探针复核。

## What Changes

- 重构 `crates/host/src/harness_adapter/drivers/codex_app_server_backend.rs`：引入 `SharedCodexDaemon`、`SharedDaemonInstance`、`DaemonOpLease` 与中立空目录管理；物理删除 `CodexReadWarmer` 及相关短连接池代码；将 `start_session`、`resume_session` 与 6 类一元 RPC 全部迁移至 `CodexMultiplexClient` 共享守护；实现 `thread/unsubscribe` 卸载、软取消隔离、`Draining` 双代换血、空闲无感崩溃自愈及停机全代排空。
- 扩展 `crates/host/tests/mock_codex_app_server.rs`：支持单进程多线程并发服务（递增唯一 `threadId` 分配、按请求 `threadId` 回发路由事件、不阻塞主读取循环的异步并发延迟回合）、记录守护进程启动 `cwd`/`args`/`pid`、支持 `thread/unsubscribe`（正常卸载、`-32601` 忽略与超时模式）。
- 更新并扩展 `crates/host/tests/codex_app_server_interop.rs` 与 `crates/host/tests/git_worktree_isolation.rs`：修订 `ACP-035`/`ACP-036` 以对齐共享守护与隔离强杀行为，新增多工作区单 PID 并发（含审批/提问/`collabAgentToolCall`）、Worktree 在守护存活下通过 `thread/unsubscribe` 秒删、双代平滑换血、空闲崩溃透明恢复及真实 `codex` L6 探针；适配 `git_worktree_isolation.rs` 中旧版 2 PID 退出断言为共享守护存活且 Worktree 秒删 + 宿主停机后归零。

## Capabilities

### New Capabilities

- (无)

### Modified Capabilities

- `acp-driver`: 修订 Codex 原生生命周期与软取消宽限期行为，新增节点级单进程共享守护、中立空目录隔离、`thread/unsubscribe` 解锁、双代平滑换血与崩溃自愈规格

## Impact

- 受影响代码模块：`crates/host/src/harness_adapter/drivers/codex_app_server_backend.rs`。
- 受影响测试套件：`crates/host/tests/mock_codex_app_server.rs`、`crates/host/tests/codex_app_server_interop.rs`、`crates/host/tests/git_worktree_isolation.rs`。
- 受影响规格与用例资产：`openspec/specs/acp-driver/spec.md`、`testing/suites/acp-driver/tests.md`。
- 不变边界：`crates/control-plane`、`crates/contract`、`crates/harness-driver`、`crates/platform`、`crates/transcript`、`crates/remote-gateway`、`clients/*`、`crates/host/src/harness_adapter/{mod.rs, spi.rs, descriptor.rs}`、`crates/host/src/runtime.rs` 及 `Cargo.toml`/`Cargo.lock` 均保持零改动。

## Exploration

- 前置依赖确认：`#338`（`HD-01`，PR `#346`）与 `#340`（`HA-01`，PR `#347`）均已合入 `origin/main`（当前基线 `c3a6eb70`）；`auriga-harness-driver` 已导出 `CodexMultiplexClient`、`CodexThreadRouteHandle`、`CodexMultiplexConfig`、`CodexThreadRouteConfig`、`ThreadUnsubscribeParams` 及 `subscribe_active_route_count()`。
- 控制面空闲崩溃自愈确认：经核查 `crates/control-plane/src/domain/session_hub.rs:3124-3140`，当 `active_run_id.is_none()` 时下行 `events` 通道关闭（无 `HarnessStreamEvent::Failed`），`SessionActor` 会静默清空 `harness` 与 `harness_events` 而不发出错误流帧，并在下次收到用户消息时自动调用 `resume_session` 透明恢复。
- 中立空目录基准确认：经核查 `crates/host/src/runtime.rs:1201-1206`，宿主机运行时向 `DriverRuntimeConfig.blobs_dir` 传入 `<data_dir>/blobs`，因此优先通过 `blobs_dir.parent()` 解析 `<data_dir>/runtime/codex-empty-cwd`，并在 `blobs_dir == None` 的纯内存测试中回退至隔离临时目录（随后端 `shutdown`/`Drop` 清理）。
- CLI 参数实测确认：本机实测 `codex-cli 0.172.0` 的 `codex app-server --help` 确认原生支持 `-c, --config <key=value>`，因此默认未显式覆盖 `thread_unload_delay_secs` 时追加 `-c thread_unload_delay_secs=5` 符合真实 CLI 契约。
- 存量测试耦合确认：经核查 `crates/host/tests/git_worktree_isolation.rs:546-567,649-666`，现存用例在 Worktree 归档/硬删除后仍断言包括 `codex` 只读进程在内的全部 PID 退出（原设计针对每会话独立进程 + `CodexReadWarmer`），需在 `HA-02` 同步适配为“唯一共享守护 PID 保持存活、Worktree 目录仍无句柄冲突秒删、最终 `host.shutdown()` 归零”；无其他未消除的阻断性未知。
