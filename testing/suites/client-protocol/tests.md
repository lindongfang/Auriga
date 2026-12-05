# client-protocol 长期验收套件

- 对应长期规格：openspec/specs/client-protocol/spec.md
- Stable IDs: PROT-001, PROT-002, PROT-003, PROT-004, PROT-005, PROT-006, PROT-007, PROT-008, PROT-009, PROT-010, PROT-011, PROT-012, PROT-013, PROT-014, PROT-015, PROT-016, PROT-017, PROT-018, PROT-019, PROT-020, PROT-021, PROT-022, PROT-023
- Source definitions: openspec/changes/archive/2026-12-02-m1-headless-session-loop/tests.md, openspec/changes/archive/2026-12-02-m1-platform-and-contract/tests.md, openspec/changes/archive/2026-12-03-m2-collab-idempotency-approvals/tests.md, openspec/changes/archive/2026-12-03-m2-lifecycle-external-backup/tests.md, openspec/changes/archive/2026-12-03-m2-subagent-tree-pi-compat/tests.md, openspec/changes/archive/2026-12-04-m4-keyvault-trust-and-pairing/tests.md, openspec/changes/archive/2026-12-05-acp-prewarm-and-read-warmer/tests.md, openspec/changes/archive/2026-12-05-agy-acp-runtime-guardrails/tests.md, openspec/changes/archive/2026-12-05-m4-remote-gateway-and-tls/tests.md, openspec/changes/archive/2026-12-05-m5-remote-notifier-and-hpke/tests.md, openspec/changes/archive/2026-12-05-transcript-tiered-compaction-and-storage-ops/tests.md

## 需求关联

| 长期规格路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| openspec/specs/client-protocol/spec.md | 统一顶层协议帧联合与长度前缀硬上限编解码 | 统一帧联合往返序列化与判别字段对齐 | PROT-001 |
| openspec/specs/client-protocol/spec.md | 统一顶层协议帧联合与长度前缀硬上限编解码 | 长度头超过 256 KiB 硬上限或为零时拒绝分配内存 | PROT-002 |
| openspec/specs/client-protocol/spec.md | 统一顶层协议帧联合与长度前缀硬上限编解码 | 单订阅拒绝帧携带分类错误与消息往返对齐 | PROT-008 |
| openspec/specs/client-protocol/spec.md | 首批强类型宿主管控与单会话指令契约 | 强类型指令与对应结果响应序列化校验 | PROT-003、PROT-011、PROT-012 |
| openspec/specs/client-protocol/spec.md | 主子会话树结构化模型与只读分页契约 | 子 Agent 状态、分页方向枚举前向兼容与往返序列化 | PROT-011、PROT-012 |
| openspec/specs/client-protocol/spec.md | 协议加法演进与安全枚举失败关闭兜底 | 含未知扩展字段与未知非安全枚举值的前向兼容解析 | PROT-004 |
| openspec/specs/client-protocol/spec.md | 协议加法演进与安全枚举失败关闭兜底 | 未知客户端形态与未知权限范围失败关闭 | PROT-005 |
| openspec/specs/client-protocol/spec.md | 线上协议样本回归与跨端 TypeScript 契约同步 | v1 线上消息样本全量解析与 TypeScript 契约漂移检测 | PROT-006、PROT-007 |
| openspec/specs/client-protocol/spec.md | 严格权限审批与临时 Blob 租约强类型指令契约 | 新增指令、审批卡载荷序列化及 TypeScript 契约同步验证 | PROT-009、PROT-010 |
| openspec/specs/client-protocol/spec.md | 会话管理、外部原生会话与宿主在线备份强类型指令契约 | 新增七类强类型指令往返序列化、旧版兼容与 TypeScript 同步 | PROT-013 |
| openspec/specs/client-protocol/spec.md | 设备信任管理强类型指令、配对状态快照与脱敏断言契约 | 设备管理指令、PairedDevices 快照往返序列化与旧版样本兼容 | PROT-014 |
| openspec/specs/client-protocol/spec.md | 设备信任管理强类型指令、配对状态快照与脱敏断言契约 | TypeScript 契约生成逐字一致与前端强类型传输映射同步 | PROT-015 |
| openspec/specs/client-protocol/spec.md | 远程网关热插拔与待审配对请求强类型指令契约 | 远程网关与配对请求六类指令往返编解码、旧样本兼容及配对码脱敏 | PROT-016 |
| openspec/specs/client-protocol/spec.md | 远程网关热插拔与待审配对请求强类型指令契约 | TypeScript 契约逐字同步与前端六类指令强类型推导校验 | PROT-017 |
| openspec/specs/client-protocol/spec.md | 节点存储账单查询与冷态瘦身强类型指令契约 | 存储账单与瘦身指令往返编解码、旧样本兼容及未知软水位枚举兜底 | PROT-018 |
| openspec/specs/client-protocol/spec.md | 节点存储账单查询与冷态瘦身强类型指令契约 | TypeScript 契约逐字同步与前端存储指令强类型推导校验 | PROT-018 |
| openspec/specs/client-protocol/spec.md | 会话后台预热强类型指令契约与跨端同步 | `session_prewarm` 指令往返编解码、旧版兼容与 TypeScript 契约逐字同步 | PROT-019 |
| openspec/specs/client-protocol/spec.md | Harness 运行时健康、风控熔断契约与本机管理指令 | 风控枚举前向兼容、旧版 `HostDoctorSummary` 兼容与指令授权裁剪 | PROT-020、PROT-021 |
| openspec/specs/client-protocol/spec.md | 推送目标自助绑定强类型指令与定长 HPKE 摘要明文契约 | 推送绑定指令、摘要明文与扩展字段往返序列化及旧版兼容与脱敏 | PROT-022 |
| openspec/specs/client-protocol/spec.md | 推送目标自助绑定强类型指令与定长 HPKE 摘要明文契约 | TypeScript 契约零漂移与新增推送指令双向类型推导 | PROT-023 |

## Cases

### PROT-001 统一帧联合往返序列化与判别字段对齐

- 用例级别：L2/L3
- 操作步骤：在 `crates/contract` 单元测试中构造全部 `ClientFrame` 变体（`Hello`（含与不含 `DeviceAssertion`）、`Command`、`Subscribe`（含 `Watch` 与 `CursorStream` 两种 `SubscriptionTarget`）、`Unsubscribe`）及全部 `ServerFrame` 变体（`Welcome`、`CommandResult`、`WatchUpdate`（含全部 `WatchState` 变体）、`StreamDelta`、`StreamReset`、`StreamLagged`、`SubscriptionClosed`、`Goodbye`），执行 `serde_json::to_value`、`to_string` 与 `from_str` 往返测试，并校验顶层 `type` 与属性键格式。
- 预期结果：全部上下行帧序列化结果均携带 `snake_case` 的 `type` 判别字段（如 `"hello"`、`"command"`、`"command_result"`、`"watch_update"`、`"stream_delta"`、`"stream_reset"`、`"stream_lagged"`、`"subscription_closed"`、`"goodbye"`）与 `camelCase` 属性键，反序列化无损还原并与原值完全相等。

