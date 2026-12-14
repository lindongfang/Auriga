# client-protocol 长期验收套件

- 对应长期规格：openspec/specs/client-protocol/spec.md
- Stable IDs: PROT-001, PROT-002, PROT-003, PROT-004, PROT-005, PROT-006, PROT-007, PROT-008, PROT-009, PROT-010, PROT-011, PROT-012, PROT-013, PROT-014, PROT-015, PROT-016, PROT-017, PROT-018, PROT-020, PROT-021, PROT-022, PROT-023, PROT-024, PROT-025, PROT-026, PROT-027, PROT-028, PROT-029, PROT-030, PROT-032, PROT-033, PROT-034, PROT-035, PROT-036, PROT-037, PROT-038, PROT-039, PROT-040, PROT-041, PROT-042, PROT-043, PROT-044, PROT-045, PROT-046, PROT-047, PROT-048, PROT-049, PROT-050, PROT-051, PROT-052, PROT-053, PROT-054, PROT-055, PROT-056, PROT-057, PROT-058, PROT-059, PROT-060, CRT-001, CRT-002, CRT-003, CRT-004, CRT-005, CRT-006, CRT-007, CNO-001, CNO-002, CNO-003, CNO-004, CNO-005, CNO-006, WGIT-005, WGIT-006, IMB-013, IMB-014, IMB-018, IMB-019, IMB-020
- Source definitions: openspec/changes/archive/2026-12-02-m1-headless-session-loop/tests.md, openspec/changes/archive/2026-12-02-m1-platform-and-contract/tests.md, openspec/changes/archive/2026-12-03-m2-collab-idempotency-approvals/tests.md, openspec/changes/archive/2026-12-03-m2-lifecycle-external-backup/tests.md, openspec/changes/archive/2026-12-03-m2-subagent-tree-pi-compat/tests.md, openspec/changes/archive/2026-12-04-m4-keyvault-trust-and-pairing/tests.md, openspec/changes/archive/2026-12-05-agy-acp-runtime-guardrails/tests.md, openspec/changes/archive/2026-12-05-m4-remote-gateway-and-tls/tests.md, openspec/changes/archive/2026-12-05-m5-notifier-ui-and-schema-probe/tests.md, openspec/changes/archive/2026-12-05-m5-remote-notifier-and-hpke/tests.md, openspec/changes/archive/2026-12-05-transcript-tiered-compaction-and-storage-ops/tests.md, openspec/changes/archive/2026-12-06-codex-superset-control-plane/tests.md, openspec/changes/archive/2026-12-06-contract-workbench-c01/tests.md, openspec/changes/archive/2026-12-06-contract-workbench-c02/tests.md, openspec/changes/archive/2026-12-06-driver-model-permission-switch/tests.md, openspec/changes/archive/2026-12-06-elicitation-barrier-b06/tests.md, openspec/changes/archive/2026-12-06-fix-queued-prompt-lifecycle/tests.md, openspec/changes/archive/2026-12-06-pairing-role-downgrade-b08/tests.md, openspec/changes/archive/2026-12-07-contract-cleanup-cln01/tests.md, openspec/changes/archive/2026-12-07-control-session-init-config-cp01/tests.md, openspec/changes/archive/2026-12-08-host-create-directory-388/tests.md, openspec/changes/archive/2026-12-08-host-list-directories-356/tests.md, openspec/changes/archive/2026-12-09-contract-p3-c1-421/tests.md, openspec/changes/archive/2026-12-10-p3-qa1-harness-alignment-428/tests.md, openspec/changes/archive/2026-12-11-acp-url-elicitation-reverse-notice-420/tests.md, openspec/changes/archive/2026-12-12-harness-capabilities-session-options-498/tests.md, openspec/changes/archive/2026-12-13-harden-protocol-boundaries/tests.md, openspec/changes/archive/2026-12-13-normalize-extension-wire-values/tests.md, openspec/changes/archive/2026-12-13-rename-contract-to-protocol/tests.md, openspec/changes/archive/2026-12-14-consolidate-client-runtime/tests.md, openspec/changes/archive/2026-12-14-extract-client-node-access/tests.md, openspec/changes/archive/2026-12-14-harden-workspace-git/tests.md, openspec/changes/archive/2026-12-14-integrate-main-backend/tests.md

## 需求关联

| 长期规格路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| openspec/specs/client-protocol/spec.md | 统一顶层协议帧联合与长度前缀硬上限编解码 | 统一帧联合往返序列化与判别字段对齐 | PROT-001 |
| openspec/specs/client-protocol/spec.md | 统一顶层协议帧联合与长度前缀硬上限编解码 | 长度头超过 256 KiB 硬上限或为零时拒绝分配内存 | PROT-002 |
| openspec/specs/client-protocol/spec.md | 统一顶层协议帧联合与长度前缀硬上限编解码 | 单订阅拒绝帧携带分类错误与消息往返对齐 | PROT-008 |
| openspec/specs/client-protocol/spec.md | 首批强类型宿主管控与单会话指令契约 | 强类型指令与对应结果响应序列化校验 | PROT-003、PROT-011、PROT-012 |
| openspec/specs/client-protocol/spec.md | 主子会话树结构化模型与只读分页契约 | 子 Agent 状态、分页方向枚举前向兼容与往返序列化 | PROT-011、PROT-012 |
| openspec/specs/client-protocol/spec.md | 协议加法演进与安全枚举失败关闭兜底 | 含未知扩展字段与未知非安全枚举值的前向兼容解析 | PROT-004 |
| openspec/specs/client-protocol/spec.md | 协议加法演进与安全枚举失败关闭兜底 | 未知客户端形态与未知权限范围失败关闭 | PROT-005、PROT-056 |
| openspec/specs/client-protocol/spec.md | 协议加法演进与安全枚举失败关闭兜底 | 排队取消用户提示状态枚举前向兼容、省略兼容及跨端契约同步 | PROT-025 |
| openspec/specs/client-protocol/spec.md | 线上协议样本回归与跨端 TypeScript 契约同步 | v1 线上消息样本全量解析与 TypeScript 契约漂移检测 | PROT-006、PROT-007、PROT-054、PROT-058 |
| openspec/specs/client-protocol/spec.md | 严格权限审批与临时 Blob 租约强类型指令契约 | 新增指令、审批卡载荷序列化及 TypeScript 契约同步验证 | PROT-009、PROT-010 |
| openspec/specs/client-protocol/spec.md | 会话管理、外部原生会话与宿主在线备份强类型指令契约 | 新增七类强类型指令往返序列化、旧版兼容与 TypeScript 同步 | PROT-013 |
| openspec/specs/client-protocol/spec.md | 设备信任管理强类型指令、配对状态快照与脱敏断言契约 | 设备管理指令、PairedDevices 快照往返序列化与旧版样本兼容 | PROT-014 |
| openspec/specs/client-protocol/spec.md | 设备信任管理强类型指令、配对状态快照与脱敏断言契约 | TypeScript 契约生成逐字一致与前端强类型传输映射同步 | PROT-015 |
| openspec/specs/client-protocol/spec.md | 远程网关热插拔与待审配对请求强类型指令契约 | 远程网关与配对请求六类指令往返编解码、旧样本兼容及配对码脱敏 | PROT-016 |
| openspec/specs/client-protocol/spec.md | 远程网关热插拔与待审配对请求强类型指令契约 | TypeScript 契约逐字同步与前端六类指令强类型推导校验 | PROT-017 |
| openspec/specs/client-protocol/spec.md | 节点存储账单查询与冷态瘦身强类型指令契约 | 存储账单与瘦身指令往返编解码、旧样本兼容及未知软水位枚举兜底 | PROT-018 |
| openspec/specs/client-protocol/spec.md | 节点存储账单查询与冷态瘦身强类型指令契约 | TypeScript 契约逐字同步与前端存储指令强类型推导校验 | PROT-018 |
| openspec/specs/client-protocol/spec.md | Harness 运行时健康、风控熔断契约与本机管理指令 | 风控枚举前向兼容、旧版 `HostDoctorSummary` 兼容与指令授权裁剪 | PROT-020、PROT-021、PROT-038 |
| openspec/specs/client-protocol/spec.md | 推送目标自助绑定强类型指令与定长 HPKE 摘要明文契约 | 推送绑定指令、摘要明文与扩展字段往返序列化及旧版兼容与脱敏 | PROT-022 |
| openspec/specs/client-protocol/spec.md | 推送目标自助绑定强类型指令与定长 HPKE 摘要明文契约 | TypeScript 契约零漂移与新增推送指令双向类型推导 | PROT-023 |
| openspec/specs/client-protocol/spec.md | 公开协议版本化 JSON Schema 单一真源导出与防漂移门禁 | 公开协议 JSON Schema 导出逐字一致、样本兼容校验及生产零新依赖 | PROT-024、PROT-048、PROT-049、PROT-050、PROT-052 |
| openspec/specs/client-protocol/spec.md | 协议加法演进与安全枚举失败关闭兜底 | 排队取消用户提示状态枚举前向兼容、省略兼容及跨端契约同步 | PROT-025 |
| openspec/specs/client-protocol/spec.md | `HarnessCapabilities` 能力协商契约与运行视图扩展 | 能力清单向后兼容往返与旧版样本解码 | PROT-026、PROT-030、IMB-013 |
| openspec/specs/client-protocol/spec.md | 会话超集控制指令与原生反馈响应契约 | 超集指令、审查目标与省略新字段旧样本编解码 | PROT-027 |
| openspec/specs/client-protocol/spec.md | 结构化文件 Diff（Blob 旁路引用）与 Token 缓存遥测时间线契约 | Diff 与 Token 遥测往返、旧版样本兼容及 TypeScript 契约零漂移 | PROT-028、PROT-029、PROT-049、PROT-051 |
| openspec/specs/client-protocol/spec.md | 会话重命名与运行配置动态切换强类型指令契约 | `session_rename` 与 `session_config_update` 往返序列化、脱敏调试与控制面占位鉴权 | PROT-030、SESS-025、PROT-036、PROT-037、IMB-013、IMB-016 |
| openspec/specs/client-protocol/spec.md | Git Worktree 隔离生命周期字段与 2A 配对最小权限降级契约 | Worktree 与 `grantedRole` 向后兼容、失败关闭及跨端 TS/Schema 零漂移 | PROT-032 |
| openspec/specs/client-protocol/spec.md | 单向只读任务规划清单时间线契约 | `PlanChecklist` 编解码、旧版省略兼容、脱敏 `Debug` 与流合并透传 | PROT-033 |
| openspec/specs/client-protocol/spec.md | 多子题结构化提问卡与单次裁决强类型指令契约 | `ElicitationCard` 与 `elicitation_respond` 往返编解码、闭合裁决失败关闭、脱敏与控制面占位鉴权 | PROT-034 |
| openspec/specs/client-protocol/spec.md | 严守 `256 KiB` 硬上限的工作区文件列表与内联加 Blob 源码读取契约 | 工作区文件列表、`workspace_read_file` 内联与 Blob 旁路双模式、脱敏、权鉴及跨端零漂移 | PROT-035、DAEM-030、DAEM-032、PROT-039 |
| openspec/specs/client-protocol/spec.md | 受控宿主机目录浏览强类型指令契约 | `host_list_directories` 往返编解码、路径脱敏、写令牌鉴权及 42 变体跨端零漂移 | PROT-040 |
| openspec/specs/client-protocol/spec.md | 受控宿主机目录创建强类型指令契约 | `host_create_directory` 往返编解码、路径脱敏、写令牌鉴权、细化错误透传及 43 变体跨端零漂移 | PROT-041 |
| openspec/specs/client-protocol/spec.md | 回合静默软提示实时状态契约 | `TurnIdleWarningPayload` 与 `SessionSummary.idleWarning` 往返编解码及旧版兼容 | PROT-042 |
| openspec/specs/client-protocol/spec.md | 本机登录环境重载与驱动平滑换代强类型指令契约 | `harness_reload_env` 往返编解码、全量脱敏、本机管理权鉴与 `Ephemeral` 占位路由 | PROT-043 |
| openspec/specs/client-protocol/spec.md | 声明式按需集成 Harness 配置与目录契约扩展 | `HarnessCatalogEntry`、声明式配置字段与 `harness_config_remove` 往返、脱敏、旧版兼容及 45 变体跨端零漂移 | PROT-044、ACP-083 |
| openspec/specs/client-protocol/spec.md | URL 模式网页授权契约、`elicitation_open_url` 指令与只读诊断提示卡片（46 变体） | ElicitationMode::Url、elicitation_open_url 与 DiagnosticNotice 往返编解码、全脱敏与 46 变体零漂移 | PROT-045 |
| openspec/specs/client-protocol/spec.md | 扩展驱动交互/模态能力矩阵与声明式会话/轮次选项契约 | 新增能力位与扩展选项契约的 v1 前向兼容、敏感脱敏及 46 变体零漂移导出 | PROT-046、PROT-047、PROT-049、PROT-051 |
| openspec/specs/client-protocol/spec.md | 只读扩展的未知值兼容和执行拒绝 | 状态包含未来事件 | PROT-054 |
| openspec/specs/client-protocol/spec.md | 只读扩展的未知值兼容和执行拒绝 | 请求包含未来操作或授权事件 | PROT-054、PROT-055 |
| openspec/specs/client-protocol/spec.md | 配对与临时附件旁路兼容 | 轮询令牌仅通过线上响应交付 | PROT-053 |
| openspec/specs/client-protocol/spec.md | 配对与临时附件旁路兼容 | 附件默认边界和有效期 | PROT-057 |
| openspec/specs/client-protocol/spec.md | TypeScript 扩展状态的运行时兼容 | 客户端直接接收新版节点的扩展状态 | PROT-059、PROT-060 |
| openspec/specs/client-protocol/spec.md | Rust 客户端远程控制通道与命令结果判定 | 远程写入受阻或协议错误 | CRT-001、CRT-002、CRT-003 |
| openspec/specs/client-protocol/spec.md | Rust 客户端远程控制通道与命令结果判定 | 未确认命令与恢复 | CRT-003、CRT-004、CRT-005 |
| openspec/specs/client-protocol/spec.md | Rust 客户端连接级历史编号预算 | 编号达到预算及换连接 | CRT-004、CRT-006、CRT-007 |
| openspec/specs/client-protocol/spec.md | Rust 远程节点访问操作 | 配对及设备签名 | CNO-001、CNO-002、CNO-003、CNO-005 |
| openspec/specs/client-protocol/spec.md | Rust 远程节点访问操作 | 远程附件及连接代际 | CNO-001、CNO-004、CNO-005、CNO-006 |
| openspec/specs/client-protocol/spec.md | 文件列表区分变更不可用与成功空集 | 跨版本空列表与响应预算 | WGIT-005、WGIT-006、IMB-028 |
| openspec/specs/client-protocol/spec.md | 持久命令的唯一精简回执 | 迟到的成功确认与结果不可用 | IMB-014 |
| openspec/specs/client-protocol/spec.md | 桌面请求标识的生成与复用 | 重启后重复操作 | IMB-014 |
| openspec/specs/client-protocol/spec.md | 一致轮内续读和授权详情 | 双方向分片与并发修改 | IMB-018 |
| openspec/specs/client-protocol/spec.md | 一致轮内续读和授权详情 | 位置失效与详情限制 | IMB-019 |
| openspec/specs/client-protocol/spec.md | 一致轮内续读和授权详情 | 下行增量超出整帧预算后的单订阅恢复 | IMB-020 |

## Cases

### PROT-001 统一帧联合往返序列化与判别字段对齐

- 用例级别：L2/L3
- 操作步骤：在 `crates/protocol` 单元测试中构造全部 `ClientFrame` 变体（`Hello`（含与不含 `DeviceAssertion`）、`Command`、`Subscribe`（含 `Watch` 与 `CursorStream` 两种 `SubscriptionTarget`）、`Unsubscribe`）及全部 `ServerFrame` 变体（`Welcome`、`CommandResult`、`WatchUpdate`（含全部 `WatchState` 变体）、`StreamDelta`、`StreamReset`、`StreamLagged`、`SubscriptionClosed`、`Goodbye`），执行 `serde_json::to_value`、`to_string` 与 `from_str` 往返测试，并校验顶层 `type` 与属性键格式。
- 预期结果：全部上下行帧序列化结果均携带 `snake_case` 的 `type` 判别字段（如 `"hello"`、`"command"`、`"command_result"`、`"watch_update"`、`"stream_delta"`、`"stream_reset"`、`"stream_lagged"`、`"subscription_closed"`、`"goodbye"`）与 `camelCase` 属性键，反序列化无损还原并与原值完全相等。

### PROT-002 长度头超过 256 KiB 硬上限或为零时拒绝分配内存

- 用例级别：L2/L3/L5
- 操作步骤：在 `crates/protocol` `codec` 单元测试中执行：① 对最小有效帧及序列化后恰好等于 `MAX_CONTROL_FRAME_BYTES`（`262144` 字节）的边界帧调用 `write_frame` 与 `read_frame` 验证正常收发；② 向 `read_frame` 喂入仅含 4 字节大端头 `0x0000_0000`（长度 `0`）、`0x0004_0001`（`262145` 字节）及 `0xFFFF_FFFF` 且后面无任何后续载荷字节的切片输入；③ 构造序列化后超过 `262144` 字节的帧调用 `encode_frame_bytes` / `write_frame`。
- 预期结果：合法帧（含 `262144` 字节上限帧）编码解码全绿；对于长度头为 `0`、`262145` 及 `0xFFFF_FFFF` 的短输入流，`read_frame` 在分配载荷缓冲或读取载荷字节之前即刻返回 `FrameCodecError::EmptyFrame` 或 `FrameCodecError::FrameTooLarge`（不会因缺载荷报 `UnexpectedEof`，也不触发大内存分配）；发送侧超限同样返回 `FrameCodecError::FrameTooLarge`。

### PROT-003 强类型指令与对应结果响应序列化校验

- 用例级别：L2/L3
- 操作步骤：在 `crates/protocol` 单元测试中构造首批全部 6 类强类型指令（`host_status`、`host_shutdown`、`host_doctor`、`session_create`、`session_prompt`、`session_cancel`）及其 `ClientFrame::Command` / `CommandPayload`、`ServerFrame::CommandResult` 中的 `CommandOutcome::Ok(CommandResponse)` 与 `CommandOutcome::Err` 进行 JSON 编码与解码；随后输入未知 `action`（如 `"unknown_action"`）、参数字段缺失（如 `session_prompt` 缺少 `sessionId`）或类型不匹配的 JSON 样本测试反序列化。
- 预期结果：6 类指令与结果响应均精确携带 `snake_case` `action` 判别字段与对应的强类型结构载荷，往返无损一致，且线上 JSON 不含客户端声明的 `durability` 或 `controlEpoch` 字段；未知 `action` 字符串或非法参数结构在反序列化阶段立即返回错误被拒绝。

### PROT-004 含未知扩展字段与未知非安全枚举值的前向兼容解析

- 用例级别：L2/L3
- 操作步骤：构造附带未知扩展 JSON 字段（含嵌套未知对象）以及包含未知非安全枚举字符串 `"future_unknown_variant"`（分别覆盖 `PrimitiveKind`、`DeltaMergeMode`、`AttentionUrgency`、`ContractErrorCategory`、`TimelineItemKind`、`WatchTopic`、`DisconnectReason` 与 `SubscriptionCloseReason`）的完整协议帧与独立对象 JSON，分别通过 `serde_json::from_str` 与 `codec::read_frame` 解码。
- 预期结果：全部 JSON 帧均成功解析而不报错崩溃，未知扩展字段被透明忽略，上述非安全枚举全部确定性解析为各自的 `Unknown` 兜底分支，同帧内其他合法业务字段完整保留。

### PROT-005 未知客户端形态与未知权限范围失败关闭

- 用例级别：L3/L5
- 操作步骤：分别将含 `"clientKind":"future_client"`、`"role":"future_role"` 与 `"grantedScope":"future_scope"` 的 JSON 反序列化为 `ClientKind::Unknown`、`RemotePeerRole::Unknown` 与 `AccessScope::Unknown`，校验 `ClientKind::Unknown.is_local_only()` 与 `is_known_remote()` 均为 `false`；随后在 `crates/node` 与 `crates/node/src/transport/remote` 测试中验证：① 将 `HelloFrame { client_kind: ClientKind::Unknown, .. }` 分别提交至 `TrustGate::admit_local`（覆盖 `InProcessChannel` 与匹配同用户 `OsPeerCredential` 两种证据）及 `TrustGate::admit_remote`（即使设备已配对且签名校验桩返回 `true`）；② 将 `ClientKind::Unknown` 以及构造返回 `RemotePeerRole::Unknown` 的后端测试桩传入 `RemoteGateway::admit`；③ 核验 `AccessScope::Unknown` 不具备任何读写、管理或中继能力映射。
- 预期结果：`ClientKind::Unknown`、`RemotePeerRole::Unknown` 与 `AccessScope::Unknown` 均安全解析为 `Unknown` 变体且永不映射为任何合法本地或远程权限；`TrustGate::admit_local`、`TrustGate::admit_remote` 与 `RemoteGateway::admit` 面对 `Unknown` 客户端形态或 `Unknown` 角色一律执行失败关闭，拒绝授予任何会话读写、管理或监听令牌并返回 `Err(ContractErrorCategory::Unauthorized)`。

