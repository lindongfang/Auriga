# Proposal: 标准 ACP `url` 模式网页授权安全确认卡与未知反向请求只读诊断提示（#420 / D10b）

## Why

围绕 [Harness 管控原则](../../../../docs/architecture/backend/harness.md) 与 [客户端协议](../../../../docs/architecture/protocol.md)，外部标准 ACP 驱动会通过 `elicitation/create { mode: "url" }` 引导用户完成 OAuth 等网页登录授权，同时标准 ACP 与 Codex App Server 在协议演进过程中可能向宿主发起尚未支持的新版反向 JSON-RPC `ServerRequest`。当前宿主仅支持 `mode: "form"` 且对未知反向请求静默回复 `-32601`，用户在前端既无法处理合规网页授权也无法获知未知反向请求已被安全拒收。本变更在守住「完整敏感 URL 绝不落库/不进日志/不入 WebView JS、仅限本机拥有者打开浏览器与裁决、`transcript.db` 零 Schema 迁移、未知反向请求持续 `-32601` 不阻塞会话」前提下，补齐端到端闭环。

## Success Criteria

- **SC1（标准 ACP `url` 模式白名单与仅会话协商）**：仅当挂载会话级交互路由时于标准 ACP `initialize` 声明 `{"elicitation":{"form":{},"url":{}}}`（冷探测保持不声明 `url`）；对 `elicitation/create { mode: "url" }` 实施严格协议与主机白名单校验（仅放行 `https://` 与 loopback `http://localhost` / `http://127.0.0.1` / `http://[::1]`），拒绝危险 scheme、`@` userinfo、控制字符/空白、非 loopback `http://` 及非 ASCII 主机名并立即回复 `{"action":"cancel"}` 兼发射 `BlockedExternalUrlAuth` 观察通知。
- **SC2（完整 URL 内存驻留与 `LocalOwnerOnly` 安全隔离）**：已校验通过的完整授权 URL 仅驻留在宿主内存 `PendingElicitation` 槽位（零写入日志、`control.db`、`transcript.db`、`replay_ring`、远程订阅流、历史分页或 WebView JS），线缆仅透传脱敏 `ElicitationUrlAuthWire`；新增闭合第 46 号指令 `elicitation_open_url` 与 `mode: "url"` 下的 `elicitation_respond` 强制校验 `CommandAuthRequirement::LocalOwnerOnly`，非本机拥有者（`RemoteClient`、`LocalAdmin`、`RemoteNotifier`）返回 `Unauthorized` 且不消费待决提问；前端远程视图仅显示本机只读引导、零交互按钮。
- **SC3（双轨未知反向请求只读诊断提示卡）**：标准 ACP 与 Codex App Server（单会话与 `Mux` 并发多槽位）对未知反向请求持续直接回复 `-32601` 且零阻塞当前及兄弟槽位回合，同时清洗方法名控制字符并丢弃原始载荷后触发只读 `DiagnosticNotice`（`UnsupportedReverseRequest` / `BlockedExternalUrlAuth`）；`SessionActor` 串行定序写入事件流且不计入 `AttentionTracker`、`transcript.db` 保持基线 v6 零迁移；桌面 `DiagnosticNoticeCard` 纯声明式只读渲染且零 `innerHTML`。
- **SC4（全仓验证与文档收敛）**：同步更新 [protocol.md](../../../../docs/architecture/protocol.md)，保持 `contract.ts` 与 `auriga-protocol.v1.schema.json` 逐字零漂移；`npm run check:spec`、`npm run check:web`、`$env:CARGO_BUILD_JOBS="2"; npm run check:rust` 全绿通过。
- **Non-Goals**：不在 WebView 内嵌外部 OAuth 页面或截留授权回调；不放宽 Tauri `capabilities/main.json` 权限白名单；不改变 `transcript.db` 基线 v6 表结构；不针对未知反向请求向底层驱动发明专有降级流程。

## What Changes