### PROT-002 长度头超过 256 KiB 硬上限或为零时拒绝分配内存

- 用例级别：L2/L3/L5
- 操作步骤：在 `crates/contract` `codec` 单元测试中执行：① 对最小有效帧及序列化后恰好等于 `MAX_CONTROL_FRAME_BYTES`（`262144` 字节）的边界帧调用 `write_frame` 与 `read_frame` 验证正常收发；② 向 `read_frame` 喂入仅含 4 字节大端头 `0x0000_0000`（长度 `0`）、`0x0004_0001`（`262145` 字节）及 `0xFFFF_FFFF` 且后面无任何后续载荷字节的切片输入；③ 构造序列化后超过 `262144` 字节的帧调用 `encode_frame_bytes` / `write_frame`。
- 预期结果：合法帧（含 `262144` 字节上限帧）编码解码全绿；对于长度头为 `0`、`262145` 及 `0xFFFF_FFFF` 的短输入流，`read_frame` 在分配载荷缓冲或读取载荷字节之前即刻返回 `FrameCodecError::EmptyFrame` 或 `FrameCodecError::FrameTooLarge`（不会因缺载荷报 `UnexpectedEof`，也不触发大内存分配）；发送侧超限同样返回 `FrameCodecError::FrameTooLarge`。

### PROT-003 强类型指令与对应结果响应序列化校验

- 用例级别：L2/L3
- 操作步骤：在 `crates/contract` 单元测试中构造首批全部 6 类强类型指令（`host_status`、`host_shutdown`、`host_doctor`、`session_create`、`session_prompt`、`session_cancel`）及其 `ClientFrame::Command` / `CommandPayload`、`ServerFrame::CommandResult` 中的 `CommandOutcome::Ok(CommandResponse)` 与 `CommandOutcome::Err` 进行 JSON 编码与解码；随后输入未知 `action`（如 `"unknown_action"`）、参数字段缺失（如 `session_prompt` 缺少 `sessionId`）或类型不匹配的 JSON 样本测试反序列化。
- 预期结果：6 类指令与结果响应均精确携带 `snake_case` `action` 判别字段与对应的强类型结构载荷，往返无损一致，且线上 JSON 不含客户端声明的 `durability` 或 `controlEpoch` 字段；未知 `action` 字符串或非法参数结构在反序列化阶段立即返回错误被拒绝。

### PROT-004 含未知扩展字段与未知非安全枚举值的前向兼容解析

- 用例级别：L2/L3
- 操作步骤：构造附带未知扩展 JSON 字段（含嵌套未知对象）以及包含未知非安全枚举字符串 `"future_unknown_variant"`（分别覆盖 `PrimitiveKind`、`DeltaMergeMode`、`AttentionUrgency`、`ContractErrorCategory`、`TimelineItemKind`、`WatchTopic`、`DisconnectReason` 与 `SubscriptionCloseReason`）的完整协议帧与独立对象 JSON，分别通过 `serde_json::from_str` 与 `codec::read_frame` 解码。
- 预期结果：全部 JSON 帧均成功解析而不报错崩溃，未知扩展字段被透明忽略，上述非安全枚举全部确定性解析为各自的 `Unknown` 兜底分支，同帧内其他合法业务字段完整保留。

### PROT-005 未知客户端形态与未知权限范围失败关闭

- 用例级别：L3/L5
- 操作步骤：分别将含 `"clientKind":"future_client"`、`"role":"future_role"` 与 `"grantedScope":"future_scope"` 的 JSON 反序列化为 `ClientKind::Unknown`、`RemotePeerRole::Unknown` 与 `AccessScope::Unknown`，校验 `ClientKind::Unknown.is_local_only()` 与 `is_known_remote()` 均为 `false`；随后在 `crates/control-plane` 与 `crates/remote-gateway` 测试中验证：① 将 `HelloFrame { client_kind: ClientKind::Unknown, .. }` 分别提交至 `TrustGate::admit_local`（覆盖 `InProcessChannel` 与匹配同用户 `OsPeerCredential` 两种证据）及 `TrustGate::admit_remote`（即使设备已配对且签名校验桩返回 `true`）；② 将 `ClientKind::Unknown` 以及构造返回 `RemotePeerRole::Unknown` 的后端测试桩传入 `RemoteGateway::admit`；③ 核验 `AccessScope::Unknown` 不具备任何读写、管理或中继能力映射。
- 预期结果：`ClientKind::Unknown`、`RemotePeerRole::Unknown` 与 `AccessScope::Unknown` 均安全解析为 `Unknown` 变体且永不映射为任何合法本地或远程权限；`TrustGate::admit_local`、`TrustGate::admit_remote` 与 `RemoteGateway::admit` 面对 `Unknown` 客户端形态或 `Unknown` 角色一律执行失败关闭，拒绝授予任何会话读写、管理或监听令牌并返回 `Err(ContractErrorCategory::Unauthorized)`。

### PROT-006 v1 线上消息样本全量解析回归

- 用例级别：L2/L3
- 操作步骤：执行 `cargo test -p auriga-contract`，运行内嵌的 v1 典型线上 JSON 消息样本集合回归测试，逐一校验标准上下行帧样本（含 `Hello`、`Welcome`、首批 6 类强类型 `Command` 与 `CommandResult`、`Subscribe`/`WatchUpdate`/`StreamDelta`/`StreamReset`/`StreamLagged`/`SubscriptionClosed`/`Goodbye`）及带未知字段/未知枚举值的前向兼容样本。
- 预期结果：全部标准 v1 样本与前向兼容样本均按预期结构与语义成功解码并断言通过，无未覆盖变体或反序列化回归失败。

### PROT-007 Rust 与 TypeScript 契约漂移检测及强类型端口静态检查

