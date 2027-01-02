# V0.1 子 Agent 状态与缓存探测

2027-01-02，Windows x64，基线 `c2e63bd`，L3，结论 **PARTIAL**。探针验证[直聊四态与缓存要求](../requirements/002-direct-session-and-remote-approval.md#验收表)。未修改运行代码，未接入外部模型。

**建议先补齐 Codex 的子线程事件和审批归属，再做页面汇总。** 只改页面会保留两处误判。子任务还在执行时，现有页面可以显示“已完成”。原生子线程等待审批时，Auriga 的待办列表可以为空。Pi 在本次配置下只能确认主回合状态。

本次基线未加载 Pi 子 Agent 插件。[后续复验](pi-subagents-v01.md)已确认插件能报告子任务，节点会在子任务仍运行时显示已完成。

以下为改动前的证据。当前分支的节点探针已更新为[修复后的回归检查](session-activity-v01.md)。原探针保留在提交 `374dd99`。

## 两处可复现的缺口

[节点探针](probes/auriga.mjs)运行现有 Windows 节点、独立 Codex daemon、HTTP 客户端和 WebSocket 订阅。回环模型只控制输出内容和释放时间，线程派生、等待、执行策略与通知由 Codex 处理。

| 操作 | 独立证据 | 节点与客户端观测 |
| --- | --- | --- |
| 主回合先结束 | 模型已收到子请求，暂不返回。确认主线程原生记录有 `task_complete`，子响应仍未结束。 | 快照已为 `completed`。最后一条创建工具结果是 `spawnAgent.completed`，子状态还是 `pendingInit`。 |
| 放行子响应 | 子线程原生记录出现对应回复和 `task_complete`。 | 250 ms 后快照仍为 `completed`，本次按游标采样未见新增事件。 |
| 主回合等待子命令 | 子线程执行 `Get-Location`。在同一 daemon 上按子线程 ID 读两次元数据，校验父线程 ID。两次均有 `waitingOnApproval`。 | 两次读取之间的快照为 `running`，审批数为 0。此前每隔 250 ms 取一次快照，30 次都无审批。主线程工具为 `wait.inProgress`。 |

最后一行确认两端信息不一致。只凭等待标记无法确定审批人，也不能证明节点连接收到过可回复的原始请求。探针用原生 `turn/interrupt` 收尾，未批准命令。

当前 [Codex 监听器](../../crates/plugins/auriga-plugin-codex/src/events.rs#L42) 会忽略其他线程，按当前回合处理终态。[节点存储](../../crates/auriga-node/src/kernel/store/direct.rs#L429) 结束该回合并使其未决请求失效。[页面](../../packages/auriga-ui/src/query/direct.ts#L1) 直接显示回合结果。尚未确认共享 daemon 在原连接上转交子审批的完整路径，不能靠删除线程过滤器解决。

## 原生事件和审批责任

[Codex 探针](probes/codex.mjs)使用独立的 stdio app-server。[Pi 探针](probes/pi.mjs)使用真实 SDK、现有宿主与隔离测试扩展。下表的展示建议尚未接入页面。

| 实验 | 原生事实 | 建议展示 |
| --- | --- | --- |
| Codex 创建和等待 | `collabAgentToolCall` 给出发送方和接收方 ID。创建工具可以先完成，子回合随后才开始。部分试跑在启动时还出现短暂的 `idle`。 | 有已确认的在途任务就保持运行中。工具返回或单条空闲通知不能代表所有子任务结束。 |
| Codex 同一子命令，`untrusted`，审核者为用户 | 子线程先发出 `waitingOnApproval`，再发出带请求 ID 的 `item/commandExecution/requestApproval`。探针拒绝后收到同 ID 的 `serverRequest/resolved`。 | 确认归属、有效期和用户责任后显示待审批。解决后重新汇总。 |
| 同一命令，`on-request`，仍为只读沙箱 | `Get-Location` 执行成功，未收到审批请求。 | 运行中，不生成用户待办。 |
| Codex 子线程提问、主线程提问 | 子线程调用 `request_user_input` 被原生工具拒绝，仅根线程可用。主线程在 Plan 模式收到 `isBlocking=true` 的用户请求，答复后撤销。 | 子线程尝试提问不产生待回复。明确向用户提问才显示待回复。 |
| 子模型请求返回 HTTP 400 | 子回合失败，主线程等待工具报告 `errored`，随后主回合正常完成。 | 子失败本身不触发人工介入。主回合继续时仍为运行中。 |
| Pi 普通工具与确认框 | `read` 返回真实文件内容，无交互请求。扩展确认框产生 `interaction/confirm`。另一个确认框超时后发出同 ID 的 `dismiss`。 | 普通工具运行中。需要用户确认的弹窗为待回复，超时后移除。 |
| Pi 子任务可见性 | 本次只暴露 `read`、`bash`、`edit`、`write`。未观察到独立的子 Agent 身份和终态。 | 标明“仅主回合”。其他扩展能否提供父子关系仍待验证。 |

## 观察方式与缓存证据

优先复用原生事件。若只剩已知子线程 ID，按需补读元数据是候选方案。不要定时询问模型或逐个恢复子会话。

- **Codex 被动观察**。普通直聊和主回合先结束各按关、关、开运行。每次使用独立进程和新线程，工作区、输入与回环响应规则一致。普通直聊每次 1 个模型请求和 1 个会话文件，派生子任务每次 3 个请求和 2 个文件。客户端调用序列均为 `initialize`、`thread/start`、`turn/start`，无额外恢复。
- **Codex 比对限制**。两次关闭观察的原始 `input` 摘要也不同。新会话消息 ID 会变化。移除消息 ID 后，初始请求的消息内容、系统及开发者指令和工具声明相同。主线程后续请求包含动态子 ID 和昵称，完整内容仍不同，只有排除末尾工具结果的前缀相同。不能据此宣称完整历史字节一致。
- **Codex 按需补读**。在子响应挂起和放行后分别执行 `thread/read` 且 `includeTurns=false`，以及限定工作区和派生来源的 `thread/list` 且 `useStateDbOnly=true`。状态依次为 `active`、`idle`。直接读取能核对 `parentThreadId`，列表这次只能从 `source.subAgent.thread_spawn.parent_thread_id` 核对。换新进程读同一历史得到 `notLoaded`，不能当空闲。最终采样在读取前等待 350 ms，查询前后会话文件摘要一致。早期紧跟终态查询时有文件变化，无法排除正常写入，未证明查询绝无副作用。
- **Pi 被动订阅**。依次关闭、开启额外 SDK 订阅。每组执行读取文件、拒绝确认、确认超时、继续对话。各 3 个回环请求，逐次 HTTP 请求体摘要相同。宿主各直接创建 1 次、打开 0 次，每组 1 个会话文件，10 条记录的类型和顺序相同。

两套实验都没有测量物理写入次数或线上模型缓存命中率。没有覆盖用户安装的扩展、多层子任务、断网重连和真实手机。两项新增验收均保留 **PARTIAL**。

## 最小接入建议

1. 先验证共享 daemon 的原生请求送达与回复路径。在驱动中核对工作区、父子关系、回合和请求 ID。只有可归属且需用户决定的请求才进入待办。归属不明时保留原生提示，禁止猜测、代答或跨会话转交。
2. 在节点按会话维护可见任务和未决请求的内存摘要。独立保存主回合结果，禁止仅因主回合结束而清掉仍有效的子请求。保持[原生运行与缓存保护](../architecture/auriga-harness-runtime.md#状态观察与缓存保护)。
3. 页面按待审批、待回复、运行中、空闲的顺序显示一个状态。内部重试、自动处理和主 Agent 等待都不要求用户介入。缺少事件或重启后无法确认时单独显示同步提示。

## 复跑

在 Windows 分支根目录使用 Node.js 22.20.0、Codex CLI 0.180.0 和 Pi 1.12.0。依赖与本地程序要求见[原验收记录](phase-one-v01.md#复跑)。先确保已经安装锁定依赖。最后两条命令需要构建出的节点二进制。

```powershell
$env:CARGO_TARGET_DIR = Join-Path (Get-Location) 'target'
$env:CARGO_BUILD_BUILD_DIR = $env:CARGO_TARGET_DIR
npm run verify
node docs/verification/probes/codex.mjs
node docs/verification/probes/pi.mjs
node docs/verification/probes/auriga.mjs
node docs/verification/probes/auriga.mjs --approval
```

`npm run verify` 返回 0。八项门禁均通过，Rust 52 项、Node.js 41 项测试通过。四条探针命令均退出 0。节点探针退出 0 表示采样完成，判断状态是否正确还要比对输出。独立只读复核对照脚本及日志，未发现阻断项。

首次审批试跑结束时仍有未决请求，测试服务未能按时退出。已中断该测试回合并停止隔离服务和更新器，初次临时目录因清理被拦截而保留。最终脚本先中断测试子回合和主回合，两种模式都能正常清理。此次未重跑整套集成与长连接测试，未验证生产实现的四态显示和缓存行为。
