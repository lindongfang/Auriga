# Design: M5-2 桌面 RemoteNotifier 审批治理、公开协议 JSON Schema 与本地模拟协议探针宿主

## Context

`Auriga` 已在 `main` 完成 Milestone 5 Slice 1（`m5-remote-notifier-and-hpke`，PR #280），落地了 `push_target_register`/`push_target_unregister`、`control.db` v5 `push_targets` 签名账本、`RemoteNotifier` 作用域过滤与 RFC 9180 HPKE `256B` 加密 `AttentionDigest`，且前序 `#268`、`#269`、`#273`、`#274` 均已合入。本设计（M5-2，`m5-notifier-ui-and-schema-probe`）聚焦 Milestone 5 最后三项产品化交付与 R1 留存加固：公开协议 JSON Schema 导出、零凭据本地模拟协议探针宿主 `auri probe`、桌面 `HostOpsPanel` 面向 `RemoteNotifier` 与推送绑定的可视化治理，以及三方跨端联合总验收（动机与 `SC1`~`SC6` 见 [proposal.md](proposal.md)）。

## Goals / Non-Goals

**Goals:**
- 以 `auriga-contract` 为唯一真源生成完整版本化 JSON Schema（`schemas/protocol/v1/auriga-protocol.v1.schema.json`）及多语言接入指引，建立 `cargo test` 逐字防漂移与样本一致性校验，确保 `auriga-contract` 运行时零新增第三方依赖。
- 在 `crates/host` 交付进程内确定性模拟后端 `ProbeHarnessPort` 及安全隔离的 `auri probe` CLI 启动命令，复用真实 `HeadlessHost`、`ControlPlaneApp`、`TrustGate`、`SqliteControlStore`、`TranscriptStore` 与 `RemoteGateway`，无需任何 AI API Key 或外部 CLI 二进制即可供外部移动端/推送中继仓一键联调。
- 在 `@auriga/desktop-workbench` `HostOpsPanel` 补齐 `RemoteNotifier` 2A 指纹核对审批警告、基于 `PairedDeviceSummary` 已有脱敏字段的推送绑定状态展示、角色统计与按角色分级提示级联影响的二次确认撤销。
- 顺手关闭 M5-1 R1 审阅记入的两项 Minor 加固项（`session_hub.rs` 排队派发失败同步关注状态、`PushTargetRecord` 自定义脱敏 `Debug`），并在真实 `auri probe` 节点完成桌面+移动端+推送中继三方同连联合总验收。

**Non-Goals:**
- **不新增或修改线上 Wire 字段与协议版本号**：`PROTOCOL_VERSION` 保持 `1`，`CommandPayload` / `ServerFrame` / `PairedDeviceSummary` 线上 JSON 格式零变动（`#[cfg_attr(test, derive(schemars::JsonSchema))]` 仅作编译/测试期元数据导出）。
- **不向 `auri` CLI 暴露任何会话交互命令**：严格坚守 `ADR-0004`，`auri probe` 仅为带隔离环境和内置模拟驱动的守护启动命令，所有会话/输入/审批操作必须通过控制通道协议连接完成。
- **不构建独立假 Socket 协议服务器或浏览器端私钥持有**：`auri probe` 复用真实 `HeadlessHost` + `RemoteGateway`；桌面界面严禁渲染原始 HPKE 公钥或完整 `pt_<32hex>` 随机路由 ID。

## Decisions

### 1. 公开协议 JSON Schema 单一真源导出方案（`schemars` 仅测试期挂载）