- 用例级别：L1/L3
- 操作步骤：在不设置 `AURIGA_UPDATE_TS_BINDINGS` 环境变量的校验模式下运行 `cargo test -p auriga-contract ts_bindings`，核对 Rust 真源渲染输出与 `clients/packages/contract-client/src/generated/contract.ts`；随后执行 `npm run check:web`（含 `tsc --build tsconfig.json --pretty false`、`tsc --noEmit -p tests/tsconfig.json` 严格类型检查与 `clients/tests/workspace-boundaries.test.mjs`、`clients/tests/security-boundaries.test.mjs`），在位于 `clients/tests/` 独立 `tsconfig.json`（`noEmit: true`，不向应用 `dist/` 产生任何构建产物）的 `.ts` 类型测试文件中，同时覆盖 `SessionTransportPort.sendCommand` 与基于 `KnownWatchTopic` 推导 `WatchState` 的 `SessionTransportPort.subscribeWatch` 的正向匹配调用，以及各自至少一组带有 `// @ts-expect-error` 负向类型断言的不匹配调用（`sendCommand` 错误 `(action, payload)` 或错误响应类型；`subscribeWatch` 传入 `"unknown"` 或不匹配主题的 `WatchState` 快照类型）。
- 预期结果：`ts_bindings` 漂移检测测试通过，确认 `contract.ts` 与 Rust 真源逐字一致；`npm run check:web`（含 `tsc --build tsconfig.json --pretty false` 与 `tsc --noEmit -p tests/tsconfig.json`）全量退出码为 `0`（若 `sendCommand` 或 `subscribeWatch` 未在编译期对不匹配参数或响应/快照类型报错则 `// @ts-expect-error` 触发 TS2578 unused directive 编译失败），且应用生产构建 `dist/` 不包含任何测试文件，证实 `@auriga/contract-client`、`@auriga/desktop-workbench` 及强类型 `SessionTransportPort` 正反双向类型约束均严格生效。

### PROT-008 单订阅拒绝帧携带分类错误与消息往返对齐

- 用例级别：L2/L3
- 操作步骤：在 `crates/contract` 中构造包含 `subscription_id`、`category`（分别覆盖 `ContractErrorCategory::Unauthorized` 与 `ContractErrorCategory::InvalidRequest`）及脱敏 `message` 的 `ServerFrame::SubscriptionRejected` 变体执行 JSON 与 `codec` 长度前缀帧往返测试；检查 `crates/contract/tests/fixtures/v1/wire_samples.json` 中新增的 `"subscription_rejected"` 样本解析回归；随后在不设置 `AURIGA_UPDATE_TS_BINDINGS` 环境变量的校验模式下运行 `cargo test -p auriga-contract --locked` 与 `npm run check:web`，核对 `clients/packages/contract-client/src/generated/contract.ts` 与 Rust 真源的一致性。
- 预期结果：`ServerFrame::SubscriptionRejected` 序列化结果精确携带 `type: "subscription_rejected"` 与 `camelCase` 属性键（`subscriptionId`、`category`、`message`），反序列化与 `wire_samples.json` 回归完全还原无损；`ts_bindings` 漂移检测与 `npm run check:web` 全绿退出码为 `0`，证实 TypeScript 联合类型 `ServerFrame` 已同步包含 `subscription_rejected` 分支。

### PROT-009 新增审批与临时 Blob 指令、载荷往返及 v1 样本兼容性

- 用例级别：L2/L3
- 操作步骤：在 `crates/contract` 执行单元测试与样本回归（`cargo test -p auriga-contract --locked`）：① 构造并序列化/反序列化 `CommandPayload::ApprovalDecide`（分别覆盖选定自定义 `optionId` 与取消裁决）、`CommandPayload::BlobLeaseRelease` 及对应 `CommandResponse` 变体，核对 `action` 判别字段与属性命名风格；② 构造含多个自定义 `optionId`（含原始 JSON 字面量 `option_id_raw_json` 与完整 `raw_json` 扩展字段）的 `PermissionOptionWire` 与 `TimelineItemKind::ApprovalCard`（分别覆盖 `is_complete: false` 待决与 `is_complete: true` 终态），以及缺失 `queuedInputs` 与 `approvalCard` 字段的既有 v1 `SessionSummary` / `TimelineDelta` JSON 样本执行编解码往返与向后兼容反序列化；③ 读取 `crates/contract/tests/fixtures/v1/wire_samples.json` 全量样本执行往返校验，同时核查 `crates/contract/Cargo.toml` 中未引入任何新增外部运行时依赖（仅保留既有 `serde` 与 `serde_json` 用于 `codec` 同步编解码，公开 DTO 字段不含 `serde_json::value::RawValue`）。
- 预期结果：所有新增指令与响应均精确按 `snake_case` `action` 判别字段与 `camelCase` 属性键无损往返编解码，`PermissionOptionWire` 完整保留原始 `option_id_raw_json` 词法与 `raw_json` 扩展载荷；缺少新字段的旧版 v1 样本零破坏解码并回填默认值；`wire_samples.json` 全部样本解析通过，`auriga-contract` 保持零新增外部运行时依赖且公开 DTO 零 `RawValue` 暴露。

### PROT-010 TypeScript 契约同步漂移检测与强类型端口正反校验

- 用例级别：L1/L3
- 操作步骤：在不设置 `AURIGA_UPDATE_TS_BINDINGS` 环境变量的校验模式下运行 `cargo test -p auriga-contract ts_bindings --locked` 验证 `clients/packages/contract-client/src/generated/contract.ts` 与 Rust 真源一致性；随后在 `clients/tests/contract-types.test.ts` 中补充覆盖 `approval_decide` 与 `blob_lease_release` 的 `SessionTransportPort.sendCommand` 正向强类型调用、带审批卡 `TimelineDelta` 与 `SessionSummary.queuedInputs` 类型推导，以及至少一组带有 `// @ts-expect-error` 的负向不匹配参数/响应断言，最后执行 `npm run check:web`。
- 预期结果：`ts_bindings` 漂移检测测试通过退出码为 `0`；`contract.ts` 精确包含 `approval_decide`、`blob_lease_release`、`PermissionOptionWire`、`ApprovalCardPayload` 与 `queuedInputs` 定义；`npm run check:web`（含 `tsc --build tsconfig.json --pretty false`、`tsc --noEmit -p tests/tsconfig.json` 与边界测试）全绿通过，负向 `// @ts-expect-error` 未触发 TS2578 未使用指令报错。


### PROT-011 新增主子会话树与只读分页指令往返、旧版省略字段兼容及 Unknown 枚举兜底

