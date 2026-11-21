# 子 Agent 身份与父步骤展开技术设计

## Context

`deliver-history-navigation` 已在 `v2`（基线提交 `cbd8bd36`）落地父级历史分页（`history.page`）、结构化视图（`ItemProjection` / `createStructuredTimeline`）、本地展示快照库（`transcript-cache.sqlite3`）、会话控制权协调（`SessionControlCoordinator`）与主从树关系表（`node_session_parents`）。本设计在此基础上交付多级 Agent 会话树（`deliver-agent-session-tree`），覆盖 ACP v2 协议协商与载荷保留、重复委派与生命周期更新区分、逐层直属父子校验证明、根重放窗口子帧缓冲与树对账裁剪、实时交替子流观测、整条根树控制与审批继承、以及 Web 父步骤卡片内原位正序分页。

实际检查基线 `app/src/adapters/acp/strategy.rs`（`#L233-L269`）与工作区 `@agentclientprotocol/codex-acp`（`2.5.0`，`dist/index.js`）表明：

1. ACP `Version::V1` 通过 `session/load` 重放；而 ACP `Version::V2` 在适配器与 `codex-acp` `v2Agent` 侧均使用 **`session/resume` + `replayFrom: {"type": "start"}`** 进行标准全量历史重放（`resumeSessionV2` → `streamStandardHistory`），`codex-acp 2.5.0` 不注册 `session/load` 也不实现私有 `_io.github.lindongfang.acp-remote/child-history` 扩展。
2. 当接入通过 ACP `Version::V2` 运行时，`codex-acp` 的 `toV1ClientCapabilitiesView` 在解析客户端 `capabilities` 时会丢弃 `subagents` 字段，并在 v2 默认启用 `StandardSubagentEventRouter`：
   - 实时执行与 `session/resume`（`replayFrom: start`）重放期间向父会话发送 `sessionUpdate: "subagent_update"`（含复合子会话标识 `${encodeURIComponent(rootSessionId)}:subagent:${encodeURIComponent(threadId)}`、可选标题/描述/能力/状态），同时向子 `sessionId` 发送标准 `user_message_chunk` / `agent_message_chunk` / `tool_call` / `tool_call_update` / `state_update` 等通知（部分通用扩展 peer 亦可能使用 `session_message`）。
   - 父会话中针对子 Agent 的多次委派/跟进调用（如 `spawnAgent`、`sendInput`、`resumeAgent`、`followupTask`）在标准工具流上表现为带唯一 `toolCallId` 的 **`tool_call` / `tool_call_update`**（`CollabAgentReporter` / `SubagentActivityReporter` 其 `rawInput` / 扩展输入包含 `prompt`、`senderThreadId`、`receiverThreadIds`、`agentsStates` 或 `agentThreadId`，使用裸 `threadId`）。

## Goals / Non-Goals

**Goals:**

- 在 ACP `Version::V2` 下声明客户侧 `capabilities.subagents`（同时不强依赖服务端 `initialize` 响应回显该键），完整保留 `subagent_update` 与委派 `tool_call` / `delegation` 的结构化字段及原始 JSON 字节；明确区分同一委派的生命周期状态更新与多次不同委派呼叫的独立父步骤卡片，绝不因仅有通用 `tool_call`（无已证明子身份）而伪造子会话。
- 为父级 `history.page`（默认每页 10 轮、倒序）与父步骤内子级展开（传递 `target`、`child`、显式直属 `parent` 与 `turns`（`"1"`..`"50"`，默认 `"10"`），从 Turn 1 正序分页，支持多层级联展开）提供严格的作用域与游标绑定，以及树范围内直属边校验（防止同源跨树、跨兄弟或跨祖父冒充）。
- 打通 `transport/{state.rs,reader.rs}` 与 `replay.rs` 的根 `session/resume` 重放窗口子帧归类，完成原子快照代际提交与 `node_session_parents` / `CapacityTree` / `SourceSlot.tree_observations` / `transcript-cache.sqlite3` 陈旧后代裁剪对账；命中有效本地展示快照时零子进程、零 50 槽位、不重置 30 分钟闲置、不顺延 30 天 TTL。
- 打通运行期 `SharedViews` 子目标实时流绑定与多流 Web 路由，支持父子实时交替输出观测且不受父忙碌阻塞；打通从 `approval_inventory` 到 `approval_service::verify_actor` 的全链条根树 `SessionControlState` 继承及异步建边竞争屏障。
- 严格遵守 Web 分层（Layer 0–3）、字节一致契约（`FIXTURE-SHA256.md` 6 文件）、模块行数上限、既有 `tool` 卡片 DOM 断言顺序与 `history-navigation` 手工子历史兼容入口。

