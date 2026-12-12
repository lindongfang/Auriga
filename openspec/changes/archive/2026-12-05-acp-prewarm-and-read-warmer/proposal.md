# Proposal

## Why

当前 `Auriga` 在桌面端新建会话或聚焦冷会话准备输入时缺少轻量预热指令，首轮发送必须串行经历冷启动、ACP 握手与 `session/new`/`session/resume` 延迟；同时外部原生会话只读浏览（`session/list` 与 `session/load`）每次都新建并立即销毁 `AcpConnection`，且 `translate_update_to_preview` 将所有非根 `sessionId` 一律当作子会话处理。现作为 GitHub Issue #269 第二阶段（Batch 2），在零退化既有 `SESS-013` 零进程历史浏览红线的前提下补齐跨端后台预热（P1）与外部只读短时连接池及跨会话隔离（P2）。

## Success Criteria

- **SC1（`SessionPrewarm` 跨端强类型契约与鉴权幂等）**：`auriga-contract` 新增 `CommandPayload::SessionPrewarm`（`action: "session_prewarm"`、`SessionPrewarmParams { sessionId }`）与 `CommandResponse::SessionPrewarm`（`SessionPrewarmResult { sessionId, generation, alreadyWarm }`），同步更新 `wire_samples.json`、`ts-rs` 导出产物 `contract.ts` 与 `@auriga/contract-client` `SessionTransportPort` 正负向类型断言，且旧版 `v1` 样本保持零破坏兼容；控制面要求 `SessionWriteToken` 鉴权（`LocalAdmin` / `RemoteNotifier` 返回 `Unauthorized`）且静态映射为 `CommandDurability::Ephemeral`（内存有界 LRU 去重、零占用 `control.db` 写锁）。
- **SC2（复用预热唤醒与空预热 `180s` 短 TTL 状态机）**：`SessionPrewarm` 复用 `ActorContext::ensure_harness_ready()` 完成 `connect_acp` + `initialize` + `session/new` 或 `session/resume`（并发空闲卸载返回 `ActorClosed` 时参照 `resume_session_only` 自动恢复重试一次）；`SessionResourcePolicy` 新增 `prewarm_idle_reclaim_seconds`（默认 `180` 秒，`0` 禁用短 TTL 并回退标准空闲阈值，且在 `HeadlessHostConfig` / `AppConfig` / `SessionHub` 暴露 `prewarm_idle_reclaim_override` 支持测试缩时）；仅当当前 `SessionActor` 由预热唤醒且尚未受理任何 `SessionPrompt` 时启用空预热短 TTL（与标准 `idle_reclaim_seconds` 并存时取较小值），首轮 `SessionPrompt` 受理后立即切回标准 `3600s`；对已热会话重复调用 `session_prewarm` 返回 `alreadyWarm: true` 且绝不缩短标准 `3600s` 阈值。
- **SC3（桌面工作台无阻塞预热接入与 `SESS-013` 零退化）**：桌面工作台新建会话严格按 `session_create -> Subscribe(CursorStream) 完成挂流 -> 异步非阻塞 session_prewarm` 顺序调用，规避 `SessionActor` 单邮箱队头阻塞；点击侧栏既有冷会话纯浏览历史保持零进程拉起（严守 `SESS-013`）；仅当具写权限用户在非运行态冷会话输入框执行主动聚焦（排除切换会话时的程序性自动聚焦）或键入首个非空字符时按防抖去重策略异步触发 `session_prewarm`，预热失败静默降级且不阻断后续正常发送。
- **SC4（外部原生会话短 TTL 只读连接池 `Short-TTL Read Warmer` 与跨会话隔离）**：`HostHarnessAdapter` 按 `(canonical_workspace_path, harness_id)` 缓存外部只读浏览连接（`HeadlessHostConfig.external_read_warmer_ttl` 默认 `45s`，支持配置 `0` 禁用及测试缩时覆写），复用期间单键串行借用、借出前排空残余通知、遇超时/协议错误/`-32601` 立即销毁不回池；将 `translate_update_to_preview` 升级为基于 `PreviewScopeTracker` 的严格作用域隔离（仅接收匹配当前 `native_session_id` 或本次 `session/load` 明确委派的子会话通知，丢弃前次残留或未声明跨会话事件）；`start_session`、`resume_session`（覆盖 `external_session_prompt`）与 `delete_native_session` 执行前主动驱逐同键只读池连接；接入 `HeadlessHost::shutdown()` 五步停机流程彻底排空回收所有只读池连接，且只读浏览全过程继续保持 `control.db` 与 `transcript.db` 零新增写入。
- **SC5（工作区依赖隔离、零新三方依赖与全量回归）**：不新增任何 `Cargo.toml` / `package.json` 第三方依赖；严格遵守 `workspace_dependency_rules` 单向门禁；确保 `SESS-013`、`SESS-014`、`SESS-015`、`SESS-017`、`WKBN-005`、`WKBN-007` 与双内核防溢出/防 XSS 全量回归无退化。
- **非目标（Non-Goals）**：GitHub Issue #269 中的 P3（首轮 Prompt 可选附带轻量级工作区 Git 焦点摘要）留待后续实测目标 Harness 后单独立项推进，不在本变更实现。

## What Changes

- **跨端协议契约与客户端内核（`auriga-contract` & `@auriga/contract-client`）**：
  - 新增 `SessionPrewarmParams`、`SessionPrewarmResult`、`CommandPayload::SessionPrewarm` 与 `CommandResponse::SessionPrewarm`，更新 `v1/wire_samples.json` 与自动生成的 `clients/packages/contract-client/src/generated/contract.ts`。
