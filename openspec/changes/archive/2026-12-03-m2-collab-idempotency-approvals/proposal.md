# Proposal: M2-1 多端协同、两级有界幂等、严格权限审批与临时 Blob 租约旁路

## Why

Milestone 1 已交付三平台 7-Crate 底座与单客户端无头单会话闭环，但尚未打通多端免顶号协同、跨重启与在途指令的 `(clientId, requestId)` 两级有界幂等、连接撤销主动踢出、Harness 反向权限审批的先到唯一裁决与最小审计，以及上行大载荷临时 `Blob` 租约旁路。按 [演进路线图](https://github.com/lindongfang/Auriga/blob/1bba6602b9892d7f8780f807bef446611061b2b6/docs/roadmap.md) 将 Milestone 2 拆分为 M2-1、M2-2、M2-3 推进，本变更作为 M2-1 率先补齐控制面协同、幂等、审批与临时 `Blob` 底座。

## Success Criteria

- `SC1`（协议契约扩展与跨端同步）：`auriga-contract` 新增 `ApprovalDecide` 与 `BlobLeaseRelease` 强类型指令、ACP 权限选项原样透传 DTO（以 `String` 承载原始 JSON 片段，保持 `auriga-contract` 零新增外部运行时依赖且公开 DTO 零 `serde_json::value::RawValue` 暴露，维持已有 `serde`+`serde_json` 同步帧编解码边界）、`TimelineDelta` 可选审批卡载荷与 `SessionSummary.queuedInputs`（向后兼容已有 v1 线上样本），`ts-rs` 导出与 `@auriga/contract-client` 严格类型编译全绿。
- `SC2`（`control.db` v2 迁移与两级有界幂等）：`control.db` 通过在线备份 + 单事务从 v1 升级至 v2（新增 `command_idempotency` 与 `approval_audit` 表，全新空库直接建齐 v2），`ControlStore` 与 `InMemoryControlStore` 语义一致；按 `ConnectionGrant` 派生权威 `clientId`，支持 `Persistent`/`Ephemeral` 静态分级、规范化 SHA-256 载荷摘要、原子同步占位下的在途并发去重、同键同参重放、同键异参 `InvalidRequest` 冲突拒绝及窗口静默清理。
- `SC3`（连接撤销、动态 `Watch` 与多连接免顶号队列）：`TrustGate` 撤销或重配对推进代际时，连接注册表主动向受影响连接下发 `Goodbye` 并断连（含 `Lagged` 兜底扫除）；多个持有 `SessionWriteToken` 的连接可免顶号并发向同一会话入队提示词与提交审批，由唯一 `SessionActor` 串行排队，且 `WatchUpdate` 随运行、队列与待决审批状态变化递增 `revision` 动态推送。
- `SC4`（严格权限审批与最小审计脱敏）：打通下行 ACP `session/request_permission` 至 `SessionActor`，原样透传全部 `PermissionOption`/`optionId` 与扩展上下文；强制 `SessionWriteToken` 鉴权（`LocalAdmin` 与 `RemoteNotifier` 拒绝），多连接抢批先到唯一裁决生效并拒绝后到者；校验伪造 `optionId` 返回 `InvalidRequest`；`control.db` 原子记录不含敏感正文的审批来源最小审计后方回送 Harness；会话取消或宿主停机时未决审批一律失败关闭返回 `Cancelled`。
- `SC5`（上行临时 `Blob` 租约旁路与孤儿清理）：`auriga-transcript` 落地单附件字节上限校验、临时 `Blob` 不覆写防碰撞落盘、归属校验原子转正、幂等显式释放及按连接/TTL 清理；通过新增 `auriga-control-plane::ports::blob::BlobLeasePort` 维持控制面与 `auriga-transcript` 零依赖；`SessionPrompt` 携带非法/过期/越权 `blobId` 拒绝入队，归属客户端全部连接归零断开时自动清理未转正临时附件。
- `SC6`（全仓门禁与无退化）：严守 7-Crate 工作区依赖方向、控制面四层单向目录静态门禁、13 个防伪造令牌 `compile_fail` doctest 与脱敏日志零泄漏断言；明确排除多子 Agent 派生、`session_subagents` 侧表、轮次分页、Pi 兼容、3600s 空闲卸载、外部原生会话接入、归档硬删除与 `auri backup`（留待 M2-2 / M2-3）。

## What Changes

- **协议契约（`auriga-contract` & `@auriga/contract-client`）**：扩展 `CommandPayload`/`CommandResponse`（`ApprovalDecide`、`BlobLeaseRelease`）、`PermissionOptionWire`、`PermissionDecisionInput`、`ApprovalCardPayload` 与 `SessionSummary.queuedInputs`，更新 v1 样本与 `contract.ts`。
- **展示快照与 Blob 存储（`auriga-transcript`）**：为 `blobs` 元数据记录归属 `owner_client_id`，新增临时 `Blob` 写入限流（默认 16 MiB）与冲突防覆写、原子校验转正、幂等释放与按连接批量清理。
- **核心控制面（`auriga-control-plane`）**：新增 `ports::blob::BlobLeasePort`；扩展 `ControlStore` 与 `HarnessPort`；`TrustGate` 暴露认证代际失效广播；`domain::ops` 落地静态持久分级与两级有界幂等服务（含原子占位防在途重入）；`domain::session_hub` 落地严格权限审批裁决与多端免顶号结构化输入队列；`ingress` 落地设备撤销主动 `Goodbye`、动态 `Watch` 推送与连接归零清理临时 `Blob`。
- **宿主与测试基建（`auriga-host`）**：`SqliteControlStore` 实施 v1 → v2 在线备份与单事务迁移及新库直接初始化至 v2；`HostHarnessAdapter` 桥接 `permission_handler`；新增 `HostBlobLeaseAdapter` 并装配周期 TTL 清理任务；扩展 `mock_acp_harness`、`InProcessProtocolClient` 及端到端集成测试。

## Capabilities

### New Capabilities

- `permission-approvals`: 严格权限审批端到端行为契约（ACP `PermissionOption`/`optionId` 原样透传、先到唯一裁决、伪造选项拒绝、取消/停机失败关闭、最小审计不含敏感正文）。

### Modified Capabilities

- `client-protocol`: 新增审批裁决与临时 `Blob` 释放强类型指令契约、`TimelineDelta` 可选审批卡与 `SessionSummary.queuedInputs` 兼容演进及 TypeScript 同步。
- `control-store`: 新增 `control.db` v1→v2 在线备份与只前进迁移、持久命令幂等存储及审批来源最小审计端口。
- `session-execution`: 新增连接注册表设备撤销主动 `Goodbye`、动态 `Watch` 状态推送、`(clientId, requestId)` 两级有界幂等与在途防重、多连接免顶号共享输入队列及 `BlobLeasePort` 租约接入。
- `session-transcript`: 新增上行临时 `Blob` 单附件字节硬上限、防覆写冲突拦截、归属校验原子转正、幂等显式释放及按连接/TTL 孤儿清理。
- `host-daemon`: 新增宿主双向权限审批桥接、`BlobLeasePort` 装配、多客户端并发抢批与跨重启幂等端到端闭环。

## Impact

- 影响目录：`crates/contract/`、`crates/transcript/`、`crates/control-plane/`、`crates/host/`、`clients/packages/contract-client/src/generated/contract.ts`、`clients/tests/`、`docs/dependencies.md`。
- 依赖影响：全部复用根 [Cargo.toml](../../../../Cargo.toml) 已有锁定依赖（`sha2` / `serde_json` 接入 `auriga-control-plane` 均属根工作区已锁定版本，并随 WP2 同步登记至 [技术选型与依赖合规](../../../../docs/architecture/dependencies.md) 允许模块列表，零新增外部 Crate，不改变 7-Crate 单向依赖拓扑）。

## Exploration

- 路线图拆分与能力边界以 [演进路线图](https://github.com/lindongfang/Auriga/blob/1bba6602b9892d7f8780f807bef446611061b2b6/docs/roadmap.md) 及用户确认启动 **M2-1** 为准；相关架构取舍遵循 [ADR-0001](../../../../docs/architecture/decisions.md)、[ADR-0005](../../../../docs/architecture/decisions.md)、[ADR-0007](../../../../docs/architecture/decisions.md)、[ADR-0008](../../../../docs/architecture/decisions.md)、[ADR-0011](../../../../docs/architecture/decisions.md)、[ADR-0012](../../../../docs/architecture/decisions.md)、[ADR-0013](../../../../docs/architecture/decisions.md)、[ADR-0014](../../../../docs/architecture/decisions.md) 与 [ADR-0017](../../../../docs/architecture/decisions.md)。
- 复核 [领域术语表](../../../../docs/architecture/glossary.md)：全部术语（`Run`、主会话、授权凭证 `ConnectionGrant`、展示快照 `transcript`、`Blob`、安全失败关闭）与规范保持一致，无需新增或修改 ADR。
