# Proposal: 打通多题结构化提问卡（Elicitation）反向请求与单次裁决屏障（B-06）

## Why

前置契约单 `#300`（`C-02`）已冻结 `ElicitationCardPayload` 时间线模型与 `elicitation_respond` 控制面指令契约，但当前控制面仅以 `CapabilityUnsupported` 占位响应且双轨下行驱动尚不支持拦截结构化提问反向请求。承接 GitHub Issue `#306`（`[B-06]`，Track B 6/8），需打通标准 ACP `elicitation/create` 与 Codex App Server `item/tool/requestUserInput` 反向请求拦截、控制面单次裁决屏障、看门狗协同、失败关闭与历史持久化闭环，并在物理隔离边界内零 `clients/*` 改动支撑下游 `#312`（`F-04`）前端独立联调。

## Success Criteria

- **SC1（双轨反向提问拦截与看门狗协同）**：标准 ACP 引擎支持接收 `elicitation/create`（显式声明表单能力），Codex 原生引擎支持接收 `item/tool/requestUserInput`，统一归一化为含 `1..N` 子题、卡片级受控补充开关（`allowCustomInput`）与子会话归属（`subagentSessionId`）的 `ElicitationCardPayload`；在途未决提问与未决权限审批一致计入人工交互挂起计数（等待作答超过 `turn_idle_timeout` 不误杀进程），提交答案后精准写回驱动 `stdin` 并继续执行后续审批或文本回复；未归属来源或无效请求立即安全拒绝且不污染看门狗。
- **SC2（控制面单次裁决屏障与抢答互斥）**：控制面 `elicitation_respond` 维持 `CommandDurability::Persistent` 分类并强制校验 `SessionWriteToken`（`LocalAdmin` 与 `RemoteNotifier` 返回 `Unauthorized`）；严格校验每道子题至少含选中项或在 `allowCustomInput == true` 时提供非空补充说明（非法输入返回 `InvalidRequest` 且不消费待决提问）；实现多端并发抢答先到唯一生效、后到冲突拒绝及同 `(clientId, requestId)` 幂等重放，并广播终态 `TimelineDelta` 冻结卡片与同步更新 `AttentionTracker`。
- **SC3（全路径失败关闭与历史还原）**：当对端发来 `$/cancel_request` 或 `serverRequest/resolved`、用户调用 `session_cancel`、底层连接断开、子代理单轮结束、回合失败或宿主五步停机时，自动以 `Cancelled` 失败关闭全部受影响在途提问卡、清除 `AttentionTracker` 提醒并正确释放看门狗/空闲回收锁；终态卡片随时间线落盘并在 `session_history_page` 无损还原（不升级 `transcript.db` Schema 版本）。
- **SC4（严格隐私脱敏与物理隔离边界）**：全部新增跨层结构体均手写脱敏 `Debug`，**绝对禁止**将用户选项文本或自由补充说明（`custom_note`）写入 `tracing` 日志或 `control.db` 最小公开审计表；在 `crates/harness-driver/src/elicitation.rs` 与 `crates/control-plane/src/domain/elicitation.rs` 独立承载核心逻辑，`session_hub.rs` 仅作薄委托；全程零 `clients/*` 文件改动、零 `crates/contract` 线格式改动且工作区单向依赖门禁全绿。

## What Changes

- **下行驱动反向请求拦截与归一化（`crates/harness-driver/src/elicitation.rs`、`engines/acp/`、`engines/codex_app_server/`、`crates/harness-driver/src/lib.rs`）**：
  - 新建独立 `elicitation.rs` 承载 ACP `elicitation/create`（支持显式 `questions` 扩展与标准 `requestedSchema` 表单映射，拒绝 `url` 等非表单模式）与 Codex `item/tool/requestUserInput` 编解码、回包构造及全结构体脱敏 `Debug`。
  - 在 ACP 与 Codex 连接引擎接入反向请求路由、在途计数注册（复用 `PendingPermissionRegistry` 同步至看门狗）、对端取消（`$/cancel_request` / `serverRequest/resolved`）与停机清理。