- 用例级别：L2/L3
- 操作步骤：在 `crates/contract` 执行单元测试与样本回归（`cargo test -p auriga-contract --locked`）：① 构造并编解码 `CommandPayload::SessionHistoryPage`（`session_history_page`，覆盖 `generation`、`subagentSessionId`、`direction`、`cursorTurn`、`turnsPerPage` 省略与显式传入）与 `CommandPayload::SessionSubagentsList`（`session_subagents_list`，覆盖 `parentSessionId` 省略与嵌套父子传参）及对应 `CommandResponse::SessionHistoryPage` / `CommandResponse::SessionSubagentsList`；② 构造 `SubagentDelegationPayload`、`SubagentIndexEntry`、`TimelineHistoryItem` 以及携带/省略 `subagentSessionId` 和 `delegation` 的 `TimelineDelta` 与 `ApprovalCardPayload` 进行 `serde_json` 与 `codec` 长度前缀帧往返校验；③ 反序列化包含未来未知枚举字符串（`"future_subagent_status"`、`"future_page_dir"`）的 JSON 样本，以及缺失 `subagentSessionId`/`delegation` 字段的既有 `crates/contract/tests/fixtures/v1/wire_samples.json` 样本和未识别 `action`（如 `"session_unknown_op"`）的非法指令样本；④ 核查 `crates/contract/Cargo.toml` 未引入新增外部运行时依赖。
- 预期结果：① 全部新增指令与响应精确携带 `snake_case` `action` 判别字段与 `camelCase` 属性键（不含 `durability`/`controlEpoch` 等禁用字段）并无损往返一致；② `TimelineDelta` 与 `ApprovalCardPayload` 省略可选子会话字段时序列化省略对应键，旧版 `wire_samples.json` 样本 100% 零破坏解码；③ 未知 `SubagentStatus` 与 `TurnPageDirectionWire` 字符串安全退化为 `Unknown` 分支且不破坏同帧其他合法字段；④ 未知或格式不匹配的 `action` 在反序列化阶段立即返回错误拒绝；⑤ `crates/contract/Cargo.toml` 保持零新增外部运行时依赖。

### PROT-012 跨端 TypeScript 契约零漂移与正反类型断言校验

- 用例级别：L1/L3
- 操作步骤：在不设置 `AURIGA_UPDATE_TS_BINDINGS` 环境变量的校验模式下运行 `cargo test -p auriga-contract ts_bindings --locked`，验证 Rust 真源与 `clients/packages/contract-client/src/generated/contract.ts` 一致性；随后在 `clients/tests/contract-types.test.ts` 中覆盖 `SessionTransportPort.sendCommand` 调用 `session_history_page` 与 `session_subagents_list` 的正向强类型参数与返回类型推导、`TimelineDelta` / `ApprovalCardPayload` 可选 `subagentSessionId` / `delegation`、以及 `SubagentStatus` / `TurnPageDirectionWire` / `SubagentIndexEntry` / `TimelineHistoryItem` 类型断言，并至少添加一组带有 `// @ts-expect-error` 的负向不匹配调用（如 `session_history_page` 传入错误参数键或断言错误的响应字段类型）；最后在仓库根目录执行 `npm run check:web`（含 `tsc --build tsconfig.json --pretty false`、`tsc --noEmit -p tests/tsconfig.json`、`clients/tests/workspace-boundaries.test.mjs` 与 `clients/tests/security-boundaries.test.mjs`）。
- 预期结果：① `ts_bindings` 漂移检测测试退出码为 `0`，`contract.ts` 与 Rust 契约真源逐字一致并完整导出 `session_history_page`、`session_subagents_list`、`SubagentStatus`、`TurnPageDirectionWire`、`SubagentDelegationPayload`、`SubagentIndexEntry` 与 `TimelineHistoryItem`；② `npm run check:web` 全量退出码为 `0`；③ `clients/tests/contract-types.test.ts` 中全部 `// @ts-expect-error` 负向断言均被 TypeScript 严格捕获（未出现 TS2578 未使用指令错误），且生产构建目录 `clients/packages/contract-client/dist/` 不包含任何测试文件。

### PROT-013 新增七类强类型指令往返序列化、旧版兼容与 TypeScript 同步

- 用例级别：L1/L2/L3
- 操作步骤：在 `crates/contract` 与前端测试目录执行协议契约与同步检验：① 运行 `cargo test -p auriga-contract --locked`，构造并编解码 `session_list`（`includeArchived`）、`session_archive`（`sessionId`、`archived`）、`session_delete_hard`（`sessionId`）、`external_sessions_list`（`workspacePath`、`harnessId`、`cursor` 省略与显式传入）、`external_session_preview`（`workspacePath`、`harnessId`、`nativeSessionId`）、`external_session_prompt`（覆盖 `text: None`、`text: Some(...)`、`title`、`attachmentBlobIds`）与 `host_backup_create`（`outputPath`）全部 `CommandPayload` 与对应 `CommandResponse` 模型，验证 `serde_json` 与 `codec` 长度前缀帧往返，并核对 `crates/contract/tests/fixtures/v1/wire_samples.json` 全量回归；② 构造缺失 `archived` 字段的旧版 `SessionSummary` JSON、含未知 `action`（如 `"session_unknown_lifecycle"`）及缺失必填参数的非法 JSON 执行反序列化，并核查 `crates/contract/Cargo.toml` 无新增外部依赖；③ 在未设置 `AURIGA_UPDATE_TS_BINDINGS` 环境变量的校验模式下运行 `cargo test -p auriga-contract ts_bindings --locked`；④ 在 `clients/tests/contract-types.test.ts` 中覆盖上述 7 类指令及 `SessionSummary.archived` 的 `SessionTransportPort.sendCommand` 正向类型推导，并补充至少一组带 `// @ts-expect-error` 的负向不匹配参数/响应断言，随后在仓库根目录执行 `npm run check:web`。
- 预期结果：① 全部 7 类新指令与响应精确按 `snake_case` `action` 判别字段与 `camelCase` 属性键无损往返一致（不含客户端声明的 `durability`、`controlEpoch` 字段），省略 `archived` 的旧版 `SessionSummary` 默认解析为 `archived == false`，未知 `action` 或字段缺失在反序列化阶段立即报错拒绝；② `crates/contract/Cargo.toml` 保持零新增第三方依赖；③ `ts_bindings` 漂移检测与 `npm run check:web` 全部退出码为 `0`，`clients/packages/contract-client/src/generated/contract.ts` 与 Rust 真源逐字同步，全部 `// @ts-expect-error` 负向断言被 TypeScript 严格捕获（未出现 TS2578 未使用指令报错），且 `dist/` 不含测试文件。

### PROT-014 设备信任指令、`PairedDevices` 快照、状态诊断扩展往返兼容及 `DeviceAssertion` 脱敏