### PROT-006 v1 线上消息样本全量解析回归

- 用例级别：L2/L3
- 操作步骤：执行 `cargo test -p auriga-protocol`，运行内嵌的 v1 典型线上 JSON 消息样本集合回归测试，逐一校验标准上下行帧样本（含 `Hello`、`Welcome`、首批 6 类强类型 `Command` 与 `CommandResult`、`Subscribe`/`WatchUpdate`/`StreamDelta`/`StreamReset`/`StreamLagged`/`SubscriptionClosed`/`Goodbye`）及带未知字段/未知枚举值的前向兼容样本。
- 预期结果：全部标准 v1 样本与前向兼容样本均按预期结构与语义成功解码并断言通过，无未覆盖变体或反序列化回归失败。

### PROT-007 Rust 与 TypeScript 契约漂移检测及强类型端口静态检查

- 用例级别：L1/L3
- 操作步骤：在不设置 `AURIGA_UPDATE_TS_BINDINGS` 环境变量的校验模式下运行 `cargo test -p auriga-protocol ts_bindings`，核对 Rust 真源渲染输出与 `clients/packages/contract-client/src/generated/contract.ts`；随后执行 `npm run check:web`（含 `tsc --build tsconfig.json --pretty false`、`tsc --noEmit -p tests/tsconfig.json` 严格类型检查与 `clients/tests/workspace-boundaries.test.mjs`、`clients/tests/security-boundaries.test.mjs`），在位于 `clients/tests/` 独立 `tsconfig.json`（`noEmit: true`，不向应用 `dist/` 产生任何构建产物）的 `.ts` 类型测试文件中，同时覆盖 `SessionTransportPort.sendCommand` 与基于 `KnownWatchTopic` 推导 `WatchState` 的 `SessionTransportPort.subscribeWatch` 的正向匹配调用，以及各自至少一组带有 `// @ts-expect-error` 负向类型断言的不匹配调用（`sendCommand` 错误 `(action, payload)` 或错误响应类型；`subscribeWatch` 传入 `"unknown"` 或不匹配主题的 `WatchState` 快照类型）。
- 预期结果：`ts_bindings` 漂移检测测试通过，确认 `contract.ts` 与 Rust 真源逐字一致；`npm run check:web`（含 `tsc --build tsconfig.json --pretty false` 与 `tsc --noEmit -p tests/tsconfig.json`）全量退出码为 `0`（若 `sendCommand` 或 `subscribeWatch` 未在编译期对不匹配参数或响应/快照类型报错则 `// @ts-expect-error` 触发 TS2578 unused directive 编译失败），且应用生产构建 `dist/` 不包含任何测试文件，证实 `@auriga/contract-client`、`@auriga/desktop-workbench` 及强类型 `SessionTransportPort` 正反双向类型约束均严格生效。

### PROT-008 单订阅拒绝帧携带分类错误与消息往返对齐

- 用例级别：L2/L3
- 操作步骤：在 `crates/protocol` 中构造包含 `subscription_id`、`category`（分别覆盖 `ContractErrorCategory::Unauthorized` 与 `ContractErrorCategory::InvalidRequest`）及脱敏 `message` 的 `ServerFrame::SubscriptionRejected` 变体执行 JSON 与 `codec` 长度前缀帧往返测试；检查 `crates/protocol/tests/fixtures/v1/wire_samples.json` 中新增的 `"subscription_rejected"` 样本解析回归；随后在不设置 `AURIGA_UPDATE_TS_BINDINGS` 环境变量的校验模式下运行 `cargo test -p auriga-protocol --locked` 与 `npm run check:web`，核对 `clients/packages/contract-client/src/generated/contract.ts` 与 Rust 真源的一致性。
- 预期结果：`ServerFrame::SubscriptionRejected` 序列化结果精确携带 `type: "subscription_rejected"` 与 `camelCase` 属性键（`subscriptionId`、`category`、`message`），反序列化与 `wire_samples.json` 回归完全还原无损；`ts_bindings` 漂移检测与 `npm run check:web` 全绿退出码为 `0`，证实 TypeScript 联合类型 `ServerFrame` 已同步包含 `subscription_rejected` 分支。

### PROT-009 新增审批与临时 Blob 指令、载荷往返及 v1 样本兼容性

- 用例级别：L2/L3
- 操作步骤：在 `crates/protocol` 执行单元测试与样本回归（`cargo test -p auriga-protocol --locked`）：① 构造并序列化/反序列化 `CommandPayload::ApprovalDecide`（分别覆盖选定自定义 `optionId` 与取消裁决）、`CommandPayload::BlobLeaseRelease` 及对应 `CommandResponse` 变体，核对 `action` 判别字段与属性命名风格；② 构造含多个自定义 `optionId`（含原始 JSON 字面量 `option_id_raw_json` 与完整 `raw_json` 扩展字段）的 `PermissionOptionWire` 与 `TimelineItemKind::ApprovalCard`（分别覆盖 `is_complete: false` 待决与 `is_complete: true` 终态），以及缺失 `queuedInputs` 与 `approvalCard` 字段的既有 v1 `SessionSummary` / `TimelineDelta` JSON 样本执行编解码往返与向后兼容反序列化；③ 读取 `crates/protocol/tests/fixtures/v1/wire_samples.json` 全量样本执行往返校验，同时核查 `crates/protocol/Cargo.toml` 中未引入任何新增外部运行时依赖（仅保留既有 `serde` 与 `serde_json` 用于 `codec` 同步编解码，公开 DTO 字段不含 `serde_json::value::RawValue`）。
- 预期结果：所有新增指令与响应均精确按 `snake_case` `action` 判别字段与 `camelCase` 属性键无损往返编解码，`PermissionOptionWire` 完整保留原始 `option_id_raw_json` 词法与 `raw_json` 扩展载荷；缺少新字段的旧版 v1 样本零破坏解码并回填默认值；`wire_samples.json` 全部样本解析通过，`auriga-protocol` 保持零新增外部运行时依赖且公开 DTO 零 `RawValue` 暴露。

### PROT-010 TypeScript 契约同步漂移检测与强类型端口正反校验

- 用例级别：L1/L3
- 操作步骤：在不设置 `AURIGA_UPDATE_TS_BINDINGS` 环境变量的校验模式下运行 `cargo test -p auriga-protocol ts_bindings --locked` 验证 `clients/packages/contract-client/src/generated/contract.ts` 与 Rust 真源一致性；随后在 `clients/tests/contract-types.test.ts` 中补充覆盖 `approval_decide` 与 `blob_lease_release` 的 `SessionTransportPort.sendCommand` 正向强类型调用、带审批卡 `TimelineDelta` 与 `SessionSummary.queuedInputs` 类型推导，以及至少一组带有 `// @ts-expect-error` 的负向不匹配参数/响应断言，最后执行 `npm run check:web`。
- 预期结果：`ts_bindings` 漂移检测测试通过退出码为 `0`；`contract.ts` 精确包含 `approval_decide`、`blob_lease_release`、`PermissionOptionWire`、`ApprovalCardPayload` 与 `queuedInputs` 定义；`npm run check:web`（含 `tsc --build tsconfig.json --pretty false`、`tsc --noEmit -p tests/tsconfig.json` 与边界测试）全绿通过，负向 `// @ts-expect-error` 未触发 TS2578 未使用指令报错。

### PROT-011 新增主子会话树与只读分页指令往返、旧版省略字段兼容及 Unknown 枚举兜底

- 用例级别：L2/L3
- 操作步骤：在 `crates/protocol` 执行单元测试与样本回归（`cargo test -p auriga-protocol --locked`）：① 构造并编解码 `CommandPayload::SessionHistoryPage`（`session_history_page`，覆盖 `generation`、`subagentSessionId`、`direction`、`cursorTurn`、`turnsPerPage` 省略与显式传入）与 `CommandPayload::SessionSubagentsList`（`session_subagents_list`，覆盖 `parentSessionId` 省略与嵌套父子传参）及对应 `CommandResponse::SessionHistoryPage` / `CommandResponse::SessionSubagentsList`；② 构造 `SubagentDelegationPayload`、`SubagentIndexEntry`、`TimelineHistoryItem` 以及携带/省略 `subagentSessionId` 和 `delegation` 的 `TimelineDelta` 与 `ApprovalCardPayload` 进行 `serde_json` 与 `codec` 长度前缀帧往返校验；③ 反序列化包含未来未知枚举字符串（`"future_subagent_status"`、`"future_page_dir"`）的 JSON 样本，以及缺失 `subagentSessionId`/`delegation` 字段的既有 `crates/protocol/tests/fixtures/v1/wire_samples.json` 样本和未识别 `action`（如 `"session_unknown_op"`）的非法指令样本；④ 核查 `crates/protocol/Cargo.toml` 未引入新增外部运行时依赖。
- 预期结果：① 全部新增指令与响应精确携带 `snake_case` `action` 判别字段与 `camelCase` 属性键（不含 `durability`/`controlEpoch` 等禁用字段）并无损往返一致；② `TimelineDelta` 与 `ApprovalCardPayload` 省略可选子会话字段时序列化省略对应键，旧版 `wire_samples.json` 样本 100% 零破坏解码；③ 未知 `SubagentStatus` 与 `TurnPageDirectionWire` 字符串安全退化为 `Unknown` 分支且不破坏同帧其他合法字段；④ 未知或格式不匹配的 `action` 在反序列化阶段立即返回错误拒绝；⑤ `crates/protocol/Cargo.toml` 保持零新增外部运行时依赖。

### PROT-012 跨端 TypeScript 契约零漂移与正反类型断言校验

- 用例级别：L1/L3
- 操作步骤：在不设置 `AURIGA_UPDATE_TS_BINDINGS` 环境变量的校验模式下运行 `cargo test -p auriga-protocol ts_bindings --locked`，验证 Rust 真源与 `clients/packages/contract-client/src/generated/contract.ts` 一致性；随后在 `clients/tests/contract-types.test.ts` 中覆盖 `SessionTransportPort.sendCommand` 调用 `session_history_page` 与 `session_subagents_list` 的正向强类型参数与返回类型推导、`TimelineDelta` / `ApprovalCardPayload` 可选 `subagentSessionId` / `delegation`、以及 `SubagentStatus` / `TurnPageDirectionWire` / `SubagentIndexEntry` / `TimelineHistoryItem` 类型断言，并至少添加一组带有 `// @ts-expect-error` 的负向不匹配调用（如 `session_history_page` 传入错误参数键或断言错误的响应字段类型）；最后在仓库根目录执行 `npm run check:web`（含 `tsc --build tsconfig.json --pretty false`、`tsc --noEmit -p tests/tsconfig.json`、`clients/tests/workspace-boundaries.test.mjs` 与 `clients/tests/security-boundaries.test.mjs`）。
- 预期结果：① `ts_bindings` 漂移检测测试退出码为 `0`，`contract.ts` 与 Rust 契约真源逐字一致并完整导出 `session_history_page`、`session_subagents_list`、`SubagentStatus`、`TurnPageDirectionWire`、`SubagentDelegationPayload`、`SubagentIndexEntry` 与 `TimelineHistoryItem`；② `npm run check:web` 全量退出码为 `0`；③ `clients/tests/contract-types.test.ts` 中全部 `// @ts-expect-error` 负向断言均被 TypeScript 严格捕获（未出现 TS2578 未使用指令错误），且生产构建目录 `clients/packages/contract-client/dist/` 不包含任何测试文件。

### PROT-013 新增七类强类型指令往返序列化、旧版兼容与 TypeScript 同步

- 用例级别：L1/L2/L3
- 操作步骤：在 `crates/protocol` 与前端测试目录执行协议契约与同步检验：① 运行 `cargo test -p auriga-protocol --locked`，构造并编解码 `session_list`（`includeArchived`）、`session_archive`（`sessionId`、`archived`）、`session_delete_hard`（`sessionId`）、`external_sessions_list`（`workspacePath`、`harnessId`、`cursor` 省略与显式传入）、`external_session_preview`（`workspacePath`、`harnessId`、`nativeSessionId`）、`external_session_prompt`（覆盖 `text: None`、`text: Some(...)`、`title`、`attachmentBlobIds`）与 `host_backup_create`（`outputPath`）全部 `CommandPayload` 与对应 `CommandResponse` 模型，验证 `serde_json` 与 `codec` 长度前缀帧往返，并核对 `crates/protocol/tests/fixtures/v1/wire_samples.json` 全量回归；② 构造缺失 `archived` 字段的旧版 `SessionSummary` JSON、含未知 `action`（如 `"session_unknown_lifecycle"`）及缺失必填参数的非法 JSON 执行反序列化，并核查 `crates/protocol/Cargo.toml` 无新增外部依赖；③ 在未设置 `AURIGA_UPDATE_TS_BINDINGS` 环境变量的校验模式下运行 `cargo test -p auriga-protocol ts_bindings --locked`；④ 在 `clients/tests/contract-types.test.ts` 中覆盖上述 7 类指令及 `SessionSummary.archived` 的 `SessionTransportPort.sendCommand` 正向类型推导，并补充至少一组带 `// @ts-expect-error` 的负向不匹配参数/响应断言，随后在仓库根目录执行 `npm run check:web`。
- 预期结果：① 全部 7 类新指令与响应精确按 `snake_case` `action` 判别字段与 `camelCase` 属性键无损往返一致（不含客户端声明的 `durability`、`controlEpoch` 字段），省略 `archived` 的旧版 `SessionSummary` 默认解析为 `archived == false`，未知 `action` 或字段缺失在反序列化阶段立即报错拒绝；② `crates/protocol/Cargo.toml` 保持零新增第三方依赖；③ `ts_bindings` 漂移检测与 `npm run check:web` 全部退出码为 `0`，`clients/packages/contract-client/src/generated/contract.ts` 与 Rust 真源逐字同步，全部 `// @ts-expect-error` 负向断言被 TypeScript 严格捕获（未出现 TS2578 未使用指令报错），且 `dist/` 不含测试文件。

### PROT-014 设备信任指令、`PairedDevices` 快照、状态诊断扩展往返兼容及 `DeviceAssertion` 脱敏

- 用例级别：L2/L3
- 操作步骤：在 `crates/protocol` 运行 `cargo test -p auriga-protocol --locked`：① 构造并编解码 `CommandPayload::DeviceList`（`device_list`）、`CommandPayload::DeviceApprove`（`device_approve`，含 `deviceId`、`role`、`publicKeyB64`）与 `CommandPayload::DeviceRevoke`（`device_revoke`，含 `deviceId`），及对应的 `CommandResponse::DeviceList`（含 `devices` 与 `tamperedRecordCount`）、`CommandResponse::DeviceApprove`（含可选 `publicKeyFingerprint` 的 `PairedDeviceSummary`）与 `CommandResponse::DeviceRevoke`（含 `deviceId`、`revoked`、`authGeneration`），以及 `WatchTopic::PairedDevices` / `WatchState::PairedDevices` 进行 `serde_json` 与 `codec` 长度前缀帧往返测试；② 分别反序列化缺失新增字段（`identityFingerprint`、`keyProtection`、`trustTamperedCount`、`keyDegraded`、`publicKeyFingerprint`）的既有 `v1` `HostStatusSnapshot`、`HostDoctorSummary`、`PairedDeviceSummary` JSON 样本，以及包含 `"keyProtection": "future_enclave_v9"` 的未知枚举样本，同步核验 `crates/protocol/tests/fixtures/v1/wire_samples.json` 全量回归；③ 构造含未知 `action`（如 `"device_unknown"`）或含 `"role": "unknown_role"` 的非法 `device_approve` 样本测试反序列化/安全拒绝，验证 `DeviceAssertion { device_id: "dev-1", compact_jws: "eyJ...SECRET_JWS_TOKEN" }` 的 `format!("{assertion:?}")` 输出，并检查 `crates/protocol/Cargo.toml` 无新增外部运行时依赖。
- 预期结果：① 全部新增指令、响应与 `WatchState` 均严格按 `snake_case` 判别字段与 `camelCase` 属性键无损往返且不含内部控制字段；② 缺失新字段的旧版 `v1` 样本 100% 无损反序列化为默认值（`KeyProtectionLevel::Unknown`、`trustTamperedCount == 0`、`keyDegraded == false`、`Option::None`），未知 `KeyProtectionLevel` 字符串安全映射至 `Unknown` 分支；③ `wire_samples.json` 全量回归通过；④ `DeviceAssertion` 的 `Debug` 输出精确包含 `device_id` 与 `"[REDACTED]"`，绝不出现 `"SECRET_JWS_TOKEN"` 或原始 JWS 串；⑤ `auriga-protocol` 保持零新增外部运行时依赖。

### PROT-015 TypeScript 契约零漂移与 `@auriga/contract-client` 设备管理及 `paired_devices` 强类型映射校验

- 用例级别：L1/L3
- 操作步骤：在仓库根目录执行跨端契约漂移与前端类型单测：① 在未设置 `AURIGA_UPDATE_TS_BINDINGS` 的严格校验模式下执行 `cargo test -p auriga-protocol ts_bindings --locked`，核对 Rust 真源生成结果与 `clients/packages/contract-client/src/generated/contract.ts`；② 在 `clients/tests/contract-types.test.ts` 中同时添加正向与负向编译期类型断言：正向覆盖 `SessionTransportPort.sendCommand` 调用 `device_list`、`device_approve`、`device_revoke` 及其返回值（`DeviceListResult`、`PairedDeviceSummary`、`DeviceRevokeResult`）、`SessionTransportPort.subscribeWatch("paired_devices", ...)` 推导 `ReadonlyArray<PairedDeviceSummary>`、以及 `KeyProtectionLevel`、`HostStatusSnapshot` 与 `HostDoctorSummary` 新字段；负向添加 `// @ts-expect-error`（如 `device_approve` 缺少 `publicKeyB64`、将 `device_revoke` 响应赋值给 `DeviceListResult`、或 `subscribeWatch("paired_devices", ...)` 赋给错误状态数组类型）；③ 在 `@auriga/contract-client` 单元测试补充 `device_list` / `device_approve` / `device_revoke` 与 `paired_devices` 编解码测试后执行 `npm run check:web`。
- 预期结果：① `ts_bindings` 漂移检测退出码为 `0`，`contract.ts` 与 Rust 契约真源逐字一致并包含 `KeyProtectionLevel`、`DeviceApproveParams`、`DeviceRevokeParams`、`DeviceListResult`、`DeviceRevokeResult`、`device_list`、`device_approve`、`device_revoke`；② `npm run check:web`（含 `tsc --build tsconfig.json --pretty false`、`tsc --noEmit -p tests/tsconfig.json`、工作区边界与安全边界测试及包单测）全绿退出码为 `0`；③ `clients/tests/contract-types.test.ts` 中的全部 `// @ts-expect-error` 均精确触发类型报错而未出现 TS2578 未使用指令错误，且生产输出 `dist/` 不含测试文件。

### PROT-016 远程网关热插拔与待审配对六类同名强类型指令往返、旧版兼容、Unknown 兜底及配对码脱敏

