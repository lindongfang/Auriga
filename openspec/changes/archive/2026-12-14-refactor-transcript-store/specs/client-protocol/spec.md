# Spec Delta

## ADDED Requirements

### Requirement: 一致轮内续读和授权详情

历史请求 MUST 支持不透明续读位置，响应分别提供代际、持久化水位、缺口、边界和下一位置。每页限制轮次、条目、编码字节与解压内存，详情独立限制返回量和解压内存。新增 history_detail 后请求和响应各 48 种闭合变体，取代此前阶段计数，Rust、JSON Schema 和 TypeScript MUST 同步，旧样本缺失恢复证据不得推断完整。

#### Scenario: 双方向分片与并发修改
- **WHEN** 主倒序或子正序补齐超大单轮，期间有追加或原位替换
- **THEN** 固定边界按稳定条目切页，页内正序，无重无漏，后续变化通过增量衔接，边界无法维持则明确要求重读。
- **THEN** session_history_page 首次恢复 SHALL 带 recoveryAfterSeq、targetSeq、expandedScopes，子域首读携 recoveryId。续页 continuation 与 cursorTurn 互斥。响应 SHALL 返回 generation、persistedWatermarkSeq、hasWriteGap、boundarySeq、recoveryId、各域 requiredFromTurn 与 requiredThroughTurn（空域均为 null）、firstTurnComplete、lastTurnComplete 和可选 nextContinuation。未完轮不得只返回 nextCursorTurn。

#### Scenario: 位置失效与详情限制
- **WHEN** 跨节点、根、作用域、代际、方向或边界使用位置，权限失效或最小条目加引用超限
- **THEN** 逐次重验，未授权统一 unauthorized，位置错配和最小条目超限分别为 invalid_request 下的 history_position_invalid 和 history_limit，快照丢失或修订变化为 internal_unavailable 下的 history_restart_required，禁止静默回首页或空页循环。合法详情按段返回完整度和下一位置

- **THEN** history_detail MUST 按 sessionId、generation、可选 subagentSessionId、itemKey、field、revision、offset 读取消息、公开推理、工具输入输出或差异文本，返回 dataBase64、status 和可选 nextOffset，按原字节推进。禁止指定路径、Blob 标识、附件或媒体，完整补丁 diffBlobId 和附件继续经授权旁路读取。每段、同键重试和并发等待者均须重验权限、有效引用及边界。

#### Scenario: 下行增量超出整帧预算后的单订阅恢复

- **WHEN** 合法输入已经受理，实时投递或回放的增量加上订阅标识与协议封装后，编码长度超过 256 KiB 硬上限
- **THEN** 宿主 MUST 保持帧上限，禁止发送超限帧或静默截断正文。仅对受影响订阅通知 StreamLagged 并以 lagged 关闭该订阅，保留连接与其他订阅。待发缓冲预算不能替代整帧限制
- **THEN** 客户端 MUST 保留已应用位置。历史暂未提交时宿主在首个恢复请求中有界异步等待，不阻塞其他订阅，超时返回 internal_unavailable 下的 history_wait_timeout。客户端待同代目标历史可用并实际补齐后再续订。原文可完整读取，后续实时增量无重无漏，不得重新提交输入或重复驱动执行。超时或写入缺口须明示未恢复，换代或断开时不得应用迟到旧页