- 用例级别：L2/L3
- 操作步骤：在 `crates/contract` 运行 `cargo test -p auriga-contract --locked`：① 构造并编解码 `CommandPayload::DeviceList`（`device_list`）、`CommandPayload::DeviceApprove`（`device_approve`，含 `deviceId`、`role`、`publicKeyB64`）与 `CommandPayload::DeviceRevoke`（`device_revoke`，含 `deviceId`），及对应的 `CommandResponse::DeviceList`（含 `devices` 与 `tamperedRecordCount`）、`CommandResponse::DeviceApprove`（含可选 `publicKeyFingerprint` 的 `PairedDeviceSummary`）与 `CommandResponse::DeviceRevoke`（含 `deviceId`、`revoked`、`authGeneration`），以及 `WatchTopic::PairedDevices` / `WatchState::PairedDevices` 进行 `serde_json` 与 `codec` 长度前缀帧往返测试；② 分别反序列化缺失新增字段（`identityFingerprint`、`keyProtection`、`trustTamperedCount`、`keyDegraded`、`publicKeyFingerprint`）的既有 `v1` `HostStatusSnapshot`、`HostDoctorSummary`、`PairedDeviceSummary` JSON 样本，以及包含 `"keyProtection": "future_enclave_v9"` 的未知枚举样本，同步核验 `crates/contract/tests/fixtures/v1/wire_samples.json` 全量回归；③ 构造含未知 `action`（如 `"device_unknown"`）或含 `"role": "unknown_role"` 的非法 `device_approve` 样本测试反序列化/安全拒绝，验证 `DeviceAssertion { device_id: "dev-1", compact_jws: "eyJ...SECRET_JWS_TOKEN" }` 的 `format!("{assertion:?}")` 输出，并检查 `crates/contract/Cargo.toml` 无新增外部运行时依赖。
- 预期结果：① 全部新增指令、响应与 `WatchState` 均严格按 `snake_case` 判别字段与 `camelCase` 属性键无损往返且不含内部控制字段；② 缺失新字段的旧版 `v1` 样本 100% 无损反序列化为默认值（`KeyProtectionLevel::Unknown`、`trustTamperedCount == 0`、`keyDegraded == false`、`Option::None`），未知 `KeyProtectionLevel` 字符串安全映射至 `Unknown` 分支；③ `wire_samples.json` 全量回归通过；④ `DeviceAssertion` 的 `Debug` 输出精确包含 `device_id` 与 `"[REDACTED]"`，绝不出现 `"SECRET_JWS_TOKEN"` 或原始 JWS 串；⑤ `auriga-contract` 保持零新增外部运行时依赖。

### PROT-015 TypeScript 契约零漂移与 `@auriga/contract-client` 设备管理及 `paired_devices` 强类型映射校验

- 用例级别：L1/L3
- 操作步骤：在仓库根目录执行跨端契约漂移与前端类型单测：① 在未设置 `AURIGA_UPDATE_TS_BINDINGS` 的严格校验模式下执行 `cargo test -p auriga-contract ts_bindings --locked`，核对 Rust 真源生成结果与 `clients/packages/contract-client/src/generated/contract.ts`；② 在 `clients/tests/contract-types.test.ts` 中同时添加正向与负向编译期类型断言：正向覆盖 `SessionTransportPort.sendCommand` 调用 `device_list`、`device_approve`、`device_revoke` 及其返回值（`DeviceListResult`、`PairedDeviceSummary`、`DeviceRevokeResult`）、`SessionTransportPort.subscribeWatch("paired_devices", ...)` 推导 `ReadonlyArray<PairedDeviceSummary>`、以及 `KeyProtectionLevel`、`HostStatusSnapshot` 与 `HostDoctorSummary` 新字段；负向添加 `// @ts-expect-error`（如 `device_approve` 缺少 `publicKeyB64`、将 `device_revoke` 响应赋值给 `DeviceListResult`、或 `subscribeWatch("paired_devices", ...)` 赋给错误状态数组类型）；③ 在 `@auriga/contract-client` 单元测试补充 `device_list` / `device_approve` / `device_revoke` 与 `paired_devices` 编解码测试后执行 `npm run check:web`。
- 预期结果：① `ts_bindings` 漂移检测退出码为 `0`，`contract.ts` 与 Rust 契约真源逐字一致并包含 `KeyProtectionLevel`、`DeviceApproveParams`、`DeviceRevokeParams`、`DeviceListResult`、`DeviceRevokeResult`、`device_list`、`device_approve`、`device_revoke`；② `npm run check:web`（含 `tsc --build tsconfig.json --pretty false`、`tsc --noEmit -p tests/tsconfig.json`、工作区边界与安全边界测试及包单测）全绿退出码为 `0`；③ `clients/tests/contract-types.test.ts` 中的全部 `// @ts-expect-error` 均精确触发类型报错而未出现 TS2578 未使用指令错误，且生产输出 `dist/` 不含测试文件。

### PROT-016 远程网关热插拔与待审配对六类同名强类型指令往返、旧版兼容、Unknown 兜底及配对码脱敏

- 用例级别：L2/L3
- 操作步骤：在 `crates/contract` 运行 `cargo test -p auriga-contract --locked`：① 构造并执行 `serde_json` 与 `codec` 长度前缀帧往返编解码，覆盖全部 6 类新指令与**严格同名**响应：`CommandPayload::RemoteStatus` ↔ `CommandResponse::RemoteStatus`、`CommandPayload::RemoteEnable`（含全缺省 `{}` 反序列化及显式 `listenAddr`/`tlsCertPemPath`/`tlsKeyPemPath`）↔ `CommandResponse::RemoteEnable`、`CommandPayload::RemoteDisable` ↔ `CommandResponse::RemoteDisable`、`CommandPayload::RemotePairingCode`（含全缺省 `{}` 反序列化及显式 `advertiseUrl`/`ttlSeconds`）↔ `CommandResponse::RemotePairingCode`、`CommandPayload::PairingRequestsList` ↔ `CommandResponse::PairingRequestsList`、`CommandPayload::PairingRequestDecide`（`approve: true`/`false`）↔ `CommandResponse::PairingRequestDecide`（含 `approvedDevice: Some(...)` / `None`）；② 反序列化缺失 `remoteListenAddr` 与 `remoteTlsSpkiFingerprint` 字段的既有 `v1` `HostStatusSnapshot` JSON 样本、包含 `"tlsMode": "future_tls_mode"` 的 `RemoteGatewayStatusResult` 与 `"status": "future_pairing_status"` 的 `PendingPairingRequestSummary` 样本，以及同步更新后的 `crates/contract/tests/fixtures/v1/wire_samples.json` 全量样本回归；③ 校验 `RemotePairingCodeResult { pairing_code: "auriga-pair:v1:SECRET_CODE", pairing_token: "SECRET_TOKEN_1234", .. }` 的 `format!("{res:?}")` 调试输出，并核查 `PendingPairingRequestSummary` 序列化 JSON 不包含 `pollToken` / `pairingToken` 字段及 `crates/contract/Cargo.toml` 无新增外部运行时依赖。
- 预期结果：① 全部 6 类新指令与同名响应严格按 `snake_case` `action` 判别字段（`"remote_status"`、`"remote_enable"`、`"remote_disable"`、`"remote_pairing_code"`、`"pairing_requests_list"`、`"pairing_request_decide"`）与 `camelCase` 属性键无损往返一致，且线上 JSON 不含内部 `durability` / `controlEpoch` 字段；② 缺失新字段的旧版 `HostStatusSnapshot` 100% 无损解析为 `None`，未知 `RemoteTlsProvisioningModeWire` 与 `PairingRequestStatusWire` 安全解析为各自 `Unknown` 兜底分支，`wire_samples.json` 全量回归通过；③ `RemotePairingCodeResult` 的 `Debug` 输出中 `pairing_code` 与 `pairing_token` 均严格输出 `"[REDACTED]"`，绝不出现 `"SECRET_CODE"` 或 `"SECRET_TOKEN_1234"`；④ `auriga-contract` 保持零新增外部运行时依赖。

