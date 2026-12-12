# Proposal

## Why

当前 Auriga 下行标准 ACP 驱动与宿主适配器将控制面握手与整轮执行的等待均绑在同一个 30 秒固定请求超时上，导致长回合推理和人工审批超时误杀热进程，同时 `observe_delegation` 对每条普通流式更新全量分配 `serde_json::Value`，且 `AcpHarnessSessionHandle::prompt` 忽略已转正的 `attachment_blob_ids`。现作为 GitHub Issue #269 第一阶段（Batch 1），在零线上协议破坏与零前端改动的前提下先行补齐纯后端 P0 能力闭环。

## Success Criteria

- **SC1（拆分 RPC 超时模型与流式看门狗）**：控制面握手/元数据 RPC（`initialize`、`session/new`、`session/resume`、`session/load`、`session/list`、`session/delete`）与 ACP v2 `session/prompt` 插入确认维持短请求超时（默认 `30s`）；ACP v1 `session/prompt` 解除驱动层 `PendingRpc` 固定 30s 截止限制并交由上层 `AcpSessionPump` 流式看门狗（默认 `300s`）托管；`await_turn` 与 `drain_foreground` 在收到通过路由归属校验（根会话或已登记子会话）的 `session/update` 增量时重置看门狗，未绑定来源噪声不重置；`ACP-016` / `ACP-017` 的 `"no-ack"` 与 `"foreign-idle"` 隔离断言零退化。
- **SC2（全协议/主子覆盖的审批免计时挂起）**：`auriga-harness-driver` 通过与待决权限集合同锁更新的只读观察通道实时报告在途未决 `session/request_permission` 数量；当存在任意合法在途未决反向审批（覆盖 ACP v1 与 ACP v2 主/子会话）且配置启用审批免计时时，看门狗暂停到期触发；当审批裁决提交、对端 `$/cancel_request` 或连接关闭使待决计数归零时，重新按完整 `turn_idle_timeout` 起算（即使对端不发送额外 `"running"` 状态通知亦然）；被路由拒绝的未绑定来源审批或无在途权限请求的空状态通知不得挂起看门狗；`HeadlessHostConfig` 独立暴露开关以兼容既有 `ACP-017` `"approval-timeout"` 失效收口测试。
- **SC3（`observe_delegation` 字节级短路预筛与保真）**：在 `acp-stdout-reader` 读线程调用的 `observe_delegation` 入口执行字节级短路预筛（排除既不含 `"subagent_"` 也不含 `"\\u"` 的普通流式更新），消除 99% 常规增量路径的全量 `serde_json::Value` 堆分配；命中路径采用支持 `Cow<'a, str>` 借用/按需解码的轻量结构提取所需字段，对含 JSON 转义字符、Unicode 转义及非字符串/`null` 混合干扰字段与原有逻辑保持 100% 委派归属等价。
- **SC4（补齐已转正附件块 `attachment_blob_ids` 下行透传）**：保持 `auriga-control-plane` 零依赖 `auriga-transcript` 的工作区单向门禁；`auriga-host` 在进入泵邮箱前经 `spawn_blocking` 只读访问持久化 `Blob` 字节与魔数嗅探类型，按对端 `initialize` 协商的 `promptCapabilities`（`image`、`embeddedContext`、`resourceLink`）及内联阈值（原始 `<= 2 MiB`）与整帧单行预算（`< 4 MiB`，预留安全余量）分级构造标准 ACP `image` / `resource` / `resource_link`（跨平台 RFC 8089 `file://` URI）内容块；主动载荷（如 SVG/HTML/XML）严禁伪装为图像或 HTML MIME；拒绝内部 `tz-*` 保留前缀与路径穿越；对端能力不支持或附件缺失/非法/越限时在写入下行连接前明确返回 `CapabilityUnsupported` 或 `InvalidRequest`，绝不静默丢弃且不误杀健康会话连接。
- **SC5（零契约破坏、零新依赖与工作区门禁保持）**：不改动 `auriga-contract` 线上 JSON 协议、`clients/` 前端代码及 `Cargo.toml` / `Cargo.lock` 第三方依赖；保持 `cargo test -p auriga-host --test workspace_dependency_rules --locked` 全绿与既有 `ACP-001`..`ACP-021` 回归兼容。
- **非目标（Non-Goals）**：Issue #269 Batch 2 中的 `CommandPayload::SessionPrewarm` 跨端预热与输入框聚焦触发、`HostHarnessAdapter` 外部原生会话短 TTL 只读连接池（`Short-TTL Read Warmer` / `SESS-016` 修订）及 P3 首轮工作区 Git 焦点摘要留待下一独立变更推进，不在本变更实现。

## What Changes

