# 子 Agent 身份与父步骤展开技术设计

## Context

`deliver-history-navigation` 已在 `v2`（基线提交 `cbd8bd36`）落地父级历史分页（`history.page`）、结构化视图（`ItemProjection` / `createStructuredTimeline`）、本地展示快照库（`transcript-cache.sqlite3`）、会话控制权协调（`SessionControlCoordinator`）与主从树关系表（`node_session_parents`）。本设计在此基础上交付多级 Agent 会话树（`deliver-agent-session-tree`），覆盖协议协商与载荷保留、重复委托锚定、逐层父子校验证明、重放代际快照同步与裁剪、根树控制继承、以及 Web 父步骤卡片内原位正序分页。

实际检查基线中的 `@agentclientprotocol/codex-acp`（`2.5.0`）表明：

1. 当客户端通过 ACP `Version::V2` 并在 `initialize` 请求中声明 `capabilities.subagents` 对象时，Codex ACP 适配器启用标准子 Agent 路由（`StandardSubagentEventRouter`），在实时执行与根会话 `session/load` 重放（`streamStandardHistory`）期间向父会话发送 `sessionUpdate: "subagent_update"`（携带子会话标识 `sessionId`、标题、描述、能力与状态），同时将子会话自身的 `session/update`（含 `session_message`、`agent_message_chunk`、`tool_call` 等）直接投递到该子 `sessionId`。
2. `@agentclientprotocol/codex-acp` `2.5.0` 不实现私有 `_io.github.lindongfang.acp-remote/child-history` 扩展，而是通过根会话 `session/load` 重放标准子会话事件流；因此需要兼容并隔离依赖 `child_history` 预置夹具的既有历史验收测试。
3. 同一子会话可能在同一父会话的不同步骤中被多次委托执行；父时间线必须将这些委托分别锚定为独立的步骤卡片，而不是合并或覆盖为单一步骤。

## Goals / Non-Goals

**Goals:**

- 在 ACP `Version::V2` 路径下完整协商并保留标准 `subagent_update` 与 `delegation` 结构化载荷及原始 JSON 字节，不静默降为纯文本，不在仅有通用 `tool_call` 时伪造子会话。
- 为父级 `history.page`（默认每页 10 轮、倒序）与子级步骤内展开（前端传参、默认每页 10 轮、正序，支持多层级联展开）提供严格隔离的分页协议、`PageCursor` 绑定和 `verify_history_child` 逐层直属父子校验。
- 实现重放子历史缓冲与代际一致性协调（`reconcile_replayed_tree`）：有效本地展示快照零子进程离线展开且不触发 50 槽位配额、30 分钟闲置回收或 30 天 TTL 刷新；权威重放缺失旧子成员时清理对应陈旧关系边与快照。
- 子会话完全继承根会话 `SessionControlState`（`controllerClientId` / `controlEpoch`）与 50 槽位/30 分钟容量归属，不创建独立控制权行；任何已连接读端均可展开只读历史，写操作与子级审批严格受当前根控制者 fenced 约束。
- 严格遵守 Web 分层（Layer 0–3）、字节一致契约（`FIXTURE-SHA256.md`）、模块行数上限与现有 `tool` 卡片 DOM 断言顺序。

**Non-Goals:**

- 不实现独立于父步骤之外的子会话独立详情页、手工输入子会话 ID 跳转入口或厂商私有子历史读取器。
- 不将展示快照拼回为模型原生上下文，不绕过 Harness 篡改子会话状态，不建立跨会话持久无限期聊天档案。
- 不改动 ACP `Version::V1` 初始化能力矩阵，确保 `v1_extension_does_not_establish_child_ownership` 等既有规则保持不变。

## Decisions

### Decision 1: ACP v2 `subagents` 能力协商、`Subagent`/`Delegation` 结构化投影与重复委托锚定

