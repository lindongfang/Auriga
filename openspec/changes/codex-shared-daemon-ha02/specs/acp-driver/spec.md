## MODIFIED Requirements

### Requirement: Codex 原生线程生命周期、无重放同步预览与降级删除

原生 Codex 驱动暴露给控制面的原生会话标识 MUST 幂等冠以保留前缀 `codex-thread:`，发往下行前剥离还原 `threadId`；`start_session` 与 `resume_session` 分别映射 `thread/start` 与 `thread/resume` 并在读线程收到 `thread.id` 当场原子绑定根路由；外部列举与预览 MUST 分别对接 `thread/list` 与一元 `thread/read(includeTurns: true)`（严禁流式重放），且外部列举、预览、删除、派生（`fork_thread`）、回退（`revert_thread`）与模型列举（`model/list`）均 MUST 直接复用节点级唯一常驻共享守护连接执行一元 RPC（未启动时按需懒启动同一共享实例，零独立 `CodexReadWarmer` 只读连接池）；会话卸载、归档或硬删除触发停机时，MUST 先注销本地路由句柄、向共享守护发送有界超时的 `thread/unsubscribe { threadId }`（对端返回 `-32601` 或已断连时安全忽略）并清理会话独占临时附件目录，绝不关闭共享守护进程；删除 MUST 优先调用 `thread/delete`，仅当返回 `-32601` 时降级调用 `thread/archive`。

#### Scenario: 原生会话创建/恢复、无重放预览与 delete 优先降级 archive

- **WHEN** 宿主针对 `"codex"` 原生轨道依次执行外部会话分页列举、`thread/read(includeTurns: true)` 同步预览、新建与恢复线程（均以 `codex-thread:` 前缀返回与传入，且 `thread/start` 响应同批紧跟反向审批）、会话句柄卸载（`shutdown()`），以及在“支持 `thread/delete`”、“仅支持 `thread/archive`（`thread/delete` 返回 `-32601`）”、“两者均返回 `-32601`”和“返回非 `-32601` 错误”四种服务端下调用 `delete_native_session` 时
- **THEN** 分页列举、同步预览、删除与新建/恢复线程 MUST 复用节点级共享守护连接，零流式事件重放且仅完成单次共享 `initialize` 握手；`OnResponseSync` MUST 在读线程原子绑定根路由；会话句柄停机时 MUST 先注销本地路由再发送有界超时 `thread/unsubscribe` 且保持共享守护进程持续存活；删除操作 MUST 优先调 `thread/delete`，仅在 `-32601` 时降级 `thread/archive`，均不支持返回 `CapabilityUnsupported`，非 `-32601` 错误直接向上传播

### Requirement: Codex 原生回合、无损中断保活、四态审批与子智能体委派树

原生 Codex 回合通过 `turn/start` 提交并受三元组 `TurnIdleWatchdog` 保护（仅归属根或已发布子 `threadId` 事件重置看门狗，未绑定噪声忽略）；本地 `cancel()` MUST 非阻塞投递 `turn/interrupt` 并立即返回，宽限期内收敛 `interrupted` 则保持进程组与路由复用；若单会话跨越 `soft_cancel_grace_timeout` 仍未收敛，宿主 MUST 将该代共享守护标记为 `Draining`、剥离该故障会话路由并上报 `Failed`，仅当该代实例上已无其他健康活跃路由时立即强杀回收受管进程组，若仍有并发健康活跃会话则绝不误伤并待健康路由归零后立即强杀回收；`commandExecution`/`fileChange` 反向审批映射为四态决策，履行发布栅栏与 `response_committed` 两阶段提交并响应 `serverRequest/resolved` 撤回；解析 `collabAgentToolCall` 投影子智能体树，子终态不结束根回合。

#### Scenario: turn/interrupt 保活复用、宽限期强杀、四态审批与子智能体多路路由