- 用例级别：L2/L3
- 操作步骤：在 `crates/protocol` 运行 `cargo test -p auriga-protocol --locked`：① 构造并执行 `serde_json` 与 `codec` 长度前缀帧往返编解码，覆盖全部 6 类新指令与**严格同名**响应：`CommandPayload::RemoteStatus` ↔ `CommandResponse::RemoteStatus`、`CommandPayload::RemoteEnable`（含全缺省 `{}` 反序列化及显式 `listenAddr`/`tlsCertPemPath`/`tlsKeyPemPath`）↔ `CommandResponse::RemoteEnable`、`CommandPayload::RemoteDisable` ↔ `CommandResponse::RemoteDisable`、`CommandPayload::RemotePairingCode`（含全缺省 `{}` 反序列化及显式 `advertiseUrl`/`ttlSeconds`）↔ `CommandResponse::RemotePairingCode`、`CommandPayload::PairingRequestsList` ↔ `CommandResponse::PairingRequestsList`、`CommandPayload::PairingRequestDecide`（`approve: true`/`false`）↔ `CommandResponse::PairingRequestDecide`（含 `approvedDevice: Some(...)` / `None`）；② 反序列化缺失 `remoteListenAddr` 与 `remoteTlsSpkiFingerprint` 字段的既有 `v1` `HostStatusSnapshot` JSON 样本、包含 `"tlsMode": "future_tls_mode"` 的 `RemoteGatewayStatusResult` 与 `"status": "future_pairing_status"` 的 `PendingPairingRequestSummary` 样本，以及同步更新后的 `crates/protocol/tests/fixtures/v1/wire_samples.json` 全量样本回归；③ 校验 `RemotePairingCodeResult { pairing_code: "auriga-pair:v1:SECRET_CODE", pairing_token: "SECRET_TOKEN_1234", .. }` 的 `format!("{res:?}")` 调试输出，并核查 `PendingPairingRequestSummary` 序列化 JSON 不包含 `pollToken` / `pairingToken` 字段及 `crates/protocol/Cargo.toml` 无新增外部运行时依赖。
- 预期结果：① 全部 6 类新指令与同名响应严格按 `snake_case` `action` 判别字段（`"remote_status"`、`"remote_enable"`、`"remote_disable"`、`"remote_pairing_code"`、`"pairing_requests_list"`、`"pairing_request_decide"`）与 `camelCase` 属性键无损往返一致，且线上 JSON 不含内部 `durability` / `controlEpoch` 字段；② 缺失新字段的旧版 `HostStatusSnapshot` 100% 无损解析为 `None`，未知 `RemoteTlsProvisioningModeWire` 与 `PairingRequestStatusWire` 安全解析为各自 `Unknown` 兜底分支，`wire_samples.json` 全量回归通过；③ `RemotePairingCodeResult` 的 `Debug` 输出中 `pairing_code` 与 `pairing_token` 均严格输出 `"[REDACTED]"`，绝不出现 `"SECRET_CODE"` 或 `"SECRET_TOKEN_1234"`；④ `auriga-protocol` 保持零新增外部运行时依赖。

### PROT-017 TypeScript 契约逐字零漂移与 `@auriga/contract-client` 六类新指令双向类型断言校验

- 用例级别：L1/L3
- 操作步骤：在仓库根目录执行跨端契约同步与前端类型检测：① 在**不设置** `AURIGA_UPDATE_TS_BINDINGS` 环境变量的严格校验模式下运行 `cargo test -p auriga-protocol ts_bindings --locked`，核对 Rust 真源渲染输出与 `clients/packages/contract-client/src/generated/contract.ts`；② 在 `clients/tests/contract-types.test.ts` 中补充覆盖全部 6 类新指令的正向与负向编译期类型断言：正向覆盖 `SessionTransportPort.sendCommand` 调用 `remote_status`、`remote_enable`、`remote_disable`、`remote_pairing_code`、`pairing_requests_list`、`pairing_request_decide` 及各自同名返回类型、`RemoteTlsProvisioningModeWire`、`PairingRequestStatusWire`、`PendingPairingRequestSummary` 与 `HostStatusSnapshot.remoteListenAddr` / `remoteTlsSpkiFingerprint`；负向至少添加 2 组 `// @ts-expect-error` 断言（例如将 `remote_pairing_code` 的返回值赋给 `RemoteGatewayStatusResult`，或向 `pairing_request_decide` 缺少必填 `approve` / 传入错误字段名）；③ 在仓库根目录执行 `npm run check:web`（含 `tsc --build tsconfig.json --pretty false`、`tsc --noEmit -p tests/tsconfig.json`、`clients/tests/workspace-boundaries.test.mjs`、`clients/tests/security-boundaries.test.mjs` 及包单测）。
- 预期结果：① `ts_bindings` 漂移检测退出码为 `0`，`clients/packages/contract-client/src/generated/contract.ts` 与 Rust 契约真源逐字一致；② `npm run check:web` 全量退出码为 `0`；③ `clients/tests/contract-types.test.ts` 中全部 `// @ts-expect-error` 负向类型断言均准确触发编译期报错（未出现 TS2578 未使用指令报错），且生产构建输出 `dist/` 不包含任何测试文件。

### PROT-018 存储指令往返编解码、旧样本与未知软水位兜底、`contract.ts` 零漂移及前端强类型双向校验

- 用例级别：L1/L2/L3
- 操作步骤：在 `crates/protocol` 与前端工作区执行协议契约与类型检查：① **Rust 往返、兼容与兜底测试**：运行 `cargo test -p auriga-protocol --locked`，构造并经 `serde_json` 与 `codec` 长度前缀帧编解码 `CommandPayload::StorageStats(EmptyCommandParams)` ↔ `CommandResponse::StorageStats(StorageStatsResult)`（含完整拆解字段、`diskAvailableBytes: Some/None`、`nativeHarnessDirs`（含 `displayPath: Some/None`、`truncated: true/false`）及 `softWarnings`）以及 `CommandPayload::StorageCompactCold(StorageCompactColdParams)`（分别覆盖全缺省 `{}` 与显式 `archivedMinAgeDays` / `subagentMinAgeDays`）↔ `CommandResponse::StorageCompactCold(StorageCompactColdResult)`；反序列化省略 `compactedAtMs` 与 `payloadRawBytes` 字段的旧版 `TimelineHistoryItem`（含同步回归 `crates/protocol/tests/fixtures/v1/wire_samples.json` 全量线上样本）；反序列化包含 `"kind": "future_storage_warning"` 的 `StorageSoftWarning` JSON 样本；校验 `crates/node` 将两指令均映射为 `CommandDurability::Ephemeral` 且 `crates/protocol/Cargo.toml` 零新增外部运行时依赖；② **TypeScript 契约零漂移校验**：在**不设置** `AURIGA_UPDATE_TS_BINDINGS` 环境变量的严格校验模式下运行 `cargo test -p auriga-protocol ts_bindings --locked`，对比 Rust 真源与 `clients/packages/contract-client/src/generated/contract.ts`；③ **前端正反双向强类型断言与单测**：在 `clients/tests/contract-types.test.ts` 中覆盖 `SessionTransportPort.sendCommand` 调用 `"storage_stats"` 与 `"storage_compact_cold"` 的正向入参/返回类型推导、`StorageSoftWarningKind`（含 `"unknown"`）、`NativeHarnessStorageRef`（`displayPath: string | null`）与 `TimelineHistoryItem` 可选折叠元数据，并添加至少 `2` 组带有 `// @ts-expect-error` 的负向编译期类型断言（如向 `"storage_compact_cold"` 传入非数字 `archivedMinAgeDays: "bad"`，或将 `"storage_stats"` 的响应赋给 `StorageCompactColdResult`）；随后在仓库根目录执行 `npm run check:web`。
- 预期结果：① `storage_stats` 与 `storage_compact_cold` 严格携带 `snake_case` `action` 判别字段与 `camelCase` 属性键无损往返且不含 `durability` / `controlEpoch` 内部字段；省略新字段的旧版 `TimelineHistoryItem` 与 `wire_samples.json` 全量样本零破坏解码且缺省字段回填 `None`；未知软水位枚举字符串安全解析为 `StorageSoftWarningKind::Unknown` 不崩溃；`auriga-protocol` 零新增外部运行时依赖；② `ts_bindings` 漂移检测退出码为 `0`，`contract.ts` 与 Rust 契约真源逐字一致；③ `npm run check:web`（含 `tsc --build`、`tsc --noEmit -p tests/tsconfig.json`、边界测试及 `@auriga/contract-client` 单元测试）全绿通过，全部 `// @ts-expect-error` 负向类型断言均准确触发编译期报错（零 TS2578 未使用指令错误），且生产 `dist/` 不包含任何测试文件。

### PROT-020 风控熔断枚举前向兼容、`HostDoctorSummary` 向后兼容、本地 Harness 管理指令往返及权限裁剪

- 用例级别：L2/L3
- 操作步骤：在 `crates/protocol` 与 `crates/node` 执行契约单元测试与授权矩阵测试（`cargo test -p auriga-protocol --locked && cargo test -p auriga-node --locked`）：① **枚举与指令帧往返**：构造并编解码 `ContractErrorCategory` 新增变体（`HarnessAuthRequired`、`HarnessTosRestricted`、`HarnessQuotaExhausted`、`HarnessCircuitOpen`）、前向兼容枚举（`HarnessCircuitStateWire`、`HarnessCircuitReasonWire`、`HarnessDeploymentAdvisoryWire`）、`HarnessDoctorEntry`、`HarnessRuntimeConfigItem`、扩展后的 `HostDoctorSummary`（含非空 `harnesses`），以及三条新指令与响应 `CommandPayload::HarnessConfigList` ↔ `CommandResponse::HarnessConfigList`、`CommandPayload::HarnessConfigUpdate` ↔ `CommandResponse::HarnessConfigUpdate`、`CommandPayload::HarnessCircuitReset` ↔ `CommandResponse::HarnessCircuitReset`，验证 `serde_json` 与 `codec` 长度前缀帧往返及 `crates/protocol/tests/fixtures/v1/wire_samples.json` 全量回归；② **前向与向后兼容解析**：反序列化省略 `harnesses` 字段的旧版 `HostDoctorSummary` JSON 样本，以及携带未知枚举字符串（`"future_circuit_state"`、`"future_circuit_reason"`、`"future_advisory"`、`"future_harness_err"`）的 JSON 样本；③ **控制面授权裁剪与幂等归类**：在 `crates/node` 核验三条新指令在 `command_durability` 归属 `CommandDurability::Ephemeral`，分别以 `LocalOwner`、`LocalAdmin`、`RemoteClient`、`RemoteNotifier` 连接调用 `harness_config_list`、`harness_config_update`、`harness_circuit_reset`；④ **依赖边界核查**：核对 `crates/protocol/Cargo.toml` 零新增第三方运行时依赖，且 控制面四层禁止直接引用 `auriga-transcript-store` 与 `auriga-harness-protocol`。
- 预期结果：① 全部新变体、DTO 与指令严格遵循 `snake_case` `action`/枚举与 `camelCase` 字段命名无损往返且不含内部控制字段，`wire_samples.json` 回归全绿；② 省略 `harnesses` 的旧版 `HostDoctorSummary` 默认解码为空列表 `[]`，全部未知枚举字符串安全退化为各自 `Unknown` 分支而不失败；③ `LocalOwner` 与 `LocalAdmin` 正常放行三条指令并路由至 `HarnessPort`，`RemoteClient` 与 `RemoteNotifier` 越权调用一律被拦截返回 `ContractErrorCategory::Unauthorized`；④ 依赖隔离与零新第三方依赖约束严格满足。

### PROT-021 跨端 TypeScript 契约零漂移与 `@auriga/contract-client` 风控及 Harness 管理指令强类型断言校验

- 用例级别：L1/L3
- 操作步骤：在仓库根目录与 `clients/` 目录执行跨端类型契约校验：① 在不设置 `AURIGA_UPDATE_TS_BINDINGS` 环境变量的严格校验模式下执行 `cargo test -p auriga-protocol ts_bindings --locked`，核对 Rust 真源生成输出与 `clients/packages/contract-client/src/generated/contract.ts`；② 在 `clients/tests/contract-types.test.ts` 添加正向与负向编译期类型断言：正向覆盖 `SessionTransportPort.sendCommand` 调用 `harness_config_list`、`harness_config_update`、`harness_circuit_reset` 及其返回值推导（`HarnessConfigListResult`、`HarnessRuntimeConfigItem`）、`HostDoctorSummary.harnesses`、`HarnessDoctorEntry`、`HarnessCircuitStateWire`、`HarnessCircuitReasonWire`、`HarnessDeploymentAdvisoryWire` 与新增 `ContractErrorCategory` 字面量；负向至少添加 2 组 `// @ts-expect-error`（如 `harness_config_update` 缺少必填 `enabled` 或向 `maxConcurrentProcesses` 传入非法类型、或将 `harness_config_list` 返回赋给 `HarnessRuntimeConfigItem`；`maxConcurrentProcesses` 已转为向后兼容可选字段并保留正向省略校验）；③ 在 `@auriga/contract-client` 单元测试补充三条新指令与扩展 `HostDoctorSummary` 编解码测试，随后执行 `npm run check:web`（含 `tsc --build tsconfig.json --pretty false`、`tsc --noEmit -p tests/tsconfig.json`、`eslint`、`clients/tests/workspace-boundaries.test.mjs`、`clients/tests/security-boundaries.test.mjs`）及 `npm --prefix clients run test:unit`。
- 预期结果：① `ts_bindings` 漂移检测退出码为 `0`，`clients/packages/contract-client/src/generated/contract.ts` 与 Rust 真源逐字一致；② `clients/tests/contract-types.test.ts` 中全部正向推导通过且全部 `// @ts-expect-error` 负向断言均准确触发 TypeScript 报错（无 TS2578 未使用指令错）；③ `npm run check:web` 与 `@auriga/contract-client` 单元测试全量退出码为 `0`，且生产构建 `dist/` 不含测试文件。

### PROT-022 推送目标绑定指令、摘要明文与扩展字段往返编解码、旧版兼容、脱敏及零新增依赖

- 用例级别：L2/L3
- 操作步骤：在 `crates/protocol` 运行单元测试与线上样本回归（`cargo test -p auriga-protocol --locked`）：① **正向往返与特性常量**：构造并执行 `serde_json` 与 `codec` 长度前缀帧往返编解码，覆盖 `CommandPayload::PushTargetRegister`（`action: "push_target_register"`，`notifierDeviceId`、`hpkePublicKeyB64`）↔ `CommandResponse::PushTargetRegister`（`pushTargetId`、`notifierDeviceId`、`updatedAtMs`）、`CommandPayload::PushTargetUnregister`（`action: "push_target_unregister"`，空参数 `{}`）↔ `CommandResponse::PushTargetUnregister`（覆盖 `removed: true, pushTargetId: Some(...)` 与 `removed: false, pushTargetId: None`）、`AttentionDigestPlaintext`（覆盖 `pendingApprovalIds` / `sessionIds` 非空及全空省略序列化）、携带显式 `revision: 42` 的 `AttentionDigestEnvelope`，以及携带可选绑定字段（`pushTargetConfigured`、`pushBindingNotifierId`、`boundPushTargetCount`）的 `PairedDeviceSummary`；同时核对 `FEATURE_ATTENTION_DIGEST_HPKE_V1 == "attention_digest_hpke_v1"`、`FEATURE_PUSH_TARGET_BINDING_V1 == "push_target_binding_v1"` 及 `HelloFrame.features` / `WelcomeFrame.accepted_features` 序列化键；② **旧版兼容与负向非法输入**：反序列化省略 `revision` 的旧版 `v1` `AttentionDigestEnvelope` JSON、省略新增可选绑定字段的旧版 `v1` `PairedDeviceSummary` JSON、带未知扩展字段的前向兼容帧及更新后的 `crates/protocol/tests/fixtures/v1/wire_samples.json` 全量回归；对缺失 `hpkePublicKeyB64`、缺失 `notifierDeviceId`、向 `push_target_unregister` 误传未知非法结构或未知 `action`（如 `"push_target_unknown"`）的样本执行反序列化拒收测试；核查序列化后的 `AttentionDigestPlaintext` 与 `PairedDeviceSummary` JSON 对象键名不含任何提示词正文、工具名、参数、文件路径、Diff、`hpkePublicKeyB64` 或原始 `pushTargetId`；③ **调试脱敏与零新运行时依赖**：构造携带高辨识公钥样本 `"BFAKE_HPKE_PUBKEY_SECRET_DO_NOT_LEAK_9988"` 的 `PushTargetRegisterParams` 并检查 `format!("{params:?}")`；核查 `crates/protocol/Cargo.toml` 中 `[dependencies]` 未新增任何异步、密码学或系统调用依赖。
- 预期结果：① 全部新增指令、响应、明文与扩展结构严格按 `snake_case` `action` 判别字段与 `camelCase` 属性键无损往返一致（`PushTargetRegisterParams` 不含 `clientDeviceId` 字段，线上载荷不含内部控制字段）；② 省略新增默认字段的旧版 `v1` 样本 `100%` 兼容解码（`AttentionDigestEnvelope.revision == 0`、`PairedDeviceSummary` 可选字段均为 `None`），`wire_samples.json` 全部样本回归通过；③ 缺失必填字段或未知 `action` 在反序列化阶段立即报错拒绝；④ `PushTargetRegisterParams` 的 `Debug` 输出仅呈现 `"[REDACTED]"`，样本串 `"BFAKE_HPKE_PUBKEY_SECRET_DO_NOT_LEAK_9988"` 出现次数严格为 `0`；⑤ `crates/protocol/Cargo.toml` 保持零新增外部运行时依赖（仅保留 `serde` 与 `serde_json`）。

### PROT-023 TypeScript 契约逐字零漂移与 `@auriga/contract-client` 新增推送指令双向类型断言

- 用例级别：L1/L3
- 操作步骤：在独立 worktree 根目录执行跨端契约校验与前端类型检查：① 在**未设置** `AURIGA_UPDATE_TS_BINDINGS` 环境变量的严格校验模式下运行 `cargo test -p auriga-protocol ts_bindings --locked`，核对 Rust 真源生成结果与 `clients/packages/contract-client/src/generated/contract.ts`；② 在 `clients/tests/contract-types.test.ts` 中新增正向与负向编译期类型断言：正向覆盖 `SessionTransportPort.sendCommand` 调用 `"push_target_register"`（传入 `PushTargetRegisterParams` 推导 `PushTargetRegisteredResult`）与 `"push_target_unregister"`（传入 `{}` 推导 `PushTargetUnregisteredResult`）、`AttentionDigestPlaintext`、`AttentionDigestEnvelope.revision`、`PairedDeviceSummary` 的可选 `pushTargetConfigured` / `pushBindingNotifierId` / `boundPushTargetCount` 字段及特性协商常量；负向添加至少 2 组 `// @ts-expect-error`（例如 `push_target_register` 缺少 `hpkePublicKeyB64` 或额外传入 `clientDeviceId`，以及将 `push_target_unregister` 的返回值直接赋给 `PushTargetRegisteredResult`）；③ 在 `@auriga/contract-client` 单元测试补充新指令编解码断言后运行 `npm run check:web`（含 `tsc --build tsconfig.json --pretty false`、`tsc --noEmit -p tests/tsconfig.json`、`clients/tests/workspace-boundaries.test.mjs`、`clients/tests/security-boundaries.test.mjs` 与包单测）。
- 预期结果：① `ts_bindings` 漂移检测测试退出码为 `0`，`clients/packages/contract-client/src/generated/contract.ts` 与 Rust 契约真源逐字一致并导出 `AttentionDigestPlaintext`、`PushTargetRegisterParams`、`PushTargetRegisteredResult`、`PushTargetUnregisteredResult`、`push_target_register`、`push_target_unregister` 及特性常量；② `npm run check:web` 全量退出码为 `0`；③ `clients/tests/contract-types.test.ts` 中全部 `// @ts-expect-error` 均精确触发 TypeScript 类型检查报错（未出现 TS2578 未使用指令错误），且构建产物目录 `clients/packages/contract-client/dist/` 不包含任何测试文件。

### PROT-024 公开协议版本化 JSON Schema 单一真源导出、逐字防漂移与零运行时依赖合规

