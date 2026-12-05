# 研发与验收踩坑观察池

本文件是研发与验收复盘的踩坑观察池（错题本），每轮复盘按固定格式追加记录，便于对照修复与后续规则晋升。

## 晋升与维护规则

- 同一类问题在**三次不同事件**中出现后，提炼为正式工程规则晋升至 [hard-rules.md](hard-rules.md)，并同步从本文件删除原条目。
- 晋升完成后，正式规则只保留在 [hard-rules.md](hard-rules.md) 中；后续若再次发生同类问题，直接更新 `hard-rules.md` 对应规则与复发记录，不得重新写回本文件。

记录格式模板：

```markdown
**<简明扼要的防踩坑结论标题>**
- 现象与后果：<触发条件、错误表现及导致的实际影响>
- 修复 commit：`<commit-sha>`；<关键修复路径与机制>
- Done right: <可复用的正向工程不变量与审查判据>
- Seen 1× (YYYY-MM-DD)
```

## 观察记录

- **[Seen 1× (2026-12-02)] Windows 后台分离启动隐式句柄继承卡死调用方输出管道**：`std::process::Command::spawn()` 默认 `bInheritHandles = TRUE`，若父进程正经 `Command::output()` 捕获标准流，直接拉起 `DETACHED_PROCESS` 子进程仍可能继承父匿名管道写端导致调用方无限挂起；`auriga_platform::process::spawn_detached_daemon` 须在 Windows 显式关闭当前标准句柄的 `HANDLE_FLAG_INHERIT` 并固定 `Stdio::null()` 与 `DETACHED_PROCESS | CREATE_NO_WINDOW`。
- **[Seen 1× (2026-12-02)] Windows `cmd.exe`/`npm` 的 `=` 前缀内部环境变量导致环境快照误报或拒启**：经 `npm` / `cmd.exe` 触发子进程时，Windows 环境块含 `=C:`、`=ExitCode` 等以 `=` 开头的键，直接透传至子进程环境或解析逻辑易引发失败；`LoginEnvSnapshot::from_filtered_map` 须统一过滤 `!k.contains('=')`。
- **[Seen 1× (2026-12-03)] 异步 `broadcast` `Lagged` 恢复测试因仅配对新设备未触发失效广播产生假阳性**：`TrustGate::approve_pairing` 仅对既有设备重配对（`had_previous == true`）或 `revoke_device` 发送失效广播，测试中循环配对新 `device_id` 发出 `0` 条广播，导致 64 槽位 `broadcast` 从未溢出且 `sweep_revoked_connections` 未被真实覆盖。修复 commit：`690c9be3`；改为在无 `.await` 同步块内先撤销目标设备再连续 `80` 次重配对同一既有设备，并在 `ConnectionRegistry` 增加 `#[cfg(test)] lagged_sweeps` 计数器显式断言 `>= 1`。Done right: 所有异步背压、溢出或降级兜底路径测试必须直接验证底层计数或行为发生跃迁，严禁仅靠外部最终状态掩盖兜底分支未触发。
- **[Seen 1× (2026-12-03)] ACP `session/load` / `session/resume` 重放通知未并发排空导致有界通道反压死锁**：下游驱动发送 `session/load` 时会同步推入历史事件至默认 256 容量的有界 `update_rx` 通道，若调用方等待 RPC 返回后再消费 `update_rx`，超过 256 条通知将使子进程 stdout 读循环阻塞并连带卡死 RPC 应答。修复 commit：`86332f25`；改为在 `tokio::select!` 中并发消费 `update_rx` 并于 RPC 返回后排空尾帧。Done right: 所有可能产生高频增量通知的阻塞式 RPC 调用，必须在同一 `select!` 循环内持续排空事件接收端并构造超过通道容量的回放压测用例。
- **[Seen 1× (2026-12-04)] `HeadlessHost` 后台登录环境取消标志误与本机监听停机标志共享导致生命周期耦合**：将 `env_cancel_flag` 复用本机通道监听 `stop_flag` 会导致环境预热取消信号与监听器启停耦合，在局部清理或并发停机分支产生过早触发或隔离失效风险。修复 commit：`36070f94`；在 `crates/host/src/runtime.rs` 拆分为独立的 `env_cancel_flag` 并补充单元测试与 `m3_daemon_startup_and_trust` 集成回归。Done right: 不同后台子系统的取消令牌必须独立持有所有权并在统一停机编排阶段显式联动，严禁复用无关通道的停机标志。
- **[Seen 1× (2026-12-04)] `AttachedOwnerPipe` 跨重启使用固定 `desk-1` 请求前缀导致持久化命令幂等键碰撞**：当守护进程跨桌面重启保持存活时，先后两个桌面实例若使用从 `1` 开始的相同 `requestId` 序列，将与 `control.db` 中同一 `(clientId="local:owner", requestId)` 持久化幂等键碰撞并返回旧响应。修复 commit：`36070f94`；在 `crates/host/src/desktop/attached_pipe.rs` 为每个附着客户端实例生成包含原子序号、进程 PID 与纳秒时间戳的唯一 `req_prefix`。Done right: 凡接入跨重启持久化命令幂等层的客户端实例，在跨进程重启复用同逻辑 `clientId` 时必须使用全局唯一请求前缀，并通过真实重启连续性集成测试覆盖。
- **[Seen 1× (2026-12-05)] Hyper HTTP/1.1 `upgrade` 派生的 WS 任务脱离外层连接生命周期导致停机排空漏等**：`hyper::upgrade::on` 返回 `101 Switching Protocols` 后外层 HTTP 服务任务即结束，若升级后在 `handle_ws_upgrade` 中用裸 `tokio::spawn` 拉起 `run_ws_session` 而未注册进 `supervisor_task` 的 `JoinSet`，`shutdown_and_drain` 在外层任务退出后即提前返回，可能截断 `Goodbye(HostShutdown)` 与优雅关闭。修复 commit：`12fa920d`；通过 `supervisor_tx` 仅在 HTTP 路由层向 `supervisor_task` 登记 `ws_handle`（`GatewayConnContext` 不持有 `supervisor_tx` 避免停机通道引用环），并对升级异步施加 `conn_cancel` 取消分支。Done right: 所有跨协议升级派生的长期异步任务必须显式汇入同一停机监督 `JoinSet`，但会话上下文不得反向持有通道发送端；须通过挂起活跃 WS 与握手期 WS 的停机排空单测验证计数归零与 `Goodbye` 送达。
- **[Seen 1× (2026-12-06)] 控制面外层 `session_prompt` / `external_session_prompt` 在入队及唤醒前提前转正 `Blob` 导致孤儿泄漏与语义冲突**：此前 `ControlPlaneApp` 在调用 `SessionHub` 之前提前执行 `BlobLeasePort::claim_for_session`，一旦发生共享队列已满拒收或首次唤醒 `start_session`/`resume_session` 失败，已转正 `is_ephemeral = 0` 的 `Blob` 会成为无时间线引用孤儿，或依赖旧回滚误删原客户端仍可重传的临时租约。修复 commit：`9b2dce63`；通过 `SessionHub::with_blob_lease` 将 `BlobLeasePort` 收口至 `SessionActor` 串行边界，入队先判容量再认领、直发先 `ensure_harness_ready()` 再认领、出队传 `claim_owner = None` 跳过二次认领，并同步对齐 `m2_lifecycle_external_backup` 回滚语义。Done right: 所有持久化资源（`Blob` 转正、脏标落库、时间线写入）的副作用提交必须收口在所有前置准入、队列容量检查与驱动就绪之后，禁止在外层异步桥接前提前提交持久副作用。
