# Design: 标准 ACP `url` 模式网页授权安全确认卡与未知反向请求只读诊断提示（#420 / D10b）

## Context

背景与目标见 [proposal.md](proposal.md)。既有结构化提问机制已覆盖标准 ACP `mode: "form"` 与 Codex 原生 `item/tool/requestUserInput` 表单提问，此前对 `mode: "url"` 一律拒收且不在 `initialize` 声明 `url` 能力；此外，驱动层遇到未识别的反向 JSON-RPC `ServerRequest` 时虽然稳定回写 `-32601`，但控制面与桌面前端缺少可见的只读提示渠道。

## Goals / Non-Goals

**Goals:**
- 以严格最小权限与最小暴露面安全支持标准 ACP `elicitation/create { mode: "url" }`：完整 URL 仅留在宿主进程内存中，仅向前端同步脱敏来源信息（`originDisplay`、`hostname`、`isLoopback`、`browserOpened`），且仅允许 `LocalOwner` 触发本机系统浏览器打开及最终确认；
- 对所有危险协议、非 loopback明文 `http://`、`@` 用户信息凭据、控制字符、空白或非 ASCII 主机名的 `url` 请求 fail-close 拒收并写入只读 `BlockedExternalUrlAuth` 诊断提示；
- 为标准 ACP、Codex 单会话与 Codex `Mux` 共享守护的未知反向 `ServerRequest` 增加无阻塞、脱敏 `UnsupportedReverseRequest` 只读 `DiagnosticNotice` 卡片，并在 `transcript.db` 基线 v6 原有 `payload_json` 中实现跨重启无损回读；
- 严格遵守工作区单向依赖（`auriga-platform` / `auriga-contract` 零 `tokio`/`tracing`，`auriga-harness-driver` 零 `auriga-contract`）。

**Non-Goals:**
- 不修改 Tauri `capabilities/main.json` 权限白名单或引入 WebView Shell 打开插件；
- 不改变 `transcript.db` Schema 版本号；
- 不将只读 `DiagnosticNotice` 计入 `AttentionTracker` 阻塞待决提示。

## Decisions

### D1. URL 白名单校验收口于 `auriga-platform` 且复用共享解析规则
- **选择**：在 `crates/platform/src/browser.rs` 实现纯同步 `validate_external_auth_url` 与 `open_external_url`（Windows 使用 `ShellExecuteW` + `SW_SHOWNORMAL` 打开受限 URL 进程或系统处理，macOS `open`，Linux `xdg-open`，不经过 Shell 字符串拼接）；只允许 `https://` 与 loopback HTTP（`localhost`、`127.0.0.1`、`[::1]`），严格拦截 `@` userinfo、控制字符、空白、非 ASCII 域及其他全部 scheme（如 `file://`、`javascript:`、`data:`、`ms-*:` 等）。
- **取舍**：`auriga-harness-driver` 通过依赖 `auriga-platform` 的同一校验函数来抽取脱敏字段，避免在驱动层与平台层维护两份安全解析逻辑；打开系统浏览器前平台适配器再次校验，形成纵深防御。

### D2. 完整 URL 仅驻留宿主 `PendingElicitation` 内存槽位，协议契约只暴露 `ElicitationUrlAuthWire`
- **选择**：`PendingElicitation` 额外保存 `raw_auth_url: Option<String>` 与 `url_auth_wire: Option<ElicitationUrlAuthWire>`；所有出站 `TimelineDelta`、`TimelineHistoryItem`、`CursorStream`、`replay_ring`、`transcript.db`、`control.db` 均只接触仅含安全来源与打开状态标记的 `ElicitationUrlAuthWire`，`logging.rs` 额外补充 `http://`/`https://` 查询串与 `#fragment` 脱敏。
- **取舍**：宿主机重启后旧进程内存销毁，若历史挂起卡片已于停机/崩溃阶段自动 `Cancelled`，前端无需保留打开浏览器能力，历史页只回显已取消/已完成终态元数据，零泄露且无陈旧授权状态问题。