- **方案选型与备选对比**：
  - *备选方案 1*：基于现有 `ts-rs` 输出由 Node.js 脚本正则转为 JSON Schema —— 易因 TS 联合类型与 Rust `serde` 属性（如 `CommandPayload` 的 `#[serde(tag = "action", content = "payload")]`、`CommandResponse` 的 `#[serde(tag = "action", content = "data")]`、`#[serde(other)]`、`#[serde(default)]`）细微差异产生语义失真。
  - *选定方案 2*：在根目录 `Cargo.toml` 声明 `schemars = { version = "1.2.3", default-features = false, features = ["derive", "std"] }`，并仅将其挂载至 `crates/contract/Cargo.toml` 的 `[dev-dependencies]`。全部公开协议类型通过 `#[cfg_attr(test, derive(schemars::JsonSchema))]` 自动推导，并对两类自定义序列化语义显式覆写 Schema：
    1. **`TimelineGeneration` 手写字符串令牌**：为其实现 `#[cfg(test)] impl schemars::JsonSchema`（生成 `type: "string"` 且附 `pattern: "^tg1_[0-9a-f]{16}_[0-9a-f]{16}$"`，避免自动派生为 `{ host_boot_id, counter }` 对象而背离线上真实格式）；
    2. **`#[serde(other)]` 开放前向兼容枚举（共 21 个）**：通过共享测试期自定义 `JsonSchema` 宏/辅助实现输出 `anyOf: [{ enum: [<已知变体...>] }, { type: "string" }]`，既向 SDK 清晰暴露所有已知枚举字面量，又接纳 `v1/wire_samples.json` 中 11 处 `future_*` 前向兼容未知字符串（同时注明安全敏感枚举遇到未知字符串在业务层按 `ADR-0007` 失败关闭）。
- **许可证与多版本合规边界**：
  - `schemars` 1.2.3 为 `MIT` 许可证，符合 `docs/dependencies.md` 准入策略；其 proc-macro `schemars_derive` 若引入与既有 `ts-rs-macros` 同系列的 `syn@2`，仓库 `deny.toml` 已有 `syn@2.0.119` 豁免条目；如实测 `cargo deny --locked` 发现 `schemars_derive` 专属的构建期多版本条目（且确认零进入六大目标生产依赖），须同步评估最小精确说明或调整特征并在 `docs/dependencies.md` 登记，严禁引入 GPL/MPL 运行时污染。
- **冻结导出结构契约（`schemas/protocol/v1/`）**：
  - 生成单一体积可控、自包含的根文档 `schemas/protocol/v1/auriga-protocol.v1.schema.json`：采用统一根联合包装结构（在测试模块内定义仅用于 Schema 根发布的 `#[derive(schemars::JsonSchema)] struct AurigaProtocolV1Root` 或直接组合 `schema_for!(...)` `$defs`），确保外部代码生成器（Swift/Kotlin/Go/TS/Python）可通过 `$defs` 直接索引全部公开类型：
    - 顶层入口与帧：`ClientFrame`、`ServerFrame`、`HelloFrame`、`WelcomeFrame`、`GoodbyeFrame`；
    - 三原语核心：`CommandPayload`（全部 34 类强类型 `action` 指令）、`CommandResponse`、`CommandOutcome`、`WatchTopic`、`WatchState`、`StreamResumeCursor`、`CursorStreamFrame_for_TimelineDelta`、`TimelineDelta`、`StreamLaggedNotice`；
    - 远程推送与信任：`AttentionDigestEnvelope`、`AttentionDigestPlaintext`、`PushTargetRegisterParams`、`PushTargetRegisteredResult`、`PushTargetUnregisteredResult`、`PairedDeviceSummary`、`PendingPairingRequestSummary`；
    - 标准错误与枚举：`ContractErrorCategory`、`AccessScope`、`ClientKind`、`RemotePeerRole`、`DisconnectReason` 等。
  - 在 `crates/contract/tests/`（或 `crates/contract/src/lib.rs` `#[cfg(test)] mod json_schema`）提供与 `ts_bindings` 对等的双模式门禁：
    - 默认 `cargo test -p auriga-contract --locked`：实时生成并与 `schemas/protocol/v1/auriga-protocol.v1.schema.json`（规范 `\n` 行尾 + 2 空格美化缩进）逐字比对，漂移立即失败；同时在测试中构建结构化 Schema 校验器，逐条核验 `v1/wire_samples.json` 全部样本（含未知字段、`TimelineGeneration` 字符串与 `future_*` 变体）均满足导出 Schema 约束，并验证缺失必填键或非法 `action` 样本被拒收；
    - 环境变量 `AURIGA_UPDATE_JSON_SCHEMA=1 cargo test -p auriga-contract --locked`：覆盖刷新 Schema 资产。
  - 配套输出 `schemas/protocol/v1/README.md`（使用示例、特征协商常量 `attention_digest_hpke_v1` / `push_target_binding_v1` 说明，以及 `AttentionDigestPlaintext` 256B 定长填充解码与 RFC 9180 HPKE AAD 字节级拼装规范）。