- **平台与安全打开（`crates/platform`）**：新增 `browser.rs`（`validate_external_auth_url`、`open_external_url`），启用 Windows `Win32_UI_Shell` / `Win32_UI_WindowsAndMessaging` 受控系统浏览器启动并实施三平台一致 URL 校验与敏感摘要提取。
- **契约与跨端生成（`crates/contract` & `schemas/` & `clients/packages/contract-client`）**：扩展 `ElicitationMode`（`Form` / `Url` / `Unknown`）、脱敏 `ElicitationUrlAuthWire`、`ElicitationDecisionInput::UrlAuthCompleted`、`elicitation_open_url`（第 46 闭合指令变体）、`DiagnosticNoticeKind` / `DiagnosticNoticePayload` / `TimelineItemKind::DiagnosticNotice`；同步生成 `contract.ts` 与 `auriga-protocol.v1.schema.json`。
- **存储、驱动与控制面（`crates/transcript`、`crates/harness-driver`、`crates/control-plane`、`crates/host`）**：`transcript` 无 Schema 迁移透传 `diagnostic_notice` 与 `url_auth`；ACP 驱动支持 `url` 模式校验与未知反向请求观察、Codex 单会话与 `Mux` 接入 `unknown_reverse_request_observer`；控制面落地 `ExternalBrowserPort`、`LocalOwnerOnly` RBAC、宿主内存 URL 保管与 `DiagnosticNotice` 投射；宿主补齐 `logging.rs` URL query/fragment 脱敏与 `PlatformExternalBrowserAdapter`。
- **桌面前端（`clients/`）**：新增只读 `DiagnosticNoticeCard.tsx`，扩展 `ElicitationCard.tsx` 与状态存储按 `local_owner` vs 远程只读条件渲染 URL 授权卡片，补齐 Vitest 单元测试与 Mock 契约覆盖。

## Capabilities

### New Capabilities
无

### Modified Capabilities
- `acp-driver`: 标准 ACP `initialize` 按会话声明 `url` 模式、严格 URL 白名单校验失败关闭与 ACP/Codex 双轨未知反向请求 `-32601` 脱敏观察回调。
- `client-protocol`: 新增 `ElicitationMode::Url`、`ElicitationUrlAuthWire`、`ElicitationDecisionInput::UrlAuthCompleted`、`elicitation_open_url`（46 变体）及 `DiagnosticNotice` 时间线条目。
- `session-execution`: 新增 `LocalOwnerOnly` 权鉴校验、完整 URL 仅驻留宿主内存不落库及只读 `DiagnosticNotice` 投射（不污染 `AttentionTracker`、`transcript.db` 零升级）。
- `desktop-workbench`: 新增本机 URL 网页授权卡片与远程只读引导隔离，及只读防 XSS `DiagnosticNoticeCard`。

## Impact

- 受影响 Rust 模块：`crates/platform/`、`crates/contract/`、`crates/transcript/`、`crates/harness-driver/`、`crates/control-plane/`、`crates/host/` 及根 `Cargo.toml`。
- 受影响前端与契约产物：`schemas/protocol/v1/auriga-protocol.v1.schema.json`、`clients/packages/contract-client/`、`clients/apps/desktop-workbench/`、`clients/tests/`。
- 受影响权威文档：`docs/architecture/protocol.md`。

## Exploration

- **权威输入依据**：依据 GitHub Issue `#420`（`[Follow-up][D10b]`）及主线 `#419`，参照 [总体系统架构](../../../../docs/architecture/overview.md)、[安全与威胁模型](../../../../docs/architecture/security.md)、[客户端协议](../../../../docs/architecture/protocol.md) 与 [领域术语表](../../../../docs/architecture/glossary.md) 核验安全边界与模块单向依赖。
- **关键安全与隐私边界**：完整授权 URL（可能携 OAuth `code`/`state`/`token`）一旦跨越控制面边界落库或进入 WebView JS 即扩大泄露面，因此仅允许在宿主控制面 `PendingElicitation` 内存槽位短期持有，打开系统浏览器亦通过宿主机 `ExternalBrowserPort` 仅凭 `LocalOwner` 身份触发，WebView 始终零接触完整 URL。
