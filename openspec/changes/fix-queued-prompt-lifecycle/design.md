# Design

## Context

详见 `proposal.md` 的动机、成功判据与探索依据。当前工程基线（`origin/main`）中：
1. `ControlPlaneApp::session_prompt` 与 `external_session_prompt` 在进入 `SessionHub` 之前即调用 `blob_lease.claim_for_session` 将 `attachment_blob_ids` 转正，无法感知 `SessionActor` 内“队列已满”状态，且在空闲恢复/外部会话唤醒或后续派发失败时造成持久孤儿 `Blob`。
2. `SessionActor`（`crates/control-plane/src/domain/session_hub.rs`）在 `active_run_id.is_some()` 时仅将输入压入内存 `VecDeque<QueuedPrompt>`，未在取消（`handle_cancel`）、异常失败（`HarnessStreamEvent::Failed`）、出队派发失败（`handle_harness_turn_finished`）或宿主停机（`handle_shutdown`）时落入时间线，而是直接 `self.queued_prompts.clear()`。
3. 桌面端时间线投影器（`clients/packages/contract-client/src/timeline.ts`）严格按 `anchorSeq` 升序排列条目；因此“入队即提前写时间线”会导致前序回合后续新增工具调用或审批卡的 `anchorSeq` 大于下一轮排队提示词而产生跨轮次交错。

## Goals / Non-Goals

**Goals:**
- 采用 **方案 A（排空终态留痕）+ `SessionActor` 内收口附件认领**：正常排队期间不提前发射时间线条目；仅在排队输入因取消、失败、派发失败或停机被排空时，按 FIFO 顺序将未派发提示词以 `UserPrompt`（`prompt_status: Some(UserPromptStatus::CancelledQueued)`、`is_complete: true`）定序写入实时流与 `transcript.db`。
- 保证临时 `Blob` 认领发生在队列校验与底层驱动就绪之后、无并发重复认领，彻底杜绝队满、唤醒失败或取消引起的孤儿持久 `Blob`。
- 以向后兼容方式在协议、快照与前端完整传递 `promptStatus` 并在桌面端以零 `innerHTML` 状态徽章展现。

**Non-Goals:**
- 不修改 `transcript.db` 或 `control.db` 的 SQLite 表结构版本号（维持 `transcript.db` v4，复用 `payload_json` JSON 字段）。
- 不新增独立 `QueueItem` 时间线条目类型或破坏既有 `anchorSeq` 单调排序模型。
- 不将已转正附件做“逆向降级回退为临时 `Blob`”（因已留痕于会话时间线并保持 `session_blob_refs` 一致引用）。

## Decisions

### 1. 协议契约冻结（`auriga-contract`）
- 新增开放枚举 `UserPromptStatus`：
  ```rust
  #[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
  #[cfg_attr(test, derive(ts_rs::TS))]
  #[serde(rename_all = "snake_case")]
  pub enum UserPromptStatus {
      /// 活跃运行期入队成功，但在实际派发给下行 Harness 前因取消、前序失败或停机而被排空。
      CancelledQueued,
      /// 未知未来用户提示词状态（前向兼容兜底）。
      #[serde(other)]
      Unknown,
  }
  ```
- 在 `auriga-contract` 的 `json_schema` 模块中使用 `impl_open_enum_json_schema!(UserPromptStatus, "UserPromptStatus", ["cancelled_queued"]);` 与其余开放枚举保持一致（不额外 derive `schemars::JsonSchema`，避免重复实现冲突）；在 `ts_bindings::push_ts_domain_decls` 中将 `push_decl::<UserPromptStatus>(cfg, out);` 注册于 `TimelineHistoryItem` / `TimelineDelta` 之前。
- 在 `TimelineDelta` 与 `TimelineHistoryItem` 新增向后兼容可选字段：
  ```rust
  /// 可选用户提示词状态（常规已派发提示词与非 `UserPrompt` 条目省略；未派发取消排队项为 `CancelledQueued`）。
  #[serde(default, skip_serializing_if = "Option::is_none")]
  pub prompt_status: Option<UserPromptStatus>,
  ```
- 备选对比：若直接在提示词文本前拼接 `"[已取消] "` 前缀而不扩展协议，虽然改动小但会污染用户原文且无法区分用户本来输入的前缀，违反 SC3/SC4。因此采用结构化可选枚举字段。