### PROT-017 TypeScript 契约逐字零漂移与 `@auriga/contract-client` 六类新指令双向类型断言校验

- 用例级别：L1/L3
- 操作步骤：在仓库根目录执行跨端契约同步与前端类型检测：① 在**不设置** `AURIGA_UPDATE_TS_BINDINGS` 环境变量的严格校验模式下运行 `cargo test -p auriga-contract ts_bindings --locked`，核对 Rust 真源渲染输出与 `clients/packages/contract-client/src/generated/contract.ts`；② 在 `clients/tests/contract-types.test.ts` 中补充覆盖全部 6 类新指令的正向与负向编译期类型断言：正向覆盖 `SessionTransportPort.sendCommand` 调用 `remote_status`、`remote_enable`、`remote_disable`、`remote_pairing_code`、`pairing_requests_list`、`pairing_request_decide` 及各自同名返回类型、`RemoteTlsProvisioningModeWire`、`PairingRequestStatusWire`、`PendingPairingRequestSummary` 与 `HostStatusSnapshot.remoteListenAddr` / `remoteTlsSpkiFingerprint`；负向至少添加 2 组 `// @ts-expect-error` 断言（例如将 `remote_pairing_code` 的返回值赋给 `RemoteGatewayStatusResult`，或向 `pairing_request_decide` 缺少必填 `approve` / 传入错误字段名）；③ 在仓库根目录执行 `npm run check:web`（含 `tsc --build tsconfig.json --pretty false`、`tsc --noEmit -p tests/tsconfig.json`、`clients/tests/workspace-boundaries.test.mjs`、`clients/tests/security-boundaries.test.mjs` 及包单测）。
- 预期结果：① `ts_bindings` 漂移检测退出码为 `0`，`clients/packages/contract-client/src/generated/contract.ts` 与 Rust 契约真源逐字一致；② `npm run check:web` 全量退出码为 `0`；③ `clients/tests/contract-types.test.ts` 中全部 `// @ts-expect-error` 负向类型断言均准确触发编译期报错（未出现 TS2578 未使用指令报错），且生产构建输出 `dist/` 不包含任何测试文件。

### PROT-018 存储指令往返编解码、旧样本与未知软水位兜底、`contract.ts` 零漂移及前端强类型双向校验

- 用例级别：L1/L2/L3
- 操作步骤：在 `crates/contract` 与前端工作区执行协议契约与类型检查：① **Rust 往返、兼容与兜底测试**：运行 `cargo test -p auriga-contract --locked`，构造并经 `serde_json` 与 `codec` 长度前缀帧编解码 `CommandPayload::StorageStats(EmptyCommandParams)` ↔ `CommandResponse::StorageStats(StorageStatsResult)`（含完整拆解字段、`diskAvailableBytes: Some/None`、`nativeHarnessDirs`（含 `displayPath: Some/None`、`truncated: true/false`）及 `softWarnings`）以及 `CommandPayload::StorageCompactCold(StorageCompactColdParams)`（分别覆盖全缺省 `{}` 与显式 `archivedMinAgeDays` / `subagentMinAgeDays`）↔ `CommandResponse::StorageCompactCold(StorageCompactColdResult)`；反序列化省略 `compactedAtMs` 与 `payloadRawBytes` 字段的旧版 `TimelineHistoryItem`（含同步回归 `crates/contract/tests/fixtures/v1/wire_samples.json` 全量线上样本）；反序列化包含 `"kind": "future_storage_warning"` 的 `StorageSoftWarning` JSON 样本；校验 `crates/control-plane` 将两指令均映射为 `CommandDurability::Ephemeral` 且 `crates/contract/Cargo.toml` 零新增外部运行时依赖；② **TypeScript 契约零漂移校验**：在**不设置** `AURIGA_UPDATE_TS_BINDINGS` 环境变量的严格校验模式下运行 `cargo test -p auriga-contract ts_bindings --locked`，对比 Rust 真源与 `clients/packages/contract-client/src/generated/contract.ts`；③ **前端正反双向强类型断言与单测**：在 `clients/tests/contract-types.test.ts` 中覆盖 `SessionTransportPort.sendCommand` 调用 `"storage_stats"` 与 `"storage_compact_cold"` 的正向入参/返回类型推导、`StorageSoftWarningKind`（含 `"unknown"`）、`NativeHarnessStorageRef`（`displayPath: string | null`）与 `TimelineHistoryItem` 可选折叠元数据，并添加至少 `2` 组带有 `// @ts-expect-error` 的负向编译期类型断言（如向 `"storage_compact_cold"` 传入非数字 `archivedMinAgeDays: "bad"`，或将 `"storage_stats"` 的响应赋给 `StorageCompactColdResult`）；随后在仓库根目录执行 `npm run check:web`。
- 预期结果：① `storage_stats` 与 `storage_compact_cold` 严格携带 `snake_case` `action` 判别字段与 `camelCase` 属性键无损往返且不含 `durability` / `controlEpoch` 内部字段；省略新字段的旧版 `TimelineHistoryItem` 与 `wire_samples.json` 全量样本零破坏解码且缺省字段回填 `None`；未知软水位枚举字符串安全解析为 `StorageSoftWarningKind::Unknown` 不崩溃；`auriga-contract` 零新增外部运行时依赖；② `ts_bindings` 漂移检测退出码为 `0`，`contract.ts` 与 Rust 契约真源逐字一致；③ `npm run check:web`（含 `tsc --build`、`tsc --noEmit -p tests/tsconfig.json`、边界测试及 `@auriga/contract-client` 单元测试）全绿通过，全部 `// @ts-expect-error` 负向类型断言均准确触发编译期报错（零 TS2578 未使用指令错误），且生产 `dist/` 不包含任何测试文件。

### PROT-019 `session_prewarm` 强类型指令往返编解码、`v1` 样本兼容与 TypeScript 契约同步