- **控制面端口、单次裁决屏障与关注跟踪（`crates/control-plane/src/ports/harness.rs`、`domain/elicitation.rs`、`domain/attention.rs`、`domain/session_hub.rs`、`app/mod.rs`）**：
  - 在 `HarnessPort` 事件模型新增 `HarnessElicitationRequest`、`HarnessElicitationDecision` 与 `ElicitationRequested` / `ElicitationCancelled` 事件。
  - 新建 `crates/control-plane/src/domain/elicitation.rs` 实现 `ElicitationTracker`、必填/多选/补充文本校验、先到唯一消费与已决冲突拒绝及脱敏 `Debug`。
  - 扩展 `AttentionTracker` 追踪未决结构化提问（计入 `total_count` 与 `session_ids`，隔离于 `pending_approval_count` / `pending_approval_ids`）并保持 `transition_session_failed` 零虚假 `Silent`。
  - 将 `ControlPlaneApp::elicitation_respond` 占位实现接通至 `SessionHub` / `SessionActor` 串行裁决屏障，同步保护 `is_idle_for_reclaim` 并在取消/断开/失败/停机路径自动 `Cancelled` 失败关闭。
- **宿主双驱动适配、历史持久还原与确定性端到端验收（`crates/transcript/src/store.rs`、`crates/host/src/snapshot_adapter.rs`、`crates/host/src/harness_adapter/drivers/`、`crates/host/tests/`）**：
  - 在 `transcript` 零 Schema 迁移下经 `payload_json` 无损透传并还原 `elicitation_card`。
  - 在 `AcpBackend` 与 `CodexAppServerBackend` 接入提问路由器（含子会话归属与发布栅栏等待）及两阶段 `response_committed` 交付确认。
  - 扩展 `mock_acp_harness` / `mock_codex_app_server` 并新增 `elicitation_barrier_e2e.rs` 与控制面/驱动/存储单元测试。

## Capabilities

### New Capabilities
- 无

### Modified Capabilities
- `acp-driver`: 新增双轨驱动 `elicitation/create` 与 `item/tool/requestUserInput` 反向提问请求拦截、归一化、子会话归属与发布栅栏、看门狗人工交互挂起协同与失败关闭要求。
- `session-execution`: 新增控制面 `elicitation_respond` 串行裁决屏障、写令牌鉴权、答案校验、多端抢答互斥与幂等、卡片终态冻结落盘还原、`AttentionTracker` 联动与全生命周期零文本泄漏失败关闭要求。
- `client-protocol`: 将 `elicitation_respond` 在既有需求中的控制面占位状态（`CapabilityUnsupported`）修订为经 `SessionWriteToken` 与 `Persistent` 幂等服务路由至 `SessionActor` 执行真实裁决。

## Impact

- **受影响代码模块**：`crates/harness-driver`、`crates/control-plane`、`crates/transcript`、`crates/host`；零 `clients/*` 文件改动、零 `crates/contract` 线格式改动、零 `transcript.db` / `control.db` Schema 版本升级。
- **前置与协同关系**：承接已合入 `origin/main` 的 `#300`（`C-02`）；与 `#303`（`B-03`）通过独立 `elicitation.rs` 子模块及 `session_hub.rs` 薄委托保持最小合并接触面；支撑下游 `#312`（`F-04`）前端多题提问卡与顶部待答提醒条。

## Exploration

- **用户已确认需求**：通过 GitHub Issue `#306`（`[B-06]`）明确要求承接 `#300`（`C-02`）实现双轨驱动反向提问拦截、控制面单次裁决屏障、看门狗挂起协同、全路径自动 `Cancelled` 失败关闭、严格日志与审计零自由文本泄漏及零 `clients/*` 改动。
- **代码基线核实**：工作区已基于 `origin/main`（`333fd782`）创建隔离分支 `feat/b06-elicitation`；`C-02` 契约类型与 `ingress/session.rs` `elicitation_card` 流合并逻辑已就绪；`PendingPermissionRegistry` 与 `TurnIdleWatchdog` 提供了线程安全的在途计数与挂起机制；`transcript` `payload_json` 支持零表结构迁移透传 `elicitation_card`。
- **术语与 ADR 复核**：已核对 [领域术语表](../../../../docs/architecture/glossary.md) 与 [架构决策记录](../../../../docs/architecture/decisions.md)，本变更沿用既有依赖反转端口（ADR-0013）、双轨静态选路与 `SessionActor` 串行定序架构，无新增架构级决策或术语，无需新增 ADR。