- **下行 ACP 驱动层（`auriga-harness-driver`）**：
  - 将 `PendingRpc` 超时从必选截止重构为可选截止（`enqueue_rpc_with_timeout`），并对出站 JSON-RPC 请求执行单行 `MAX_ACP_LINE_BYTES` 防越限拦截；`submit_prompt` 对 ACP v2 保留 `request_timeout` 确认超时、对 ACP v1 交由上层回合看门狗托管（`session_prompt` 便捷封装维持显式超时防无限挂死）。
  - 在 `AcpConnection` 新增同锁维护的在途待决权限审批计数订阅通道（`subscribe_pending_permissions`）以及基于 `InitializeResult` 协商能力解析的只读提示能力摘要（`prompt_capabilities`）。
- **宿主下行适配器与运行时（`auriga-host`）**：
  - 在 `HeadlessHostConfig` 与 `HostHarnessAdapter` 新增独立配置的 `harness_turn_idle_timeout`（默认 `300s`）与 `harness_suspend_timeout_during_approval`（默认 `true`），将 `AcpSessionPump::await_turn` 与 `drain_foreground` 改造为基于有效路由更新与审批计数挂起的流式看门狗状态机。
  - 优化 `NativeSessionRoute::observe_delegation` 为字节级短路预筛 + `Cow<'a, str>` 轻量反序列化，保持与原有委派规则等价。
  - 在 `HeadlessHost` 装配路径向 `HostHarnessAdapter` 注入 `blobs_dir`，并在 `AcpHarnessSessionHandle::prompt` 补齐 `attachment_blob_ids` 的 `spawn_blocking` 只读读取、魔数嗅探、跨平台 `file://` URI 编码与按能力分级 ACP 内容块组装。

## Capabilities

### New Capabilities

无

### Modified Capabilities

- `acp-driver`: 拆分控制面短请求超时与基于有效路由更新及待决权限审批免计时的回合流式看门狗契约，新增基于对端 `initialize` 协商能力与字节上限的已转正附件块分级下行透传及安全拒绝需求。

## Impact

- **受影响 Crate 与源码**：
  - `crates/harness-driver/src/protocol.rs`、`crates/harness-driver/src/connection.rs` 及 `crates/harness-driver/tests/acp_driver_integration.rs`。
  - `crates/host/src/harness_adapter.rs`、`crates/host/src/runtime.rs`、`crates/host/src/blob_read.rs`（复用现有魔数探测，不改变外部语义）及 `crates/host/tests/`（`codex_acp_interop.rs`、`headless_session_loop.rs`、`mock_acp_harness.rs` 等）。
- **协议、前端与依赖影响**：零 `auriga-contract` 线上帧改动、零 `clients/` 前端改动、零 `Cargo.toml` / `Cargo.lock` 第三方依赖变更；完全维持 `auriga-control-plane` 与 `auriga-transcript` 零直接依赖隔离边界。
- **跨变更承接**：本变更为 GitHub Issue #269 Batch 1；归档后由后续独立 OpenSpec 变更承接 Batch 2（`SessionPrewarm`、外部只读连接池 `Short-TTL Read Warmer` 与可选工作区 Git 焦点摘要）。

## Exploration

- **用户已明确确认的决策**：
  1. **变更拆分粒度**：将 GitHub Issue #269 拆分为 2 个递进 OpenSpec 变更——本次先推进 Batch 1（纯后端 P0 三项：超时看门狗+审批免计时、`observe_delegation` 预筛、附件透传），归档后再推进 Batch 2。
  2. **附件下行透传分级策略**：按对端 `initialize` 协商能力分级——对端声明支持内联且原始体积 `<= 2 MiB`（且整帧序列化低于 `4 MiB` 安全单帧预算）时优先内联（光栅图 `image` Base64、合法 UTF-8 文本 `resource`）；超限、非文本二进制或超帧预算时若对端支持资源引用则降级为标准 ACP `resource_link`（`file://` URI）；对端不支持或附件缺失/非法/越限时明确返回 `CapabilityUnsupported` 或 `InvalidRequest`，绝不静默丢弃。
  3. **回合看门狗默认值**：`harness_turn_idle_timeout` 默认 `300 秒`（5 分钟）；控制握手/元数据与 v2 `session/prompt` 确认维持 `30 秒`；审批挂起期间自动免计时默认开启（`true`）；三项参数均在 `HeadlessHostConfig` 独立配置并支持测试缩时覆写。
- **领域术语复核（[docs/glossary.md](../../../../docs/architecture/glossary.md)）**：复核“标准 ACP”“受管 Harness”“展示快照库”等术语定义，本次仅完善下行驱动超时、热路径解析与标准 ACP 附件块语义，无新增或冲突领域术语，无需修订 `docs/glossary.md`。
- **架构决策复核（[docs/architecture/decisions.md](../../../../docs/architecture/decisions.md)）**：严格维持 `ADR-0013`（控制面与驱动/存储依赖反转隔离）及 `workspace_dependency_rules.rs` 单向依赖边界，不引入新的架构级例外，无需新增 ADR。