- 用例级别：L1/L3
- 操作步骤：在隔离工作树根目录执行契约测试、样本结构校验与依赖门禁：① **逐字零漂移与更新开关验证**：在**不设置** `AURIGA_UPDATE_JSON_SCHEMA` 环境变量的严格校验模式下运行 `cargo test -p auriga-protocol --locked`，核对实时渲染的规范化 JSON Schema 文本（`\n` 行尾与 2 空格缩进）与仓内 `schemas/protocol/v1/auriga-protocol.v1.schema.json` 是否逐字完全一致，并核查 `schemas/protocol/v1/README.md` 包含协议版本、能力协商常量（`attention_digest_hpke_v1`、`push_target_binding_v1`）、`256B` 定长填充及 RFC 9180 HPKE AAD 拼装说明（同时验证在受控路径设置 `AURIGA_UPDATE_JSON_SCHEMA=1` 可导出相同规范文本）；② **顶层类型、`TimelineGeneration` / 开放枚举映射、`v1` 样本结构校验与负向拒收**：解析导出的 `auriga-protocol.v1.schema.json` `$defs` 与根结构，核验其完整覆盖 `ClientFrame`、`ServerFrame`、`HelloFrame`、`WelcomeFrame`、`GoodbyeFrame`、全部 `34` 类强类型 `CommandPayload` `action` 指令与 `CommandResponse`、`WatchTopic`/`WatchState`、`StreamResumeCursor`/`TimelineDelta`/`StreamLaggedNotice`、`AttentionDigestEnvelope`/`AttentionDigestPlaintext`、`PushTargetRegisterParams`/`PushTargetRegisteredResult`/`PushTargetUnregisteredResult`、`PairedDeviceSummary`/`PendingPairingRequestSummary` 及标准枚举（`ContractErrorCategory`、`AccessScope`、`ClientKind`、`RemotePeerRole`、`DisconnectReason`），并明确检查 `TimelineGeneration` 映射为 `type: "string"`（附 `^tg1_[0-9a-f]{16}_[0-9a-f]{16}$` 正则格式约束）且全部 `21` 个开放 `#[serde(other)]` 枚举映射为 `anyOf: [{ enum: [...] }, { type: "string" }]`；在测试中以结构化 JSON Schema 校验逻辑逐条核验 `crates/protocol/tests/fixtures/v1/wire_samples.json` 全量样本（覆盖 `ClientFrame`、`ServerFrame`、`AttentionDigestPlaintext`、`TimelineGeneration` 字符串、`future_*` 未知变体及未知扩展字段）全部匹配，并添加负向断言校验缺失必填字段或非法 `action` 样本被拒收；同时确认既有 `ts_bindings` 测试与 `npm run check:web` 无任何回归；③ **零运行时依赖污染与供应链/工作区依赖合规**：检查 `crates/protocol/Cargo.toml` 中 `[dependencies]` 仅保留 `serde` 与 `serde_json`（`schemars` 仅位于 `[dev-dependencies]` 并通过 `#[cfg_attr(test, ...)]` 挂载），随后运行 `cargo test -p auriga-node --test workspace_dependency_rules --locked`、`cargo test -p auriga-node -p auriga-desktop --all-features --test workspace_dependency_rules --locked` 与 `cargo deny check --locked`。
- 预期结果：① 默认校验模式下 `cargo test -p auriga-protocol --locked` 退出码为 `0`，实时渲染输出与 `schemas/protocol/v1/auriga-protocol.v1.schema.json` 逐字完全一致，配套 `schemas/protocol/v1/README.md` 规范完整；② Schema 精确覆盖全部 `34` 类 `CommandPayload` 指令、`ServerFrame`/`WatchState`/`AttentionDigestPlaintext` 与核心枚举，`TimelineGeneration` 映射为符合正格式的 `string`、`21` 个 `#[serde(other)]` 枚举输出开放 `anyOf` 结构；结构化 Schema 校验逻辑对 `v1/wire_samples.json` 全量样本（含 `future_*` 与未知扩展字段）100% 匹配通过且精确拒收缺字段或非法 `action` 负向样本，`ts_bindings` 与 `npm run check:web` 均通过；③ `crates/protocol/Cargo.toml` 生产 `[dependencies]` 保持零新增外部运行时依赖，`workspace_dependency_rules`（含与不含 `desktop-shell`）及 `cargo deny check --locked`（六目标依赖图、许可证与多版本策略）全部退出码为 `0`。

### PROT-025 `UserPromptStatus` 前向与向后兼容、`v1` 样本回归及 TS/JSON Schema 零漂移

- 用例级别：L1/L2/L3
- 操作步骤：在 `crates/protocol` 与 `clients/` 下执行协议编解码、跨端生成一致性与依赖合规验证：① **Rust 编解码往返、省略兼容与未知兜底**：运行 `cargo test -p auriga-protocol --locked`，分别构造并经 `serde_json` 与 `codec` 长度前缀帧往返编解码携带 `prompt_status: Some(UserPromptStatus::CancelledQueued)` 与 `prompt_status: None` 的 `TimelineDelta` 与 `TimelineHistoryItem`（覆盖 `UserPrompt` 与非 `UserPrompt` 条目）；反序列化省略 `promptStatus` 字段的旧版 `TimelineDelta` / `TimelineHistoryItem` JSON，以及携带 `"promptStatus": "future_prompt_status"` 的前向兼容 JSON；同步更新并回归解析 `crates/protocol/tests/fixtures/v1/wire_samples.json` 全量样本；核查 `crates/protocol/Cargo.toml` 的 `[dependencies]` 未引入任何新增外部运行时依赖；② **TypeScript 绑定与 JSON Schema 零漂移验证**：在**不设置** `AURIGA_UPDATE_TS_BINDINGS` 与 `AURIGA_UPDATE_JSON_SCHEMA` 环境变量的严格校验模式下运行 `cargo test -p auriga-protocol --locked`（含 `ts_bindings` 与 `json_schema` 校验），核对实时导出与 `clients/packages/contract-client/src/generated/contract.ts`、`schemas/protocol/v1/auriga-protocol.v1.schema.json` 逐字一致，检查 `UserPromptStatus` 在 JSON Schema 中映射为开放枚举 `anyOf: [{ enum: ["cancelled_queued"] }, { type: "string" }]` 且 `TimelineDelta` / `TimelineHistoryItem` 均声明可选 `promptStatus`；③ **前端强类型正反断言**：在 `clients/tests/contract-types.test.ts` 中覆盖 `UserPromptStatus`、`TimelineDelta.promptStatus` 与 `TimelineHistoryItem.promptStatus` 正向推导，并添加至少一组带有 `// @ts-expect-error` 的负向不匹配赋值断言（如将非枚举字面量 `"bad_prompt_status"` 或数字赋给 `promptStatus`），随后在根目录执行 `npm run check:web`（含 `tsc --build`、`tsc --noEmit -p tests/tsconfig.json`、`eslint` 与边界测试）。
- 预期结果：① 携带 `UserPromptStatus::CancelledQueued` 的载荷精确序列化为 `"promptStatus": "cancelled_queued"` 且无损往返；`prompt_status: None` 条目在序列化 JSON 中省略 `"promptStatus"` 键；省略该字段的旧版载荷默认反序列化为 `None`；未知枚举字符串 `"future_prompt_status"` 安全解析至 `UserPromptStatus::Unknown` 而不引发整帧解析失败；`wire_samples.json` 全量回归通过，`crates/protocol/Cargo.toml` 保持零新增外部运行时依赖；② `ts_bindings` 与 `json_schema` 逐字防漂移检测全部退出码为 `0`；③ `npm run check:web` 退出码为 `0`，全部 `// @ts-expect-error` 均被 TypeScript 严格捕获而未触发 TS2578 未使用指令错误，且生产 `dist/` 不含测试文件。

### PROT-026 `HarnessCapabilities` 能力协商契约往返、旧版样本回填与 `DriverTrackWire::Unknown` 兜底

- 用例级别：L2/L3
- 操作步骤：在 `crates/protocol` 运行 `cargo test -p auriga-protocol --locked`：① 构造携带完整 `HarnessCapabilities`（包含 `driverTrack` 覆盖 `Auto`/`StandardAcp`/`Native`、`supportsEffort`、`supportedEfforts: ["low","medium","high","xhigh"]`、`supportsSteer`、`supportsFork`、`supportsRevert`、`supportsReview`、`supportsStructuredDiff`、`supportsUsageTelemetry`）的 `HarnessDoctorEntry`、`HarnessRuntimeConfigItem`、`SessionSummary` 与 `SessionCreatedResult` 样本，分别经 `serde_json` 与 `codec` 长度前缀帧执行编解码往返，核对 JSON 属性键命名；② 构造省略 `capabilities` 字段的旧版 `v1` `HarnessDoctorEntry`、`HarnessRuntimeConfigItem`、`SessionSummary` 与 `SessionCreatedResult` JSON 样本执行反序列化；③ 构造含未知枚举 `"driverTrack": "future_track_v9"` 与未知嵌套扩展字段的 `HarnessCapabilities` JSON 样本执行反序列化，并核查 `crates/protocol/Cargo.toml` 无新增外部运行时依赖。
- 预期结果：① 全部四类运行与会话视图均按 `camelCase` 精确无损往返序列化 `HarnessCapabilities` 的所有布尔标记与 `supportedEfforts` 列表；② 省略 `capabilities` 的旧版 `v1` 样本 100% 兼容解码且不报错，回填保守不可用默认视图（`driver_track == DriverTrackWire::Unknown`、全部七项 `supports_* == false`、`supported_efforts.is_empty()`）；③ 未知 `"driverTrack"` 字符串安全解析为 `DriverTrackWire::Unknown` 且未知扩展字段被透明忽略而不影响同帧合法字段；④ `auriga-protocol` 保持零新增外部运行时依赖。

### PROT-027 五组会话超集控制指令、`ReviewTargetWire` 四态往返、旧 `effort` 省略兼容与非法载荷拒收

- 用例级别：L2/L3
- 操作步骤：在 `crates/protocol` 运行 `cargo test -p auriga-protocol --locked`：① 分别构造携带 `effort: Some("high")` 与省略 `effort: None` 的 `CommandPayload::SessionPrompt` / `ExternalSessionPrompt` 样本执行往返，以及反序列化缺少 `effort` 键的旧版 `v1` JSON；② 构造并经 `serde_json` 与 `codec` 长度前缀帧往返编解码四组新指令与对应响应：`CommandPayload::SessionSteer`（`action: "session_steer"`，核查序列化 JSON 仅含 `sessionId`/`text`/`attachmentBlobIds` 而绝不含客户端自报 `expectedTurnId`、`durability` 或 `controlEpoch`）↔ `CommandResponse::SessionSteered`（`sessionId`/`runId`/`turnId`）、`CommandPayload::SessionFork`（`action: "session_fork"`）↔ `CommandResponse::SessionForked`（`sourceSessionId`/`forkedSessionId`/`generation`）、`CommandPayload::SessionRevert`（`action: "session_revert"`，`beforeTurnIndex`）↔ `CommandResponse::SessionReverted`（显式校验 `filesystemUnchanged: true`、`generation`、`revertedToTurnIndex`）、`CommandPayload::SessionReview`（`action: "session_review"`）↔ `CommandResponse::SessionReviewStarted`（`sessionId`/`runId`/`generation`）；③ 对 `ReviewTargetWire` 分别测试全部四种变体（`{"type":"uncommittedChanges"}`、`{"type":"baseBranch","branch":"main"}`、`{"type":"commit","sha":"...","title":"..."}`、`{"type":"custom","instructions":"..."}`）；④ 输入含未知 `ReviewTargetWire` `type`（`"futureTarget"`）、未知 `action`、缺失 `beforeTurnIndex` 或越界负整数、缺失 `text` 的非法指令样本测试反序列化拒收，同时检查含合成 `instructions` 秘文哨兵的结构 `Debug` 脱敏表现。
- 预期结果：① 全部合法超集指令与响应均精确携带 `snake_case` `action` 判别字段与 `camelCase` 属性键无损往返，`effort: None` 时从序列化 JSON 隐去 `"effort"` 键且旧版无 `effort` 样本 100% 兼容解码；② `SessionSteerParams` 不包含任何客户端声明的 `expectedTurnId`、`durability` 或 `controlEpoch` 字段；`SessionRevertedResult` 无损往返 `filesystemUnchanged: true`；`ReviewTargetWire` 四类目标精确对齐 `#[serde(tag = "type", rename_all = "camelCase")]` 线格式；③ 未知 `ReviewTargetWire` 目标、未知 `action` 与缺失/非法类型参数均在反序列化阶段立即报错拒绝；④ 含敏感 `instructions`/`text` 哨兵的结构调试输出按协议脱敏边界无泄漏且 `crates/protocol/Cargo.toml` 零新增外部运行时依赖。

### PROT-028 `FileDiff` / `TurnUsage` 时间线模型、`Unknown` 前向兜底、`wire_samples.json` 全量回归与零新依赖

- 用例级别：L2/L3
- 操作步骤：在 `crates/protocol` 运行 `cargo test -p auriga-protocol --locked`：① 构造 `TimelineItemKind::FileDiff`（`"file_diff"`）与 `TimelineItemKind::TurnUsage`（`"turn_usage"`）及对应 `TimelineDelta` 与 `TimelineHistoryItem`，其中 `FileDiffPayload { itemId, files, totalRawBytes }` 覆盖 `FileDiffChangeKind` 的 `Add`、`Delete`、`Update` 及含 `"movePath"`、`truncated: true`、`diffBlobId: Some("df-0123456789abcdef0123456789abcdef")`、`preview` 受限文本、`byteLen` 的多条目，以及 `TurnUsagePayload { last, total, modelContextWindow: Some(258400) }`（覆盖 `inputTokens`、`cachedInputTokens`、`cacheWriteInputTokens`、`outputTokens`、`reasoningOutputTokens`、`totalTokens`）执行 `serde_json` 与 `codec` 帧往返；② 构造仅含旧字段（`fileDiff: None`、`turnUsage: None`）的 `TimelineDelta` / `TimelineHistoryItem` 验证序列化省略对应键，以及反序列化包含 `"kind": "future_diff_kind"`（`FileDiffChangeKind::Unknown`）、`"itemKind": "future_timeline_kind"`（`TimelineItemKind::Unknown`）与未知扩展键的前向兼容样本；③ 回归解析更新后的 `crates/protocol/tests/fixtures/v1/wire_samples.json` 全量样本（同时验证既有历史 `v1` 样本保持 100% 完整且未发生破坏性改写）；④ 检查 `crates/protocol/Cargo.toml` 无新增外部运行时依赖且公开 DTO 零 `serde_json::value::RawValue` 暴露。
- 预期结果：① `FileDiff` 与 `TurnUsage` 精确按 `"file_diff"` / `"turn_usage"` 与 `camelCase` 属性键无损往返，`cachedInputTokens`、`diffBlobId`、`totalRawBytes` 等字段逐字节一致；② 省略可选 `fileDiff` / `turnUsage` 时 JSON 不输出冗余 `null` 键；未知 `FileDiffChangeKind` 与 `TimelineItemKind` 安全退化为 `Unknown` 分支而不失败；③ `wire_samples.json` 全部既有与新增 `v1` 样本 100% 解析通过；④ `auriga-protocol` 保持零新增外部运行时依赖且公开 DTO 零 `RawValue`。

### PROT-029 跨端 TypeScript 契约零漂移、`contract-client` 双向 `// @ts-expect-error` 断言与工作台零 UI 改动兼容编译

- 用例级别：L1/L3
- 操作步骤：在独立 worktree 根目录执行跨端契约与前端检查：① 在**未设置** `AURIGA_UPDATE_TS_BINDINGS` 环境变量的严格校验模式下运行 `cargo test -p auriga-protocol ts_bindings --locked`，核对 Rust 真源渲染输出与 `clients/packages/contract-client/src/generated/contract.ts` 一致性；② 检查 `clients/packages/contract-client/src/index.ts` 与 `clients/tests/contract-types.test.ts`，验证正向类型覆盖 `HarnessCapabilities`、`DriverTrackWire`、`SessionPromptParams.effort`、`ExternalSessionPromptParams.effort`、`SessionTransportPort.sendCommand` 调用 `"session_steer"` / `"session_fork"` / `"session_revert"` / `"session_review"` 及其强类型响应、`ReviewTargetWire` 四类目标、`FileDiffPayload` / `FileDiffEntry` / `FileDiffChangeKind` 与 `TurnUsagePayload` / `TokenUsageBreakdownWire`；并在 `clients/tests/contract-types.test.ts` 验证至少 `3` 组带 `// @ts-expect-error` 的负向编译期类型断言（如向 `"session_steer"` 误传未声明的 `expectedTurnId` 或缺失 `text`、将 `"session_revert"` 响应赋给 `SessionForkedResult`、向 `"session_review"` 传入非法 `target.type`）；③ 在仓库根目录运行 `npm run check:web`（含 `tsc --build tsconfig.json --pretty false`、`tsc --noEmit -p tests/tsconfig.json`、`eslint`、`clients/tests/workspace-boundaries.test.mjs`、`clients/tests/security-boundaries.test.mjs`）及 `npm --prefix clients run test:unit`，同时核查 `git diff` 确认 `clients/apps/desktop` 仅包含新契约字段的最小默认兼容性补全而无 UI 布局或交互重构。
- 预期结果：① `ts_bindings` 漂移检测测试退出码为 `0`，`contract.ts` 与 Rust 契约真源逐字一致；② `clients/tests/contract-types.test.ts` 中全部正向推导通过，且全部 `// @ts-expect-error` 负向断言均精确触发 TypeScript 编译期报错（未出现 TS2578 未使用指令报错）；③ `npm run check:web` 与 `npm --prefix clients run test:unit` 全量退出码为 `0`，`clients/packages/contract-client/dist/` 不含任何测试文件，且 `desktop-workbench` 保持零 UI 与面板重构。

### PROT-030 `HarnessCapabilities` 能力清单与 `session_rename` / `session_config_update` 往返编解码、旧版兼容、脱敏 `Debug` 及控制面占位鉴权

- 用例级别：L2/L3/L5
- 操作步骤：在独立工作区执行两阶段验证：① **契约编解码、旧版兼容与脱敏调试**（`cargo test -p auriga-protocol --locked`）：构造携带完整 `HarnessCapabilities`（含 `models`、`defaultModel`、`permissionModes`（含 `HarnessPermissionModeWire { id, label, description, dangerous: true }`）与 `defaultPermissionMode`）的 `HarnessDoctorEntry`、`HarnessRuntimeConfigItem`、`SessionSummary`、`SessionCreatedResult` 样本及省略 `capabilities` 或新扩展字段的旧版 `v1` JSON 样本执行 `serde_json` 与 `codec` 长度前缀帧往返；构造并编解码 `CommandPayload::SessionRename`（`action: "session_rename"`，分别覆盖 `title: Some("敏感会话标题_SENTINEL")` 与 `title: None` 清空标题，以及省略 `title` 键的旧载荷）↔ `CommandResponse::SessionRename(SessionSummary)`、`CommandPayload::SessionConfigUpdate`（`action: "session_config_update"`，含可选 `model` / `permissionMode`）↔ `CommandResponse::SessionConfigUpdate(SessionSummary)`，以及携带/省略 `model`、`permissionMode` 的 `SessionCreateParams` 与 `SessionSummary`；对携带 `/secret/workspace/path_SENTINEL` 与 `敏感会话标题_SENTINEL` 的 `SessionRenameParams`、`SessionCreateParams` 与 `SessionSummary` 检查 `format!("{val:?}")` 输出；核查 `crates/protocol/Cargo.toml` 无新增外部运行时依赖；② **控制面幂等归类、授权矩阵与非静默占位保护**（`cargo test -p auriga-node --locked`）：核查 `domain::ops::command_durability` 对 `SessionRename` 与 `SessionConfigUpdate` 的持久级别归类；通过 `TrustGate` 建立 `LocalOwner`、`RemoteClient`、`LocalAdmin` 与 `RemoteNotifier` 四类连接，向挂载默认 `HarnessPort`/`HarnessSessionHandle` 占位实现的内存控制面依次提交 `session_rename`、`session_config_update` 及携带 `model`/`permissionMode` 的 `session_create`。
- 预期结果：① 全部 `HarnessCapabilities`、`HarnessPermissionModeWire`、`session_rename`、`session_config_update`、`SessionCreateParams` 与 `SessionSummary` 严格按 `snake_case` `action` 与 `camelCase` 属性键无损往返（`SessionRenameParams { title: None }` 序列化保留 `"title": null`），省略 `capabilities` 或新扩展字段的旧版 `v1` 样本 100% 兼容解码为保守默认值（空 `models`/`permissionModes` 列表与 `None`）；② `SessionRenameParams`、`SessionCreateParams` 与 `SessionSummary` 的 `Debug` 文本对工作区路径与标题原文严格输出 `"[REDACTED]"`，绝不出现 `"path_SENTINEL"` 或 `"敏感会话标题_SENTINEL"`；③ `SessionRename` 与 `SessionConfigUpdate` 精确归属 `CommandDurability::Persistent`；控制面对 `SessionWriteToken` 严格鉴权，`LocalAdmin` 与 `RemoteNotifier` 调用 `session_rename`、`session_config_update` 或带新字段的 `session_create` 一律被拦截返回 `ContractErrorCategory::Unauthorized`；`LocalOwner` 与 `RemoteClient` 调用占位 `session_rename`/`session_config_update` 或带未就绪 `model`/`permissionMode` 的 `session_create` 一律显式返回 `ContractErrorCategory::CapabilityUnsupported` 而不静默丢弃字段；④ `crates/protocol/Cargo.toml` 保持零新增外部运行时依赖。

### PROT-032 Git Worktree 生命周期与 2A `grantedRole` 降级契约、失败关闭、TS/JSON Schema 零漂移及前端双向类型断言

