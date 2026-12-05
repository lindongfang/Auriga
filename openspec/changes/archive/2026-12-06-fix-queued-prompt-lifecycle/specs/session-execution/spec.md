# Spec Delta

## MODIFIED Requirements

### Requirement: 多连接免顶号共享输入队列、动态状态推送与 Blob 租约旁路接入

多个持有会话写令牌的连接无需抢锁顶号即可向同一会话提交提示词进入根主会话 `SessionActor` 有界共享队列串行执行；订阅 `Watch` 的客户端 MUST 持续收到递增版本号快照；控制面通过 `BlobLeasePort` 在 `SessionActor` 串行边界内验证并转正临时 `Blob`（零直接包依赖展示快照库，非法/过期/越权或队满/唤醒失败时 MUST 拒绝且不转正，断连时清理未转正租约）；队列因取消、失败、派发失败或停机被排空时，未派发提示词 MUST 按 FIFO 顺序以已取消排队终态定序落盘（硬删除除外）。

#### Scenario: 多连接免顶号排队执行、动态 Watch 推送与非法附件拦截

- **WHEN** 两个已授权连接交替向正在运行的同一会话提交提示词并保持或超出队列容量，同时另有客户端订阅 `SessionsSummary` 状态流，且随后提交携带未归属或已释放 `Blob` 的提示词以及断开已暂存临时 `Blob` 的连接时
- **THEN** 合法排队提示词 MUST 按序依次唤醒执行且订阅端持续收到反映运行/排队/审批计数变化的递增修订 `WatchUpdate`；非法或未归属 `Blob` 提交 MUST 被拒绝返回非法请求错误，且连接断开后其未转正临时 `Blob` MUST 被彻底清理

#### Scenario: 排队提示词在取消、前序失败、派发失败与停机时的终态留痕

- **WHEN** 活跃运行中会话的共享输入队列已入队多条携带持久附件的提示词，分别触发 `session_cancel`、前序回合 `Failed`（含下行意外断开）、队首出队派发失败或宿主确定性停机排空队列，随后校验实时流、只读历史分页与硬删除清理时
- **THEN** 所有未派发的排队提示词 MUST 按先进先出顺序作为 `UserPrompt`（`promptStatus = cancelled_queued`、`isComplete = true`）定序写入实时流与 `transcript.db`（且保留完整原始文本与有效 `turnIndex`，不与前序或后续新建轮次序号冲突）；后续触发硬删除时该会话所有快照条目与已转正持久 `Blob` MUST 被彻底清理归零

#### Scenario: `Blob` 认领收口至 `SessionActor` 杜绝队满与唤醒失败孤儿泄漏

- **WHEN** 分别在共享输入队列已满时提交携带有效临时 `Blob` 的 `session_prompt`、在底层驱动 `start_session` / `resume_session` 失败时提交携带有效临时 `Blob` 的空闲会话或外部会话 `external_session_prompt`，随后检查持久附件状态与显式释放或断连清理时
- **THEN** 上述失败请求 MUST 全部被拒绝且目标 `Blob` MUST 保持未转正临时态（零新增持久 `session_blob_refs` 孤儿记录），原有客户端随后仍可显式释放或随连接归零被自动回收清理
