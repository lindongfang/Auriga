# Proposal

## Why

当前 `auriga-harness-driver` 与 `auriga-host` 的 `harness_adapter.rs` 单文件仍将底层进程管道、JSON-RPC 分帧与标准 ACP 协议深度绑定，且 PR #272 合入后仍遗留若干运行期与安全收敛缺口（`ADR-0023` 架构边界未登记、审批有限超时与非阻塞软取消兜底未闭环、`observe_delegation` 未对含 `\u001b` 终端输出的常规更新做 `O(1)` 头部跳过、附件透传尚未经 `session_blob_refs` 做跨会话强校验）。推进 Issue #274 将在零 `auriga-contract` 线上变更的前提下抽离多协议 L1/L2 传输引擎与 L3 宿主多驱动 SPI，并收口上述运行期加固，为后续 #271 与 #273 扫清障碍。

## Success Criteria

- **SC1**：登记 `ADR-0023`（顺延自当前已到 `ADR-0022` 的决策记录）并刷新 `docs/architecture/modules.md`，严格遵守 7-Crate 单向依赖门禁（零新增 Crate、`auriga-harness-driver` 零依赖 `auriga-contract`）。
- **SC2**：`crates/harness-driver` 完成 L1 `transport/{spawner,framing,router}` + L2 `engines/acp/` + 协议中立 `DriverError`（含风控分类提示与 `AcpDriverError` 兼容别名）拆层；严格仅按 `\n` 分帧（禁切 `U+2028`/`U+2029`）、分配前 `4 MiB` 硬上限、支持 `ALLOW_BLANK_LINES` 方言开关、泛化 `RpcCorrelationId`（整数零堆分配与字符串 ID）、`RpcTimeout` 分级超时、在途反向审批计数 `watch` 与读线程同步钩子 `on_response_sync`。
- **SC3**：`crates/host/src/harness_adapter/` 完成多驱动 SPI 拆层（`mod.rs`、`spi.rs`、`read_pool.rs`、`watchdog.rs`、`blob_bridge.rs`、`drivers/acp_backend.rs`）；`HostHarnessAdapter` 具备三段式门面（预留风控熔断、并发 `Semaphore` 与 `Singleflight` 槽位）、`DriverTrack` 静态选路禁止运行期静默跨轨回退、跨轨 `native_session_id` 隔离校验、可选泛型 `ShortTtlReadPool<C>`，并在 `HeadlessHost::shutdown()` Step 3 调用 `harness_adapter.shutdown().await`。
- **SC4**：收口运行期加固：① 独立纯计时状态机 `TurnIdleWatchdog` 与 `HeadlessHostConfig` 三元组超时（`harness_request_timeout`、`harness_turn_idle_timeout`、`harness_approval_timeout: Option<Duration>` 默认 `None`）；② `observe_delegation` ANSI `\u001b` 与非 ASCII 转义免疫字节预筛与 last-wins 宽容反序列化保真；③ 两阶段非阻塞软取消（`cancel()` 立即返回，宽限期超时由后台泵异步强杀进程组并失败收口）。
- **SC5**：收口附件安全闭环：内部 `HarnessLaunchSpec` 补充 `root_session_id`（零 `auriga-contract` 线上修改），通过 `TranscriptStore` 强校验 `session_blob_refs` 归属与 `storage_kind == 'attachment' AND is_ephemeral == 0 AND compression == 'none'`（阻断跨会话越权、`cm-*` 与 `tz-*`）及协议可配总内联字节预算。
- **SC6**：现有 `ACP-001..025`、工作区依赖门禁、`m2_*` 回归及新增验收用例 `ACP-026..030` 全部通过独立 `tester` 与 `reviewer` 集成交付门禁并完成归档。

## What Changes

- **架构治理与模块边界**：在 `docs/architecture/decisions.md` 新增 `ADR-0023`，同步更新 `docs/architecture/modules.md` 对 `auriga-harness-driver` 与 `auriga-host` 的职责与内部切分描述。
- **驱动层拆迁与泛化（`auriga-harness-driver`）**：
  - 将 `AcpDriverError` 重命名为协议中立 `DriverError`（附风控/鉴权分类提示方法，保留 `pub type AcpDriverError = DriverError;`）；
  - 抽离 `transport/{spawner,framing,router}` 通用 JSONL/RPC 传输原语（严格 `\n` 分帧、`ALLOW_BLANK_LINES`、`RpcCorrelationId`、`RpcTimeout`、`on_response_sync` 与 `PendingPermissionRegistry`）；
  - 将既有 `protocol.rs` 与 `connection.rs` 迁入 `engines/acp/`，保持既有公开重导出兼容。
- **宿主多驱动 SPI 与运行期加固（`auriga-host`、`auriga-control-plane`、`auriga-transcript`）**：
  - 在 `crates/control-plane/src/ports/harness.rs` 的 `HarnessLaunchSpec` 新增 `pub root_session_id: Option<String>`，并在 `SessionActor` 启动/恢复时填入（外部只读操作填 `None`）；
  - 在 `crates/transcript/src/store.rs` 新增 `is_claimed_session_attachment` 只读归属校验方法；
  - 将 `crates/host/src/harness_adapter.rs` 拆分为 `harness_adapter/` 模块族，落地三段式门面、`HarnessDriverBackend` SPI、`DriverTrack`、`ShortTtlReadPool<C>`、`TurnIdleWatchdog`、`BlobAttachmentBridge` 及两阶段非阻塞软取消；
  - 将 `HeadlessHostConfig.harness_suspend_timeout_during_approval: bool` 演进为 `harness_approval_timeout: Option<Duration>`（默认 `None`，保留构造器兼容方法），并在 `HeadlessHost::shutdown()` Step 3 排空 `harness_adapter`。

## Capabilities

### New Capabilities
- 无

### Modified Capabilities
- `acp-driver`: 扩展多协议 L1/L2 分层与 L3 宿主多驱动静态选路隔离、`TurnIdleWatchdog` 三元组超时（含审批有限超时）、两阶段非阻塞软取消、ANSI `\u001b` 免疫委托预筛及基于 `session_blob_refs` 的附件归属强校验。

## Impact

- 受影响 Crate：`auriga-harness-driver`、`auriga-control-plane`（仅内部端口 `HarnessLaunchSpec`、`app/mod.rs` 与 `SessionActor` 构造点）、`auriga-transcript`（仅新增只读归属查询）、`auriga-host`（`harness_adapter/`、`runtime.rs` 及集成测试夹具）。
- 零修改范围：`auriga-contract` 线上线协议零改动；`auriga-platform`、`auriga-remote-gateway` 与前端 `clients/` 零改动；7-Crate 工作区依赖关系保持不变。
- 跨变更关系：基于已合入的 PR #270 与 PR #272，前置支撑后续 #269 Batch 2、#271 与 #273。

## Exploration

- **基线核对**：经查最新 `origin/main`（`ea3fb365`）已合入 PR #272（基础看门狗、基础预筛与路径读盘附件投递），且 `docs/architecture/decisions.md` 已登记至 `ADR-0022`。因此本变更按 Issue #274 推进并顺延登记为 `ADR-0023`，聚焦 L1/L2/L3 拆层与 PR #272 遗留的四项运行期及安全收敛缺口，不重复造轮子。
- **术语表复核**：复核 `docs/glossary.md`，复用 `SessionActor` 与 `transcript.db` 等既有术语定义，未引入需额外修订术语表的概念冲突。
- **用户指令确认**：用户明确要求基于独立 worktree 分支推进 Issue #274，未要求修改远端分支（本地完成并保留提交，不执行 `git push`）。