**Non-Goals:**

- **不删除或破坏既有 `HistoryPageController.childControls()` 手工子历史兼容入口与 `history.page` `parent = None` 既有行为**（保留 `openspec/specs/history-navigation/spec.md` 与 `HN-012`/`HN-020`/`HN-027` 兼容性）；仅不在新的时间线步骤卡片体系内新建独立子会话详情页或新增手工子 ID 跳转表单，也不建设厂商专用读取器。
- 不将展示快照拼回为模型原生上下文，不绕过 Harness 篡改子会话状态，不建立无期限永久聊天档案。
- 不改动 ACP `Version::V1` 初始化能力矩阵与 `SessionUpdate` 子所有权禁止规则，确保 `v1_extension_does_not_establish_child_ownership` 等既有基线完全不变。

## Decisions

### Decision 1: ACP v2 协商、标准 `subagent_update` / `CollabAgent` 委派投影与重复委派锚定

- **初始化协商（`app/src/adapters/acp/strategy.rs`、`capacity_observation.rs`）**：
  - 仅当 `offer != Version::V1`（即 ACP `Version::V2`）时，在客户端 `initialize` `capabilities` 中附加 `"subagents": {}`；`Version::V1` 保持原能力矩阵，严禁因扩展通知或消息建立子会话所有权。
  - 鉴于 `codex-acp` 的 `toV1ClientCapabilitiesView` 不在握手响应中回显 `subagents`，服务端侧启用标准 `subagent_update` 解析、重放子帧缓冲与树对账的判断依据为 **`wire == Version::V2 && !child_history_enabled`**，不额外要求响应 `capabilities` 回显 `subagents`。
- **结构化种类扩展与 9 字段契约保持（`app/src/domain/shared_projection.rs`、`app/src/application/shared_views/projection_wire.rs`、`app/src/adapters/acp/shared_view_projection.rs`）**：
  - `StructuredItemKind` 新增 `Subagent`（线协议 `"subagent"`）与 `Delegation`（线协议 `"delegation"`），完整保留原始 JSON 字节（`RawJson` / `FieldKnowledge`）与未知扩展字段，保持 `ToolField`（`TOOL_FIELD_COUNT = 9`）与 `ItemProjection` 顶层键集合不变，确保 `clients/web/tests/browser/independent-dom/FIXTURE-SHA256.md` 中的 6 个受保护文件零改动。
  - **复合子 `sessionId` 规范化与可靠身份边界**：
    - `subagent_update` 携带稳定子 `sessionId` 时可建立或关联 `(root, parent, childSessionId)`。
    - 解析 Codex 标准复合子 ID `${encodeURIComponent(rootSessionId)}:subagent:${encodeURIComponent(threadId)}` 中的裸 `threadId` 映射到已知 `childSessionId`：当父级 `tool_call` / `tool_call_update`（例如 `CollabAgentReporter` 的 `rawInput` 含 `receiverThreadIds`、`senderThreadId`、`agentsStates`、`prompt`，或 `SubagentActivityReporter` 含 `agentThreadId`，或扩展 `delegation` 事件）引用某一 `threadId`/`sessionId` 时，**仅当**该标识已可匹配同一父会话在 `node_session_parents` 或同连接已观测 `subagent_update` 中的可靠子会话身份，方将其提升为 `StructuredItemKind::Delegation`（携带指向同一可靠 `childSessionId` 的关联元数据与原 `rawInput`/`rawOutput`/工具字段）；若无可靠子会话身份，则**严格保持 `StructuredItemKind::Tool`**，绝不根据工具调用或文本结果伪造子会话边或虚构可展开子历史。