### 2. 本地模拟协议探针宿主 `auri probe` 与 `ProbeHarnessPort` 设计

- **复用真实控制面而非伪造 Socket 服务器**：
  - 若在 CLI 另写一套 WebSocket 假服务器，极易与真实 `TrustGate`、`SessionActor` 定序、`StreamLagged` 计数及 `ControlPlaneApp` 发生行为漂移。因此选择在 `crates/host/src/probe_harness.rs` 实现进程内零外部子进程依赖的 `ProbeHarnessPort: HarnessPort`，通过 `HeadlessHostConfig.probe_harness: Option<Arc<dyn HarnessPort>>`（仅在 `runtime.rs` 装配层消费）注入真实 `HeadlessHost`。因 `HarnessPort` 未要求 `fmt::Debug`，同步为 `HeadlessHostConfig` 手动实现脱敏 `fmt::Debug`（将 `probe_harness` 显示为 `Some(<probe_harness>)`/`None`）。
  - *对其他组件零入侵*：仅当 `probe_harness.is_some()` 时，`ControlPlaneApp` 注册该注入的 `HarnessPort`；常规 `HeadlessHost::start`（`probe_harness: None`）行为保持 100% 不变。`auri probe` 与普通 `auri daemon start` 共享相同的 `SqliteControlStore`、`TrustGate`、`RemoteGateway` 与五步确定性停机路径。
- **隔离边界与 CLI 参数契约**：
  - `auri probe` 命令行选项：
    - `--listen <ADDR:PORT>`：默认 `127.0.0.1:0`（OS 分配高端口）；解析目标 IP 若 `!ip.is_loopback()` 且未传入 `--allow-non-loopback`，启动前立即以非零退出码拒绝并返回可读错误。
    - `--allow-non-loopback`：显式确认允许监听非回环地址（如局域网真机移动端联调）。
    - `--data-dir <PATH>` / `--log-dir <PATH>` / `--workspace-dir <PATH>`：均可选；未指定时在系统临时目录下创建唯一隔离目录 `auriga-probe-<pid>-<ts>`，关闭时自动 `remove_dir_all` 清除（显式传参时保留用户指定目录以便复盘，但仍自动隔离创建子目录结构）。
    - `--ttl <SECONDS>`：初始短期 2A 配对码有效期（默认 300s，按控制面规则合法范围 `30..=600`）。
    - `--json` / 默认行为：探针启动并开启 Direct TLS 1.3 远程网关、签发 1 个初始短期配对码后，立即向 `stdout` 刷新输出单行确定性就绪 JSON（随后进入等待停机信号循环）：
      ```json
      {
        "mode": "probe",
        "nodeId": "<node_id>",
        "identityFingerprint": "<node_fingerprint>",
        "remoteListenAddr": "127.0.0.1:<port>",
        "tlsSpkiFingerprint": "<spki_hex_64>",
        "pairingCode": "auriga-pair:v1:...",
        "pairingExpiresAtMs": 1796400000000,
        "localOwnerEndpoint": "<ipc_endpoint>",
        "dataDir": "<isolated_data_dir>",
        "workspaceDir": "<isolated_workspace_dir>",
        "scenarios": ["standard", "subagent_approval", "fail", "lag", "external_sessions"]
      }
      ```
    - 安全保护与停机句柄/临时目录回收：强制 `keyvault_prefer_hardware = false`、`allow_linux_keyfile_fallback = true`、`keyvault_isolated_namespace = Some("auriga-probe-<unique>")`、`bind_local_ipc = true` 并注入空快照 `LoginEnvProvider`（严格禁用 Unix 登录 Shell 外部采样，保持零子进程派生）。为彻底解决 Windows 下全局 `'static` `RotatingLogWriter` 永久持有 `auriga.log` 句柄导致 `remove_dir_all` 失败的问题，在 `crates/host/src/logging.rs` 为 `RotatingLogWriter` 新增显式 `close_and_disable(&self)`（置关闭标记、`flush()` 并 `current_file.take()` 释放操作系统文件句柄，此后仅写 `stderr` 或静默忽略而绝不重开日志文件）；`auri probe` 监听本机 `host_shutdown`/`auri stop` 指令以及停机信号（Unix 监听 `SIGINT`/`SIGTERM`，Windows 监听 `tokio::signal::ctrl_c()`），在完成 `HeadlessHost::shutdown()` Step 5（释放目录锁、双轨 SQLite 与端口）后先调用 `close_and_disable()` 关闭日志句柄，再由 `ProbeTempDirGuard` 删除自建临时目录（删除失败显式记录错误而不以 `let _ =` 静默吞错）。跨平台测试分工：Windows 集成测试验证 `host_shutdown` + `auri stop` 优雅退出与零目录残留（不以 `TerminateProcess` 假冒信号停机），Unix CI 同步验证 `SIGTERM` 与 `host_shutdown` 优雅清理。
