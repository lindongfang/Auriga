# Pitfalls

本文件是踩坑观察池（错题本），每晚或每轮复盘写入。每条按固定格式记录，便于对照修复与后续升级。

同一规则在三次不同事件中出现后，晋升到 [hard-rules.md](hard-rules.md)，并从本文件删除。迁移完成后，正式规则只保留在 `hard-rules.md` 中；再次发生同类问题时，只更新其中的对应规则和复发记录，不重新写回本文件。

**真实测试夹具的 release 标记必须有 RAII 兜底**
- 现象与后果：两个 `read-first-held` 原生 view 用例正常结束后没有写 release；dev child 一直停在 `session/load`，节点关闭时原生 replay 与 Storage 用户长期保留，曾表现为 `StorageDeadline` 和 `FinalResultSelected [Completed, Completed, Completed, Deadline, ...]`。
- 修复 commit：未提交工作区；`app/src/node/session_services/queue_read_development_tests.rs` 新增 `NativeViewFixtureRelease`，正常返回和 panic 展开都会释放夹具。
- Done right: 凡是阻塞真实子进程或原生调用的测试 release 标志都绑定 RAII guard；清理逻辑不能用“测试通常会走成功路径”作为前提。
- Seen 1× (2026-11-12)

**Node 停止不能只 seal session facade，必须 shutdown 原生 runtime**
- 现象与后果：`OwnedNodeSessionServices::seal()` 只封存上传、文档、队列与正文 facade，没有调用 `NativeRuntimeHandle::shutdown()`；即使 Node 已要求停止，原生 runtime 及 Storage 用户仍可能存活，close deadline 后错误收敛为未确认。
- 修复 commit：未提交工作区；`app/src/node/session_services.rs` 新增实际调用原生 shutdown 的关闭门，`app/src/node/lifecycle.rs` 使用同一 deadline 协调管理连接和 session services，并保留 deadline 后的原 cleanup/join 责任。
- Done right: Node owner 的停止路径必须显式关闭其原生 runtime；deadline 只能发布预算失败，不能丢弃 cleanup、把未 join 当已释放，或提前通知 Storage 用户完成。
- Seen 1× (2026-11-12)

**活动事件的验收必须绑定该事件处理后的状态**
- 现象与后果：容量验收曾用较早的缺字段事件和较晚恢复的活动状态拼出“缺字段后仍保护”的结论，后续 start 可以掩盖前一次错误清除工作。
- 修复 commit：未提交工作区；`runtime_child_source_clock_probe.rs` 在原活动锁内采集同 receipt 的投影后状态，`capacity_l6_real_capabilities.rs` 按原收据和工具 ID 核对；L6-CAP001 的受控 Red、8 项内存 Green 和独立复核保留在本 change 证据中。
- Done right: 验证事件的效果时，将事件身份和它自身处理后的状态一起固定；阶段末的当前状态只能作为附加检查，不能替较早事件补证。
- Seen 1× (2026-11-17)

**撤回后的重新候选检查必须保留原操作历史**
- 现象与后果：真实容量验收入口在确认关闭操作已 Withdrawn 后，复用“没有任何历史关闭操作”的首次资格检查，导致 CP011/CP032 后续流程必然被原撤回记录阻断。
- 修复 commit：未提交工作区；`capacity_l6_real_boundary.rs` 使用专用检查，绑定原操作、成员、来源与代际，拒绝其他未协调操作，并核对新活动结束后的接收及候选计时。L6-ENTRY001 保留旧调用链、受控 Red 和 3 项本地回归。
- Done right: 复用状态检查前核对它的历史前提；从撤回或失败状态继续运行时，验证原记录和新的资格，不通过删除历史或放宽首次检查来绕过。
- Seen 1× (2026-11-17)

**重放响应后同批次 `+0ms` 实时通知会将快照顶层 `read_mode` 降为 `ReplayIncomplete`**
- 现象与后果：`codex-acp 2.5.0` 在 `session/resume` 连续恢复期间会在重放响应同一 stdout 批次尾部紧随发出 `+0ms` 实时 `subagent_update`，且复合子帧（`${encodeURIComponent(root)}:subagent:${encodeURIComponent(threadId)}`）可能先于父 `subagent_update` 到达；这导致 `TargetSnapshot` 顶层 `descriptor.mode` 被 `JoinState::UnassociatedSegments` 翻转为 `ReplayIncomplete`，即便 `publications[0]`（主读取视角）已完整重放，也误阻断后续基于完整重放的分支判定。
- 修复 commit：`e40e735dbb5cfd8a601a9752243fa6857ada2dd2`；在 `app/src/application/shared_views/source.rs`、`app/src/application/shared_views/reader.rs`、`app/src/application/shared_views/reader/original_read.rs`、`app/src/adapters/acp/native_views.rs` 与 `app/src/node/native_views.rs` 引入并统一使用 `principal_replay_complete()` 判断主视角重放完成度，并在 `app/src/adapters/acp/transport/reader.rs` 与 `app/src/adapters/acp/native_views/replay.rs` 通过 `is_composite_subagent_of` 提前将前置复合子帧纳入重放窗口。
- Done right: 判定主会话是否完成标准重放时以主读取发布（`principal_replay_complete()`）为依据，不将同批尾随或未及关联的边缘扩展通知降格视为主重放失败；重放窗口匹配必须覆及先到的标准复合子会话标识。
- Seen 1× (2026-11-22)