- **生命周期原地更新 vs 重复委派独立锚定（`app/src/application/shared_views/{journal.rs,indexed_journal.rs}`、`shared_view_projection.rs`）**：
  - **`subagent_update` 生命周期更新**：同一 `(parent, childSessionId)` 且未携带独立 `toolCallId`/`delegationId` 的连续 `subagent_update`（如 `title`、`description`、`state: running -> idle`）共享同一个 `ContentIdentity::Subagent(childSessionId)` 锚点 **原地更新** 卡片状态，不拆成多张冗余状态卡。
  - **重复委派独立保留**：每次独立的委派调用（如多个带不同 `toolCallId` 的 `CollabAgentReporter` `spawnAgent` / `sendInput` / `followupTask` `tool_call`，或带独立 `delegationId`/`callId` 的 `delegation` 帧）以其 `(childSessionId, callId)` 对应到各自独立的 `ContentIdentity`（复用工具卡自身唯一 `toolCallId` 锚点，更新时同一 `toolCallId` 原地刷新 `in_progress -> completed`，而第二次委派因拥有新的 `toolCallId` 保留为第二张独立父步骤卡），均关联同一底层逻辑子会话身份。
- **子会话轮次切分（`app/src/adapters/acp/turn_classify.rs`）**：
  - `TurnIndexer` 持续按标准 ACP 用户起始帧（`user_message_chunk`）切分子会话 Turn 1..N（兼容 `codex-acp` live 与 `streamStandardHistory` 输出），并对可选通用扩展 `session_message` 中的用户角色消息保持兼容分类支持；缺少可靠用户起始帧时标记为 `unprovable` 而绝不按消息条数猜测分页。

### Decision 2: `history.page` 分层正序分页、直属父子校验与重放树对账清理

- **分页协议与游标隔离（`app/src/management_ws/session_protocol/history.rs`、`app/src/domain/history_page/cursor.rs`、`app/src/node/native_views/history.rs`、`clients/web/src/management/session-protocol/history.ts`）**：
  - 保留 `HistoryPageInput` 既有结构：`target: HistoryTarget`（`Target { targetId }` 或 `Source { selection, nativeSessionId }` 标识所属根目标/来源）、`child?: string`、`turns?: PageSize`（`"1"`..`"50"`，缺省按 `10`）、`mode: HistoryMode`。
  - 新增可选字段 `parent?: string`（直属父原生会话 ID，`bounded_non_empty_text(..., true)`）：
    - 若仅传入 `parent` 而未传 `child`，直接拒绝（`InvalidCommand` / `invalid_request`）。
    - 前端从父步骤或嵌套子步骤卡片点击展开时，总是传递 `target`、`child = 步骤关联子会话ID`、`parent = 当前卡片所在层级的原生会话ID`、`turns`（前端传参，默认 `"10"`），服务端自 Turn 1 起按正序（`ascending`）分页返回，绝不改变父时间线当前分页范围与游标。
    - 多级树（祖父 -> 父 -> 子）每一层仅传入该层直属 `(parent, child)`，不预先拉取或拼装整棵树。
  - `PageCursor` 指纹（`HistoryTarget::fingerprint(child, parent)`）：`parent == None` 时逐字节维持现有 `HN-007` 指纹兼容性；`parent == Some(p)` 时纳入独立长度前缀与域分隔，确保游标严格绑定 `(target, parent, child)` 与代际，任何跨目标/跨 `parent`/有无 `parent` 混用均拒为 `invalid_cursor`（代际失效为 `stale_cursor`）。
