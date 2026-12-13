# Tests

## 共用执行条件与真实边界

在仓库根目录执行，核对每个过滤名均命中实际断言。原始日志仅存 `testing/runs/unify-reverse-request-receipts-517/`，缺入口或环境记 `not-run`。

- ACP-073 至 ACP-075 共用 `cargo test -p auriga-host --locked --lib reverse_receipt`。四路指标准 ACP 审批、提问和 Codex 审批、提问。经生产路由和回调控制裁决、请求取消令牌与驱动提交回执，用通道、显式轮询或屏障确定先后，有界等待防挂死。排空后核对完整事件序列，不能仅凭一次队列为空判断无补偿。
- ACP-076 和 ACP-077 使用真实驱动、宿主及受管模拟子进程，核验进程实收标准流，未连接厂商服务或真实模型。每例隔离临时工作区、数据目录和进程，使用进程内客户端，无固定端口。结束、失败或取消时回收本例进程树并清理临时资源。

## 需求关联

| 当前增量路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| specs/acp-driver/spec.md | 审批和提问的提交回执与取消补偿 | 已提交的响应不产生补偿 | ACP-073、ACP-075、ACP-077 |
| specs/acp-driver/spec.md | 审批和提问的提交回执与取消补偿 | 未提交的响应只撤销对应请求一次 | ACP-073、ACP-075、ACP-076 |
| specs/acp-driver/spec.md | 审批和提问的提交回执与取消补偿 | 子代理即时请求与发布取消竞态 | ACP-074、ACP-077 |
| specs/acp-driver/spec.md | 审批和提问的提交回执与取消补偿 | 停机排空和待决计时恢复 | ACP-074、ACP-075、ACP-076 |

## Cases

### ACP-073 四路裁决与提交结果分别核对

- 用例级别：L3
- 操作步骤：四路分别接收根请求，记录事件类型和 ID。先回复选择、提交答案或显式取消，取出回调返回值后才发送驱动回执。分别发送 `true`、`false` 或丢弃发送端。另在请求投递后触发对端取消、丢弃尚未完成的回调或关闭裁决端，再给出提交结果。补测上层已放弃接收失败回执的情形。
- 预期结果：根请求无子 ID。回调无需等待提交即可按原生协议返回，取消或裁决端关闭时安全取消。驱动回执到达前不得推定成功或失败。`true` 对应成功且无补偿，包括显式取消成功提交。`false` 或断开对应失败，随后仅收到一次原 ID 的 `PermissionCancelled` 或 `ElicitationCancelled`，回调或上层回执接收端已丢弃也不漏发。

### ACP-074 已登记子代理的即时请求与发布竞争

- 用例级别：L3
- 操作步骤：在两种驱动登记子代理但暂不发布，立即发起审批和提问，确认回调已进入等待且无请求事件。分别放行委派、保持未发布至超时、先取消或让取消与发布同时就绪，另测等待中停机或关闭事件接收端。以未登记来源作对照。
- 预期结果：正常发布后每条请求只投递一次，使用该子代理的原 ID，绝不转投根或兄弟。取消和发布同时就绪时取消优先。超时、取消、关闭及未登记来源均无请求或补偿事件，已启动回调有界结束。取消和停机无需等到发布超时。

### ACP-075 有界队列背压和会话停机排空

- 用例级别：L3
- 操作步骤：四路均在已有请求时触发会话停止，核对回执和补偿。共享桥接另用容量为一的队列，填满后分别阻塞首次投递或失败补偿。首次投递前取消。补偿时先不消费队列并读取失败回执，再释放容量。另测满队列停止消费、接收端关闭、驱动回执发送端一直存活但无结果，以及已就绪的成功回执与停机并发。
- 预期结果：投递前取消无孤立事件。补偿受阻时已能读取失败，恢复消费后恰好一条对应取消。停机保留已就绪的成功结果且无补偿，失联回执有界失败，可写时仍补偿一次。停机后不接纳新请求，接收端关闭或满队列无人消费均能排空，未遗留等待回执或队列容量的任务。

### ACP-076 待决计数、静默窗口与会话隔离

- 用例级别：L5
- 操作步骤：运行 `cargo test -p auriga-harness-protocol --locked --test acp_driver_integration --test codex_app_server_mux`、`cargo test -p auriga-host --locked --lib watchdog` 和 `cargo test -p auriga-host --locked --test standard_acp_interop --test codex_app_server_interop --test elicitation_barrier_e2e -- acp_015_ acp_023_ acp_036_ acp_046_ sess_032_ --test-threads=1`。对照并发审批和提问中的单项撤销、剩余裁决、路由注销与宿主停机。
- 预期结果：两种驱动各自的待决计数从 2 降至 1 再归零，撤销只影响对应请求。普通等待期间静默计时暂停，最后一项结束后从完整窗口重新计时，到期只发软提示。单路退出后同守护其他会话仍可工作，宿主停机后受管进程回收。

### ACP-077 双轨原生回复、脱敏与启动和恢复线缆

- 用例级别：L5
- 操作步骤：运行 `cargo test -p auriga-host --locked --test agy_acp_guardrails --test harness_governance_d1_d11_e2e --test standard_acp_interop --test codex_app_server_interop --test elicitation_barrier_e2e -- acp_031_ d1_plugin_routing d2_d3_empty_model acp_resume_and_load issue_426_ acp_045_ d10b_url_mode codex_subagent_diagnostic --test-threads=1`。逐项核对实收启动参数、两轮请求间的原生恢复、子代理交互与未知方法诊断。
- 预期结果：默认 agy 仅 `acp`，Codex 仅 `app-server --stdio`，显式参数原样保留。新建和常规 `session/prompt`、`turn/start` 未改项均省略或为 `null`。`thread/resume`、`session/resume` 及回退 `session/load` 的观测值只刷新展示，下一轮无配置回写、额外设置或历史注入，用户输入不变。审批和提问保留原生选项、动作和答案，Codex 未知规则与超大整数原样回写。子审批和提问在委派后归属原子代理，未知方法仅回原 ID 的 `-32601`，诊断归属保持，展示、日志和审计不泄露敏感哨兵。