- **WHEN** 原生 Codex 会话在运行期间分别经历：（1）执行中途触发 `cancel()` 并在宽限期内收敛为 `interrupted`，随后同一会话提交第二轮提示词；（2）单会话挂起并忽略 `turn/interrupt` 直至跨越 `soft_cancel_grace_timeout`（分别在“无其他活跃会话”与“同共享守护上存在另 1 个并发健康活跃会话”两种情形下）；（3）根线程与 `collabAgentToolCall` 派生的子线程并发推送增量与 `commandExecution`/`fileChange` 审批（含 `accept`/`acceptForSession`/`decline`/`cancel` 决策、对端 `serverRequest/resolved` 撤销、未绑定 `threadId` 越权审批与未实现 `ServerRequest`）；（4）审批期间触发 `approval_timeout: None` 挂起与 `Some(duration)` 有限超时时
- **THEN** 场景（1）`cancel()` MUST 立即返回且第二轮继续复用同一存活共享守护进程组（同 PID）完成输出；场景（2）无其他活跃会话时 MUST 立即强杀回收进程组并以 `Failed` 收口，存在并发健康会话时 MUST 仅剥离故障路由上报 `Failed` 并将该代标记为 `Draining`，绝不中断健康会话的在途回合且在健康会话归零后立即强杀旧代进程组；场景（3）仅根与已发布子线程审批进入控制面并经 `response_committed` 回送精确决策（未绑定来源直回 `cancel`、未知反向请求回 `-32601`），子线程终态仅幂等发出 `SubagentTurnFinished` 而不结束根回合；场景（4）看门狗行为与三元组配置严格一致

## ADDED Requirements

### Requirement: Codex 节点级单进程共享守护、中立空目录隔离、双代平滑换血与崩溃自愈

Codex 原生后端 MUST 按需懒启动全节点唯一 1 个常驻 `codex app-server --stdio` 守护进程组（并发首次建连经 `Singleflight` 合并为单次握手，默认附带 `-c thread_unload_delay_secs=5`），其 OS `cwd` 固定绑定宿主机中立空目录以零持有业务目录句柄；配置变更时将旧代标为 `Draining` 并由新代承接；空闲崩溃保持静默并在下次发消息时经 `thread/resume` 透明恢复；宿主机停机 Step 3 确定性关闭全部活跃与 `Draining` 代实例。

#### Scenario: 跨多工作区并发单 PID 共享守护、Singleflight 懒启动、中立空目录与默认卸载延迟参数

- **WHEN** 宿主从零进程状态同时对 `>= 3` 个不同工作区或 Git Worktree 并发发起 `start_session`、外部只读查询及多轮提示词（交错触发四态审批、多题结构化提问与 `collabAgentToolCall` 子智能体），并采集受管 `codex app-server` 的 OS PID、启动参数及进程 `cwd` 时
- **THEN** 全部并发首次建连 MUST 被 `Singleflight` 合并为唯一 1 次 `initialize` 握手且底层始终保持严格唯一的 1 个 OS PID；守护进程 `cwd` MUST 为宿主机中立空目录而非任何业务工作区路径，默认参数 MUST 包含 `-c thread_unload_delay_secs=5`（显式配置覆盖时不重复追加）；多工作区全部会话事件、审批、提问与子智能体增量 MUST 零串台各自正常完成

#### Scenario: Worktree 归档与硬删除经 thread/unsubscribe 释放句柄且共享守护保持存活

- **WHEN** 在独立 Git Worktree 上运行原生 Codex 会话后，共享守护进程同时承载其他健康工作区会话或继续保持常驻，分别对该 Worktree 会话执行空闲卸载、`session_archive(cleanup_worktree: true)` 与 `session_delete_hard(cleanup_worktree: true)` 时
- **THEN** 会话停机路径 MUST 先注销本地路由并向共享守护发送有界 `thread/unsubscribe { threadId }`，同时保持共享守护进程继续存活（同 PID 未退出）；目标 Git Worktree 目录 MUST 在 Windows 与 Unix 下均无句柄占用冲突被立即彻底清除且其他工作区会话不受影响

#### Scenario: 配置变更双代平滑换血、空闲崩溃无感恢复与停机归零

- **WHEN** 共享守护处于稳定运行态时依次发生：（1）旧代共享守护上有在途活跃回合期间通过 `set_native_command` 或 `update_harness_config` 切换命令配置引发世代递增，新会话随即创建并完成交互，随后旧代在途回合结束且会话关闭；（2）存在处于空闲阅读态（无在途回合）的活跃 Codex 会话期间，底层共享守护进程意外崩溃退出，随后用户再次向该空闲会话发送新提示词；（3）最后触发 `HeadlessHost::shutdown()` 时
- **THEN** 场景（1）旧代在途回合 MUST 保持不中断并在其全部路由归零后自动销毁旧 PID，新会话 MUST 立即切入新拉起的新代 PID；场景（2）共享守护崩溃时该空闲会话 MUST 不发出错误流帧保持无感静默，并在下次发送提示词时自动拉起新共享守护进程并通过 `thread/resume` 透明恢复完成新回合；场景（3）宿主机停机 Step 3 返回后全部活跃与 `Draining` 代受管子孙进程 MUST 100% 退出归零
