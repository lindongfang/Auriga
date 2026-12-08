## MODIFIED Requirements

### Requirement: Codex 节点级单进程共享守护、中立空目录隔离、双代平滑换血与崩溃自愈

Codex 原生后端 MUST 按需懒启动全节点唯一 1 个常驻 `codex app-server --stdio` 守护进程组（并发首次建连经 `Singleflight` 合并为单次握手，默认附带 `-c thread_unload_delay_secs=5`），其 OS `cwd` 固定绑定宿主机中立空目录以零持有业务目录句柄；配置变更时将旧代标为 `Draining` 并由新代承接；空闲崩溃保持静默并在下次发消息时经 `thread/resume` 透明恢复；支持可配置的全路由空置自动休眠阈值（默认 `1800s`，设为 `0` 或 `None` 时关闭自动休眠）：当活跃代持续满足 `active_route_count() == 0 && in_flight_ops() == 0` 达到阈值且期间无新会话或一元 RPC 租约进入时，MUST 在状态锁内原子复核后零竞态切入 `Draining` 优雅回收进程组并在后续请求时透明重拉起；宿主机停机 Step 3 确定性关闭全部活跃与 `Draining` 代实例。

#### Scenario: 跨多工作区并发单 PID 共享守护、Singleflight 懒启动、中立空目录与默认卸载延迟参数

- **WHEN** 宿主从零进程状态同时对 `>= 3` 个不同工作区或 Git Worktree 并发发起 `start_session`、外部只读查询及多轮提示词（交错触发四态审批、多题结构化提问与 `collabAgentToolCall` 子智能体），并采集受管 `codex app-server` 的 OS PID、启动参数及进程 `cwd` 时
- **THEN** 全部并发首次建连 MUST 被 `Singleflight` 合并为唯一 1 次 `initialize` 握手且底层始终保持严格唯一的 1 个 OS PID；守护进程 `cwd` MUST 为宿主机中立空目录而非任何业务工作区路径，默认参数 MUST 包含 `-c thread_unload_delay_secs=5`（显式配置覆盖时不重复追加）；多工作区全部会话事件、审批、提问与子智能体增量 MUST 零串台各自正常完成

#### Scenario: Worktree 归档与硬删除经 thread/unsubscribe 释放句柄且共享守护保持存活

- **WHEN** 在独立 Git Worktree 上运行原生 Codex 会话后，共享守护进程同时承载其他健康工作区会话或继续保持常驻，分别对该 Worktree 会话执行空闲卸载、`session_archive(cleanup_worktree: true)` 与 `session_delete_hard(cleanup_worktree: true)` 时
- **THEN** 会话停机路径 MUST 先注销本地路由并向共享守护发送有界 `thread/unsubscribe { threadId }`，同时保持共享守护进程继续存活（同 PID 未退出）；目标 Git Worktree 目录 MUST 在 Windows 与 Unix 下均无句柄占用冲突被立即彻底清除且其他工作区会话不受影响

#### Scenario: 配置变更双代平滑换血、空闲崩溃无感恢复与停机归零

- **WHEN** 共享守护处于稳定运行态时依次发生：（1）旧代共享守护上有在途活跃回合期间通过 `set_native_command` 或 `update_harness_config` 切换命令配置引发世代递增，新会话随即创建并完成交互，随后旧代在途回合结束且会话关闭；（2）存在处于空闲阅读态（无在途回合）的活跃 Codex 会话期间，底层共享守护进程意外崩溃退出，随后用户再次向该空闲会话发送新提示词；（3）最后触发 `HeadlessHost::shutdown()` 时
- **THEN** 场景（1）旧代在途回合 MUST 保持不中断并在其全部路由归零后自动销毁旧 PID，新会话 MUST 立即切入新拉起的新代 PID；场景（2）共享守护崩溃时该空闲会话 MUST 不发出错误流帧保持无感静默，并在下次发送提示词时自动拉起新共享守护进程并通过 `thread/resume` 透明恢复完成新回合；场景（3）宿主机停机 Step 3 返回后全部活跃与 `Draining` 代受管子孙进程 MUST 100% 退出归零

#### Scenario: 全路由空置长周期自动休眠回收、活动重置计时、到期竞态零报错与按需透明重拉起

- **WHEN** 配置缩时全空置休眠阈值后对共享 Codex 守护依次执行：（1）并发运行多工作区会话并仅卸载其中部分会话，验证仍在途活跃路由期间越过阈值守护仍保持同 PID 存活；（2）全部会话卸载归零后在空置阈值半程发起一次一元 RPC（如 `external_sessions_list`）验证重置空置计时，随后静默等待超过完整空置阈值；（3）在受管进程休眠退出归零后再次向已登记的历史 Codex 会话发送新提示词；（4）在空置到期临界点多轮并发涌入 `start_session`、`resume_session` 与 `list_external_sessions`；（5）将自动休眠阈值设为 `0` 或 `None` 后全部会话卸载归零并等待超过原短阈值再执行 `HeadlessHost::shutdown()` 时
- **THEN** 场景（1）与（2）有活跃路由或半程一元 RPC 介入期间原共享 PID MUST 保持存活无中断，全部路由与在途 RPC 持续归零满阈值后原共享 PID MUST 自动切入 `Draining` 并在 OS 进程表退出归零（零孤儿残留）；场景（3）后续历史会话消息 MUST 透明拉起全新共享守护 PID 并通过 `thread/resume` 正常完成新回合输出；场景（4）到期临界点并发请求 MUST 100% 成功完成、零请求因实例切出或关闭报错；场景（5）关闭自动休眠时全路由归零后守护进程 MUST 持续常驻直至 `HeadlessHost::shutdown()` 确定性回收归零