- 用例级别：L1/L2/L3/L5
- 操作步骤：在仓库根目录执行四组跨端契约、控制面拦截与前端类型验证（原始日志存入 `testing/runs/pairing-role-downgrade-b08/`）：① **Worktree 与 `grantedRole` 编解码、旧样本兼容及脱敏 `Debug`**（`cargo test -p auriga-protocol --all-targets --all-features --locked`）：构造并编解码携带与省略 `useWorktree`/`baseBranch`/`newBranch` 的 `SessionCreateParams` 与 `SessionForkParams`、携带与省略 `gitBranch`/`isWorktree`/`worktreePath`/`worktreeCleaned` 的 `SessionSummary`、携带与省略 `cleanupWorktree` 的 `SessionArchiveParams` 与 `SessionDeleteHardParams`，以及携带已知角色、未知角色字符串 `"future_peer_role"` 与省略 `grantedRole` 的 `PairingRequestDecideParams`；对含 `/secret/worktree/dir_SENTINEL` 的 `SessionSummary` 检查 `format!("{summary:?}")` 输出；② **`ts_bindings`、`json_schema`（`41` 变体闭合）零漂移与零新增运行时依赖**（不设置 `AURIGA_UPDATE_TS_BINDINGS` 与 `AURIGA_UPDATE_JSON_SCHEMA` 环境变量）：核验 `ts_bindings` 确认 `clients/packages/contract-client/src/generated/contract.ts` 与 Rust 真源逐字一致（且 `SessionArchiveParams` / `SessionDeleteHardParams` 导出 `cleanupWorktree?: boolean`、`HarnessConfigUpdateParams` 导出 `maxConcurrentProcesses?: number`）；核验 `json_schema` 确认 `schemas/protocol/v1/auriga-protocol.v1.schema.json` 逐字一致、完整覆盖 `41` 个闭合 `CommandPayload` 变体且 `cleanupWorktree` 与 `maxConcurrentProcesses` 均不在 `required` 数组中；全量回归校验 `crates/protocol/tests/fixtures/v1/wire_samples.json`；核查 `crates/protocol/Cargo.toml` `[dependencies]` 无新增外部运行时依赖并运行 `cargo test -p auriga-node --test workspace_dependency_rules --locked`；③ **控制面未实现 Worktree 保护与 `grantedRole` 入口前置失败关闭**（`cargo test -p auriga-node --locked`）：核验 `session_archive`、`session_delete_hard`、`session_create`、`session_fork` 将未实现 Worktree 参数拦截置于方法入口最前，以及 `pairing_request_decide` 在入口前置拦截 `Some(RemotePeerRole::Unknown)` 与 `approve == false` 非空 `grantedRole`；在内存控制面以合法权限分别使用存在与**不存在的 `request_id`/`session_id`** 提交：携带 `useWorktree: Some(true)` / `baseBranch` / `newBranch` 的 `session_create`（并对照 `useWorktree: Some(false)` 正常路径）与 `session_fork`、携带 `cleanupWorktree: true` 的 `session_archive` 与 `session_delete_hard`，以及 `pairing_request_decide`（分别测试：`approve: true/false` 携带 `Some(RemotePeerRole::Unknown)`、`approve: false` 携带 `Some(RemotePeerRole::Client | RemotePeerRole::Notifier)`，以及 `approve: true` 携带 `Some(RemotePeerRole::Client | RemotePeerRole::Notifier)` 对不存在 `request_id` 走待审队列查找），同时核查拒绝路径未触发删除守卫或锁副作用；④ **前端强类型正负向 `// @ts-expect-error` 断言、既有 `PROT-021` 同步修订与零 UI 改动检查**：核查 `clients/tests/contract-types.test.ts` 覆盖全部新增指令、并发池常量、Worktree 字段、`grantedRole`、可选 `cleanupWorktree` 及**省略 `maxConcurrentProcesses` 调用 `harness_config_update`** 的正向编译期类型断言，并确认因 `HarnessConfigUpdateParams.maxConcurrentProcesses` 转为可选，已将 `clients/tests/contract-types.test.ts` 第 609 行既有 `PROT-021` 原“缺少 `maxConcurrentProcesses`”的 `// @ts-expect-error` 同步修订为有效负向断言（如缺少必填 `enabled` 或传入非法类型 `maxConcurrentProcesses: "2"`，归档时同步更新长期套件 `PROT-021` 描述），同时新增至少 `3` 组覆盖新指令/字段的 `// @ts-expect-error` 负向不匹配断言；随后在仓库根目录执行 `npm run check:web`（含 `tsc --build tsconfig.json --pretty false`、`tsc --noEmit -p tests/tsconfig.json`、`eslint`、`workspace-boundaries.test.mjs`、`security-boundaries.test.mjs`、`vitest` 单测及 `vite build`）与 `npm run check:spec`。
- 预期结果：① 省略新增字段的旧版载荷 100% 兼容解码（`cleanupWorktree == false`、`isWorktree == false`、`worktreeCleaned == false`、`grantedRole == None`、`worktreePath == None`）；未知 `grantedRole` 字符串安全解析为 `Some(RemotePeerRole::Unknown)`；`SessionSummary` `Debug` 对 `worktreePath` 输出 `"[REDACTED]"` 且绝不含 `"dir_SENTINEL"`；② `ts_bindings` 与 `json_schema` 逐字零漂移校验退出码为 `0`，`auriga-protocol.v1.schema.json` 闭合包含 `41` 个 `CommandPayload` 变体，`wire_samples.json` 全量样本回归通过，`crates/protocol/Cargo.toml` 保持零新增外部运行时依赖且 `workspace_dependency_rules` 退出码为 `0`；③ 控制面对启用 Worktree 的 `session_create`/`session_fork`、`cleanupWorktree == true` 的 `session_archive`/`session_delete_hard` 均在入口最前优先返回 `ContractErrorCategory::CapabilityUnsupported`（即使目标 `session_id` 不存在亦不报 `NotFound` 且不产生删除守卫/锁副作用；`useWorktree: Some(false)` 保持正常创建行为）；对 `pairing_request_decide` 在入口前置拦截 `Some(RemotePeerRole::Unknown)`（含 `approve: true/false`）及 `approve == false` 携带非空 `grantedRole`（含不存在 `request_id`）均直接返回 `ContractErrorCategory::InvalidRequest`，而 `approve: true` 携带 `Some(RemotePeerRole::Client | RemotePeerRole::Notifier)` 对不存在 `request_id` 走待审队列查找返回 `ContractErrorCategory::InvalidRequest`（而非 `CapabilityUnsupported`），绝不静默丢弃或误授高权限；④ `npm run check:web` 与 `npm run check:spec` 全部退出码为 `0`，`clients/tests/contract-types.test.ts` 中全部正向（含省略 `maxConcurrentProcesses` 调用 `harness_config_update`）与 `// @ts-expect-error` 负向断言（含修订后的 `PROT-021` 断言）均准确生效且绝不触发 `TS2578` 未使用指令报错，生产构建 `dist/` 不含测试文件且桌面工作台保持零 UI 重构；Linux/macOS 平台实测在 Windows 本地验收中如实标记 `not-run`。

### PROT-033 `PlanChecklist` 编解码、旧版省略兼容、脱敏 `Debug` 与流合并透传

- 用例级别：L2/L3/L5
- 操作步骤：在独立工作区执行协议编解码、脱敏及流合并验证：① **契约编解码与旧版省略兼容**（`cargo test -p auriga-protocol --locked`）：构造 `TimelineItemKind::PlanChecklist`（`"plan_checklist"`）以及携带 `PlanChecklistPayload`（分别覆盖含 `title: Some("计划标题_SENTINEL")` 与省略 `title: None`，`items` 覆盖 `PlanChecklistItemStatus` 的 `Pending`、`InProgress`、`Completed` 与未知未来状态字符串 `"future_step_status"`）的 `TimelineDelta` 与 `TimelineHistoryItem`，执行 `serde_json` 与 `codec` 长度前缀帧往返测试；反序列化省略 `planChecklist` 字段的旧版 `v1` `TimelineDelta` / `TimelineHistoryItem` JSON 样本，并检查 `plan_checklist: None` 序列化行为；② **自定义脱敏 `Debug` 校验**：构造含敏感标题 `"计划标题_SENTINEL"` 与条目正文 `"步骤秘文_SENTINEL"` 的 `PlanChecklistItem`、`PlanChecklistPayload`、`TimelineDelta` 与 `TimelineHistoryItem`，检查 `format!("{val:?}")` 输出；③ **控制面时间线流合并透传校验**（`cargo test -p auriga-node --locked`）：在 `crates/node` 通过 `ingress::session` 时间线增量流合并窗口（`IndexedStreamCoalescer` / `AnchorMeta`）处理同一条目上携带 `planChecklist` 的连续 `DeltaMergeMode::Append` 与 `DeltaMergeMode::Replace` 帧（含后继帧仅更新部分文本或替换最新清单快照的场景）。
- 预期结果：① `TimelineItemKind::PlanChecklist` 与 `PlanChecklistItemStatus` 严格按 `snake_case`（`"plan_checklist"`、`"pending"`、`"in_progress"`、`"completed"`）编解码，属性键按 `camelCase`（`planChecklist`、`title`、`items`、`id`、`text`、`status`）无损往返；未知条目状态安全映射为 `PlanChecklistItemStatus::Unknown`；旧版省略 `planChecklist` 样本 100% 兼容解码为 `plan_checklist == None`，且 `None` 字段序列化时不输出冗余键；② `PlanChecklistItem`、`PlanChecklistPayload` 及外层时间线结构体的 `Debug` 输出对 `title` 与 `text` 严格输出 `"[REDACTED]"`，绝不出现 `"计划标题_SENTINEL"` 或 `"步骤秘文_SENTINEL"` 原文；③ 控制面时间线流合并帧在 `Append` 合并与 `Replace` 替换后均完整保留最新 `planChecklist` 快照，绝不丢失任务清单载荷。

### PROT-034 `ElicitationCard` 与 `elicitation_respond` 往返编解码、闭合裁决失败关闭、脱敏与控制面鉴权裁决

- 用例级别：L2/L3/L5
- 操作步骤：在独立工作区执行契约编解码、闭合安全枚举校验、脱敏及控制面授权路由验证（原始日志存入 `testing/runs/elicitation-barrier-b06/`）：① **提问卡与 `elicitation_respond` 往返及旧版兼容**（`cargo test -p auriga-protocol --locked`）：构造 `TimelineItemKind::ElicitationCard`（`"elicitation_card"`）以及覆盖 `ElicitationCardStatus` 的 `Pending`、`Submitted`、`Cancelled` 与未知未来状态字符串 `"future_card_status"` 的 `ElicitationCardPayload`（含 `1..N` 多子题 `ElicitationQuestionWire`（含可选 `shortStem`、`prompt`、`multiSelect`、`options: Vec<ElicitationOptionWire>`）、卡片级 `allowCustomInput`、可选 `subagentSessionId` 与冻结回显 `submittedAnswer: Some(ElicitationAnswerSnapshot { answers, custom_note })`），在 `TimelineDelta` 与 `TimelineHistoryItem` 上执行 `serde_json` 与 `codec` 长度前缀帧往返，并反序列化省略 `elicitationCard` 的旧版时间线 JSON；构造并往返编解码 `CommandPayload::ElicitationRespond(ElicitationRespondParams)`（`action: "elicitation_respond"`，覆盖 `ElicitationDecisionInput::Submit { answers, custom_note }` 与 `ElicitationDecisionInput::Cancelled`）↔ `CommandResponse::ElicitationRespond(ElicitationRespondedResult)`，并输入含未知 `kind` 变体（如 `{"kind":"future_decision"}`）的 `ElicitationDecisionInput` 及 `elicitation_respond` 非法 JSON 样本测试反序列化；② **全量自定义脱敏 `Debug` 校验**：对携带敏感哨兵的 `ElicitationOptionWire`（`"label_SENTINEL"`、`"desc_SENTINEL"`）、`ElicitationQuestionWire`（`"stem_SENTINEL"`、`"prompt_SENTINEL"`）、`ElicitationAnswerSnapshot`、`ElicitationCardPayload`、`ElicitationDecisionInput` 与 `ElicitationRespondParams`（`"note_SENTINEL"`）检查 `format!("{val:?}")` 输出；③ **控制面幂等归类、流合并透传、`SessionWriteToken` 鉴权与 `SessionActor` 串行裁决路由**（`cargo test -p auriga-node --locked`）：核验 `domain::ops::command_durability` 对 `CommandPayload::ElicitationRespond` 的持久级别归类；校验 `ingress::session` 增量合并保留最新 `elicitation_card` 快照；通过 `TrustGate` 建立 `LocalOwner`、`RemoteClient`、`LocalAdmin` 与 `RemoteNotifier` 四类连接，分别在无对应待决提问卡片以及存在合法/非法待决卡片状态下向控制面提交 `elicitation_respond`；④ **跨端契约零漂移基线回归**：在不设置 `AURIGA_UPDATE_TS_BINDINGS` 与 `AURIGA_UPDATE_JSON_SCHEMA` 环境变量模式下运行 `cargo test -p auriga-protocol --all-targets --all-features --locked` 与 `npm run check:web`（核对 `clients/tests/contract-types.test.ts` 正负向类型断言持续有效）。
- 预期结果：① `ElicitationCardPayload`（含多子题、冻结 `submittedAnswer` 与未知状态兜底 `ElicitationCardStatus::Unknown`）与 `elicitation_respond`（`#[serde(tag = "kind", rename_all = "snake_case", rename_all_fields = "camelCase")]` 闭合 `submit` / `cancelled`）无损往返；省略 `elicitationCard` 的旧版时间线 JSON 解码为 `elicitation_card == None`；② 闭合安全枚举 `ElicitationDecisionInput` 对未知 `kind` 变体在反序列化阶段立即报错失败关闭（无 `Unknown` 兜底）；③ 所有含题干、选项描述或补充说明的结构体 `Debug` 文本均严格脱敏为 `"[REDACTED]"`，绝不泄露 `"label_SENTINEL"`、`"desc_SENTINEL"`、`"stem_SENTINEL"`、`"prompt_SENTINEL"` 或 `"note_SENTINEL"`；④ `CommandPayload::ElicitationRespond` 精确归类为 `CommandDurability::Persistent`；控制面流合并完整保留最新 `elicitationCard`；控制面对 `LocalAdmin` 与 `RemoteNotifier` 调用 `elicitation_respond` 一律拦截返回 `ContractErrorCategory::Unauthorized`，对 `LocalOwner` 与 `RemoteClient` 调用登记 `Persistent` 幂等分类并路由至目标 `SessionActor` 执行真实校验裁决（无对应待决卡片或答案非法时返回 `ContractErrorCategory::InvalidRequest`，不再返回旧占位 `CapabilityUnsupported`）；⑤ `auriga-protocol` TS / JSON Schema 零漂移校验与 `npm run check:web` 全绿退出码为 `0`。

### PROT-035 工作区文件列表、`workspace_read_file` 内联与 Blob 旁路双模式、脱敏、权鉴及跨端零漂移

- 用例级别：L1/L2/L3/L5
- 操作步骤：在独立工作区执行跨端契约、控制面权鉴与前端类型全量验证（原始日志存入 `testing/runs/contract-workbench-c02/`）：① **阈值常量、工作区指令双模式编解码、脱敏 `Debug` 与 `v1` 样本回归**（`cargo test -p auriga-protocol --all-targets --all-features --locked`）：校验协议常量 `WORKSPACE_READ_FILE_MAX_BYTES == 512 * 1024`（`524_288`）与 `WORKSPACE_READ_FILE_INLINE_MAX_BYTES == 128 * 1024`（`131_072`）；构造并编解码 `CommandPayload::WorkspaceFilesList(WorkspaceFilesListParams)`（`action: "workspace_files_list"`，覆盖 `changedOnly`、`pathPrefix`）↔ `CommandResponse::WorkspaceFilesList(WorkspaceFilesListResult)`（含 `WorkspaceFileEntryWire`、`WorkspaceFileChangeKind` 的 `Added`/`Modified`/`Deleted` 及未知枚举 `"future_change_kind"` → `Unknown`、`additions`/`deletions`、`truncated: true` 与可选 `totalCount`）；构造并编解码 `CommandPayload::WorkspaceReadFile(WorkspaceReadFileParams)`（`action: "workspace_read_file"`，覆盖 `includeBase: true/false`）↔ `CommandResponse::WorkspaceReadFile(WorkspaceReadFileResult)`，分别覆盖 `<= 128 KiB` 内联直返模式（含 `content`/`baseContent` 且无 `blobId`）、`> 128 KiB` 且 `<= 512 KiB` 的 Blob 旁路模式（`content`/`baseContent` 为 `None` 并携带 `contentBlobId`/`baseContentBlobId`）以及 `exceedsSizeLimit: true` / `isBinary: true` 状态；对携带敏感哨兵（`"secret_prefix_SENTINEL"`、`"secret_path_SENTINEL"`、`"secret_content_SENTINEL"`、`"secret_base_SENTINEL"`）的请求与响应结构体检查 `format!("{val:?}")` 输出；全量回归解析更新后的 `crates/protocol/tests/fixtures/v1/wire_samples.json`（覆盖内联与 `blobId` 旁路双模式样本、新时间线卡片样本与全部既有 `v1` 历史样本）；② **跨端 TS / JSON Schema（`44` 变体）零漂移与依赖门禁**（不设置 `AURIGA_UPDATE_TS_BINDINGS` 与 `AURIGA_UPDATE_JSON_SCHEMA` 环境变量）：核验 `ts_bindings` 确认 `clients/packages/contract-client/src/generated/contract.ts` 与 Rust 真源逐字一致（含 `WORKSPACE_READ_FILE_MAX_BYTES`、`WORKSPACE_READ_FILE_INLINE_MAX_BYTES` 与全部新类型）；核验 `json_schema` 确认 `schemas/protocol/v1/auriga-protocol.v1.schema.json` 与 Rust 真源逐字一致且闭合包含 `44` 个 `CommandPayload` 变体；核查 `crates/protocol/Cargo.toml` `[dependencies]` 零新增外部运行时依赖并运行 `cargo test -p auriga-node --test workspace_dependency_rules --locked`；③ **控制面 `Ephemeral` 归类、`ClientReadToken` 鉴权与 `CapabilityUnsupported` 占位保护**（`cargo test -p auriga-node --locked`）：核查 `domain::ops::command_durability` 对 `WorkspaceFilesList` 与 `WorkspaceReadFile` 的归类；通过 `TrustGate` 建立 `LocalOwner`、`RemoteClient`、`LocalAdmin` 与 `RemoteNotifier` 四类连接调用 `workspace_files_list` 与 `workspace_read_file`；④ **前端正负向 `// @ts-expect-error` 断言与零 UI 重构校验**：核查 `clients/tests/contract-types.test.ts` 覆盖新常量、`PlanChecklistPayload`、`ElicitationCardPayload` 及 `SessionTransportPort.sendCommand` 调用 `elicitation_respond`、`workspace_files_list`、`workspace_read_file`（内联与 `blobId` 旁路字段）的正向类型推导，并包含至少 `3` 组带 `// @ts-expect-error` 的负向编译期类型断言（如向 `elicitation_respond` 传入未知 `decision.kind`、向 `workspace_read_file` 缺少必填 `path` 或将响应赋给 `WorkspaceFilesListResult`）；核查 `clients/apps/desktop/src/workbench/mock-transport.ts` 仅含占位命令分支同步而无 UI 视图或样式重构，并在工作树根目录执行 `npm run check:web` 与 `npm run check:spec`。
- 预期结果：① `WORKSPACE_READ_FILE_MAX_BYTES == 524_288`、`WORKSPACE_READ_FILE_INLINE_MAX_BYTES == 131_072`；`workspace_files_list`、`workspace_read_file`（内联、`blobId` 旁路、超限/二进制边界）及 `wire_samples.json` 全量样本 100% 无损往返，未知 `WorkspaceFileChangeKind` 安全映射为 `Unknown`；② 所有含路径、`pathPrefix`、`content` 与 `baseContent` 的请求与响应 `Debug` 输出均严格脱敏为 `"[REDACTED]"`（`WorkspaceFilesListResult` 仅输出 `session_id`、`files_len`、`truncated`、`total_count`），绝不泄露哨兵明文；③ `ts_bindings` 与 `json_schema` 严格校验零漂移退出码为 `0`，`auriga-protocol.v1.schema.json` 闭合包含 `44` 个 `CommandPayload` 变体，`crates/protocol/Cargo.toml` 保持零新增外部运行时依赖，`workspace_dependency_rules` 退出码为 `0`；④ `WorkspaceFilesList` 与 `WorkspaceReadFile` 精确归类为 `CommandDurability::Ephemeral`；控制面对 `LocalAdmin` 与 `RemoteNotifier` 一律拦截返回 `ContractErrorCategory::Unauthorized`，对 `LocalOwner` 与 `RemoteClient` 占位调用返回 `ContractErrorCategory::CapabilityUnsupported`；⑤ `npm run check:web` 与 `npm run check:spec` 全部退出码为 `0`，`clients/tests/contract-types.test.ts` 中全部正向推导与 `// @ts-expect-error` 负向断言均准确生效且绝不触发 `TS2578` 未使用指令报错，生产构建 `dist/` 不含测试文件且桌面工作台保持零 UI 重构；Linux/macOS 实测在 Windows 本地验收中如实标记 `not-run`。