- **严格直属父子与根树范围校验（`app/src/application/native_dispatch/read_source.rs`、`session_tree_records.rs`）**：
  - 必须保留根树范围守护：`path.root == Some(target_session)` 或 `path.ancestors.contains(&target_session)`（防止持有同一 `source_id` 下 `Target_A` 时通过伪造 `{ target: Target_A, parent: TreeB_Parent, child: TreeB_Child }` 跨树越界读取）。
  - 在上述根树范围内，若携带显式 `parent = Some(p)`，严格核验 `path.ancestors.first() == Some(p)`（即 SQLite `node_session_parents` 直属边 `parent_session_id == p`）：同树兄弟互冒、祖父越级冒充（仅带 `root` 查孙）、跨树目标、通用 `tool_call` ID 或伪造子 ID 均拒为 `InvalidTarget`；若 `parent == None` 则维持 `HN-020` 既有后代兼容路径。
- **重放窗口子帧归类、树对账清理与零开销离线快照（`app/src/adapters/acp/transport/{state.rs,reader.rs}`、`app/src/adapters/acp/native_views/replay.rs`、`app/src/node/native_views.rs`、`app/src/session_storage/session_tree.rs`、`app/src/application/native_dispatch/{session_tree_records.rs,capacity_tree.rs,source_tree.rs}`、`app/src/transcript_cache/coordinator.rs`）**：
  - **重放窗口接纳子会话**：在 `Version::V2 && !child_history_enabled` 发起根 `RequestKind::Replay(root)` 期间，`transport/state.rs` 与 `transport/reader.rs` 对在途重放窗口关联的已知及窗口内由 `subagent_update` 新公告的子会话标识，统一按该重放窗口归类为 `UpdateOrigin::DuringReplay`（非 `Live`/`Current`），防止根重放取消/失败时误由 `tap.on_live_update` 污染 `transcript-cache.sqlite3`；仅在根非重放期间到达的子帧维持 `UpdateOrigin::Live`。
  - **多会话缓冲提交与陈旧后代裁剪**：`replay.rs` 在 `DuringReplay` 窗口同时收集 `root` 与各自子会话的有序重放帧，并对重放树构造 Observed Tree（记录本次出现的全部 `(root, parent, child)` 边）；重放提交完成时，依次对 `root` 与每个重放子会话计算 `TurnIndexer` 索引并原子调用 `replace_with_replay` 刷新展示快照与代际令牌，同时在存在 `subagents` 更新语义的 `Version::V2 && !child_history_enabled` 模式下调用：
    1. `SessionTreeRepository::reconcile_replayed_tree(source, root, observed_edges)`（原子支持合法重挂载，并删除本次权威重放缺失的陈旧 `node_session_parents` 后代边）；
    2. 清理 `SourceSlot.tree_observations` 与内存 `CapacityTree` 中已消失的后代成员节点；
    3. 对每个被裁剪移除的子原生会话调用 `TranscriptCacheCoordinator::purge_deleted_native_session`，防止外部已删子会话通过离线缓存“复活”。
  - **离线零开销四重不变量**：`transcript-cache.sqlite3` 中存在未过期且 `turn_state == 'provable'` 的有效子快照（含冷节点无连接与根有活跃连接两种工况）时，`history.page` 直接从本地快照库正序分页返回：0 子进程启动、0/50 槽位消耗、不新建或重置 30 分钟闲置计时、不更新 `transcript_sessions.last_updated_at_ms` 延长 30 天 TTL。

### Decision 3: 实时交替子流观测、根树 `SessionControlState` 继承与异步屏障

- **实时父子交替流与只读共享（`app/src/application/shared_views/source.rs`、`app/src/node/native_views/{mod.rs,history.rs}`）**：
  - 当活跃 `Version::V2` 连接的运行期会话产生可靠子会话事件（`subagent_update` + 子 `session/update`），`SharedViews` 对该源下已存在的子会话或由活跃父节点刚建立关系的子会话延迟/自动准备只读内存 `TargetWorker`（消耗零额外子进程名额），完整保留子实时帧流并允许多个控制端/只读端通过各自独立 `streamId` 实时观测。
  - 请求子步骤历史展开（`history.page` 含 `child`）时：若目标子会话当前在活跃 `SharedViews` 中拥有实时流/记忆快照（`try_open_live_socket`），支持按前端指定页大小（默认 `"10"`、`1..=50`）从 `Turn 1` 起正序切分并返回带 `liveTail: true` 的实时视图（无需等待父会话空闲，不误受父 `history_replay_allowed` 拦截）；若仅存在本地有效缓存（无活跃流），走零开销快照分页；若既无实时/缓存快照且无重放可用或轮次不可证明，按边界规则返回限制与既有摘要（兼容 `HN-020` 无数据时返回 `unsupported_capability`）。
