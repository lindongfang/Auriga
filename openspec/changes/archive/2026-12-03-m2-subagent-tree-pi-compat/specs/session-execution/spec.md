## MODIFIED Requirements

### Requirement: 单根会话 `SessionActor` 串行定序、无阻塞落库与回放环续传

每个活跃根主会话与其派生的整棵子 Agent 执行树 MUST 共驻唯一非阻塞串行化的根 `SessionActor` 并共享事件定序器与有界回放环；仅凭可靠非空子会话 ID 建立委派（仅工具调用不伪造），同身份多次委派独立保留且父子按作用域隔离；高频增量仅走内存广播与非阻塞快照写入而不阻塞控制面，多子交错合并时 MUST 保留子归属与委派载荷；重续支持回放环补帧、`StreamReset` 换代、慢流 `StreamLagged` 降级及分页补齐重续。

#### Scenario: 单会话流式执行、回放环无缝续传、取消与慢连接隔离

- **WHEN** 客户端创建会话、订阅时间线、提交提示词触发流式输出并在流式中途断开后携上次已收水位重续，同时另一条慢连接停滞消费直至积压超限，随后发起运行取消时
- **THEN** 重续连接 MUST 从内存回放环无缝收到断连期间错过的全部增量且事件序号严格单调递增；慢连接 MUST 收到 `StreamLagged` 与关闭提示而不阻塞健康连接，且慢连接调用只读快照分页补齐后携新水位重续 MUST 无缝恢复实时接收；取消指令 MUST 中断活跃运行并将终态完整投递至订阅端及展示快照库

#### Scenario: 多子 Agent 交错索引合并保真、多次委派与无身份工具结果不伪造子会话

- **WHEN** 同一主会话派发多个并行子 Agent 交错输出、对同一子身份发起两次不同委派以及执行一条不带可靠子会话 ID 的委派工具调用，且下游在积压窗口触发跨交错帧原位合并时
- **THEN** 合并后的下行增量帧 MUST 保持 `eventSeq` 严格递增、`Replace` 粘滞语义以及各自的 `subagentSessionId` 与委派元数据无丢失；两次委派均在父步骤保留；不带可靠子会话 ID 的工具调用 MUST 仅保留工具记录而不产生虚构子会话

## ADDED Requirements

### Requirement: 零进程拉起的历史只读分页与子 Agent 侧表查询编排

控制面 MUST 通过依赖反转的只读快照端口向持有会话读令牌（`ClientReadToken`）的连接提供主/子会话轮次分页查询与子 Agent 委派侧表查询指令（本地管理范围 `LocalAdmin` 与推送中继 `RemoteNotifier` 一律返回未授权拒绝）；上述只读查询 MUST 采用内存瞬态幂等而不争抢控制面库写锁，且严禁激活或拉起任何底层 Harness 进程；宿主在命中本地有效展示快照时首屏查询响应延迟 SHALL 满足性能质量基线（`≤ 200 ms`）。

#### Scenario: 跨重启零进程拉起命中快照首屏与越权读拦截

- **WHEN** 宿主重启且尚未拉起任何底层 Harness 进程时，分别以持有 `ClientReadToken` 的客户端与仅持 `LocalAdmin` 的连接发起 `SessionHistoryPage` 与 `SessionSubagentsList` 指令查询既有持久化会话时
- **THEN** 授权客户端 MUST 在 `≤ 200 ms`（Release 基线）内准确收到隔离分页的父/子历史条目与子委派列表，且期间底层 Harness 进程启动次数严格为 `0`；`LocalAdmin` 连接的查询请求 MUST 被拒绝并返回未授权错误