- **核心控制面（`auriga-control-plane`）**：
  - 将 `CommandPayload::SessionPrewarm` 归类为 `CommandDurability::Ephemeral`，在 `ControlPlaneApp` 强制校验 `SessionWriteToken` 与非空 `sessionId` 后调用 `SessionHub::prewarm_session`。
  - 扩展 `SessionResourcePolicy` 与 `ActorContext` 空闲回收状态机，区分“仅预热未收提示（`180s`）”与“已受理提示词（`3600s`）”生命周期阈值，并在 `SessionActor` 新增 `ActorCommand::Prewarm`。
- **宿主下行适配器与停机回收（`auriga-host`）**：
  - 在 `HeadlessHostConfig`、`HostHarnessAdapter` 与 `build_app_config` 接入 `external_read_warmer_ttl`（默认 `45s`）与 `prewarm_idle_reclaim_override`。
  - 在 `HostHarnessAdapter` 落地 `ExternalReadWarmer` 短 TTL 只读连接池（单键串行借用、借前排空、异常销毁、写接管/删除主动驱逐、TTL 后台到期回收与五步停机排空）及 `PreviewScopeTracker` 跨会话隔离。
- **桌面工作台（`@auriga/desktop-workbench`）**：
  - 在 `DesktopWorkbenchApp.tsx` 与纯逻辑预热防抖辅助函数中接入新建会话挂流后异步预热及冷会话输入框主动聚焦/首字输入异步防抖预热，并同步更新 `mock-transport.ts` 与相关单测/双内核测试。

## Capabilities

### New Capabilities

无

### Modified Capabilities

- `client-protocol`: 新增 `session_prewarm` 强类型会话后台预热指令、响应载荷及 `ts-rs`/TypeScript 强类型契约同步要求。
- `session-execution`: 新增 `SessionPrewarm` 写令牌鉴权、`Ephemeral` 幂等与空预热 `180s` 短 TTL 状态机契约；修订既有“外部原生会话零副作用浏览与发消息自动登记恢复”需求，纳入按工作区与 Harness 键复用的短 TTL 只读连接池、预览跨会话隔离、写接管驱逐与五步停机进程回收要求。
- `desktop-workbench`: 修订既有“多栏桌面工作台会话管理、共享队列输入与高频零失焦”需求，补充新建会话挂流后异步预热与冷会话输入框主动聚焦/首字输入防抖预热（保持纯历史浏览零拉起）。

## Impact

- **受影响源码与测试模块**：
  - `crates/contract/src/lib.rs`、`crates/contract/tests/fixtures/v1/wire_samples.json`
  - `crates/control-plane/src/{app/mod.rs,domain/ops.rs,domain/session_hub.rs,m2_tests.rs,tests.rs}`
  - `crates/host/src/{harness_adapter.rs,runtime.rs}`、`crates/host/tests/{m2_lifecycle_external_backup.rs,mock_acp_harness.rs}`
  - `clients/packages/contract-client/src/generated/contract.ts`、`clients/tests/contract-types.test.ts`、`clients/apps/desktop-workbench/src/workbench/{DesktopWorkbenchApp.tsx,mock-transport.ts,ops-helpers.ts}` 及 `clients/tests/{unit/,e2e/}`
- **依赖与门禁影响**：零新增第三方依赖；`auriga-control-plane` 保持零 `auriga-transcript` / `auriga-harness-driver` 耦合，`auriga-remote-gateway` 传递闭包仅依赖 `auriga-contract`。
- **规格演进说明**：本变更同步修订 [openspec/specs/session-execution/spec.md](../../../../openspec/specs/session-execution/spec.md) 与对应长期测试套件中的 `SESS-016`，明确外部只读浏览在保留零数据库副作用的前提下允许受管短 TTL 连接复用并在 TTL 到期、写接管及五步停机后进程归零。

## Exploration

- **用户已明确确认的决策**：
  1. **Batch 2 范围**：仅实施 **P1（`SessionPrewarm` 后台预热）+ P2（外部只读 `Short-TTL Read Warmer`）**，P3（工作区 Git 焦点摘要）留待后续按需单独立项。
  2. **冷会话前端预热触发时机**：新建会话挂流后自动预热 + 具写权限冷会话输入框主动聚焦（排除切换会话时的程序性自动聚焦）及首字输入时触发防抖预热；纯浏览历史保持零进程。
  3. **空预热与只读池默认 TTL**：空预热会话默认 `180s` 回收、外部只读连接池默认 `45s` 回收（均支持 `0` 禁用与测试缩时覆写）。
  4. **仓库基线同步**：已将本地 `main` 快进同步至 `origin/main`（`ea3fb365`）并清理 Batch 1 旧 worktree 与草稿目录，在干净功能分支 `feat/acp-prewarm-and-read-warmer` 上推进本变更。
- **领域术语复核（[docs/glossary.md](../../../../docs/architecture/glossary.md)）**：复核“标准 ACP”“展示快照库”“受管 Harness”等既有定义，本次新增能力“空预热短 TTL”“只读连接池”属于既有概念的生命周期策略细化，无术语冲突，无需修改 `docs/glossary.md`。
- **架构决策复核（[docs/architecture/decisions.md](../../../../docs/architecture/decisions.md)）**：继续严格遵守 `ADR-0008`（指令幂等由宿主静态判定）、`ADR-0013`（控制面单向分层与依赖反转）与 `ADR-0017`（运行期策略由宿主注入控制面监督者），未打破架构级边界，无需新增 ADR。
