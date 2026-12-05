# Proposal

## Why

当前 `auriga-harness-driver` 与 `auriga-host` 已完成 L1/L2/L3 多协议传输与多驱动 SPI 拆层（PR #276、ADR-0023），但所有下行通道仍仅接入了标准 ACP 驱动；面对非原生讲 ACP 的 Codex，若长期依赖 `@agentclientprotocol/codex-acp` Node.js 桥接器，不仅产生额外冷启动与二次转译开销，还会受限于桥接器取消/子进程稳定性并阻碍后续高阶能力演进。本变更执行 Issue #271 Phase 2A（无感换芯），在零 `auriga-contract` 线上协议改动的前提下，落地原生 `codex app-server`（`stdio` v2 Thread/Turn 协议）下行驱动与宿主双轨静态路由。

## Success Criteria

- **SC1**：严格遵守 7-Crate 单向依赖门禁（零新增 Crate、`auriga-harness-driver` 零依赖 `auriga-contract`、`auriga-control-plane` 与 `auriga-transcript` 互不依赖）且零新增 Cargo 第三方依赖、零 `auriga-contract` 线上线协议及前端 `clients/` 改动。
- **SC2**：在 `crates/harness-driver/src/engines/codex_app_server/` 实现原生 `codex app-server` v2 协议引擎与 `CodexAppServerCodec`（基于 `WireDialect::HeaderlessJsonRpc` 允许省略 `"jsonrpc"` 头且容忍空行心跳、严格 `\n` 切分、`4 MiB` 分配前硬上限、`initialize` + 无 `id` `initialized` 双阶段握手、`thread/start` / `thread/resume` / `thread/list` / `thread/read(includeTurns: true)` / `thread/delete` 优先且 `-32601` 降级 `thread/archive`、`turn/start` / `turn/interrupt`、双向四态权限审批、`serverRequest/resolved`、防御性 `serde` 未知变体兜底、`-32601` 精确映射与风控提示保留）。
- **SC3**：在 `crates/host/src/harness_adapter/` 落地 `CodexAppServerBackend`（实现 `HarnessDriverBackend`）与 `codex-thread:` 前缀编解码（与 `spi::validate_native_session_track_isolation` 跨轨隔离闭环）：1 根会话树独占 1 受管进程组、连接内多 `threadId` 多路复用（含 `collabAgentToolCall` 子会话树发布栅栏与子终态隔离）、复用 `TurnIdleWatchdog` 三元组超时、非阻塞 `turn/interrupt` 无损保活与宽限期超期强杀、四态审批两阶段审计通道、基于 `ShortTtlReadPool` 的短 TTL 只读连接池（`list_external_sessions` 无流式重放同步分页与 `preview_external_session` 秒级读库预览）及 `HeadlessHost::shutdown()` Step 3 确定性排空。
- **SC4**：复用 `AttachmentAccessGuard` 强校验（`root_session_id` + `session_blob_refs` + 拒绝 `tz-*`/`cm-*`/未转正/跨会话/非法 ID）与魔数嗅探，实现适配 Codex `UserInput` 的安全附件透传：预算内光栅图以 `image`（`data:` URL）下发、超内联预算大图通过受控会话级临时目录写入匹配扩展名的只读文件以 `localImage` 下发并在会话关闭/`Drop` 时确定性清理、合法 UTF-8 文本在预算内转 `text` 输入项、严禁将 SVG/HTML/XML 主动载荷伪装图片。
- **SC5**：在 `HostHarnessAdapter` 与 `HeadlessHost` 落地双轨静态选路：`DriverTrack::Auto` 下对 `"codex"` 优先探测并静态定轨至原生 `codex app-server`；当显式设置 `AURIGA_CODEX_DRIVER=acp`、`DriverTrack::StandardAcp` 或仅显式注册了 ACP 命令（如 `AURIGA_CODEX_ACP_CMD` 或既有 `HarnessRegistryConfig::register("codex", ...)`）时静态定轨至 `StandardAcp`；严禁运行期单次请求/回合报错时静默跨轨回退。
- **SC6**：新增确定性 Mock `codex app-server` 集成验收套件与本机真实 `codex-cli` L6 探针测试，既有 `ACP-001..030`、`workspace_dependency_rules` 与全工作区测试全绿并通过独立 `tester` 与 `reviewer` 集成交付门禁后完成归档。

## What Changes