- 用例级别：L1/L2/L3
- 操作步骤：在 `crates/contract` 与 `clients/` 下执行协议编解码、样本兼容与跨端类型检查：① 运行 `cargo test -p auriga-contract --locked`，构造并经 `serde_json` 与 `codec` 长度前缀帧往返编解码 `CommandPayload::SessionPrewarm(SessionPrewarmParams { session_id })` 与 `CommandResponse::SessionPrewarm(SessionPrewarmResult { session_id, generation, already_warm })`（分别覆盖 `alreadyWarm: false` 与 `alreadyWarm: true`）；② 验证缺失 `sessionId`、错误字段类型及未知 `action` 字符串的非法 JSON 反序列化行为，同时回归解析 `crates/contract/tests/fixtures/v1/wire_samples.json` 全量 `v1` 样本（含新增 `session_prewarm` 样本及全部既有样本），并核查 `crates/contract/Cargo.toml` 无新增外部运行时依赖；③ 在未设置 `AURIGA_UPDATE_TS_BINDINGS` 的严格校验模式下运行 `cargo test -p auriga-contract ts_bindings --locked`，核对 Rust 真源输出与 `clients/packages/contract-client/src/generated/contract.ts` 一致性；④ 在 `clients/tests/contract-types.test.ts` 中覆盖 `SessionTransportPort.sendCommand(..., "session_prewarm", { sessionId })` 返回 `SessionPrewarmResult` 的正向类型推导，以及至少一组带有 `// @ts-expect-error` 的负向不匹配断言（如传入缺少 `sessionId` 或多余错误字段的载荷，以及将返回值赋值给错误类型），最后执行 `npm run check:web`（含 `tsc --build tsconfig.json --pretty false`、`tsc --noEmit -p tests/tsconfig.json`、`workspace-boundaries.test.mjs` 与 `security-boundaries.test.mjs`）。
- 预期结果：① `CommandPayload::SessionPrewarm` 与 `CommandResponse::SessionPrewarm` 精确携带 `action: "session_prewarm"` 及 `camelCase` 字段（`sessionId`、`generation`、`alreadyWarm`），不含 `durability`、`controlEpoch` 等内部字段并无损往返；② 非法结构或未知 `action` 在反序列化阶段立即报错拒绝，`wire_samples.json` 全量既有与新增 `v1` 样本 100% 零破坏兼容，且 `crates/contract/Cargo.toml` 保持零新增第三方依赖；③ `ts_bindings` 漂移检测退出码为 `0`，`contract.ts` 与 Rust 契约真源逐字一致；④ `npm run check:web` 退出码为 `0`，全部 `// @ts-expect-error` 均被 TypeScript 严格捕获而未出现 TS2578 未使用指令报错，且生产输出 `dist/` 不含任何测试文件。

### PROT-020 风控熔断枚举前向兼容、`HostDoctorSummary` 向后兼容、本地 Harness 管理指令往返及权限裁剪

- 用例级别：L2/L3
- 操作步骤：在 `crates/contract` 与 `crates/control-plane` 执行契约单元测试与授权矩阵测试（`cargo test -p auriga-contract --locked && cargo test -p auriga-control-plane --locked`）：① **枚举与指令帧往返**：构造并编解码 `ContractErrorCategory` 新增变体（`HarnessAuthRequired`、`HarnessTosRestricted`、`HarnessQuotaExhausted`、`HarnessCircuitOpen`）、前向兼容枚举（`HarnessCircuitStateWire`、`HarnessCircuitReasonWire`、`HarnessDeploymentAdvisoryWire`）、`HarnessDoctorEntry`、`HarnessRuntimeConfigItem`、扩展后的 `HostDoctorSummary`（含非空 `harnesses`），以及三条新指令与响应 `CommandPayload::HarnessConfigList` ↔ `CommandResponse::HarnessConfigList`、`CommandPayload::HarnessConfigUpdate` ↔ `CommandResponse::HarnessConfigUpdate`、`CommandPayload::HarnessCircuitReset` ↔ `CommandResponse::HarnessCircuitReset`，验证 `serde_json` 与 `codec` 长度前缀帧往返及 `crates/contract/tests/fixtures/v1/wire_samples.json` 全量回归；② **前向与向后兼容解析**：反序列化省略 `harnesses` 字段的旧版 `HostDoctorSummary` JSON 样本，以及携带未知枚举字符串（`"future_circuit_state"`、`"future_circuit_reason"`、`"future_advisory"`、`"future_harness_err"`）的 JSON 样本；③ **控制面授权裁剪与幂等归类**：在 `crates/control-plane` 核验三条新指令在 `command_durability` 归属 `CommandDurability::Ephemeral`，分别以 `LocalOwner`、`LocalAdmin`、`RemoteClient`、`RemoteNotifier` 连接调用 `harness_config_list`、`harness_config_update`、`harness_circuit_reset`；④ **依赖边界核查**：核对 `crates/contract/Cargo.toml` 零新增第三方运行时依赖，且 `auriga-control-plane` 维持零依赖 `auriga-transcript` 与 `auriga-harness-driver`。
- 预期结果：① 全部新变体、DTO 与指令严格遵循 `snake_case` `action`/枚举与 `camelCase` 字段命名无损往返且不含内部控制字段，`wire_samples.json` 回归全绿；② 省略 `harnesses` 的旧版 `HostDoctorSummary` 默认解码为空列表 `[]`，全部未知枚举字符串安全退化为各自 `Unknown` 分支而不失败；③ `LocalOwner` 与 `LocalAdmin` 正常放行三条指令并路由至 `HarnessPort`，`RemoteClient` 与 `RemoteNotifier` 越权调用一律被拦截返回 `ContractErrorCategory::Unauthorized`；④ 依赖隔离与零新第三方依赖约束严格满足。

### PROT-021 跨端 TypeScript 契约零漂移与 `@auriga/contract-client` 风控及 Harness 管理指令强类型断言校验

- 用例级别：L1/L3
- 操作步骤：在仓库根目录与 `clients/` 目录执行跨端类型契约校验：① 在不设置 `AURIGA_UPDATE_TS_BINDINGS` 环境变量的严格校验模式下执行 `cargo test -p auriga-contract ts_bindings --locked`，核对 Rust 真源生成输出与 `clients/packages/contract-client/src/generated/contract.ts`；② 在 `clients/tests/contract-types.test.ts` 添加正向与负向编译期类型断言：正向覆盖 `SessionTransportPort.sendCommand` 调用 `harness_config_list`、`harness_config_update`、`harness_circuit_reset` 及其返回值推导（`HarnessConfigListResult`、`HarnessRuntimeConfigItem`）、`HostDoctorSummary.harnesses`、`HarnessDoctorEntry`、`HarnessCircuitStateWire`、`HarnessCircuitReasonWire`、`HarnessDeploymentAdvisoryWire` 与新增 `ContractErrorCategory` 字面量；负向至少添加 2 组 `// @ts-expect-error`（如 `harness_config_update` 缺少必填 `maxConcurrentProcesses`、或将 `harness_config_list` 返回赋给 `HarnessRuntimeConfigItem`）；③ 在 `@auriga/contract-client` 单元测试补充三条新指令与扩展 `HostDoctorSummary` 编解码测试，随后执行 `npm run check:web`（含 `tsc --build tsconfig.json --pretty false`、`tsc --noEmit -p tests/tsconfig.json`、`eslint`、`clients/tests/workspace-boundaries.test.mjs`、`clients/tests/security-boundaries.test.mjs`）及 `npm --prefix clients run test:unit`。
- 预期结果：① `ts_bindings` 漂移检测退出码为 `0`，`clients/packages/contract-client/src/generated/contract.ts` 与 Rust 真源逐字一致；② `clients/tests/contract-types.test.ts` 中全部正向推导通过且全部 `// @ts-expect-error` 负向断言均准确触发 TypeScript 报错（无 TS2578 未使用指令错）；③ `npm run check:web` 与 `@auriga/contract-client` 单元测试全量退出码为 `0`，且生产构建 `dist/` 不含测试文件。