- **整条根树控制权解析与异步建边协同（`app/src/application/native_dispatch/{source_tree.rs,approval_inventory.rs,approval_association.rs,approval_service.rs}`、`app/src/session_storage/approval_owner/{mod.rs,association.rs}`、`app/src/session_storage/request_registry.rs`、`app/src/node/{approval_owner.rs,request_authority.rs}`）**：
  - 子会话不建独立 `SessionControlState` 行，控制权全部继承属根主会话的 `controllerClientId` 与 `controlEpoch`。
  - **异步落库同步屏障**：`source_tree.rs` 为尚在 `spawn_guarded` 落库中的 `(source, childSessionId)` 边保留在途刷新句柄，收到针对该子会话的 `session/request_permission`、控制检查或 `verify_history_child` 时先显式等待对应在途父子边写入完成，避免“刚收 `subagent_update` 即发权限请求”时因 SQL 未提交导致归属丢失。
  - **全链条根目标解析与校验边界**：
    1. `approval_owner::association::lookup` 与 `queue.target_for_native` / `approval_association`：先查 `product_targets`；未命中时查询 `node_session_parents` 找到 `root_session_id`，再反查 `(source_id, root_session_id)` 对应的根 `target_id`。
    2. `node/approval_owner.rs` 与 `request_registry::current()` 维持使用根 `(target_id, source_id, root_native_id)` 校验当前受信任客户端的 `auth_generation` 与 `product_targets` 存在性，严禁跳过根归属校验。
    3. `approval_service::verify_actor` 保持要求 `actor.target` 匹配 `permission.target` 之外，在 `actor.native != permission.session` 时进一步通过 `SessionTreeRepository` / `SourceTree` 校验 `permission.session` 为同一 `source_id` 下 `actor.native` 的在树后代（杜绝同源跨树伪造审批）。
    4. `SessionControlCoordinator` 使根会话 `control.takeover` 同步作用于整棵子树：只读端可展开子历史但子审批/写操作均拒为 `session_not_controlled`；新控制者按新 `controlEpoch` 立即裁决待决子审批，旧控制者提交被 fenced 拒绝；吊销信任立即关闭连接 `4410`；活跃子加载严格纳入根主树 50 槽位/30 分钟回收预算。

### Decision 4: Web 分层、多流控制器生命周期与兼容 DOM 边界

- **严格单向分层与文件预算（对齐 `testing/probes/deliver-history-navigation/web-structure.py`）**：
  - **Layer 0（`clients/web/src/views/subagent-step.ts`、`projection.ts`、`content-store.ts`、`timeline.ts`、`timeline.css`）**：
    - `projection.ts` 扩展支持 `"subagent"` 与 `"delegation"` 种类，维持 9 个 `PROJECTION_FIELDS` 与 `ItemProjection` 顶层键集合不变；`subagent-step.ts` 仅定义纯 DOM 控件与反转接口 `TimelineChildStepPort`（不导入任何 `management` / `workbench`）；`createStructuredTimeline` 在末尾保留可选第 5 参数，兼容所有既有的 4 参数调用。
  - **Layer 1（`clients/web/src/management/session-protocol/history.ts`、`session-protocol.ts`、`session-view-display.ts`）**：
    - `history.ts` 新增可选 `parent?: string`（`historyShape` 校验存在 `parent` 时必须同时存在 `child`）；`session-protocol.ts` 仅增 `+export` 行（`<= 120` 行）。
  - **Layer 2（`clients/web/src/workbench/child-step-controller.ts`、`history-page-controller.ts`、`shared-view-controller.ts`）**：
    - `shared-view-controller.ts` 当前已 631 行（红线 650 行），仅保留极简的“步骤展开宿主 + 按 `streamId` 将流帧/事件转发给多流注册表”的轻薄委托挂钩，全部多步骤展开状态、递归 3+ 层时间线生命周期、多个并发活跃子流 `streamId -> ChildStepEntry` 注册与销毁、`turns`（默认 `"10"`）/正序继续分页、多次委派独立展开（含作用域边界说明）全部封装在 `child-step-controller.ts`（`<= 650` 行）内。
    - 完整保留 `HistoryPageController.childControls()` 手工子历史兼容控件（不破坏 `HN-012`/`HN-020`/`HN-027`）。