### 2. 快照契约冻结（`auriga-transcript`、`auriga-host`）
- `crates/transcript/src/store.rs` 中的 `StoredTimelineItem`、`PendingAnchor`、`ExistingAnchorState`、`MergedAnchorPayload` 新增 `prompt_status: Option<UserPromptStatus>`。
- 透传与合并规则：`merge_into_batch` 在同批多帧合并时（`Replace` 覆盖为 `new_prompt_status`，`Append` 仅在 `new_prompt_status.is_some()` 时更新）；`load_existing_anchor_state` 从已有行 `payload_json` 读取 `old_delta.prompt_status`（`Replace` 模式下置为 `None` 以免旧态残留）；`resolve_merged_anchor_payload` 透传 `state.prompt_status`；`upsert_single_anchor_event` 以 `final_prompt_status = item.prompt_status.or(merged.prompt_status)` 写入 `delta_payload`；`decode_turn_row` 从 `payload_json` 解析 `delta.prompt_status` 还原至 `StoredTimelineItem`。
- `crates/host/src/snapshot_adapter.rs` 在构造 `TimelineHistoryItem` 时映射 `prompt_status: item.prompt_status`。
- 旧数据库行因 `#[serde(default)]` 自动解析为 `None`，零迁移成本。

### 3. 控制面状态机与附件认领契约（`auriga-control-plane`）
- **依赖注入边界**：
  - `SessionHub` 新增 `blob_lease: Arc<dyn BlobLeasePort>` 字段（`SessionHub::new` 默认装配 `Arc::new(NoopBlobLeasePort)`，并提供 `with_blob_lease(mut self, blob_lease: Arc<dyn BlobLeasePort>) -> Self`）。
  - `ControlPlaneApp::with_services` 在构建 `SessionHub` 时调用 `.with_blob_lease(Arc::clone(&blob_lease))`。
  - 移除 `ControlPlaneApp::session_prompt` 与 `external_session_prompt` 中提前调用 `blob_lease.claim_for_session` 的代码块（保留 `external_session_prompt` 中 `text: None` 时非空 `attachment_blob_ids` 返回 `InvalidRequest` 的前置校验）。
- **`ActorContext` 内部字段与助手**：
  - `ActorContext` 新增 `blob_lease: Arc<dyn BlobLeasePort>` 与 `reserved_turns_after_active: u32`。
  - 新增 `claim_prompt_attachments(&self, blob_ids: &[String], owner_client_id: &str) -> Result<(), ContractErrorCategory>`：当 `blob_ids.is_empty()` 时直接返回 `Ok(())`；否则通过 `tokio::task::spawn_blocking`（受 `STORE_BRIDGE_TIMEOUT` 保护）在 `blob_lease` 上执行 `claim_for_session(blob_ids, &self.session_id, owner_client_id, current_unix_ms())`。
- **认领时机与去重（防队满/唤醒失败泄漏 & 防重复认领）**：
  - `handle_prompt`：
    1. 校验 `!text.trim().is_empty()` 与 `circuit_open_error`。
    2. 若 `self.active_run_id.is_some()`：
       - 先校验 `self.queued_prompts.len() < self.max_queued_inputs`，队满直接返回 `Err(InvalidRequest)`（**零认领**）。
       - 调用 `self.claim_prompt_attachments(&attachment_blob_ids, &submitted_by).await?`；认领失败返回错误（不入队）。
       - 更新 `warmup_phase = PromptActive`、`touch_activity()`、`next_run_seq += 1`、压入 `queued_prompts`，刷新 `Watch`。
    3. 若 `self.active_run_id.is_none()`：
       - 调用 `dispatch_prompt_now(&run_id, text, attachment_blob_ids, Some(&submitted_by)).await`，内部严格按序执行：① `circuit_open_error` -> ② `ensure_harness_ready().await?` -> ③ 若 `claim_owner = Some(owner)` 则 `claim_prompt_attachments` -> ④ `mark_session_active` + `emit_delta(UserPrompt, prompt_status: None)` + `active_run_id = Some(...)` -> ⑤ `handle.prompt(...)`。
       - 若 ①–③ 任意一步失败，绝不写入时间线且绝不认领附件（对外部会话首次自动登记可被 `rollback_new_session` 无副作用干净回滚）；**注意**：`handle_prompt` 在 `dispatch_prompt_now` 成功时才置 `warmup_phase = PromptActive`（避免首轮唤醒失败将冷/空预热阶段误标）。
  - `handle_harness_turn_finished` 出队派发时调用 `dispatch_prompt_now(&next.run_id, next.text, next.attachment_blob_ids, None).await`：传入 `claim_owner: None` 跳过二次认领（入队时已原子认领），避免因 `is_ephemeral == 0` 被 `claim_for_session` 拒绝。