- **确定性协议剧本定义（`ProbeHarnessPort`）**：
  - 默认外部原生会话数据：预置 3 条确定性外部原生会话（如 `probe-ext-01`、`probe-ext-02`、`probe-ext-03`），`list_external_sessions` 支持 `pageSize = 2` 的分页游标推进，`preview_external_session` 返回含 `User` / `Assistant` / `ToolCall` 条目的确定性预览，`resume_session` 顺利登记切入；不识别或含未支持前缀的 harness（如 `"unsupported-harness"`）返回 `CapabilityUnsupported` 供降级测试。
  - 提示词脚本触发规则（按前缀匹配且对常规输入确定性流式响应）：
    1. **常规文本**：发送 3 条有序 `StreamDelta` 增量（含 1 个只读工具调用块 + 文本块 + 只读摘要）后收尾 `TurnFinished`。
    2. **`[PROBE_SUBAGENT_APPROVAL]`**：先发主步骤增量 → `SubagentDelegated`（`probe-sub-1`）→ 子会话挂起触发 `PermissionRequested`（包含 3 个真实形态 `PermissionOptionWire`：`allow_once` / `allow_always` / `reject_once`，保留双轨词法与 `subagentSessionId`）；收到 `ApprovalDecide` 裁决后发射子代理完结步骤、`SubagentTurnFinished` 与主回合 `TurnFinished`（若裁决为取消或拒批则按规范发出对应终态结果）。
    3. **`[PROBE_FAIL]`**：发射 1 条进度文本后立即发出 `HarnessStreamEvent::Failed { category: ContractErrorCategory::InternalUnavailable, message: "probe simulated deterministic failure" }`（驱动 `AttentionTracker::transition_session_failed` 下发 `alert`）。
    4. **`[PROBE_LAG]`**：短周期内连续发射 **`560` 条携带独立 `item_key`（如 `"probe-lag-001"`..`"probe-lag-560"`）的有序 `StreamDelta` 增量**并收尾 `TurnFinished`——故意超过 `session_hub.rs` 每个活跃会话 `DEFAULT_REPLAY_RING_CAPACITY = 512` 帧的回放环容量上限；当 `RemoteClient` 记录初始 `(generation, early_event_seq)` 后短暂退订（或等待该 `560` 条全部入环滚出最早帧），再携带过期 `early_event_seq` 重新发送 `Subscribe(CursorStream)` 时，确定性命中 `session_hub.rs:891` 过期水位判定，由服务端下发真实 `ServerFrame::StreamLagged` 与 `SubscriptionClosed(Lagged)`，进而验证客户端通过 `session_history_page` 倒序分页拉全缺失事件并按 `persistedWatermarkSeq` 重续订阅。