- **DOM 结构、安全性与无泄漏契约**：
  - 严禁使用 `innerHTML` / `outerHTML` / `insertAdjacentHTML`，所有不可信文本一律走 `textContent`。
  - `subagent` / `delegation` / 带边界说明的 `tool` 卡片均保持既有按钮顺序：`查看原始结构` 为首按钮、`rawNotice` 紧邻 `.acp-timeline__raw` 之前，将 `.acp-timeline__tree-boundary` 严格插入 `rawHost` **之后**；未修改的纯 `tool` 卡保持现有结构零变化（通过 `clients/web/qa/timeline/browser.mjs`）；收起步骤、父页切换或会话切换时递归关闭子 `view.close` 并清理全部事件监听。

## Risks / Trade-offs

- **旧扩展与标准 ACP V2 双轨迹并行风险**：需同时保住 `HN-012`/`HN-020`/`HN-029`（依赖 V1 / `child_history` 与缺省 `parent`）和真实 `codex-acp 2.5.0`（`Version::V2` `session/resume` + `subagent_update` + `CollabAgentReporter`）。
  -> **缓解**：协议上用 `Version::V1` vs `Version::V2` 严格隔离能力面；服务端重放缓冲与裁剪对账加 `!child_history_enabled` 守卫；`history.page` 仅在显式提供 `parent` 时切换严格直属边与扩展指纹，`parent == None` 零改动兼容 `HN-007`/`HN-020`。
- **同子多次委派语义边界**：真实 Codex 中 `subagent_update` 表达单次/生命周期子状态，而再次调用以新 `tool_call`（如 `sendInput`/`followupTask`）触发，尚无“每次委派专属子回合起止范围”协议字段。
  -> **缓解**：以 `subagent_update` 更新生命周期卡、以独立 `toolCallId`（经验证子 ID 后转为 `Delegation`）保留多次委派步骤卡片，并在 UI 清晰提示底层共有同一子会话及作用域边界，绝不主观裁剪回合。
- **异步树边写入与权限请求到达的竞态风险**：`spawn_guarded` 落库晚于紧随其后的 `session/request_permission` 将造成目标查无归属。
  -> **缓解**：为活跃源连接增加每子会话落库刷新的同步等待屏障，并纳入 `WP2` 真实节点并发/时序单元测试覆盖。
- **`shared-view-controller.ts` 行数红线**：该文件仅剩 19 行余量。
  -> **缓解**：严禁在 `shared-view-controller.ts` 堆砌状态逻辑，全数下沉 `child-step-controller.ts` 并经 `web-structure.py` 自动拦截。

## Migration Plan

1. **数据库与快照兼容性**：沿用现有 `node_session_parents` 与 `transcript-cache.sqlite3` v2 表结构，零新增或破坏性 DDL；树裁剪仅通过常规 SQL 删除过时 `node_session_parents` 行与调用 `purge_deleted_native_session` 完成，保留原有数据完整性。
2. **协议与渐进生效**：ACP `Version::V1` 行为与能力完全冻结不变；ACP `Version::V2` 自动在 `session/resume`（`replayFrom: start`）与实时执行接入子帧缓冲、树对账、`Subagent`/`Delegation` 投影及实时子流；缺乏子身份的通用工具自动留在 `Tool` 与不可展开边界提示。
3. **测试与回滚路径**：所有修改保留在本地特性分支 `feat/deliver-agent-session-tree`，经编码前与交付独立门禁及受控/真实 E2E 闭环后按 OpenSpec 四步手动原子提交归档至长期规格。