### D3. 新增 `CommandAuthRequirement::LocalOwnerOnly` 保护 `elicitation_open_url` 与 `mode: "url"` 裁决
- **选择**：扩展 `domain/ops.rs` 增加 `LocalOwnerOnly` 授权等级（判定 `grant.owner_token().is_some()`）；对 `elicitation_open_url` 及针对 `PendingElicitation` (`ElicitationMode::Url`) 的 `elicitation_respond`，任何 `RemoteClient`、`LocalAdmin`、`RemoteNotifier` 一律返回 `Unauthorized` 且不消费待决槽位。
- **依据**：系统浏览器必须且只能在托管该会话的宿主机本机桌面唤醒；允许远程端唤醒宿主本机浏览器或盲目确认本地未发生的浏览器 OAuth 会制造严重越权与社工风险。

### D4. 只读 `DiagnosticNotice` 与未知反向请求 `-32601` 解耦传递、零阻塞会话
- **选择**：ACP 与 Codex 驱动在回复 `-32601 Method not found` 或拦截非法 `url` 请求后，经纯回调观察器仅传回清洗控制字符后的 `method` / 分类原因摘要，丢弃全部未知请求 JSON 参数与危险 URL 原文，不进入 `pending_permissions` 或 `AttentionTracker`，在 `SessionActor` 广播 `TimelineItemKind::DiagnosticNotice`（`DeltaMergeMode::Replace`，唯一键 `t<turn>:diag:<seq>` / `sub:<sub>:t<turn>:diag:<seq>`）并沿 `payload_json` 无迁移落库。

## Risks / Trade-offs

- `[标准 ACP 驱动线程先送出 -32601 与 turn/end，观察事件通道竞态]` → 同一连接下 `observer` 与回合泵共享有界 FIFO `events_tx`，`SessionActor` 串行定序保证同回合产生的通知按到达顺序先于后续 `TurnFinished` 投射。
- `[Codex Mux 多槽位共享同守护连接时未知反向请求串台]` → `codex_app_server/mux.rs` 与 `codex_app_server_backend.rs` 按 `threadId` 查找所属槽位与已发布子线程路由，未归属或未知路由静默丢弃，严禁跨槽投递。
- `[Windows 下共享 CARGO_TARGET_DIR 与用户运行中 auri.exe 冲突]` → 文档与脚本指引明确使用独立工作树编译目录（如 `.target-wt`）配合 `CARGO_BUILD_JOBS=2`，零影响用户后台实例。

## 出站启动参数与线缆 JSON 对照表

| 交互阶段 | 出站启动参数 / 线缆 JSON 载荷 | Observed / Override 隔离与零隐式覆写核验 |
|---|---|---|
| 标准 ACP 冷探测（`AcpBackend::refresh_capabilities` / `probe_single_acp_handshake`） | 仅最小入口参数，中性空目录 `cwd`；`initialize` 仅声明已有基础能力，**不声明 `capabilities.elicitation.url`** | 冷探测零 `session/new`、零 `session/prompt`、不打开浏览器或声明交互式 `url` 授权能力 |
| 标准 ACP 会话建连（`start_session` / `resume_session`） | 仅配置会话 `elicitation_router` 时于 `initialize` 声明 `capabilities: { "elicitation": { "form": {}, "url": {} } }` | 仅宣告能力，不注入任何额外 CLI 参数、不主动覆写模型/权限模式 |
| 常规回合（含 `url` 模式与未知反向请求） | 合法 `url` 经本机确认/取消分别回写 `{"action":"accept"}` / `{"action":"cancel"}`；非法 `url` 立即回写 `{"action":"cancel"}`；未知反向请求回写 `{"jsonrpc":"2.0","id":...,"error":{"code":-32601,"message":"Method not found"}}` | **零重发模型/权限覆写**；线缆与数据库/日志严禁回显完整授权 URL 或未知请求原始参数载荷 |
