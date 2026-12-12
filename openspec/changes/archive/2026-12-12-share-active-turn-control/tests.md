# Tests

## 共用执行条件与真实边界

- 在仓库根目录运行下列命令，核对每个过滤条件实际运行的用例。L3 使用可控时间、显式 `poll` 和预置通道精确控制竞争，测试计时和驱动的生产函数。L5 使用真实 `HeadlessHost`、控制面、受管进程和操作系统标准输入输出管道，`mock_acp_harness` 与 `mock_codex_app_server` 充当可控协议对端。现有外部真实 Harness L6 探针与这些回归分开记录，缺少可执行入口或认证时记 `not-run`。
- 每组使用各自的临时数据、日志和工作区，测试专用登录环境，进程内客户端无需固定端口。记录本次测试进程的 PID 与真实出站帧。成功、失败或取消均释放等待中的夹具、关闭宿主并清理本次受管进程树和临时目录。运行日志仅保存在 `testing/runs/share-active-turn-control/`。

## 需求关联

| 当前增量路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| proposal.md | Success Criteria | SC1 | ATC-001、ATC-005 |
| proposal.md | Success Criteria | SC2 | ATC-002、ATC-003、ATC-005 |
| proposal.md | Success Criteria | SC3 | ATC-003、ATC-004、ATC-005 |
| proposal.md | Success Criteria | SC4 | ATC-001、ATC-003、ATC-004、ATC-005 |

## Cases

### ATC-001 静默软提示、活动清除与待决交互计时

- 用例级别：L3/L5
- 操作步骤：执行 `cargo test -p auriga-host --locked --lib watchdog_`、`cargo test -p auriga-host --locked --lib turn_control_` 及 `cargo test -p auriga-host --locked --test standard_acp_interop acp_022`、`cargo test -p auriga-host --locked --test standard_acp_interop acp_023`、`cargo test -p auriga-host --locked --test elicitation_barrier_e2e acp_046` 和 `cargo test -p auriga-host --locked --test harness_governance_d1_d11_e2e d8_idle_soft_warning`。在共用等待构件上用可控时间轮询截止前、截止时及超期后，记录提示事件序列。让活跃提示因归属确认的活动或新待决项清除，重置后依次挂起审批和提问、仅结束其中之一、再将计数归零。另以有限审批模式在超期前输入活动及增加待决项。真实宿主回归中重订阅会话摘要、读取记录及从游标重放，并复查运行中的进程。
- 预期结果：窗口到点只发送一次提示，该窗口继续超期无重复提示，所属根或已登记子会话的进展清除提示并重设窗口，外部会话噪声无效。任一审批或提问未完成时，无限审批模式暂停静默计时。末项结束后须等新的一整个窗口。有限审批超时保持原错误和截止，活动和待决数增加均不延长。在线摘要可读到提示及清除，持久记录、游标重放和重启后摘要均无旧提示，提示期间回合和进程仍存续。

### ATC-002 软取消宽限与受管进程隔离

- 用例级别：L3/L5
- 操作步骤：使用 `cargo test -p auriga-host --locked --lib turn_control_`，以可控时间轮询实际共用宽限计时，比较首次取消后截止前和截止时的就绪状态。覆盖取消序号在进入等待前已经变化、等待中首次变化、关闭前有未读变化、关闭且无未读变化及宽限内重复取消的路径。执行 `cargo test -p auriga-host --locked --test standard_acp_interop acp_028` 与 `cargo test -p auriga-host --locked --test codex_app_server_interop acp_036`。让独占 ACP 桩的活动回合忽略取消并持有孙进程。再使同一 Codex 守护上的 A 忽略中断、B 持续输出，A 超期后在 B 上检查后续输出与终态并运行新会话，比较守护 PID。
- 预期结果：首次观察到有效序号变化后固定宽限截止，后续取消不延后；已关闭的监听先交付未读的变化，耗尽后等待正常挂起。宽限前取消命令已返回，进程继续存活。独占 ACP 超期沿用原错误、回收独占进程树且可开下一轮。Codex 只注销 A 的本地线程路由，超期后 A 的迟到通知不能产生第二个终态或串入 B，B 的完整增量与唯一终态可见，复用会话的守护 PID 一致。宿主停机后仍回收本次创建的进程树。

### ATC-003 驱动分支竞争、提交次数与回合终态

