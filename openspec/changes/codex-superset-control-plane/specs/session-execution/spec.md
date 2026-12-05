## ADDED Requirements

### Requirement: 唯一根 `SessionActor` 超集写指令定序与 `AccessScope` 权限隔离

`auriga-control-plane` MUST 扩展 `HarnessPort`、`HarnessSessionHandle`、`HarnessStreamEvent` 与唯一根 `SessionActor`，在维持串行定序、`LocalOwner`/`RemoteClient` 写权限隔离及四层单向依赖的前提下支持：`SessionPrompt(effort)`/`ExternalSessionPrompt(effort)`；活跃期 `SessionSteer`（直发并发连接，持权威 `native_turn_id` 且 `activeTurnNotSteerable` 不破流）；空闲期 `SessionFork`（派生独立逻辑与原生会话）；空闲期 `SessionReview`（纳入现有回合与看门狗监管）。

#### Scenario: 活跃 `steer`、空闲 `fork`/`review` 串行定序及越权/状态校验拒绝

- **WHEN** 在 `SessionActor` 与 `ingress` 集成验证中，分别由 `LocalOwner`/`RemoteClient` 与越权 `RemoteNotifier`/`LocalAdmin` 调用 `session_prompt(effort)`、`session_steer`（覆盖活跃可插话回合、`activeTurnNotSteerable` 拒收、无活跃回合）、`session_fork` 与 `session_review`（覆盖空闲态成功与忙碌/排队态冲突拒绝）时
- **THEN** 越权角色 MUST 被统一返回 `Unauthorized` 拦截且不触达下行驱动；合法 `session_steer` MUST 携正确 `expectedTurnId` 成功注入当前活跃回合且拒收不中断原有流；`session_fork` MUST 创建独立逻辑会话与独立代际，源会话原有时间线与快照 MUST 零污染；`session_review` MUST 纳入常规回合状态机直至正常完成或取消

### Requirement: `SessionRevert` 原生锚点映射、换代历史裁剪与在线订阅同步

控制面 MUST 持续通过下行 `TurnStarted { native_turn_id }` 与展示快照锚点跟踪维护每轮 `(turn_index -> native_turn_id)` 映射；仅当目标会话完全空闲且无排队输入时允许执行 `SessionRevert`：若热会话句柄在线则优先经其直接发起 `thread/revert`，仅无热连接时回落短连调用（下行失败立即中止）；待下行回退成功后排空前序写、调用 `revert_session_turns` 原子裁剪 `< before_turn_index` 并推进代际 `new_gen`，重同步定序器与回放环并广播 `StreamReset(new_gen)`，且响应声明 `filesystemUnchanged: true`；若下行成功但本地回退失败，则拒绝伪造新代际并保留脏标以供恢复换代。

#### Scenario: `SessionRevert` 跨轮次精确回退、在线订阅重同步与工作区磁盘零改写

- **WHEN** 会话完成 3 轮对话后（且在工作区目录保留本地文件修改）提交 `session_revert` 回退到第 1 轮（`beforeTurnIndex = 1`），随后检查在线订阅端收帧、只读历史分页、重启恢复后再续聊第 1 轮，以及模拟忙碌态或缺失原生锚点调用 `session_revert` 时
- **THEN** 成功回退 MUST 先推进生成新 `generation` 并向所有在线订阅端发送 `StreamReset`，只读分页与冷启动恢复 MUST 仅保留轮次 `0` 的条目并从新 `turnIndex = 1` 续接，本地工作区磁盘文件 MUST 保持原样未修改且响应 `filesystemUnchanged` 为 `true`；忙碌态、越权或原生回退失败 MUST 拒绝请求且保持原代际与本地历史完整未改

### Requirement: 控制面结构化 Diff 阈值裁剪与受管只读 Blob 旁路外置

控制面 `SessionActor` 处理来自任意下行驱动的结构化文件变更增量时 MUST 统一执行防膨胀阈值治理（单文件内联补丁预览不超过 `16 KiB`，单帧所有文件预览合计不超过 `64 KiB`）；超出阈值的 Unified Diff 文本 MUST 通过 `BlobLeasePort` 写入绑定该会话的只读受管 Blob（`df-` 保留前缀），在控制流 `FileDiffPayload` 中仅下发截断后预览、`truncated = true` 与 `diffBlobId`，以便前端与远程端复用受鉴权 `auriga-blob://` / `/api/access/v1/blobs/<blob-id>` 按需读取完整 Diff，并在会话硬删除或回合被 `revert` 裁剪后正确清理。

#### Scenario: 超限 Diff 旁路写入只读 `df-` Blob、控制流裁剪与鉴权读取

- **WHEN** 下行驱动向活跃根会话推送小补丁与超过 `16 KiB`（或合计超 `64 KiB`）的大文件 Unified Diff，控制面下发 `StreamDelta` 并落盘快照后，分别经本机 `auriga-blob` 协议与远程配对网关端点携带合法 `diffBlobId` 与 `Range` 请求拉取全文时
- **THEN** 下行控制流帧内的单个与总预览字节数 MUST 严格受控在阈值内并携带非空 `diffBlobId`；桌面与远程受鉴权读取接口 MUST 返回完整原始 UTF-8 Unified Diff（含 `Range 206` 分片支持），且该控制流防膨胀逻辑不依赖具体驱动实现