### PROT-022 推送目标绑定指令、摘要明文与扩展字段往返编解码、旧版兼容、脱敏及零新增依赖

- 用例级别：L2/L3
- 操作步骤：在 `crates/contract` 运行单元测试与线上样本回归（`cargo test -p auriga-contract --locked`）：① **正向往返与特性常量**：构造并执行 `serde_json` 与 `codec` 长度前缀帧往返编解码，覆盖 `CommandPayload::PushTargetRegister`（`action: "push_target_register"`，`notifierDeviceId`、`hpkePublicKeyB64`）↔ `CommandResponse::PushTargetRegister`（`pushTargetId`、`notifierDeviceId`、`updatedAtMs`）、`CommandPayload::PushTargetUnregister`（`action: "push_target_unregister"`，空参数 `{}`）↔ `CommandResponse::PushTargetUnregister`（覆盖 `removed: true, pushTargetId: Some(...)` 与 `removed: false, pushTargetId: None`）、`AttentionDigestPlaintext`（覆盖 `pendingApprovalIds` / `sessionIds` 非空及全空省略序列化）、携带显式 `revision: 42` 的 `AttentionDigestEnvelope`，以及携带可选绑定字段（`pushTargetConfigured`、`pushBindingNotifierId`、`boundPushTargetCount`）的 `PairedDeviceSummary`；同时核对 `FEATURE_ATTENTION_DIGEST_HPKE_V1 == "attention_digest_hpke_v1"`、`FEATURE_PUSH_TARGET_BINDING_V1 == "push_target_binding_v1"` 及 `HelloFrame.features` / `WelcomeFrame.accepted_features` 序列化键；② **旧版兼容与负向非法输入**：反序列化省略 `revision` 的旧版 `v1` `AttentionDigestEnvelope` JSON、省略新增可选绑定字段的旧版 `v1` `PairedDeviceSummary` JSON、带未知扩展字段的前向兼容帧及更新后的 `crates/contract/tests/fixtures/v1/wire_samples.json` 全量回归；对缺失 `hpkePublicKeyB64`、缺失 `notifierDeviceId`、向 `push_target_unregister` 误传未知非法结构或未知 `action`（如 `"push_target_unknown"`）的样本执行反序列化拒收测试；核查序列化后的 `AttentionDigestPlaintext` 与 `PairedDeviceSummary` JSON 对象键名不含任何提示词正文、工具名、参数、文件路径、Diff、`hpkePublicKeyB64` 或原始 `pushTargetId`；③ **调试脱敏与零新运行时依赖**：构造携带高辨识公钥样本 `"BFAKE_HPKE_PUBKEY_SECRET_DO_NOT_LEAK_9988"` 的 `PushTargetRegisterParams` 并检查 `format!("{params:?}")`；核查 `crates/contract/Cargo.toml` 中 `[dependencies]` 未新增任何异步、密码学或系统调用依赖。
- 预期结果：① 全部新增指令、响应、明文与扩展结构严格按 `snake_case` `action` 判别字段与 `camelCase` 属性键无损往返一致（`PushTargetRegisterParams` 不含 `clientDeviceId` 字段，线上载荷不含内部控制字段）；② 省略新增默认字段的旧版 `v1` 样本 `100%` 兼容解码（`AttentionDigestEnvelope.revision == 0`、`PairedDeviceSummary` 可选字段均为 `None`），`wire_samples.json` 全部样本回归通过；③ 缺失必填字段或未知 `action` 在反序列化阶段立即报错拒绝；④ `PushTargetRegisterParams` 的 `Debug` 输出仅呈现 `"[REDACTED]"`，样本串 `"BFAKE_HPKE_PUBKEY_SECRET_DO_NOT_LEAK_9988"` 出现次数严格为 `0`；⑤ `crates/contract/Cargo.toml` 保持零新增外部运行时依赖（仅保留 `serde` 与 `serde_json`）。

### PROT-023 TypeScript 契约逐字零漂移与 `@auriga/contract-client` 新增推送指令双向类型断言

- 用例级别：L1/L3
- 操作步骤：在独立 worktree 根目录执行跨端契约校验与前端类型检查：① 在**未设置** `AURIGA_UPDATE_TS_BINDINGS` 环境变量的严格校验模式下运行 `cargo test -p auriga-contract ts_bindings --locked`，核对 Rust 真源生成结果与 `clients/packages/contract-client/src/generated/contract.ts`；② 在 `clients/tests/contract-types.test.ts` 中新增正向与负向编译期类型断言：正向覆盖 `SessionTransportPort.sendCommand` 调用 `"push_target_register"`（传入 `PushTargetRegisterParams` 推导 `PushTargetRegisteredResult`）与 `"push_target_unregister"`（传入 `{}` 推导 `PushTargetUnregisteredResult`）、`AttentionDigestPlaintext`、`AttentionDigestEnvelope.revision`、`PairedDeviceSummary` 的可选 `pushTargetConfigured` / `pushBindingNotifierId` / `boundPushTargetCount` 字段及特性协商常量；负向添加至少 2 组 `// @ts-expect-error`（例如 `push_target_register` 缺少 `hpkePublicKeyB64` 或额外传入 `clientDeviceId`，以及将 `push_target_unregister` 的返回值直接赋给 `PushTargetRegisteredResult`）；③ 在 `@auriga/contract-client` 单元测试补充新指令编解码断言后运行 `npm run check:web`（含 `tsc --build tsconfig.json --pretty false`、`tsc --noEmit -p tests/tsconfig.json`、`clients/tests/workspace-boundaries.test.mjs`、`clients/tests/security-boundaries.test.mjs` 与包单测）。
- 预期结果：① `ts_bindings` 漂移检测测试退出码为 `0`，`clients/packages/contract-client/src/generated/contract.ts` 与 Rust 契约真源逐字一致并导出 `AttentionDigestPlaintext`、`PushTargetRegisterParams`、`PushTargetRegisteredResult`、`PushTargetUnregisteredResult`、`push_target_register`、`push_target_unregister` 及特性常量；② `npm run check:web` 全量退出码为 `0`；③ `clients/tests/contract-types.test.ts` 中全部 `// @ts-expect-error` 均精确触发 TypeScript 类型检查报错（未出现 TS2578 未使用指令错误），且构建产物目录 `clients/packages/contract-client/dist/` 不包含任何测试文件。