- **排空终态留痕算法（`drain_queued_prompts_as_cancelled`）与轮次序号不变量**：
  - `drain_queued_prompts_as_cancelled(&mut self)`（当 `!self.queued_prompts.is_empty()` 时执行）：
    1. 若 `!self.is_dirty`，先调用 `self.snapshot_sink.mark_session_active(&self.session_id)` 并置 `self.is_dirty = true`。
    2. 按 FIFO 顺序逐条 `pop_front()`：
       - 计算归属 `turn_index`：
         - 若 `self.active_run_id.is_some()`（典型场景：`handle_cancel` 立即排空，此时前序活跃回合仍在收尾尚未 `TurnFinished`）：`turn = self.turn_index.saturating_add(1).saturating_add(self.reserved_turns_after_active)`，并执行 `self.reserved_turns_after_active = self.reserved_turns_after_active.saturating_add(1)`。这样既能在 `session_cancel` 返回前立即可见，又不会与当前仍在产出的前序回合或之后的下一轮撞号！
         - 若 `self.active_run_id.is_none()`（典型场景：`Failed`、出队派发失败、`handle_shutdown` 在推进 `turn_index` 之后）：`turn = self.turn_index`，并执行 `self.turn_index = self.turn_index.saturating_add(1)`。
       - `self.prompt_seq = self.prompt_seq.wrapping_add(1)`，构造 `item_key = format!("user_{}", self.prompt_seq)`。
       - 发射 `TimelineDelta { item_key, kind: TimelineItemKind::UserPrompt, turn_index: turn, is_complete: true, text_delta: Some(item.text), subagent_session_id: None, delegation: None, approval_card: None, prompt_status: Some(UserPromptStatus::CancelledQueued) }`（`DeltaMergeMode::Replace`）。
  - 辅助方法 `advance_turn_past_active(&mut self)`：`self.turn_index = self.turn_index.saturating_add(1).saturating_add(self.reserved_turns_after_active); self.reserved_turns_after_active = 0;`。
  - 五大队列生命周期收口点精确约束：
    1. **`handle_cancel`**：先 `self.fail_close_pending_approvals()`、`self.drain_queued_prompts_as_cancelled()`、`self.sync_live_state_and_bump_watch()`，再若有 `harness` 则 `handle.cancel().await`；当 `harness` 随后回送 `TurnFinished` 或 `Failed` 时，`advance_turn_past_active()` 自动跳过已被取消排队项占用的轮次索引。若 `handle_cancel` 发生在尚未有 `active_run_id` 的空闲状态，队列本空无副作用。
    2. **`HarnessStreamEvent::TurnFinished`**：发射 `turn_end` -> `self.active_run_id = None` -> `self.advance_turn_past_active()` -> 若有队首则调用 `dispatch_prompt_now(..., None)`；若出队派发在发射 `UserPrompt` 前失败（`DispatchPromptError::BeforeUserPrompt(cat)`，例如熔断开启或唤醒失败），先将该队首连同剩余队列经 `drain_queued_prompts_as_cancelled()`（将队首推回队头再调用 `drain_queued_prompts_as_cancelled`）定序落盘，随后再调用 `emit_failed_delta(cat, ...)` 与 `self.turn_index = self.turn_index.saturating_add(1)` 与 `transition_session_failed`；若在发射 `UserPrompt` 之后 `handle.prompt` 失败（`DispatchPromptError::AfterUserPrompt(cat)`），先 `emit_failed_delta(cat, ...)`、`self.turn_index = self.turn_index.saturating_add(1)`，再 `drain_queued_prompts_as_cancelled()` 并 `transition_session_failed`。若无队列且 `is_dirty` 则 `flush_session_clean`。
    3. **`HarnessStreamEvent::Failed`（含下行关闭合成 `Failed`）**：`fail_close_pending_approvals_for_failure()` -> `transition_session_failed` -> `emit_failed_delta` -> `self.advance_turn_past_active()` -> `self.drain_queued_prompts_as_cancelled()` -> 清空 `harness` / `harness_events` -> `sync_live_state_and_bump_watch()`。若无队列且 `is_dirty`，在收尾时清脏？保持现有行为或注意 `handle_shutdown` 统一清脏，不对现有测试预期做意外改变（注：`emit_failed_delta` 保持会话停在失败态）。
    4. **`handle_shutdown`（宿主停机 / 空闲卸载）**：若 `self.active_run_id.is_some()` 则 `self.active_run_id = None; self.advance_turn_past_active();`，然后 `self.drain_queued_prompts_as_cancelled()`，再执行 `fail_close_pending_approvals()`、关闭 `harness`、`flush_session_clean`。
    5. **`handle_delete_shutdown`（会话硬删除）**：保持直接 `self.queued_prompts.clear()`，因为随后会立即执行全会话快照与持久 `Blob` 级联删除。