### 3. 桌面工作台 `RemoteNotifier` 审批与推送管理 UI 方案

- **零新线上字段，充分复用 M5-1 既有脱敏字段**：
  - `PendingPairingRequestSummary` 已携带 `role: RemotePeerRole`（`"client" | "notifier" | "unknown"`）、`publicKeyFingerprint`、`createdAtMs`、`expiresAtMs`；
  - `PairedDeviceSummary` 已携带 `role`、`revoked`、`authGeneration`、`pushTargetConfigured?: boolean | null`、`pushBindingNotifierId?: string | null`、`boundPushTargetCount?: number | null`。
- **纯逻辑辅助与 UI 结构扩展（`pairing-helpers.ts` + `HostOpsPanel.tsx`）**：
  - 在 `pairing-helpers.ts` 新增纯函数（供组件和 Vitest 单测复用）：
    - `summarizePairedDevicesRoles(devices)`: 返回 `{ total, clientCount, notifierCount, activeNotifierCount }`。
    - `formatPairingRoleLabel(role)`: 返回 `"推送中继 (notifier)"` / `"远程客户端 (client)"` / `"未知角色 (unknown)"`。
    - `describePairingApproveConfirm(req)`: 若 `req.role === "notifier"`，返回突出“仅授予 `RemoteNotifier` 只读加密摘要订阅权（无会话读写、命令及 `/blobs` 权限），请核对中继 64 位分段公钥指纹”的二次确认描述；否则展示常规远程客户端审批说明。
    - `formatDevicePushBindingBadge(dev)`: 
      - 当 `dev.role === "notifier"`：返回 `{ configured: (dev.boundPushTargetCount ?? 0) > 0, text: "已受管推送目标：" + (dev.boundPushTargetCount ?? 0) + " 台" }`；
      - 当 `dev.role === "client"`：若 `dev.pushTargetConfigured === true`，返回 `{ configured: true, text: dev.pushBindingNotifierId ? "推送已绑定中继：" + dev.pushBindingNotifierId : "推送已绑定中继" }`；否则返回 `{ configured: false, text: "未绑定推送目标" }`；
      - 任何分支均**绝不接受或拼接**原始 HPKE 公钥或 `pt_*`。
    - `describeDeviceRevokeConfirm(dev)`: 
      - `dev.role === "notifier"`：明确警示“撤销后将立即踢断该中继活跃 WSS 连接（`DeviceRevoked`），并同一事务级联清除全部绑定至此中继的客户端推送目标”。
      - `dev.role === "client"`：明确警示“撤销后将立刻断开设备连接，并同事务清除其登记的 HPKE 推送公钥与目标绑定”。
  - 在 `HostOpsPanel.tsx` 同步渲染：
    - `remote-pending-requests-section`：对 `req.role === "notifier"` 项展示角色徽标 `[data-testid="pending-role-badge-${req.requestId}"]` 与“受限只读中继 · 仅收加密摘要”作用域说明行；`pairing-approve-confirm-dialog` 改用 `describePairingApproveConfirm(...)`。
    - `remote-paired-devices-section`：汇总栏展示角色分布（含 `notifier` 计数 `data-testid="remote-devices-role-counts"`）；每台设备行新增推送绑定脱敏徽标 `data-testid="device-push-binding-badge-${dev.deviceId}"`；`device-revoke-confirm-dialog` 改用 `describeDeviceRevokeConfirm(...)`。
    - 为 `WKBN-017` 在 `HostOpsPanel` 补充 Vitest 纯函数测试与 Playwright `chromium` + `webkit` 双内核交互与溢出断言。

### 4. M5-1 R1 审阅留存 Minor 加固收敛与 `ADR-0025`