- **初始化协商（`app/src/adapters/acp/strategy.rs`）**：仅当 `offer != Version::V1`（即 ACP `Version::V2`）时，在客户端 `initialize` `capabilities` 中附加 `"subagents": {}`；`Version::V1` 保持原能力声明，不引入子会话能力声明。
- **结构化种类扩展与 9 字段契约保持（`app/src/domain/shared_projection.rs`、`app/src/application/shared_views/projection_wire.rs`）**：
  - `StructuredItemKind` 新增 `Subagent`（线协议 `"subagent"`）与 `Delegation`（线协议 `"delegation"`），保留全部原始 JSON 字节（`RawJson` / `FieldKnowledge`）以支持“查看原始结构”及未知扩展字段透传；不修改 `ToolField`（`TOOL_FIELD_COUNT = 9`：`content`, `metadata`, `name`, `title`, `kind`, `status`, `locations`, `rawInput`, `rawOutput`）和 `ItemProjection` 顶层键集合，保证 `clients/web/tests/browser/independent-dom/FIXTURE-SHA256.md` 中 `view-wire.ts` 契约完全稳定。
  - 在 `app/src/adapters/acp/shared_view_projection.rs` 解析 `subagent_update` 与委托载荷，提取权威结构化字段（含稳定子 `sessionId`、状态、标题/描述、能力摘要与原始字节）；当事件不具备稳定子会话身份（如普通 `tool_call` 返回文本摘要）时保持 `StructuredItemKind::Tool`，严禁伪造 `Subagent`/`Delegation` 项或生成虚假 `node_session_parents` 边。
- **重复委托独立锚定（`app/src/application/shared_views/{journal.rs,indexed_journal.rs}`、`shared_view_projection.rs`）**：
  - `ContentIdentity` 新增对重复子委托的独立身份键（结合子 `sessionId` 与同一父会话内递增的委托序号/锚点标识，而非仅用单一 `childSessionId` 覆盖），使同一子会话被同一父会话多次委托时，每次委托在 `IndexedJournal` 与前端时间线中均保留各自独立的父步骤卡片与原始状态快照，同时关联同一逻辑子会话标识与所属委托步骤锚点。
- **子会话轮次切分（`app/src/adapters/acp/turn_classify.rs`）**：
  - `TurnIndexer` 新增支持识别标准 ACP `session_message`（与 `user_message_chunk` / `agent_message_chunk` 协同），确保通过 `session/load` 重放的子会话历史按 Turn 1..N 正确切分为可分页轮次。

### Decision 2: `history.page` 分层正序分页、直属父子校验与重放树代际一致性

- **分页协议与游标隔离（`app/src/management_ws/session_protocol/history.rs`、`app/src/domain/history_page/cursor.rs`、`app/src/node/native_views/history.rs`、`clients/web/src/management/session-protocol/history.ts`）**：
  - 保留 `HistoryPageInput` 既有结构字段：`target: HistoryTarget`（`{ kind: "target", targetId }` 或 `{ kind: "source", selection, nativeSessionId }` 标识所属根目标或原生来源）、`child?: string`（目标子原生会话 ID）、`turns?: PageSize`（十进制字符串 `"1"`..`"50"`，缺省按 `10` 处理）与 `mode: HistoryMode`（`first` / `continue` / `locate`）。
  - 请求体新增可选字段 `parent?: string`（直属父原生会话 ID，复用 `bounded_non_empty_text(..., true)` 校验）：
    - 请求根会话时同时省略 `child` 与 `parent`，默认每页 10 轮、最新页起倒序翻页；若仅传 `parent` 而未传 `child`，直接按 `InvalidCommand`（`invalid_request`）拒绝。
    - 前端从父步骤卡片展开子会话时，传递 `target`（所属根目标/来源）、`child = childSessionId`、`parent = stepOwnerSessionId` 与 `turns`（前端传参，默认 `"10"`，允许 `"1"`..`"50"`），从 Turn 1 起按 **正序（ascending）** 分页返回；多级嵌套（祖父 -> 父 -> 子）中每一层各自以“本层所有者原生 ID”作为 `parent`、“所展开步骤的子 ID”作为 `child` 请求，绝不改变父时间线当前分页范围、页码或父游标状态。
  - `PageCursor` 指纹（`HistoryTarget::fingerprint(child, parent)`）与 `CursorScope`：当 `parent` 为 `None` 时保持现有编码以兼容既有 `HN-007`/`HN-020`；当 `parent` 为 `Some(p)` 时将 `p` 纳入独立长度前缀域标签，确保游标严格绑定 `(target, parent, child)` 与快照代际。跨目标、跨 `parent`、父游标用于子会话、兄游标用于弟会话或带错 `parent` 续翻一律返回 `invalid_cursor` / `stale_cursor`。
- **严格直属父子边界校验（`app/src/application/native_dispatch/read_source.rs`、`session_tree_records.rs`）**：
  - 当请求携带显式 `parent = Some(p)` 时，`verify_history_child(root_or_target, child, Some(p))` 必须核验 `node_session_parents` 中 `child` 的 **精确直属父边** `parent_session_id == p` 且 `root_session_id == root`；同树兄弟互冒直属父、祖父越级冒充直属父、跨树会话、通用 `tool_call` ID 或不存在的伪造子 ID 一律返回 `InvalidTarget`。
  - 当 `parent` 省略（`None`）时仅保留既有基于根目标的后代兼容路径，不破坏 `HN-020` 等既有只读子查询用例；Web 界面步骤卡片一律显式携带所在步骤层的 `parent`。