### PROT-036 `session_rename`/`session_config_update` 往返编解码、旧版兼容、脱敏 `Debug`、已接管鉴权行为及 `#303` 并行隔离门禁

- 用例级别：L1/L2/L3/L5
- 操作步骤：在独立工作区执行契约回归、控制面行为与并行隔离边界核验：① **契约编解码、旧版兼容与脱敏 `Debug`**（`cargo test -p auriga-protocol --locked`）：构造并往返编解码 `session_rename`（非空标题与 `title: null`）、`session_config_update`（可选 `model` / `permissionMode`）、携带或省略 `model`/`permissionMode` 的 `SessionCreateParams` 与 `SessionSummary` 及缺失新字段的旧版 `v1` JSON 样本；核查 `SessionRenameParams`、`SessionCreateParams` 与 `SessionSummary` 对标题哨兵与路径哨兵的 `Debug` 脱敏输出；在未设置 `AURIGA_UPDATE_TS_BINDINGS` 与 `AURIGA_UPDATE_JSON_SCHEMA` 的校验模式下验证 `ts_bindings` 与 `json_schema` 零漂移；② **控制面已实装双指令与保留占位边界**（`cargo test -p auriga-node --locked`）：在挂载默认能力/测试桩的 `ControlPlaneApp` 上以 `LocalOwner`、`RemoteClient`、`LocalAdmin` 与 `RemoteNotifier` 分别调用 `session_rename`、`session_config_update` 及带 `model`/`permissionMode` 的 `session_create`；③ **Issue `#303` 并行物理隔离与全仓工程门禁**：核对 `git diff --name-only` 确认零修改 `clients/*`、零修改 `crates/protocol` 与 SQLite Schema，随后执行 `cargo test --workspace --locked`、`cargo clippy --workspace --all-targets --locked`、`cargo fmt --check` 与 `npm run check:spec`。
- 预期结果：① 所有协议结构按 `snake_case` `action` 与 `camelCase` 属性键无损往返，旧版缺省样本 100% 兼容解码，`Debug` 严格输出 `"[REDACTED]"` 零泄漏敏感文本，`ts_bindings` 与 `json_schema` 逐字零漂移；② 控制面对 `LocalAdmin` 与 `RemoteNotifier` 一律返回 `Unauthorized`；已实装的 `session_rename` 与 `session_config_update` 均按真实校验执行（缺失会话返回 `InvalidRequest` 而非占位拒绝），`session_config_update` 按当前会话能力执行切换校验并返回更新后的 `SessionSummary`；带未就绪 `model`/`permissionMode` 的 `session_create` 继续严格返回 `CapabilityUnsupported` 而非静默丢弃；③ 变更严格零触及 `clients/*`、`crates/protocol` 与 SQLite Schema，全仓 Rust 测试、`clippy`、`fmt` 与 `npm run check:spec` 全部退出码为 `0`。

### PROT-037 `session_rename`、`session_config_update` 与 `SessionCreateParams.{model, permissionMode}` 真实校验、自定义模型零白名单拦截及 TS/Schema 回归

- 用例级别：L1/L2/L3/L5
- 操作步骤：在独立工作区执行契约回归、控制面行为与跨包门禁验证：① **契约往返、脱敏 `Debug` 与 TS / JSON Schema 零漂移回归**（`cargo test -p auriga-protocol --all-targets --all-features --locked`）：在不设置 `AURIGA_UPDATE_TS_BINDINGS` 与 `AURIGA_UPDATE_JSON_SCHEMA` 环境变量模式下核验 `ts_bindings` 与 `json_schema` 逐字一致，检查 `session_rename`、`session_config_update`、`SessionCreateParams`、`SessionSummary` 无损往返及旧版 `v1` 样本兼容与 `Debug` 脱敏输出；运行 `npm run check:web` 确认前端类型检查与 `clients/tests/contract-types.test.ts` 正负向类型断言通过；② **控制面真实校验、自定义模型无白名单放行与默认 `Noop` 端口兜底**（`cargo test -p auriga-node --locked`）：分别装配未装配窄端口（默认 `Noop` 返回 `DriverTrackWire::Unknown` 且无可用枚举）、已知静态/已探测能力枚举驱动及冷态空模型表驱动（`models: []`）的 `ControlPlaneApp`，经 `TrustGate` 建立 `LocalOwner`、`RemoteClient`、`LocalAdmin` 与 `RemoteNotifier` 连接调用 `session_rename`、`session_config_update` 与带 `model`/`permissionMode` 的 `session_create`（覆盖非法空白/控制字符/超长 `model`、任意合法自定义 `model` 如 `"custom/test-2026"`、合法与越界 `permissionMode`、以及无可用权限维度端口）；③ **全量 Rust 与 Spec 门禁**：执行 `cargo clippy -p auriga-node --all-targets --all-features --locked -- -D warnings`、`$env:CARGO_BUILD_JOBS="2"; npm run check:rust` 与 `npm run check:spec`。
- 预期结果：① 全部协议结构按 `snake_case` `action` 与 `camelCase` 属性键无损往返，`Debug` 严格输出 `"[REDACTED]"`，`ts_bindings`、`json_schema` 与 `npm run check:web` 全绿；② 控制面对 `LocalAdmin` 与 `RemoteNotifier` 一律返回 `Unauthorized`；对 `LocalOwner` 与 `RemoteClient`：**`model` 仅做非空/禁控制字符/长度边界安全语法校验，任何合法自定义 `model`（即使驱动冷态 `models == []`）均无本地白名单阻断并成功放行**；非法控制字符/空白 `model` 与越界 `permissionMode` 返回 `InvalidRequest`，仅无可用权限维度的未装配默认窄端口兜底返回 `CapabilityUnsupported`；③ 全量 `clippy`、`check:rust` 与 `check:spec` 退出码 `0`。

### PROT-038 共享契约净身、41 变体闭合、TS/JSON Schema 零漂移、负向类型断言与废弃符号零残留

- 用例级别：L1/L2/L3/L5
- 操作步骤：在仓库根目录保持**未设置** `AURIGA_UPDATE_TS_BINDINGS` 与 `AURIGA_UPDATE_JSON_SCHEMA` 环境变量，依次执行四组校验：① **Rust 契约与 Schema 零漂移**（`cargo test -p auriga-protocol --all-targets --all-features --locked`）：分别编解码 `harness_config_list`（返回 `{ harnesses }`）、`harness_config_update`（参数 `{ harnessId, enabled, customProgram }`）、含 `harnesses`（精简 `HarnessDoctorEntry`）的新版 `HostDoctorSummary`、省略 `harnesses` 的旧版 `HostDoctorSummary` 样本，以及含 `HarnessAuthRequired`/`HarnessTosRestricted`/`HarnessQuotaExhausted` 与未知错误字符串的 `ContractErrorCategory` 样本；校验 `ts_bindings`、`json_schema` 导出及 `auriga-protocol.v1.schema.json` 中 `CommandPayload` 闭合变体计数；运行 `cargo test -p auriga-node --test workspace_dependency_rules --locked`；② **控制面管理指令权鉴与 `RemoteClient` 越权拒绝**（`cargo test -p auriga-node --locked`）：通过 `TrustGate` 建立 `LocalOwner`、`LocalAdmin`、`RemoteClient`、`RemoteNotifier` 连接调用 `harness_config_list` 与 `harness_config_update`；③ **前端正负向编译期类型断言**：核查 `clients/tests/contract-types.test.ts` 并运行 `npm run check:web`，验证正向覆盖精简后的 `HarnessDoctorEntry`、`HarnessRuntimeConfigItem`、`HarnessConfigListResult`、`HarnessConfigUpdateParams` 与 41 个有效指令；同时验证至少 4 组 `// @ts-expect-error` 负向断言覆盖已物理移除的指令（`"session_prewarm"`、`"host_concurrency_update"`、`"harness_circuit_reset"`）与已删字段（向 `harness_config_update` 传 `maxConcurrentProcesses`、向 `HarnessDoctorEntry` 读 `circuitState`/`guardrailNotice`/`deploymentAdvisory`、引用 `HarnessCircuitStateWire`/`DEFAULT_GLOBAL_MAX_CONCURRENT_PROCESSES`）均在 TS 编译期报错失败；④ **分阶段全仓废弃符号零残留检索**：检索 `SessionPrewarm`、`session_prewarm`、`HostConcurrencyUpdate`、`host_concurrency_update`、`HarnessCircuitReset`、`harness_circuit_reset`、`HarnessCircuitStateWire`、`HarnessCircuitReasonWire`、`HarnessDeploymentAdvisoryWire`、`HarnessCircuitOpen`、`DEFAULT_GLOBAL_MAX_CONCURRENT_PROCESSES`、`MIN_GLOBAL_MAX_CONCURRENT_PROCESSES`、`MAX_GLOBAL_MAX_CONCURRENT_PROCESSES`、`guardrailNotice`、`guardrail_notice`、`TryEvictIdleHarness`、`WarmSessionEntry`、`ActorWarmupPhase`、`evict_one_idle_warm_session`、`prewarm_idle_reclaim_seconds`、`DEFAULT_EXTERNAL_READ_WARMER_TTL`、`DEFAULT_CODEX_READ_WARMER_TTL`、`evict_read_warmers_for_workspace`、`evict_read_cache`：（a）**`WP5` 集成门禁阶段**（此时依据 `openspec/config.yaml` 尚未归档同步 `openspec/specs/` 与 `testing/suites/`）：检索 `crates/`、`clients/`、`schemas/`、`docs/` 与 `README.md`（排除 `docs/prototypes/`、`clients/tests/contract-types.test.ts` 中 `// @ts-expect-error` 负向类型断言字面量及 `clients/tests/unit/workbench-settings-command.test.ts` 中否定属性检查测试字面量，并核对说明性文档/E2E 否定断言仅作历史迁移或禁止出现语境而无活动代码/配置残留）；（b）**归档收尾阶段**（`Workflow follow-up` 原子四步合并后）：同步对更新后的 `openspec/specs/` 与 `testing/suites/` 复核上述已下线符号残留（历史归档目录 `openspec/changes/archive/` 除外）。
- 预期结果：① 全部合法指令与枚举严格按 `snake_case`/`camelCase` 无损往返，未知错误分类退化为 `Unknown`，省略 `harnesses` 的旧版 `HostDoctorSummary` 解码为空列表；`ts_bindings` 与 `json_schema` 逐字零漂移退出码为 `0`，`auriga-protocol.v1.schema.json` 严格闭合包含 `41` 个 `CommandPayload` 变体；`workspace_dependency_rules` 通过且 `crates/protocol/Cargo.toml` 零新增外部运行时依赖；② `RemoteClient` 与 `RemoteNotifier` 越权调用 `harness_config_list`/`harness_config_update` 被控制面精确返回 `ContractErrorCategory::Unauthorized` 拒绝；③ `npm run check:web` 退出码为 `0`，全部 `// @ts-expect-error` 负向断言精确触发 TypeScript 编译期失败（绝不触发 `TS2578` 未使用指令报错）；④ `WP5` 集成门禁阶段下，`crates/`、`clients/`、`schemas/`、`docs/` 与 `README.md` 中上述已下线符号、常量、结构体与接口残留严格为 `0`（同时保留 `LoginEnvProvider::spawn_prewarm` 与旧版 `harness-config.json` 宽容读取逻辑完整可用）；归档收尾原子四步合并后，同步复核 `openspec/specs/` 与 `testing/suites/` 中上述已下线符号残留亦严格为 `0`。

### PROT-039 工作区文件列表、`workspace_read_file` 内联与 Blob 旁路双模式、脱敏、权鉴及跨端零漂移回归

- 用例级别：L1/L2/L3/L5
- 操作步骤：在未设置 `AURIGA_UPDATE_TS_BINDINGS` 与 `AURIGA_UPDATE_JSON_SCHEMA` 环境变量模式下执行全链路回归：① **契约编解码、脱敏与样本回归**（`cargo test -p auriga-protocol --all-targets --all-features --locked`）：验证 `WORKSPACE_READ_FILE_MAX_BYTES == 524_288` 与 `WORKSPACE_READ_FILE_INLINE_MAX_BYTES == 131_072`；编解码 `workspace_files_list`（覆盖变更统计、`Unknown` 变更类型与 `truncated: true`）及 `workspace_read_file`（覆盖 `<= 128 KiB` 内联模式、`> 128 KiB && <= 512 KiB` 转 `contentBlobId`/`baseContentBlobId` 旁路模式、`exceedsSizeLimit: true` 与 `isBinary: true`）；注入路径、前缀、正文与基准正文哨兵后检查 `Debug` 输出；全量回归解析 `crates/protocol/tests/fixtures/v1/wire_samples.json`；② **控制面权鉴与适配端口验证**（`cargo test -p auriga-node --locked`、`cargo test -p auriga-node --test workspace_fs_sandbox --locked`）：校验 `WorkspaceFilesList` 与 `WorkspaceReadFile` 的 `CommandDurability::Ephemeral` 归类；以 `LocalOwner`、`RemoteClient`、`LocalAdmin`、`RemoteNotifier` 四类连接调用（覆盖空白/不存在/并发硬删除会话、默认未装配工作区适配器的回退路径与已装配真实工作区只读端口路径）；③ **跨端零漂移与类型检查**：运行 `npm run check:web` 校验 `contract.ts`、`auriga-protocol.v1.schema.json`（`41` 个闭合 `CommandPayload` 变体）及 `clients/tests/contract-types.test.ts` 正负向类型断言。
- 预期结果：① 全部合法请求/响应与 `v1/wire_samples.json` 双模式样本 100% 无损往返；`Debug` 输出对所有工作区路径、`pathPrefix`、`content` 与 `baseContent` 严格输出 `"[REDACTED]"`；② 控制面对 `LocalAdmin` 与 `RemoteNotifier` 一律返回 `ContractErrorCategory::Unauthorized`；对 `LocalOwner` 与 `RemoteClient` 精确归类为 `Ephemeral`，对空白/不存在/并发硬删除会话返回 `InvalidRequest`，默认未装配适配器下返回 `CapabilityUnsupported`，装配真实工作区适配器后返回真实文件列表与源码读取结果；③ `ts_bindings`、`json_schema`（`41` 变体）与 `npm run check:web` 全部零错误通过，退出码为 `0`。

### PROT-040 `host_list_directories` 往返编解码、路径脱敏、写令牌鉴权及 42 变体跨端零漂移

- 用例级别：L1/L2/L3/L5
- 操作步骤：在仓库根目录执行协议契约、控制面鉴权与前端类型回归（原始日志存入 `testing/runs/host-list-directories-356/`）：① **线格式往返与脱敏 `Debug`**：运行 `cargo test -p auriga-protocol --all-targets --all-features --locked`，校验省略 `path`（`{}`）、携带 `~/...` 与完整路径的 `HostListDirectoriesParams` 以及含 `currentPath`、`parentPath`、`homePath`、`roots`、`entries`（含 `isGitRepo`）与 `truncated` 的 `HostListDirectoriesResult` 的 JSON 与 `codec` 长度前缀帧往返序列化；检查含哨兵字符串（`secret_workspace_SENTINEL`、`secret_user_SENTINEL`、`secret_repo_SENTINEL`）的 `HostListDirectoriesParams`、`HostDirectoryEntryWire` 与 `HostListDirectoriesResult` 的 `Debug` 输出；② **闭合 42 变体与 TS / JSON Schema 零漂移**：在**不设置** `AURIGA_UPDATE_TS_BINDINGS` 与 `AURIGA_UPDATE_JSON_SCHEMA` 的校验模式下核对 `ts_bindings` 与 `json_schema` 导出逐字一致性，确认闭合 `CommandPayload` 与 `CommandResponse` 变体数均为 `42` 且 `v1` 样本回归通过，同时在 `npm run check:web` 中确认 `@auriga/contract-client` 与 `clients/tests/contract-types.test.ts` 严格编译通过；③ **控制面 `SessionWriteToken` 鉴权与 `Ephemeral` 幂等**：运行 `cargo test -p auriga-node host_list_directories_enforces_session_write_scope_and_ephemeral_idempotency --locked`，在装配 `RecordingWorkspaceFsPort` 的 `ControlPlaneApp` 上验证 `command_durability` 为 `Ephemeral`，分别以 `LocalOwner`、`RemoteClient`、`LocalAdmin`、`RemoteNotifier` 及撤销后设备调用 `host_list_directories`，并测试同键同参缓存命中与同键异参冲突。
- 预期结果：① 所有 `host_list_directories` 请求与响应按 `snake_case` `action: "host_list_directories"` 与 `camelCase` 属性键无损往返，`Debug` 文本严格掩码路径与目录名哨兵（请求输出 `"[REDACTED]"`、响应仅输出 `entries_len` 等计数且零包含原始路径）；② `contract.ts` 与 `auriga-protocol.v1.schema.json`（含 `42` 类闭合指令）与 Rust 真源逐字一致零漂移，`npm run check:web` 类型检查全绿；③ `LocalOwner` 与有效 `RemoteClient` 放行并转发至 `WorkspaceFsPort::list_directories`（记录调用次数恰好为 `2`），`LocalAdmin`、`RemoteNotifier` 及撤销设备一律返回 `ContractErrorCategory::Unauthorized` 且零调用底层端口；同键同参命中 `Ephemeral` LRU 缓存不重复下发，同键异参返回 `ContractErrorCategory::InvalidRequest`。

### PROT-041 `host_create_directory` 往返编解码、路径脱敏、写令牌鉴权、细化错误透传及 43 变体跨端零漂移

- 用例级别：L1/L2/L3/L5
- 操作步骤：在仓库根目录执行协议契约、控制面鉴权与前端类型回归（原始日志存入 `testing/runs/host-create-directory-388/`）：① **线格式往返与脱敏 `Debug`**：运行 `cargo test -p auriga-protocol --all-targets --all-features --locked`，构造携带 `parentPath`（覆盖 `~/...` 与完整路径）和 `name` 的 `HostCreateDirectoryParams` 以及包含 `path`、`name`、`parentPath` 的 `HostCreateDirectoryResult`，验证 JSON 与 `codec` 长度前缀帧双向序列化与反序列化；检查包含路径及目录名哨兵（`secret_parent_SENTINEL`、`secret_dir_SENTINEL`）的 `HostCreateDirectoryParams`、`HostCreateDirectoryResult` 与 `HostDirectoryCreateRequest` 的 `Debug` 输出；② **闭合 43 变体与 TS / JSON Schema 零漂移**：在**不设置** `AURIGA_UPDATE_TS_BINDINGS` 与 `AURIGA_UPDATE_JSON_SCHEMA` 环境变量的校验模式下核对 `ts_bindings` 与 `json_schema` 导出逐字一致性，确认闭合 `CommandPayload` 与 `CommandResponse` 变体数均更新为 `43` 且既有 `v1` 样本回归通过，并在 `npm run check:web` 中确认 `@auriga/contract-client` 与 `clients/tests/contract-types.test.ts` 正反类型断言编译通过；③ **控制面 `SessionWriteToken` 鉴权、`Ephemeral` 幂等与细化错误透传**：运行 `cargo test -p auriga-node --locked` 相关用例，在装配可控 `WorkspaceFsPort` 的 `ControlPlaneApp` 上验证 `command_durability` 为 `Ephemeral`，分别以 `LocalOwner`、`RemoteClient`、`LocalAdmin`、`RemoteNotifier` 及已撤销设备调用 `host_create_directory`，测试同 `requestId` 同参缓存命中与同 `requestId` 异参冲突，并验证默认 `NoopWorkspaceFsPort` 及全部 `HostCreateDirectoryError`（`InvalidParentPath`、`InvalidDirectoryName`、`AlreadyExists`、`PermissionDenied`、`CapabilityUnsupported`、`Unavailable`）向客户端的映射与回显。
- 预期结果：① 所有 `host_create_directory` 请求与响应严格按 `snake_case` `action: "host_create_directory"` 与 `camelCase` 属性键（`parentPath`、`name`、`path`）无损往返，`Debug` 文本完全掩码路径与目录名哨兵（请求输出 `"[REDACTED]"`、响应仅输出 `has_path` / `has_name` / `has_parent_path` 布尔值且零包含任何路径或目录名原文）；② `clients/packages/contract-client/src/generated/contract.ts` 与 `schemas/protocol/v1/auriga-protocol.v1.schema.json`（含 `43` 类闭合指令）与 Rust 真源逐字一致零漂移，`clients/tests/contract-types.test.ts` 严格通过；③ `LocalAdmin`、`RemoteNotifier` 与已撤销设备一律返回 `ContractErrorCategory::Unauthorized` 且零调用底层 `WorkspaceFsPort`；`LocalOwner` 与有效 `RemoteClient` 放行并登记 `Ephemeral` 幂等，同键同参命中缓存不重复下发，同键异参返回 `ContractErrorCategory::InvalidRequest`；默认 `NoopWorkspaceFsPort` 与各类 `HostCreateDirectoryError` 精确映射为对应 `ContractErrorCategory` 与脱敏中文 `public_message`（零泄漏路径或目录名原文）。

