# Proposal: Milestone 2-2 主子会话树、展示快照侧表与 Pi Harness 兼容

## Why

Milestone 2-1 已落地多端协同、两级幂等、严格权限审批与上行临时 `Blob` 租约旁路，但当前主会话仅能承载单线执行：缺乏主子会话树协同与 `0ms` 子审批无竞态裁决，展示快照库缺少 `session_subagents` 侧表与主/子隔离轮次分页能力，控制面缺少零进程拉起的历史只读指令，且下行 ACP 驱动尚未建立完整的 Pi Harness 无版本绑定兼容契约。为完成 [演进路线图](https://github.com/lindongfang/Auriga/blob/1bba6602b9892d7f8780f807bef446611061b2b6/docs/roadmap.md) Milestone 2 承上启下的核心控制面能力，需要一次性打通从契约、ACP 驱动、`transcript.db` v2 侧表到控制面唯一根 `SessionActor` 与宿主适配的全链路闭环。

## Success Criteria

- **用户需求**：推进 Milestone 2-2（`m2-subagent-tree-pi-compat`），在 M2-1 已归档基础上交付主子会话树协同、`session_subagents` 侧表与轮次分页、多子 Agent 交错输出索引合并与慢流恢复、Pi Harness 兼容及子 Agent ACP 能力。
- **SC1（契约与跨端 TS 同步）**：扩展 `TimelineDelta`、`ApprovalCardPayload` 等结构承载可选 `subagentSessionId` 与 `SubagentDelegationPayload`（前向兼容旧版省略），新增 `SessionHistoryPage` 与 `SessionSubagentsList` 强类型只读指令与响应，完成 `v1` 线上样本回归与 `contract.ts` 自动同步防漂移。
- **SC2（主子会话树共驻与 `0ms` 子审批）**：整棵主子会话树共驻同一根 `SessionActor` 并共享唯一 `SessionEventSequencer`，仅依据可靠非空原生子会话 ID 建立子会话与父步骤委派关联（仅有工具结果绝不伪造子会话），同一子身份多次委派独立保留互不覆盖；子 Agent 发起的权限审批经内存同步路由 **0ms** 登记不丢单，`approval_audit` 记录脱敏子会话来源，支持先到唯一裁决与父取消连带 fail-close。
- **SC3（`transcript.db` v2 侧表、隔离分页与首屏基线）**：`transcript.db` 无损迁移至 v2，同事务维护 `session_subagents` 侧表与带 `subagent_session_id` 的 `transcript_events`，硬删除级联回收空间；支持主会话倒序/子会话正序隔离轮次分页与 O(1) 侧表查询，命中有效快照首屏查询 **≤ 200 ms** 且 **0 次拉起 Harness 进程**。
- **SC4（交错合并与 `StreamLagged` 恢复闭环）**：多子 Agent 并行交错输出经 `IndexedStreamCoalescer` 按 `anchorSeq` 跨帧原位合并后仍完整保留子会话归属与委派元数据；慢连接触发 `StreamLagged` 后可通过只读快照分页补齐并携新水位重续 `CursorStream`。
- **SC5（Pi Harness 无版本绑定兼容与 L6 留痕）**：`auriga-harness-driver` 保持零 `auriga-contract` 依赖，保留 `agentInfo` 与能力协商观测，支持通过外部标准 ACP 入口接入 Pi（不绑定版本号、不将 Pi RPC 或隐式 Shell 当 ACP；非 ACP 输出立即拒连回收；未声明客户端委托如 `fs/*` 严格回送 `-32601` 而不破坏其他能力）；提供可配置真实 Codex / Pi ACP L6 探针（缺适配器时如实记 `not-run`）。

## What Changes

- **协议契约（`auriga-contract` + `@auriga/contract-client`）**：新增 `SubagentStatus`、`SubagentDelegationPayload`、`TurnPageDirectionWire`、`SubagentIndexEntry`、`TimelineHistoryItem`、只读历史分页指令 `SessionHistoryPage` 与子会话列表指令 `SessionSubagentsList`；扩展 `TimelineDelta` 与 `ApprovalCardPayload` 可选子会话字段；更新样本与 `contract.ts`。
- **下行 ACP 驱动（`auriga-harness-driver`）**：扩展 `InitializeResult.agent_info` 与连接级协商摘要 `AcpNegotiatedInfo`；完整透传连接上多 `sessionId` 的通知与审批请求，强化 Pi 外部 ACP 服务端兼容性（未知委托 `-32601` 隔离与非 ACP 输出快败回收）。
- **展示快照库（`auriga-transcript`）**：升级至 Schema v2（含 `v1 -> v2` 单事务迁移与高版本只读拒启），新增 `session_subagents` 侧表及索引、`transcript_events.subagent_session_id`/`delegation_json`、同事务 upsert、硬删除级联回收及 `query_turns_page_scoped` / `list_subagents` 只读 API。
- **核心控制面（`auriga-control-plane`）**：在 `ports::snapshot` 新增只读端口 `SnapshotReadSource`（保持与 `auriga-transcript` 物理零依赖）及非清脏预刷方法；扩展 `ports::harness` 与 `ApprovalAuditRecord`；在唯一根 `SessionActor` 实现主子会话树定序、多层嵌套子步骤与 `0ms` 子审批；修复 `ingress::session` `AnchorMeta` 合并保留子会话元数据；在 `app` 与 `domain::ops` 落地 `SessionHistoryPage` / `SessionSubagentsList` 只读编排（`ClientReadToken` 鉴权 + `CommandDurability::Ephemeral` 内存瞬态幂等 + 零进程拉起）。
- **宿主装配与跨端验收（`auriga-host`）**：`SqliteControlStore` 迁移至 v3 补齐 `approval_audit.subagent_session_id`；`HostSnapshotReadAdapter` 实现 `SnapshotReadSource`（`HostSnapshotWriteAdapter` 实现 `flush_pending_keep_dirty`）；`HostHarnessAdapter` 解析主/子会话事件、子审批来源与 `AURIGA_PI_ACP_CMD` 注册；升级 `mock_acp_harness` 并新增 M2-2 端到端集成测试、Release 200ms 首屏基准与真实 Codex/Pi ACP L6 探针。

## Capabilities

### New Capabilities
无

### Modified Capabilities
- `client-protocol`: 扩展 `TimelineDelta`、`ApprovalCardPayload` 可选子会话与委派载荷，新增 `SessionHistoryPage`、`SessionSubagentsList` 强类型只读指令及前向兼容样本同步。
- `acp-driver`: 增强 `initialize` 的 `agentInfo`/能力摘要保留、多 `sessionId` 通知/审批无损透传，以及 Pi 外部标准 ACP 服务端无版本绑定接入与未声明委托 `-32601` 隔离边界。
- `session-transcript`: `transcript.db` Schema v2 升级、新增 `session_subagents` 侧表与索引、支持主/子会话隔离轮次分页与 O(1) 子委派查询，以及硬删除级联空间回收。
- `session-execution`: 整棵主子会话树共驻唯一根 `SessionActor`、可靠身份委派约束、多子交错索引合并保真、`StreamLagged` 快照分页补齐续传，以及零进程拉起的历史只读指令编排。
- `permission-approvals`: 子 Agent 反向权限审批经唯一根 `SessionActor` 实现 0ms 内存同步登记与抢批唯一裁决，父会话取消/停机连带 fail-close，审计记录追溯可选 `subagent_session_id`。

## Impact

- **受影响 Crate / Package**：`auriga-contract`、`auriga-harness-driver`、`auriga-transcript`、`auriga-control-plane`、`auriga-host`、`@auriga/contract-client`（`auriga-platform` 与 `auriga-remote-gateway` 不改动）。
- **依赖方向与门禁**：`auriga-harness-driver` 保持零 `auriga-contract` 依赖；`auriga-control-plane` 与 `auriga-transcript` 保持互不依赖；不新增第三方依赖或修改 `Cargo.toml` 外部依赖表。
- **数据库兼容**：`transcript.db` 从 v1 升至 v2、`control.db` 从 v2 升至 v3（遵循在线备份与只前进单事务迁移，高版本继续只读拒启）。
- **前置/后续关系**：承接 M2-1（已归档）；完成后为 M2-3（`3600s` 空闲卸载、外部原生会话只读浏览与 `auri backup`）与 M3 桌面工作台时间线子步骤展开提供完整控制面与快照底座。

## Exploration

- **已确认设计依据**：
  - 主子会话树共驻唯一根 `SessionActor`、`0ms` 子审批零跨库查表、先到唯一裁决、多子交错 `IndexedStreamCoalescer` 合并、默认不限流人工会话及 `transcript.db` 永久保留不淘汰均已在 [overview.md](../../../../docs/architecture/overview.md)、[后端架构](../../../../docs/architecture/backend/overview.md)、[protocol.md](../../../../docs/architecture/protocol.md) 与 [ADR-0017](../../../../docs/architecture/decisions.md) 定案。
  - `session_subagents` 侧表、父会话默认倒序 / 子会话在父步骤内正序分页、多次委派保留同一子身份不互相覆盖及 Pi 无版本绑定外部 ACP 接入约束已与 [roadmap.md](https://github.com/lindongfang/Auriga/blob/1bba6602b9892d7f8780f807bef446611061b2b6/docs/roadmap.md) 及 [glossary.md](../../../../docs/architecture/glossary.md) 复核对齐。
- **环境与已知边界**：
  - 本机（Windows 11）已探测到 `pi.ps1` 与 `codex.exe`，但目前未配置 `AURIGA_CODEX_ACP_CMD` 或 `AURIGA_PI_ACP_CMD` 外部标准 ACP 适配器；自动化验收使用编译的确定性跨进程模拟 ACP 桩覆盖，真实 L6 探针通过可配置环境变量触发（缺失时显式 `panic!` 防假阳性并如实记 `not-run`）。
- **新增 ADR 需求**：无（全部实现均落入既有 ADR-0001～0018 架构边界内）。