### 4. 客户端投影与工作台展示契约（`@auriga/contract-client`、`@auriga/desktop-workbench`）
- `ProjectedTimelineItem` 新增 `readonly promptStatus: UserPromptStatus | null;`。
- `historyItemToProjected` 与 `mergeDeltaIntoList` 从 `TimelineHistoryItem` / `TimelineDelta` 透传 `promptStatus ?? null`（原位更新时遵循 `mergeMode === "replace"` 覆盖、否则保留/更新）。
- `MessageCard.tsx`：当 `props.item.kind === "user_prompt" && props.item.promptStatus === "cancelled_queued"` 时：
  - 外层 `<article>` 附加 `data-prompt-status={props.item.promptStatus}` 与条件类 `tl-card-cancelled-queued`；
  - 头部 `<header class="tl-card-header">` 渲染受控状态徽章 `<span class="tl-status-badge tl-status-cancelled-queued" data-testid={`prompt-status-${props.item.itemKey}`}>已取消（未派发）</span>`；
  - 原文 `<div class="tl-card-body">` 完整保留 `parseMessageBlocks(props.item.text)` 安全渲染，零 `innerHTML`。
- `mock-transport.ts` 在 `session_prompt` 时若当前会话处于运行态（`wasRunning === true`）仅将条目压入模拟排队缓冲（不提前 `emitStreamDelta`），仅在 `session_cancel` 时按 FIFO 为模拟排队缓冲补发对应 `UserPrompt`（`promptStatus: "cancelled_queued"`, `isComplete: true`）增量帧并清零 `queuedInputs`。

## Risks / Trade-offs

- **\[风险] 取消后 `handle_cancel` 先发射 `CancelledQueued` `UserPrompt`，而前序运行回合的 `TurnFinished` 随后才到达** → **缓解措施**：`handle_cancel` 先不清除 `active_run_id` 且使用 `self.turn_index + 1 + reserved_turns_after_active` 分配后续轮次号，保证 `turn_end` 仍归属前序轮次、`CancelledQueued` 归属其后不重叠，且最终 `TurnFinished` 到达时 `advance_turn_past_active()` 越过所有已占轮次。
- **\[风险] 宿主断连后触发 `handle_shutdown` 排空队列时，队列项刚落入异步 `SnapshotWriteSink` 需要确保写盘落定** → **缓解措施**：`handle_shutdown` 在 `drain_queued_prompts_as_cancelled()` 之后执行 `snapshot_sink.flush_session_clean(&self.session_id)`，沿用既有 FIFO 写屏障顺序保证在 `shutdown_all` 排空前全部写入 `transcript.db`。
- **\[风险] 长期保留未派发提示词携带的持久 `Blob` 占用空间** → **缓解措施**：由于 `UserPrompt` 条目明确保留在会话时间线中并与 `session_blob_refs` 一一对应，用户可回看上下文且在 `session_delete_hard` 时随会话一并彻底回收，不会产生无主孤儿。

## Migration Plan

- 线协议：`promptStatus` 附带 `#[serde(default, skip_serializing_if = "Option::is_none")]`，常规已派发消息与旧版客户端/服务端完全向后兼容。
- 存储层：`transcript.db` 维持 v4 结构；历史行缺失 `promptStatus` 时反序列化为 `None`，无需执行数据库表结构迁移或数据回填。
- 回滚策略：可整批回退本功能分支提交，既有 v4 `transcript.db` 对含或不含 `promptStatus` 的 `payload_json` 均保持可读兼容。