### PROT-042 `TurnIdleWarningPayload` 与 `SessionSummary.idleWarning` 往返编解码、脱敏及旧版兼容

- 用例级别：L1/L2/L3/L5
- 操作步骤：在仓库根目录执行协议契约、JSON Schema 与前端类型验证（原始日志存入 `testing/runs/contract-p3-c1-421/`）：① **正向往返与省略语义**（`cargo test -p auriga-protocol --all-targets --all-features --locked`）：构造携带 `idleWarning: Some(TurnIdleWarningPayload { idle_secs: 600, triggered_at_ms: 1_765_000_000_000 })` 与 `idleWarning: None` 的 `SessionSummary` 及 `WatchState::SessionsSummary` 帧，分别执行 `serde_json::to_value`/`to_string`/`from_str` 与 `codec` 长度前缀帧往返测试；② **旧版 `v1` 兼容与负向非法样本**：反序列化省略 `idleWarning` 字段的旧版 `v1` `SessionSummary` JSON 样本及 `crates/protocol/tests/fixtures/v1/wire_samples.json` 全量样本；同时输入缺失 `idleSecs` 或 `triggeredAtMs` 或字段类型错误的 `TurnIdleWarningPayload` 非法 JSON 样本，校验反序列化及 JSON Schema 拒绝行为；③ **脱敏 `Debug` 哨兵校验**：构造携带高辨识敏感哨兵（`workspace_path: "/secret/ws_SENTINEL"`、`worktree_path: Some("/secret/wt_SENTINEL")`、`title: Some("secret_title_SENTINEL")`）及 `idle_warning: Some(...)` 的 `SessionSummary`，检查 `format!("{summary:?}")` 输出；④ **TS 类型正负向断言**：核查 `clients/tests/contract-types.test.ts` 对 `TurnIdleWarningPayload` 与 `SessionSummary.idleWarning` 的正向可读访问与省略字面量兼容断言，以及对错误字段类型（如 `idleSecs: "600"`）的 `// @ts-expect-error` 负向断言，并在 `npm run check:web` 中校验编译通过。
- 预期结果：① 携带 `idleWarning` 的 `SessionSummary` 与 `WatchState::SessionsSummary` 严格按 `camelCase` 属性键（`idleWarning`、`idleSecs`、`triggeredAtMs`）在 JSON 与 `codec` 帧中无损往返；当 `idleWarning` 为 `None` 时序列化结果严格省略 `idleWarning` 键；② 省略 `idleWarning` 的旧版 `v1` `SessionSummary` 与 `wire_samples.json` 100% 无损解码为 `idle_warning == None` 且重新序列化不输出该键；缺失必填字段或类型非法的 `TurnIdleWarningPayload` 样本在反序列化与 JSON Schema 校验阶段立即拒绝报错；③ `SessionSummary` 的 `Debug` 输出完整包含 `idle_warning` 标量状态的同时，对 `workspace_path`、`worktree_path` 与 `title` 严格输出 `"[REDACTED]"`，绝不出现 `"ws_SENTINEL"`、`"wt_SENTINEL"` 或 `"secret_title_SENTINEL"`；④ `npm run check:web` 中 TypeScript 正向推导与 `// @ts-expect-error` 负向断言均精确生效（零 TS2578 未使用指令错），且既有桌面前端消费 `SessionSummary` 无需修改。

### PROT-043 `harness_reload_env` 往返编解码、全量脱敏、本机管理权鉴与控制面真实端口转发（`Noop` 兜底 `CapabilityUnsupported`）

- 用例级别：L1/L2/L3/L5
- 操作步骤：在仓库根目录执行契约单测、控制面四角色授权测试与前端类型验证：① **线格式往返与负向拒收**（`cargo test -p auriga-protocol --all-targets --all-features --locked`）：编解码全量（`{}`）与指定 `harnessId` 的 `CommandPayload::HarnessReloadEnv` ↔ `CommandResponse::HarnessReloadEnv`（`envRevision`、`pathEntriesCount`、`reloadedHarnessIds`、`reloadedAtMs`），回归 `wire_samples.json` 与 `json_schema`；② **全量脱敏 `Debug` 哨兵校验**：构造携带哨兵的 `HarnessReloadEnvParams` 与 `HarnessReloadEnvResult`，检查 `format!("{val:?}")` 输出；③ **控制面 `Ephemeral` 幂等、四角色权鉴与真实端口转发对比默认 `Noop` 兜底**（`cargo test -p auriga-node --locked`）：分别在（a）**已装配真实驱动端口**的 `ControlPlaneApp` 与（b）**未装配端口（默认 `Noop` 桩）**的 `ControlPlaneApp` 上，以 `LocalOwner`、`LocalAdmin`、`RemoteClient`、`RemoteNotifier` 调用 `harness_reload_env`（覆盖 `{}`、指定 `"codex"` 与空白 `"   "`）；④ **前端强类型正负向断言**：核查 `clients/tests/contract-types.test.ts` 中 `harness_reload_env` 正负向类型断言并运行 `npm run check:web`。
- 预期结果：① `harness_reload_env` 按 `snake_case` `action` 与 `camelCase` 属性键无损往返；② `HarnessReloadEnvParams` `Debug` 将 `harness_id` 隐匿为 `"[REDACTED]"`，`HarnessReloadEnvResult` `Debug` 仅打印标量计数而零泄漏 `reloadedHarnessIds` 元素或路径环境变量原文；③ 控制面静态归类为 `CommandDurability::Ephemeral`；`RemoteClient` 与 `RemoteNotifier` 一律返回 `Unauthorized`；`LocalOwner` 与 `LocalAdmin` 拦截空白参数返回 `InvalidRequest`，在已装配真实端口时**真实转发执行环境重载并返回最新结果**，仅默认未装配 `Noop` 端口兜底返回 `CapabilityUnsupported`；④ `npm run check:web` 全绿且 `// @ts-expect-error` 精确生效。

### PROT-044 `HarnessCatalogEntry`、声明式配置字段与 `harness_config_remove` 往返、脱敏、旧版兼容、控制面转发及 45 变体跨端零漂移

- 用例级别：L1/L2/L3/L5
- 操作步骤：在仓库根目录保持**未设置** `AURIGA_UPDATE_TS_BINDINGS` 与 `AURIGA_UPDATE_JSON_SCHEMA` 环境变量，执行契约、控制面、依赖门禁与跨端类型全量校验：① **协议往返、开放枚举兜底、旧版 `v1` 兼容与负向校验**（`cargo test -p auriga-protocol --all-targets --all-features --locked`）：编解码 `HarnessIntegrationSource`、`HarnessCatalogEntry`、`HarnessConfigListResult.availableCatalog`、`HarnessRuntimeConfigItem` / `HarnessConfigUpdateParams` 声明式字段（`displayName`、`customArgs`、`source`、`removable`）及 `harness_config_remove` 请求响应，回归 `wire_samples.json` 与 `PermissionOptionWire`/`DriverTrackWire`；② **全量配置结构脱敏 `Debug` 哨兵校验**：检查 `HarnessCatalogEntry`、`HarnessRuntimeConfigItem`、`HarnessConfigUpdateParams`、`HarnessConfigRemoveParams`、`HarnessConfigRemoveResult` 的 `Debug` 输出；③ **控制面四角色权鉴、`Ephemeral` 归类、远程 `customArgs` 脱敏与真实端口转发对比 `Noop` 兜底**（`cargo test -p auriga-node --locked`）：在已装配真实窄端口与未装配默认 `Noop` 端口上分别以 `LocalOwner`、`LocalAdmin`、`RemoteClient`、`RemoteNotifier` 调用 `harness_config_remove`（覆盖空白 ID、内置受保护插件 `"codex"` 及可移除声明式项）与 `harness_config_list`；④ **TS / 45 变体 JSON Schema 零漂移与全量检查**：核验 `ts_bindings` 与 `json_schema`（`45` 个闭合 `CommandPayload` 与 `45` 个 `CommandResponse` 变体）逐字一致、`workspace_dependency_rules --locked`、`npm run check:web`（含 `contract-types.test.ts` 正负向断言）、`$env:CARGO_BUILD_JOBS="2"; npm run check:rust` 与 `npm run check:spec`。
- 预期结果：① 全部新结构、指令与响应无损往返，未知 `HarnessIntegrationSource` 降级为 `Unknown`，旧版样本无损兼容；② 五类配置/移除结构体 `Debug` 严格掩码本地路径、参数明细、`displayName` 与目标 `harnessId` 为 `"[REDACTED]"`；③ 控制面对 `HarnessConfigRemove` 登记 `CommandDurability::Ephemeral`、对 `RemoteClient`/`RemoteNotifier` 返回 `Unauthorized`、对本机管理拦截空白 `harnessId` 返回 `InvalidRequest` 并在已装配端口真实执行移除（对内置受保护插件 `"codex"` 返回 `Ok({ harness_id: "codex", removed: false })` 并完整保留配置，仅未装配 `Noop` 端口兜底返回 `CapabilityUnsupported`）；`harness_config_list` 对 `RemoteClient` 强制清空 `customProgram`、`detectedProgram` 与 `customArgs`；④ `ts_bindings`、`json_schema`（45 变体）、`workspace_dependency_rules`、`npm run check:web`、`npm run check:rust` 与 `npm run check:spec` 全部退出码 `0`。

### PROT-045 `ElicitationMode::Url`、`elicitation_open_url` 与 `DiagnosticNotice` 往返编解码、全脱敏与 46 变体零漂移

- 用例级别：L1/L2/L3/L5
- 操作步骤：在**未设置** `AURIGA_UPDATE_TS_BINDINGS` 与 `AURIGA_UPDATE_JSON_SCHEMA` 环境变量下执行 `cargo test -p auriga-protocol --all-targets --all-features --locked` 与 `npm run check:web`：① 编解码 `ElicitationMode::Url`、`ElicitationUrlAuthWire`、`ElicitationOpenUrlParams`/`Result`、`ElicitationDecisionInput::UrlAuthCompleted`、`DiagnosticNoticePayload`/`DiagnosticNoticeKind`（含未知开放枚举兜底 `Unknown`、未定义裁决拒绝与省略新字段旧版 JSON 样本及 `wire_samples.json`）；② 注入高辨识展示与来源哨兵检查全字段 `Debug` 输出；③ 校验 `contract.ts`、`auriga-protocol.v1.schema.json`（46 变体闭合）及 `clients/tests/contract-types.test.ts` 正负向 TS 类型断言。
- 预期结果：① 全部新结构及第 46 个闭合指令 `elicitation_open_url` 无损往返，旧版兼容且未知闭合裁决拒收；② `Debug` 对敏感展示/来源/摘要全部掩码（零明文哨兵泄漏）；③ TS 与 JSON Schema 严格 46 变体零漂移且 `npm run check:web` 全绿退出码 `0`。

### PROT-046 `HarnessCapabilities` 6 项边界位与扩展会话/轮次选项的往返编解码、开放枚举降级及 `Debug` 敏感脱敏

- 用例级别：L2/L3
- 操作步骤：在 `crates/protocol` 运行单元测试与线上样本回归（`cargo test -p auriga-protocol --all-targets --all-features --locked`）：① **完整新契约往返编解码**：构造携带全部 6 个新增布尔位（`supportsInteractiveApproval`、`supportsElicitation`、`supportsNativeResume`、`supportsExternalSessions`、`supportsExternalPreview`、`supportsImageAttachments`）与覆盖 `SessionOptionScopeWire::Session` 和 `SessionOptionScopeWire::Turn`（分别含带 `SessionOptionChoiceWire` 候选项枚举与自由文本、含/不含 `defaultValue`）的 `SessionOptionDescriptorWire` 的 `HarnessCapabilities`，以及包含非空 `sessionOptions`/`turnOptions` 的 `SessionCreateParams`、`SessionConfigUpdateParams`、`SessionSummary`、`SessionPromptParams` 与 `ExternalSessionPromptParams`，执行 `serde_json` 与 `codec` 长度前缀帧往返校验；核对空 `session_options`/`turn_options` 映射在序列化时省略（`skip_serializing_if = "BTreeMap::is_empty"`）；② **旧版 `v1` 兼容与开放枚举降级**：反序列化省略全部 6 个能力布尔位、`optionDescriptors`、`sessionOptions` 与 `turnOptions` 的旧版 `v1` JSON 样本及 `crates/protocol/tests/fixtures/v1/wire_samples.json` 全量样本，并解析包含未知 `"scope": "future_scope_v2"` 的 `SessionOptionDescriptorWire` 样本；③ **`Debug` 脱敏防泄露**：为 `SessionCreateParams`、`SessionConfigUpdateParams`、`SessionPromptParams`、`ExternalSessionPromptParams` 与 `SessionSummary` 的 `session_options`/`turn_options`（以及 `title`/`workspace_path`/`text`）注入高辨识敏感口令哨兵（如 `"SECRET_OPTION_TOKEN_498"`），检查 `format!("{val:?}")` 输出；④ **纯契约包依赖边界**：核查 `crates/protocol/Cargo.toml` 未引入新增外部运行时依赖。
- 预期结果：① 全部新增能力位、描述符结构与 `sessionOptions`/`turnOptions` 精确遵循 `camelCase` 属性键与 `snake_case` 开放枚举规则无损往返，空扩展选项映射在 JSON 中自动省略；② 省略新增字段的旧版 `v1` 样本与 `wire_samples.json` 全量回归 100% 解码为保守默认（6 个新增布尔位均为 `false`、`optionDescriptors` 为空、`sessionOptions`/`turnOptions` 为空映射），未知作用域字符串安全降级为 `SessionOptionScopeWire::Unknown`；③ 五类参数与摘要结构体的 `Debug` 输出绝不包含 `"SECRET_OPTION_TOKEN_498"` 原文（扩展选项仅暴露脱敏占位与条目计数，如 `[REDACTED; N entries]`）；④ `crates/protocol/Cargo.toml` 保持零新增第三方依赖。

### PROT-047 46 变体 TypeScript / JSON Schema 零漂移校验与 `@auriga/contract-client` 正负向类型断言

- 用例级别：L1/L3
- 操作步骤：在**未设置** `AURIGA_UPDATE_TS_BINDINGS` 与 `AURIGA_UPDATE_JSON_SCHEMA` 环境变量的严格校验模式下执行 `cargo test -p auriga-protocol --all-targets --all-features --locked`，随后检查前端类型契约并运行 `npm --prefix clients run check:static`：① **Rust 真源零漂移校验**：运行 `ts_bindings::generated_typescript_contract_is_up_to_date`、`json_schema::generated_json_schema_is_up_to_date` 与 `json_schema::schema_validates_wire_samples_and_rejects_invalid_samples`，核对 `clients/packages/contract-client/src/generated/contract.ts` 与 `schemas/protocol/v1/auriga-protocol.v1.schema.json`（含 `SessionOptionScopeWire` 的 `anyOf` 开放枚举导出、`CommandPayload` 与 `CommandResponse` 严格保持 `46` 个闭合指令变体、`wire_samples.json` 全样本通过且未知 `action` 仍被拒绝）；② **客户端正负向双向类型断言**：在 `clients/tests/contract-types.test.ts` 中验证正向调用——构造包含 6 个新布尔位与 `optionDescriptors` 的 `HarnessCapabilities`、向 `session_create`/`session_config_update` 传入可选 `sessionOptions`（含向后兼容省略写法）、向 `session_prompt`/`external_session_prompt` 传入可选 `turnOptions`（含省略写法）以及读取 `SessionSummary.sessionOptions`；同时补充 `// @ts-expect-error` 负向断言（包括向 `sessionOptions` / `turnOptions` 传入显式 `null`、数字或布尔值而非 `Record<string, string>`，或将错误类型赋给 `SessionOptionDescriptorWire.scope`）；③ 执行 `npm --prefix clients run check:static`（含 `tsc --build tsconfig.json --pretty false`、`tsc --noEmit -p tests/tsconfig.json` 与边界测试）。
- 预期结果：① `ts_bindings` 与 `json_schema` 零漂移校验全部通过，确认 `CommandPayload` 与 `CommandResponse` 严格维持 `46` 个闭合变体且与 `contract.ts`、`auriga-protocol.v1.schema.json` 逐字一致；② `clients/tests/contract-types.test.ts` 中正向类型推导与省略可选字段向后兼容全部成立，全部 `// @ts-expect-error` 负向断言均准确触发 TypeScript 编译报错（零 TS2578 未使用指令报错）；③ `npm --prefix clients run check:static` 退出码 `0`，且应用生产 `dist/` 不包含任何测试文件。

### PROT-048 工作区依赖与远程网关隔离

- 用例级别：L1
- 操作步骤：运行 `cargo metadata --locked --format-version 1 --no-deps`，对照基线成员、依赖声明与锁文件。对 auriga-protocol 和 auriga-node 分别执行 `cargo tree --locked -e normal -p <包名>`，再加 `--all-features` 重跑。执行 `npm run check:rust`、`npm run build:rust` 和 `cargo deny check`，核实 workspace_dependency_rules 和 harness_governance_rules 实际执行。
- 预期结果：七包中仅协议包改名，路径为 crates/protocol，无兼容别名，node 与 transcript-store 直接消费边保持。两种配置下远程传输工作区导入仅含 auriga-protocol，后者无工作区依赖，生产直接依赖仅 serde 和 serde_json，schemars 与 ts-rs 仅作开发依赖。构建、护栏及许可证检查全部通过。

### PROT-049 基线资产比对与默认生成器校验

- 用例级别：L3
- 操作步骤：用 `git rev-parse <提交>:<路径>` 比较迁移前后 schemas/protocol/v1/auriga-protocol.v1.schema.json 及 crates/{contract,protocol}/tests/fixtures/v1/wire_samples.json 的 Git 对象。按原始字节读取两版 clients/packages/contract-client/src/generated/contract.ts，仅将基线首行 crates/contract 换成 crates/protocol、次行 auriga-contract 换成 auriga-protocol 后逐字节比较。运行 `cargo test -p auriga-protocol --locked`，检查 ts_bindings、json_schema 和样本正反例结果及执行后 Git 差异。
- 预期结果：Schema 与样本各自的对象 ID 不变，保留载荷内的旧路径。TS 比较完全一致。默认生成器逐字校验通过且没有写回。Schema 的 $defs 覆盖 ClientFrame、ServerFrame、WatchState、AttentionDigestPlaintext 及错误类型，CommandPayload 与 CommandResponse 各有 46 个闭合变体，全量 v1 样本通过，非法指令被拒。

### PROT-050 工作区外独立编解码

- 用例级别：L5
- 操作步骤：在独立 Cargo 项目仅按绝对路径依赖 crates/protocol 下的 auriga-protocol。用 `auriga_protocol::codec::encode_frame_bytes` 编码字符串并由 `read_frame` 读回 String。再分别输入四字节大端长度 0、MAX_CONTROL_FRAME_BYTES + 1 的空载荷头、长度 1 后接单字节左花括号、合法帧截去最后一字节的流，执行 `cargo test`。同步内存调用无异步取消接口，以提前结束的读取覆盖中断。
- 预期结果：独立编译通过，长度头与 JSON 字节数相等，字符串无损还原。异常依次返回 EmptyFrame、FrameTooLarge、Json 和 Io，未接受部分帧。

### PROT-051 时间线、能力与扩展选项兼容

- 用例级别：L2/L3
- 操作步骤：执行 `cargo test -p auriga-protocol --all-targets --all-features --locked` 与 `npm run check:web`。核对 prot_027、prot_028、prot_046 和全量样本断言，覆盖时间线增量与历史、六项能力、含候选与自由文本及有无默认值的双作用域描述符、创建、更新、摘要和两种提示参数。分别使用完整、缺字段、未知枚举及带合成敏感值的输入，核对 clients/tests/contract-types.test.ts 正负例。
- 预期结果：受限预览、diffBlobId、cachedInputTokens 和选项值无损往返，字段为 camelCase、枚举为 snake_case。缺失 Diff 和用量不输出，旧数据六位默认 false，描述符和两类选项为空，空选项省略。未知变更种类与作用域降级为 Unknown，Debug 不含敏感值。@auriga/contract-client 保持可选字段，正确调用及省略写法通过，错误参数、响应误配和非法选项触发预期类型错误，无未生效的 @ts-expect-error。