- **L2 协议引擎（`crates/harness-driver`）**：
  - 新增 `src/engines/codex_app_server/{mod.rs, protocol.rs, connection.rs}`，实现 `CodexAppServerCodec`、防御性 `serde` 协议模型与 `CodexAppServerConnection` 连接 Actor；
  - 在 `src/engines/mod.rs` 与 `src/lib.rs` 公开导出 `codex_app_server` 模块与核心句柄类型。
- **L3 宿主多驱动适配器与装配（`crates/host`）**：
  - 新增 `src/harness_adapter/drivers/codex_app_server_backend.rs`，实现 `CodexAppServerBackend`、只读短 TTL 连接池、活跃根/子 `threadId` 多路复用泵、`collabAgentToolCall` 委派投影与无损 `turn/interrupt`；
  - 扩展 `src/harness_adapter/blob_bridge.rs`，新增 `build_codex_turn_inputs_with_attachments` 与受控临时 `localImage` 目录 RAII 守卫；
  - 扩展 `src/harness_adapter/mod.rs`（`HarnessRegistryConfig` 原生/ACP 命令与 `AURIGA_CODEX_DRIVER` 解析、静态选路优先级、`with_external_read_warmer_ttl` / `cancel_read_warmer_now` / `set_command` 同步多后端）与 `src/runtime.rs`（默认注册 `CodexAppServerBackend`）。
- **验证与文档资产**：
  - 新增 `crates/host/tests/codex_app_server_interop.rs`（含内置跨平台确定性 Mock 子进程模式及真实 `codex app-server --stdio` L6 探针）；
  - 按需同步 `docs/architecture/modules.md` 对 `crates/harness-driver` 与 `crates/host` 原生 Codex 驱动的职责描述。

## Capabilities

### New Capabilities
- 无

### Modified Capabilities
- `acp-driver`: 扩展多协议下行底座上的原生 `codex app-server`（`stdio` v2 Thread/Turn）协议驱动、基于 `codex-thread:` 前缀的跨轨隔离与静态双轨选路、只读同步分页预览、`thread/delete` 优先且 `-32601` 降级 `thread/archive`、`turn/interrupt` 无损保活、四态审批、`collabAgentToolCall` 子会话映射以及 `image`/`localImage` 安全附件透传。

## Impact

- 受影响 Crate：`auriga-harness-driver`、`auriga-host`。
- 零修改范围：`auriga-contract`（零线上契约与 `ts-rs` 改动）、`auriga-platform`、`auriga-transcript`、`auriga-control-plane`、`auriga-remote-gateway` 与前端 `clients/` 保持零修改；7-Crate 依赖方向与第三方依赖零变化。
- 跨变更关系：承接 PR #276（`ADR-0023`）与 PR #278（只读连接池），先落位 Issue #271 Phase 2A；后续 Phase 2B（`HarnessCapabilities`、`effort`、`turn/steer`、`thread/fork`、`thread/revert`、Diff/Usage 面板联动）另起独立变更推进。

## Exploration

- **用户确认边界**：
  1. 本次优先推进并归档 Phase 2A（无感换芯），Phase 2B 另起独立 OpenSpec 变更；
  2. `DriverTrack::Auto` 下对 `"codex"` 优先探测并静态定轨至原生 `codex app-server`，仅在显式 `AURIGA_CODEX_DRIVER=acp` / `StandardAcp` 或仅显式注册 ACP 命令时走 `StandardAcp`，严禁运行期静默跨轨回退；
  3. `delete_native_session` 优先调用 `thread/delete`，对端返回 `-32601` 时降级调用 `thread/archive`。
- **最新基线与协议 Schema 实测核对**：
  - 本变更基于最新 `origin/main`（`188bb0bb`，已合入 PR #276/#277/#278）。
  - 通过本机 `codex-cli 0.172.0` 的 `codex app-server generate-json-schema` 核对真实线协议：`ClientNotification` 仅含 `{"method":"initialized"}`（无 `id` 与 `params`）；`UserInput::image` 字段为 `url`（Data URL），`localImage` 字段为 `path`；`Thread.updatedAt` 为 `i64` Unix 秒；`ServerRequest.id` 为 `int64 | string`；`serverRequest/resolved` 携带 `{ requestId, threadId }`；`thread/delete` 与 `thread/archive` 并存；`collabAgentToolCall` 携带 `senderThreadId`、`receiverThreadIds`、`agentsStates`、`tool` 与 `status`。
- **术语表核对**：复核 `docs/glossary.md`，复用既有 `SessionActor`、`transcript.db`、`Harness` 术语，未引入冲突概念；双轨架构依据已由 `ADR-0023` 登记，无需新增 ADR。