- **重放子事件缓冲、零进程离线展开与陈旧快照裁剪（`app/src/adapters/acp/native_views/replay.rs`、`app/src/node/native_views.rs`、`app/src/transcript_cache/coordinator.rs`）**：
  - 根会话在 `session/load` 重放且满足 `version == Version::V2 && negotiated.capabilities.subagents && !child_history_enabled` 时：
    - 拦截重放流上的 `subagent_update` 建立/更新 `(root, parent, child)` 树边，按 `childSessionId` 缓冲该子会话在重放窗口内收到的标准 `session/update` 轮次条目。
    - 重放完成提交新读取代际时，原子写入每个被重放子会话的展示快照与关系边，并调用 `reconcile_replayed_tree` 比对本次权威重放集合，对同一根树下已从 Harness 重放消失的旧子成员执行 `purge_deleted_native_session`，同时清理陈旧 `node_session_parents` 边与本地快照，杜绝已删除子会话通过离线缓存“复活”。
    - 对 `!child_history_enabled` 的显式门控确保既有使用 `childHistory: true` 与预置 `node_session_parents` 夹具的 `HN-012` / `HN-029` 历史验收用例行为不变。
  - 子步骤展开读取（`history.page` 含 `child`）优先命中 `transcript-cache.sqlite3` 有效展示快照：此时 **零子进程启动**、不占用 50 槽位运行配额、不触发 30 分钟闲置计时器、亦不顺延 `last_updated_at_ms` 30 天 TTL 过期时间。

### Decision 3: 根树 `SessionControlState` 继承与容量统一归属

- **无独立控制表行与整条根树控制权解析链（`app/src/session_storage/approval_owner/{mod.rs,association.rs}`、`app/src/application/native_dispatch/{approval_service.rs,approval_inventory.rs,approval_association.rs}`、`app/src/node/{approval_owner.rs,request_authority.rs}`）**：
  - 子会话不写入独立的 `SessionControlState` 记录，其唯一控制权威来自所属根会话的 `controllerClientId` 与 `controlEpoch`。
  - 打通整条子会话审批与控制权归属解析链路：
    1. `approval_owner::association::lookup`（`app/src/session_storage/approval_owner/association.rs`）先查 `product_targets`；未直接命中时经由 `node_session_parents` 回溯至 `root_session_id` 解析所属产品目标（`target_id`）。
    2. `app/src/node/approval_owner.rs` 与 `resolve_target` / `resolve_control_root` 协调对子原生会话标识反查所属根控制实体，保证子会话请求与审批关联到根 `SessionControlState`。
    3. `approval_service::verify_actor`（`app/src/application/native_dispatch/approval_service.rs`）及权限登记/裁决校验允许当 `permission.session` 为 `actor.native`（根会话）的已知直系/后代子会话时通过归属绑定（同时核验来源与根一致，防止跨树伪造）。
  - 只读客户端（`clientId != root.controllerClientId`）在任意子步骤可执行只读历史展开，但提交子级权限审批或写控制时按与根会话一致的权限拒绝规则拦截（`session_not_controlled`）；根会话执行 `control.takeover` 递增 `controlEpoch` 后，新控制者立即可处置待决子级权限请求，旧控制者请求因 epoch 过期而被 fenced 拒绝。
- **容量与生命周期继承（`app/src/node/native_views.rs`、`app/src/adapters/acp/native_dispatch/capacity_observation.rs`）**：
  - 本地有效快照离线展开零配额消耗；当业务需按原生路径实际加载或延续活跃子目标时，并发槽位与闲置回收均归入根主树共享名额（50 槽位/30 分钟规则），按 `session-resource-policy` 执行。

### Decision 4: Web 模块分层、Layer 0 依赖反转与 DOM 结构保护

