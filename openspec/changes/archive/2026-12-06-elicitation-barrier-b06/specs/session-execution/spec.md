## ADDED Requirements

### Requirement: 控制面结构化提问单次裁决屏障、状态持久化与隐私脱敏

控制面 `SessionActor` 与 `AttentionTracker` MUST 在收到提问请求时广播 `Pending` 卡片并记录待答提醒；`elicitation_respond` MUST 校验 `SessionWriteToken` 与答案合法性（每道子题须有选中项或受控补充文本，非法返回 `InvalidRequest` 且不消费卡片），经单次消费屏障提交后冻结 `Submitted`/`Cancelled` 并消除提醒（抢答后到冲突拒绝，同键遵循 `Persistent` 幂等）；未决期间 MUST 阻止空闲回收，取消、子回合结束、失败或停机 MUST 自动失败关闭并随 `transcript.db` 还原；日志与审计表 MUST 零选项与补充文本泄漏。

#### Scenario: 权鉴校验、答案合法性约束、并发抢答互斥、持久幂等与历史还原

- **WHEN** `LocalAdmin`、`RemoteNotifier`、`LocalOwner` 与 `RemoteClient` 对待决结构化提问发起 `elicitation_respond`（依次覆盖越权访问、缺失必答题或禁用 `allowCustomInput` 提交 `customNote`、两写客户端并发抢答、同 `(clientId, requestId)` 重试与重开历史分页查询）时
- **THEN** `LocalAdmin` 与 `RemoteNotifier` MUST 返回 `Unauthorized`；非法答案提交 MUST 返回 `InvalidRequest` 且保持待决提问未消费；并发抢答 MUST 仅胜出者成功并将卡片冻结为 `Submitted`（含规范化 `submittedAnswer`），落败方 MUST 返回 `InvalidRequest` 且驱动仅收到一次写入；胜出者同键重试 MUST 通过 `Persistent` 幂等窗口直接重放；`session_history_page` MUST 无损还原终态 `ElicitationCardPayload` 且不改变 `transcript.db` Schema 版本

#### Scenario: 全生命周期自动 `Cancelled` 失败关闭、`AttentionTracker` 联动与零文本泄漏

- **WHEN** 会话在存在待决结构化提问期间发生对端取消、用户 `session_cancel`、子回合结束（仅清理所属子会话提问）、回合失败、热删除或宿主停机，同时启用控制面 `tracing` 日志与 `control.db` 审计记录（提问含敏感特征哨兵文本）时
- **THEN** 所有受影响待决提问 MUST 自动进入 `Cancelled` 终态并清除待决槽位及 `AttentionTracker` 提醒（异常失败跃迁须在同一原子锁内清除待决提问并标为失败，不产生虚假 `Silent` 闪烁）；`tracing` 日志输出与 `control.db` 持久化审计表中 MUST 零任何选项文本、题干或 `custom_note` 哨兵出现