### PROT-052 现行入口与历史证据

- 用例级别：L1
- 操作步骤：以 `git grep -n -E 'auriga[-_]contract|crates/contract|join\("contract"\)'` 查受测提交，逐项检查清单、脚本、Rust 导入、样本读取、README、AGENTS、架构、Schema 指南和长期套件命令。按文件所在目录解析相关 Markdown 链接，运行 `npm run check:spec`。归档前对照本次增量，归档后复核长期规格。
- 预期结果：现行命令和文件引用均可解析到新入口，无旧包依赖或失效链接。历史描述、更名对照和样本数据保留原义。长期规格按归档时点同步，规格检查通过，未改动客户端包名、协议版本、存储格式或驱动行为。

### PROT-053 配对响应调试脱敏与线上往返

- 用例级别：L5
- 操作步骤：运行 `cargo test -p auriga-protocol --locked`。为同一 `RemotePairingSubmitOutcome` 设置唯一合成令牌，分别检查普通及美化 Debug、JSON 字段和反序列化结果。
- 预期结果：两种调试文本均不含令牌，JSON 的 `pollToken` 精确保值，`requestId`、`status`、`expiresAtMs` 及整对象往返一致。

### PROT-054 扩展请求与状态跨端兼容

- 用例级别：L5
- 操作步骤：运行 PROT-053 的协议测试、`npm --prefix clients run check:static` 与 `npm --prefix clients run test:unit`。在 v1 状态响应的 subscriptions、grants 已知项间混入未来事件，另构造未来 operation、grant 和 revoke 带未来 kind 的请求，往返完整帧并核对导出物。
- 预期结果：已知项保留原值和位置，未知字符串分别进入对应 Unknown，重编码为 `unknown`，不映射到已有操作或事件。TypeScript 与 JSON Schema 均包含两种枚举的规范输出，生成校验无漂移，既有合法样本仍可读。

### PROT-055 未知扩展请求拒绝且无副作用

- 用例级别：L6
- 操作步骤：运行 `cargo test -p auriga-node --test read_only_extensions --locked` 和 `cargo test -p auriga-node -p auriga-control-store --locked`。经真实节点握手协商只读扩展，以本机所有者启用 counter 并授权一种事件。记录策略、成功幂等条目和投递计数，分别发送 PROT-054 的异常请求，覆盖新标识和已有成功请求标识。检查拒绝前后状态并用新标识查询，验证合法撤权、在途撤权与关闭，回归未协商及非所有者访问。
- 预期结果：已协商所有者的未知请求一律返回 InvalidRequest，不能重放成功，策略与原成功记录不变，未新增成功条目、授权或投递。合法操作仍生效，撤权后新事件不再投递，关闭可收尾，原协商与授权限制不放宽。

### PROT-056 账本授权与网关隔离

- 用例级别：L6
- 操作步骤：运行 `cargo test -p auriga-node --locked` 以及 `cargo test -p auriga-node --test workspace_dependency_rules --test m5_remote_notifier_and_hpke --locked`。核对测试账本登记的客户端、中继分别携有效断言和匹配 Hello 握手，再试错配、未知角色或未知形态。对比认证结果和 Welcome，检查签发可见性与工作区依赖闭包。
- 预期结果：仅信任域按账本授予 RemoteClient 或 RemoteNotifier，网关沿用认证范围，中继无会话读取权。错配及未知身份不能获准，不能自报提权。协议只保留握手一致性校验，网关传递依赖的其他工作区包仅有 auriga-protocol，签发边界未放宽。

### PROT-057 临时附件上限与租约默认值

- 用例级别：L5
- 操作步骤：运行 PROT-053 的协议测试及 `cargo test -p auriga-transcript-store -p auriga-client -p auriga-desktop -p auriga-node --locked blob`。核对客户端、桌面、节点入口与存储默认值来源。测试 16777216 和 16777217 字节，另把存储实例上限调小，测试其边界和多一字节。分别省略 `ttlSeconds` 和传入 0、60、3601。
- 预期结果：线上和默认存储共用一个 16 MiB 定义，等于上限可通过大小检查，多一字节被拒绝。收紧仅影响该存储实例。省略值解码为 600 秒，显式值原样解码，节点分别限制为 1、60、3600 秒，不影响配对有效期。

### PROT-058 协议模块与公开路径兼容

- 用例级别：L5
- 操作步骤：运行 `cargo check --workspace --all-targets --locked` 与 PROT-053 的协议测试。核对协议模块、根重导出、既有调用点和 v1 样本，检查长度头为 0、262144、262145 的边界。
- 预期结果：握手、帧、命令响应、事件订阅、错误、测试和契约导出按职责分开，无新增包或连接状态。除约定移除的角色授权方法及新增枚举分支外，原导入路径可编译，既有线上字段和版本保持兼容。合法上限通过长度检查，零值和超限在分配前拒绝。

### PROT-059 共享传输端口规范化原始扩展状态

- 用例级别：L5
- 操作步骤：运行 `npm --prefix clients run test:unit -- tests/unit/contract-client-transport.test.ts` 和 `npm --prefix clients run check:static`。完成握手，发送 read_only_extension 请求，保存匹配成功帧的深拷贝。在 subscriptions 与 grants 中混排三个已知事件、重复的未来字符串、unknown、constructor 和 __proto__，另测空列表。分别注入非数组列表、错配 action 和服务端拒绝，检查并发其他请求与下一次正常查询，再关闭端口并投递迟到响应。
- 预期结果：仅匹配的扩展成功数据被规范化。turn_completed、turn_failed、approval_pending 保持原值，其他字符串逐项变为 unknown，顺序、重复次数、空列表、标识、版本、启用状态和计数均保持。原帧与副本深度相等，返回列表与原列表不共享引用。畸形列表和错配响应仅拒绝对应请求，服务端错误保持原语义，回调不抛错，请求不挂起。并发及后续合法请求成功，关闭后待决请求被拒绝，迟到响应无效。

### PROT-060 开放枚举保留线上兜底且契约生成无诊断屏蔽

- 用例级别：L5
- 操作步骤：不设置 `AURIGA_UPDATE_TS_BINDINGS` 或 `AURIGA_UPDATE_JSON_SCHEMA`，使用独立空目标目录执行 `cargo test -p auriga-protocol --locked`，核对完整编译诊断、开放枚举导出测试、v1 样本及两项生成物比对。检查 ts-rs 特性和导出调用点，对照变更前版本逐字比较 contract.ts 与 auriga-protocol.v1.schema.json。检查未来扩展事件及操作的 Rust 解码和重新编码。
- 预期结果：未知字符串仍解码为 Unknown 并编码为 unknown，已知事件不变。各开放枚举的 TypeScript 联合类型恰含一次对应线上兜底值，保留已知成员和声明文档，未内联缺失兜底的类型。两项生成物与基线逐字一致，样本校验通过。完整编译输出无 ts-rs 对 serde(other) 的解析警告，未启用 no-serde-warnings、全局压制或日志过滤。

### CRT-001 独立消费者与连接封装

- 用例级别：L2
- 操作步骤：执行 `cargo fetch --locked`、`node testing/ci/client-consumers.mjs`，比对变更前后工作区成员。远程消费者用 Socket 别名和 RemoteConnection 检查 connect、into_parts、收发与 close，另尝试直接取裸流。
- 预期结果：六种特性组合的正例通过，裸流访问编译失败。无新增工作区包，纯远程不带本机附着，纯本机不带客户端 TLS 或 WebSocket 栈。

### CRT-002 两条远程路径共用握手、控制帧与上限

- 用例级别：L6
- 操作步骤：独立 SDK 和桌面连接泵分别经 Client 建连，记录 Hello，依次测试合法 Welcome、静默握手和不兼容版本。成功连接中交错 Ping、Pong 与正常回执，另按连接分别送入编码后恰为 262144 字节的合法帧、多一字节的帧和含测试标记的非法 JSON。
- 预期结果：每连接仅一次 Hello，握手静默 5 秒超时，不兼容可从建连失败中辨认。接收时应答 Ping，控制帧不进入业务分发，桌面主动探活，SDK 空闲无后台探活。合法边界通过，超限和非法帧均归协议错误，错误不含正文。

### CRT-003 写入阻塞、取消与连接释放

- 用例级别：L5
- 操作步骤：两条路径分别让对端读到部分命令后停读，确认写入挂起，分别推进时钟、主动取消、注入断开，再尝试发送。另测桌面探活剩余不足 5 秒、Ping 或 Pong 写阻塞、接收中取消与关闭受阻。
- 预期结果：写入最迟在 5 秒或更早的桌面探活期限结束，关闭有界。取消读写、超时和半帧失败释放流，旧连接无法续用。写入中断的命令结果未知，不重发。

### CRT-004 未发送、等待中断与取消隔离

- 用例级别：L5
- 操作步骤：提交未获授权和编码后超限的命令，检查对端帧数与用量。并发保留 A、B 两条请求，调用 cancel_wait 取消 A，再提交同号 A，依次送回旧 A、B 回执。另在完整写出后分别断流和发送非法帧。
- 预期结果：本地拒绝明确未发送，不占编号额度、不写帧。取消只移除 A 的等待，不发服务端取消，同号被拒，迟到回执不影响 B。等待断线和协议错误可区分，均不推定命令执行结果。

### CRT-005 仅恢复仍获授权的订阅

- 用例级别：L5
- 操作步骤：建立 Watch 和事件流，收到第 8 条但只确认应用至第 7 条。保留一条未确认命令后断开，分别重连原节点、权限缩减的原节点和其他节点，另测断开前收到撤权通知。检查新连接出站帧。
- 预期结果：同节点只恢复获准订阅，Watch 取新快照，事件流按已应用的第 7 条游标续接。跨节点不恢复，撤权可辨认且清除恢复意图，所有分支均无命令重发。

### CRT-006 两类编号分别判重、合并计量

- 用例级别：L5
- 操作步骤：分别设置零额度、仅条数受限、仅字节受限、两项均限及默认配置。以请求和订阅各使用一次“甲”达到 2 条、6 个 UTF-8 字节，再提交新编号和同类重复编号。满额时完成请求、退订，另测取消后复用，逐步核对用量和对端帧。
- 预期结果：零额度拒绝新增，等于上限允许，任一超限在发送前拒绝，重复优先报重。拒绝不改变用量或在途操作，退订仍可发送，完成、取消、退订均不释放历史额度，同类编号不可复用。默认配置允许超过该示例额度。

### CRT-007 换连接恢复前整批检查

- 用例级别：L5
- 操作步骤：旧连接完成一个请求并保留两条获准订阅。分别换用只容一条、字节少一、恰容两条及有剩余额度的新连接，记录恢复帧和用量。再令其中一条失去权限，以单条额度重连。
- 预期结果：不足时报告超额且零条订阅发出。足额时仅按实际恢复的获准订阅重新记账，旧请求不占额度，在有余量的新连接可使用该请求编号。

### CNO-001 工作区外调用

- 用例级别：L5
- 操作步骤：依次执行 `cargo fetch --locked` 和 `node testing/ci/client-consumers.mjs`。在仅 remote 的消费者中以调用方签名回调编译解析、提交、单次查询、断言、下载和暂存调用，检查普通依赖树。
- 预期结果：六组构建及原负例均符合预期。纯远程闭包无平台包、Node、Desktop 或两存储包，无需本机密钥库。

### CNO-002 地址与单次配对

- 用例级别：L5
- 操作步骤：解析合法配对码、损坏码和明文地址。分别用错误和正确公钥指纹连接，核对提交 202 与查询 200 pending 的请求次数、路径、设备公钥和令牌。再返回 401、404、畸形正文、超时，取消一次等待中的查询。
- 预期结果：非法输入和指纹不符时无 HTTP 请求。每次成功调用只发一次，提交令牌和轮询令牌各限对应操作。保留失败状态，取消后无后台轮询或重试。预览、错误及调试输出不含令牌、完整配对码或对端敏感正文。

### CNO-003 设备断言互操作

- 用例级别：L5
- 操作步骤：复跑 native 的 `device_assertion_preserves_wire_bytes_and_verifies`。纯 remote 下捕获回调签名输入，同秒重复生成 ws、blob 断言，解码并验签，再令回调失败。
- 预期结果：既有编码向量通过。ES256 签名为 64 字节，设备、节点、指纹和作用域匹配，有效期 60 秒，每次标识不同。失败不生成断言，错误与调试输出隐藏签名和敏感输入。

### CNO-004 附件请求与回执

- 用例级别：L5
- 操作步骤：核对下载 Range、206 响应头和正文，分别流式返回 2 MiB 及多一字节。暂存 16 MiB、超一字节和非法标识，核对 201 回执与畸形回执。两操作分别返回 401、403，检查调用次数。
- 预期结果：区间和字节准确，下载超限中止，非法标识及超限上传在发包前拒绝。核对暂存标识、长度、到期时间与本地内容摘要，畸形回执无成功结果。授权拒绝可区分且无重发，错误不回显正文。

### CNO-005 真实节点配对与附件往返

- 用例级别：L6
- 操作步骤：复跑 M4 中 desk_011、desk_012 及联合限额用例。用真实无头节点和桌面连接池走签发、预览、提交、待审、拒绝及另一次批准、WSS 握手和跨节点附件暂存与读取。另用可控响应验证轮询 401、404 和超限分块下载。
- 预期结果：仅批准后保存节点，角色与宿主授权一致，失效轮询会话清除。指纹不符拒绝连接。附件按目标节点路由，无本机路径泄露，危险媒体类型或文件头不符时降级并保留安全头，超限返回 413。

### CNO-006 迟到的附件响应与撤权

- 用例级别：L5
- 操作步骤：在 M4 可控回环服务中阻塞节点 A 的下载和暂存，断开并重新连接 A，分别释放旧成功响应及 401、403。对当前连接重复授权拒绝，观察节点 B 和请求计数。
- 预期结果：旧结果不可用，旧拒绝不改变新连接。当前拒绝仅作用于 A 当前代际，按原撤权规则断开，无自动重发。B 保持连接。

### WGIT-005 跨版本与帧预算

- 用例级别：L6
- 操作步骤：关闭导出更新开关运行 `cargo test -p auriga-protocol --all-features --locked`、workspace_fs_sandbox 与 `npm run check:web`。将真实宿主列表响应经控制面、完整 ServerFrame 编码送至合同客户端。双向交叉旧版解码夹具和新版 true、false、缺字段样本，另试字符串冒充布尔。Rust 解码另试显式 null、数字及其他原可空字段为 null 的对照。在严格类型检查包含的测试中直接引用生成的 WorkspaceFilesListResult，分别构造省略字段和两个布尔值，再以仅该字段错误的字符串样本配合 `@ts-expect-error`，禁止类型强转。用多字节及需转义路径和长合法请求标识使旧预算仅余少于新增字段的空间，组合两种 changedOnly 与截断状态。构造含头完整帧恰为 262143、262144 和 262145 字节的候选，对照协议测长、实际编码长度与控制面裁剪结果。
- 预期结果：Rust、TypeScript、JSON Schema 与线上样本一致。旧端忽略新字段，新端保留三态，None 编码省略，Rust 拒绝 changesAvailable 显式 null、字符串和其他非布尔值，原可空字段仍接受 null。TypeScript 正例编译，负例必须实际触发字段类型错误，去掉指令时失败，放宽为任意类型会触发未使用指令错误。协议层可测超限候选，计入帧头与外层信封。控制面保留未超限候选，等限和超限时增量裁剪并复测，最终完整帧严格小于 262144 字节，必要时优先截背景文件，截断与可用性、可选统计互不替代。

### WGIT-006 桌面展示与迟到响应

- 用例级别：L5
- 操作步骤：运行 `npm run check:web`，核实 Chromium、WebKit 均命中。通过模拟传输向工作台文件面板返回有普通文件且无变更的 true、false、缺省，分别组合截断，再返回有变更但统计缺失。刷新、切会话、跨节点同会话号切换、撤销读权、加载错误及卸载后逆序放行旧响应。联查 Vue 文件面板、输入区文件引用与模拟传输样本，切到历史轮次对照。
- 预期结果：只有成功、完整且查询范围内确实无变更时可断言无变化，false 明示不可用，缺省保留未知。可用普通文件仍能筛选和打开，截断提示与总数保持，缺失行数不伪造。旧结果不污染当前文件与状态，清空时同步重置，历史差异无回归。

### IMB-013 版本与回执合同

- 用例级别：L5
- 操作步骤：用 Rust、Schema、共享 TypeScript 交叉验证所有请求与响应、未知 action、旧版能力与历史样本、完整模型、危险权限模式及默认项，核对生成差异。
- 预期结果：协议 v1 双向各 48 个闭合变体，包括 history_detail。action 为 snake_case，属性为 camelCase。改名及配置只确认 sessionId，创建另有 generation，设备及配对内设备只含 deviceId、authGeneration 和实际 role。Doctor、RuntimeConfig 和 Summary 完整往返，旧能力保守空列表与空默认值，缺恢复证据不推断完整。

### IMB-014 迟到回执和桌面重启

- 用例级别：L6
- 操作步骤：从当前桌面入口两个窗口向真实节点创建、查询和改名，重启重做相同及不同配置。甲改乙再改丙，延迟乙确认，注入 ReceiptUnavailable 和断线未知结果，切换节点和主体。
- 预期结果：每次新操作及查询使用新随机号，只有同节点同主体原请求重传可复用，无旧键误命中。订阅仍为丙，提醒不被旧回执覆盖。未知结果提示核实，无自动补发、跨节点续发或重复执行。

### IMB-018 双向轮内恢复

- 用例级别：L5
- 操作步骤：构造主倒序、子正序、空域和超大单轮，按 recoveryAfterSeq、targetSeq、expandedScopes 首读，子域携 recoveryId，按 continuation 拼页。限制轮次、条数、编码和解压量，页间追加和替换，再混传 cursorTurn。覆盖 #582 的 TSREF-004（对照 11e02c3b:clients/tests/unit/timeline-index.test.ts 第 106 行）。在 clients/tests/unit/contract-client-timeline-recovery.test.ts 使用共享投影 createEmptySessionTimeline、applyHistoryPage 和 applyStreamDelta，不引入 #579 的 TimelineIndex。向同代主域写入两条 itemKey 为 shared、文本为 history、anchorSeq 分别为 1 和 2 的历史，依次以 (eventSeq, anchorSeq) 为 (3,1)、(4,2)、(5,2) 追加 x。先在修复前运行 npm --prefix clients run test:unit -- tests/unit/contract-client-timeline-recovery.test.ts -t TSREF-004，再在修复后原样复跑，留存脱敏的先红后绿证据。
- 预期结果：各域 generation、水位、缺口、边界、恢复号、所需首尾轮和头尾完整标记准确，空域两端 null。未完轮有下一位置，游标互斥。固定边界、页内正序、按稳定键无重漏，变化经增量衔接或明确要求重读。TSREF-004 修复前因同域复用键的锚点混淆而断言失败，修复后实际执行通过，缺依赖、编译失败或零用例不算复现。mainItems 恰有两条，按 (anchorSeq, text, lastItemEventSeq) 核对为 (1, historyx, 3) 与 (2, historyxx, 5)，两条文本和末次事件序号独立。

### IMB-019 详情和位置复验

- 用例级别：L5
- 操作步骤：跨节点、根、作用域、代际、方向和边界复用续读位置，耗尽最小条目预算、丢快照或换修订。按会话、代际、子域、条目、字段、修订及偏移读取消息、公开推理、工具输入输出与差异，分段中途撤权或解除引用，重试同键及并发等待。
- 预期结果：未授权统一 unauthorized，错位及超限为 invalid_request 下 history_position_invalid 和 history_limit，修订或快照失效为 internal_unavailable 下 history_restart_required。无回首页或空转。dataBase64 逐段按原字节 nextOffset 还原且 status 正确，返回及解压独立有界。逐次复验，拒绝路径、Blob、附件和媒体，完整补丁及附件只经授权旁路。

### IMB-020 单订阅超帧恢复

- 用例级别：L6
- 操作步骤：在真实 Client 与 Node 间开两个订阅，受控驱动产生实时及回放封装后恰达和超过 256 KiB 的增量，延迟提交、制造缺口、换代、断开并投递迟到页，再用同代完整历史恢复。
- 预期结果：无超限帧或静默截断，超限仅目标收 StreamLagged 并以 lagged 关闭。保留应用位置，首读有界异步等待，不阻塞旁路订阅，超时为 internal_unavailable 下 history_wait_timeout。缺口和超时明确未恢复，丢弃旧页。同代实际补齐再续订，正文完整无重漏，输入及执行各一次。