- **`crates/control-plane/src/domain/session_hub.rs`（排队出队失败状态同步）**：
  - 在 `handle_harness_turn_finished` 弹出 `self.queued_prompts.pop_front()` 并调用 `dispatch_prompt_now(...)` 返回 `Err(cat)` 时，同步清空剩余 `self.queued_prompts.clear()`（与 `HarnessStreamEvent::Failed` 分支保持一致，避免 `queuedInputs > 0` 滞留并阻塞 `is_idle_for_reclaim()`）、调用 `self.attention.transition_session_failed(&self.session_id);` 与 `self.sync_live_state_and_bump_watch();`，确保排队派发失败同样通过 `AttentionDigest` 发出 `alert` 且状态机一致收敛。
- **`crates/control-plane/src/ports/control_store.rs`（`PushTargetRecord` 自定义脱敏 `Debug`）**：
  - 移除 `#[derive(Debug)]`，手动实现 `fmt::Debug`，仅输出 `client_device_id`、`notifier_device_id`、`auth_generation`、`updated_at_ms`，而对 `push_target_id`、`hpke_public_key_b64`、`record_signature` 统一输出 `"[REDACTED]"`，保持与 `PairedDeviceRecord` 及 `PushTargetRegisterParams` 一致的密钥防误打边界。
- **架构决策记录（`ADR-0025`）与收官文档同步**：
  - `docs/architecture/decisions.md` 顺延登记 `ADR-0025`（记录 Milestone 5 收官策略：以 `auriga-contract` `[dev-dependencies]` `schemars` 冻结单真源 JSON Schema、`auri probe` 进程内注入真实 `HeadlessHost` 避免假协议漂移、以及桌面 WorkBench 基于脱敏摘要闭环 `RemoteNotifier` 治理）。
  - 同步刷新 `docs/dependencies.md`（准入 `schemars` dev-only）、`docs/architecture/protocol.md`（Schema 路径与 `auri probe` 联调入口）、`docs/roadmap.md`（Milestone 5 M5-1 + M5-2 全量完成收官）与 `README.md`。

## Risks / Trade-offs

- **[风险] `schemars` 1.2.3 传递依赖触发 `deny.toml` `multiple-versions = "deny"`** → **缓解措施**：优先启用 `default-features = false, features = ["derive", "std"]` 最小特征集；若 `schemars_derive` 因 `syn@2` 以外的工具库触发开发期多版本告警，在确认零引入生产依赖图的前提下精确审计并记录于 `docs/dependencies.md`，严禁扩大生产依赖或放宽许可证白名单。
- **[风险] `crates/contract` 既有 `#[serde(other)]` 与自定义枚举属性导致 `schemars` 生成多余或失效约束** → **缓解措施**：在逐字漂移测试中直接解析导出的 `auriga-protocol.v1.schema.json` 并用 `serde_json` / JSON Schema 结构检查（枚举变体名、必填键、`camelCase` / `snake_case` 与 `v1/wire_samples.json` 字段对齐），对不兼容默认推导的类型使用 `#[cfg_attr(test, schemars(...))]` 精确修正。
- **[风险] `auri probe` 在进程退出或测试异常中止时遗留临时目录或 `host.lock`** → **缓解措施**：在 `crates/host/src/logging.rs` 增加 `RotatingLogWriter::close_and_disable()` 释放 Windows 文件句柄后，统一经 Ctrl+C/SIGTERM、`auri stop` 与 `host_shutdown` 五步停机释放锁与端口，再由 `ProbeTempDirGuard` 删除自建临时目录并在 `DAEM-028` 实测断言零残留。
- **[风险] `HostOpsPanel.tsx` 新增徽标与角色长文本在 `390×600` 窄视口下发生水平溢出** → **缓解措施**：沿用现有 `.ext-path-text`（`overflow-wrap: anywhere`）与 `.ops-inline-row` 折行样式，并在 `WKBN-017` 双内核 Playwright 用例于 `390×600` 窄视口直接断言 `scrollWidth <= clientWidth` 与 `scrollHeight <= clientHeight`。