- 用例级别：L3/L5
- 操作步骤：执行 `cargo test -p auriga-host --locked --lib turn_control_`。直接调用 ACP 活跃等待、ACP 排空和 Codex 活跃等待在生产路径使用的私有分支选择函数，用已就绪的控制 future 代表宽限到期。首次轮询前同时准备实际协议类型的 ACP v1 `Finished` 响应、ACP v2 根会话终态更新、ACP 排空的 `idle` 更新或 Codex 根线程 `turn/completed` 通知，逐组观察选中分支。再让 Codex 停止信号与线程通知同时就绪，分别观察 ACP 更新和 Codex 通知通道关闭时选择的分支。实际共用计时的截止精度由 ATC-002 单独验证。跨进程执行 `cargo test -p auriga-host --locked --test standard_acp_interop acp_int_02_`、`cargo test -p auriga-host --locked --test standard_acp_interop acp_013_014`、`cargo test -p auriga-host --locked --test standard_acp_interop acp_015_cancels_before_and_after_ack` 与 `cargo test -p auriga-host --locked --test codex_app_server_interop acp_036`，核对提交与取消帧、插入回执两侧的活动定序及归属、终态与后续回合。
  执行 `cargo test -p auriga-host --locked --test codex_app_server_interop turn_control_codex_cancel_while_turn_start_response_is_held`。模拟对端收到第一轮 `turn/start` 后暂扣响应，用户取消后释放响应，再在同一线程发起下一轮。
- 预期结果：ACP v1 竞争组选中宽限分支。ACP v2 终态更新和排空的 `idle` 更新竞争组选中更新分支。Codex 竞争组中，线程通知先于宽限，显式停止先于已入队的线程通知。通道关闭仍交由对应驱动分支处理，保留各自错误、已就绪响应收口或正常结束语义。端到端观察到未提交的已取消请求可被放弃，已提交请求只下发一次且取消关联正确回合，每个回合最多有一个终态，已排队的流式更新顺序保持原样，旧前台活动或孤立回执不结束下一回合。
  Codex 暂扣响应场景中，第一轮只提交一次 `turn/start`。收到原生回合 ID 后恰好补发一次指向该回合的 `turn/interrupt`。下一轮使用同一线程，两轮各产生一个终态。

### ATC-004 子代理登记发布与后续活动的屏障

- 用例级别：L3/L5
- 操作步骤：执行 `cargo test -p auriga-host --locked --lib turn_control_` 与 `cargo test -p auriga-host --locked --lib reverse_receipt_stop_releases_blocked_delegation_and_failure`。测试两轨实际发布入口，覆盖入队成功、接收端关闭、成功时还无订阅者及后续订阅的情况。Codex 额外以有界队列制造满队列停止，再令队列可写和停止同轮就绪。跨进程执行 `cargo test -p auriga-host --locked --test standard_acp_interop acp_011`、`cargo test -p auriga-host --locked --test standard_acp_interop acp_int_03_routes_delegated_permission`、`cargo test -p auriga-host --locked --test elicitation_barrier_e2e codex_subagent_diagnostic_matches_delegation_approval_and_question`，以及 ATC-002 的 Codex 回归。对照标准 ACP 恢复重放和实时流中的登记、子代理活动与终态。
- 预期结果：只有入队成功才打开发布屏障，晚订阅可观察已发布状态。Codex 可写时委派先入队，队列满且停止时及时退出且屏障保持未发布。两轨均先交付委派登记，再交付同一子代理的合法后续流式事件、审批或提问。未归属的更新不能越过屏障。恢复重放、后续实时活动和终态沿用既有顺序。

### ATC-005 共用构件实际调用与协议线缆保持

- 用例级别：L1/L5
- 操作步骤：审阅 `kernel/` 与 ACP、Codex 的 `session.rs`，追踪创建、活动、待决变化、宽限和委派的实际调用点。运行 `cargo test -p auriga-host --locked --test workspace_dependency_rules --test harness_governance_rules`。执行 `cargo test -p auriga-host --locked --test harness_governance_d1_d11_e2e d1_plugin_routing_declarative_acp` 与同目标的 `d2_d3_empty_model_catalog`；执行 `cargo test -p auriga-host --locked --test standard_acp_interop acp_resume_and_load_refresh_observed_without_loopback_override` 和 `cargo test -p auriga-host --locked --test codex_app_server_interop issue_426_codex_resume_observation`，核对协议桩实际收到的启动参数数组和出站 JSON。
- 预期结果：两条驱动及 ACP 排空路径确实复用内核等待构件，两个委派路径均使用共用发布屏障。分支优先级、消息归属、关闭结果、超期回收与路由注销由对应驱动保留。ACP 启动只含声明入口和用户参数，含空格的参数按单个元素传递。Codex 启动恰为 `["app-server", "--stdio"]`。常规 `session/new`、`session/prompt`、`thread/start`、`turn/start` 的未改配置省略或为 `null`，没有额外配置下行。ACP 的 `session/resume` 和 `session/load` 以及 Codex 的 `thread/resume` 更新观测状态后，接续提示或回合仍零覆写、无重复提交，驱动不增加可能干扰原生流程或模型缓存的调用。