- **分层与文件预算（对齐 `testing/probes/deliver-history-navigation/web-structure.py`）**：
  - **Layer 0（`clients/web/src/views/`）**：新增 `subagent-step.ts` 定义纯视图接口 `TimelineChildStepPort` 与子步骤边界卡片 DOM 渲染器，不反向导入 `management` 或 `workbench`；更新 `projection.ts`、`content-store.ts`、`timeline.ts`（`createStructuredTimeline` 末尾新增可选第 5 参数，兼容所有 4 参既有调用）、`timeline.css`。
  - **Layer 1（`clients/web/src/management/`）**：扩展 `session-protocol/history.ts`（`parent` 字段与正序子分页响应解析）、`session-protocol.ts`（仅增量 `+export`）、`session-view-display.ts`（子步骤状态/摘要呈现）。
  - **Layer 2（`clients/web/src/workbench/`）**：新增 `child-step-controller.ts` 管理按“父步骤委托实例唯一键”索引的原位展开状态、递归嵌套 `createStructuredTimeline`（复用同一 `TimelineChildStepPort` 模式支持多层子步骤级联展开）、Turn 1 起始正序分页与“查看原始结构”；协调 `history-page-controller.ts` 与 `shared-view-controller.ts` 保持父时间线分页边界与当前阅读视图不受子步骤展开影响。
  - 严禁使用 `innerHTML` / `outerHTML` / `insertAdjacentHTML`；保持 `clients/web/tests/browser/independent-dom/FIXTURE-SHA256.md` 列出的 6 个基准文件零字节修改；遵守各文件行数上限（`workbench/*.ts`、`management/session-protocol/*.ts`、`management/history-page-view.ts` `<= 650` 行，`main.ts <= 250` 行，`session-protocol.ts <= 120` 行）。
- **DOM 顺序与工具卡兼容性（`clients/web/qa/timeline/browser.mjs` 约束）**：
  - 普通 `tool` 卡片 DOM 结构与位置保持零变化。
  - `subagent` / `delegation` 步骤卡片保持 `查看原始结构` 为首按钮、`rawNotice` 紧邻 `.acp-timeline__raw` 之前（`previousElementSibling === rawNotice`），将原位展开与子分页容器 `.acp-timeline__tree-boundary` 挂载在 `rawHost` 之后。

## Risks / Trade-offs

- **旧扩展与新标准协议共存风险**：测试套件同时存在依赖 `_io.github.lindongfang.acp-remote/child-history` 与预置树表的存量用例，以及使用真实 Codex ACP v2 标准 `subagents` 的新路径。
  -> **缓解**：在服务端重放裁剪逻辑中显式保留 `!child_history_enabled` 守卫，并通过 `V1` 不声明 `subagents` 保持协议代际隔离，同时用全量回归确认存量 `HN-*` / `TC-*` / `CT-*` 测试不退化。
- **同子多委托的键值冲突风险**：若索引轴线仍按单一 `childSessionId` 去重，同一子会话被父会话反复委托时会发生 UI 步骤合并或快照覆写。
  -> **缓解**：在 `ContentIdentity` 与 Web `child-step-controller.ts` 中将委托步骤实例键与逻辑子会话标识分离建模；子历史内容指向同一 `(parent, child)` 权威历史流，但步骤卡片与委托元数据彼此独立展开、互不串联。
- **Web 视图与协议字节变更波及受保护夹具**：改动 `ToolField` 或 `FIXTURE-SHA256.md` 受保护文件会导致静态结构检查失败。
  -> **缓解**：保持 9 个 `PROJECTION_FIELDS` 和 `ItemProjection` 顶层键集合不变，仅扩展 `StructuredItemKind` 值域，并在 WP3 执行复制的 `web-structure.py` 与 `qa/timeline/browser.mjs` 进行门禁前验证。
- **多层递归展开引起 DOM 泄漏或父分页状态抖动**：展开三层以上或反复收起/切换父页时，嵌套监听器或游标若绑定在父状态上易出错。
  -> **缓解**：`child-step-controller.ts` 为每个激活步骤维护独立生命周期与销毁句柄，收起或父列表替换时递归清理子树监听器；子分页参数与游标独立隔离，绝不触发父级 `history.page` 重拉或页边界重算。

## Migration Plan

1. **数据库与快照兼容性**：沿用现有 `node_session_parents` 与 `transcript-cache.sqlite3` Schema（不破坏既有 `v2` 本地库迁移或已有表结构）；在需要时通过增量兼容字段或协调逻辑完成树同步与失效清理，无破坏性重建表操作。
2. **协议与渐进生效**：ACP `Version::V1` 连接行为完全不变；ACP `Version::V2` 在初始化协商启用 `subagents` 能力后自动接入标准 `subagent_update` 投影、重放树对齐与原位展开；不支持或未返回 `subagent_update` 的通用 `tool_call` 自动降级为普通步骤卡与不可展开边界提示。
3. **测试与回滚路径**：全部分层改造集中在独立功能分支 `feat/deliver-agent-session-tree` 内，经独立编码前与交付门禁以及真实 Codex 端到端验证后按 OpenSpec 四步闭环归档至长期规格；若集成阶段发现回归，可按工作包或提交边界安全回退且不影响 `v2` 既有单层会话能力。