**异步父子边落库与 `0ms` 子会话权限请求到达存在归属竞态**
- 现象与后果：ACP 对端发出 `subagent_update` 建立子关系后若紧接着（`0ms` 间隔）发出该子会话的 `session/request_permission`，`source_tree` 经后台任务异步写入 `node_session_parents` 可能尚未提交，导致审批目录或请求归属反查找不到所属根目标而丢单或误拒。
- 修复 commit：`e40e735dbb5cfd8a601a9752243fa6857ada2dd2`；在 `app/src/application/native_dispatch/source_tree.rs` 提供 `reconcile_tree_observations` / `flush_source_tree_observations` 在途落库刷新屏障，并在 `app/src/application/native_dispatch/approval_inventory.rs`、`app/src/application/native_dispatch/approval_association.rs`、`app/src/application/native_dispatch/approval_repair.rs` 与 `app/src/application/native_dispatch/read_source.rs` 于查询 `node_session_parents` 前显式等待对应建边落库完成。
- Done right: 凡是将拓扑/关系边异步落库又随后依赖 SQLite 查询完成鉴权、子关系校对或审批路由的链路，必须在读路径显式等待该边在途写操作刷新屏障，并通过 `0ms` 连发真实节点测试覆盖竞态窗口。
- Seen 1× (2026-11-22)

**转录缓存按页切片仅回溯页内同锚点会遗漏跨页 `subagent_update` 身份种子**
- 现象与后果：`app/src/transcript_cache/store/history.rs::page_records` 从展示快照按页构造回放流时，若仅回捞页内工具/委派锚点同身份的早期记录，当 `subagent_update` 发生在较早轮次（`< start`）或跨序轮次（`> end`）而跟进 `CollabAgent` 委派 `tool_call` 落在当前查询页内时，私有 `IndexedJournal` 会因缺失可靠 `Subagent` 种子而将该委派卡片退化投影为普通 `Tool`。
- 修复 commit：`f6ac88f771c06ce307738efa271e7044d4838005`；`app/src/transcript_cache/store/history.rs::page_records` 对存在候选委派的查询页追加跨页 `Subagent` 种子，将 `< start` 种子置入 `prior_tool_anchors` 并严格将 `> end` 种子置入 `tool_updates` 末尾，既恢复 `known_subagents` 识别，又避免未来页 `Subagent` 锚点误漏入当前页或破坏 `first_revision < floor` 窗口不变量。
- Done right: 从持久快照切片重建局部重放上下文时，跨条目状态提升所依赖的前置/跨序身份声明必须作为种子锚点注入重建流，且 `< start` 与 `> end` 种子须严格分置于各自重放边界槽位。
- Seen 1× (2026-11-22)

**显式释放临时上传条目的即刻回收不得破坏重复 `input.upload.release` 幂等性**
- 现象与后果：将 `input.upload.release` 从标记 `EntryPhase::Released` 改为直接从 `Table.entries` 删除键值对后，虽然即刻释放了内存表项，但客户端重复发送相同 `uploadId` 的 `release` 请求会因查不到键返回 `UploadError::BodyUnavailable` 而导致既有幂等测试失败。
- 修复 commit：`4560741c8979c7462f4ba215c295d2adc67bf5e8`；`app/src/node/input_upload.rs` 保留即刻从 `entries` 移除以消除泄漏，并在连接私有的 `Table` 内增设上限 64 条、随连接封存或目标清理同步回收的有界队列 `released_inputs` / `released_catalogs` 供二次 `release` 幂等命中。
- Done right: 对显式释放后须即刻回收存储槽位又要求多次调用幂等的资源标识，采用随作用域生命周期自动 Bounded 的近期已释放记忆窗口，而非在原资源池保留占位条目或牺牲幂等语义。
- Seen 1× (2026-12-01)

**冷态分页快照流拦截自定义视图状态帧前必须优先处理，避免与缓存降级契约冲突**
- 现象与后果：在分页加载路径中若遇到本地无剩余记录或远端返回 `not_found`，若未按 `ReadReason::ExplicitRefresh` 与既有缓存加载边界分流处理，`ExplicitRefresh` 遇到已外部删除会话的 `ViewError::NativeSessionNotFound` 会退化为旧缓存降级分支，或反过来在仅瞬时断连时误伤 `STC-008` 缓存首包回退。
- 修复 commit：`4560741c8979c7462f4ba215c295d2adc67bf5e8`；在 `app/src/node/native_views/history.rs` 拆分 `history_authorized()` 与 `probe_cold_explicit_refresh_not_found()`，在冷态分页遇到 `ExplicitRefresh` 时精确探测远端，并在 `history()` 入口统一识别 `ViewError::NativeSessionNotFound` 同步擦除本地快照，其余瞬时异常完整保留既有 `transcript_cache` 回退路径。
- Done right: 扩展远端删除确认语义时必须在阅读授权分支隔离区分“明确远端已删除（`occupied == false && not_found == true`）”与“瞬时不可达”，严禁混用同一错误降级路径破坏既有缓存连续性保证。
- Seen 1× (2026-12-01)

**长链路端到端验收触及单管理 WSS 连接限流时应分段新建连接而非放宽安全阈值**
- 现象与后果：`app/src/management_ws.rs` 对单条管理 WSS 连接执行每 60 秒 120 条命令限流并触发 `4429` 断开重连；在单个高密度多步端到端场景（如 `SDL-015` Step 1–4 连续执行建话、上传/队列、删除、显式刷新与维护）中可能在 ~9 秒内跑满 120 条命令导致测试后续步骤进入 60 秒重连等待。
- 修复 commit：`4560741c8979c7462f4ba215c295d2adc67bf5e8`；在 `clients/web/tests/e2e/session-data-lifecycle.mjs` 阶段切换处通过 `browserA.reload()` 获取全新 WSS 会话继续 Step 4 校验，保持服务端限流防线零放宽。
- Done right: 面对端到端驱动触发的服务端真实安全限流，通过在合理业务阶段重连或切页分离压测配额解决，严禁为了迎合单个集成脚本调高节点安全上限。
- Seen 1× (2026-12-01)
