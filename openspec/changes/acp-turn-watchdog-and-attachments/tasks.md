# Tasks

## 1. WP1 驱动层可选超时拆分、出站行防爆、待决审批观察与提示能力解析

- [x] 1.1 WP1 在 `crates/harness-driver/src/lib.rs`、`crates/harness-driver/src/protocol.rs` 与 `crates/harness-driver/src/connection.rs` 实现 `PendingRpc` 可选超时（`enqueue_rpc_with_timeout` 含出站 `MAX_ACP_LINE_BYTES` 校验、`submit_prompt` 对 v2 保留 `request_timeout`、对 v1 解除 30s 截止、`session_prompt` 保留显式超时）、同锁更新的 `subscribe_pending_permissions()` 计数通道（含异步回调 `Drop` 清理守卫）及 `AcpPromptCapabilities` 解析与导出，并补充驱动层单测与集成测试；完成判据：`cargo test -p auriga-harness-driver --locked` 全部通过。

## 2. WP2 宿主回合流式看门狗、全协议审批免计时与委派预筛优化

- [x] 2.1 WP2 在 `crates/host/src/runtime.rs` 与 `crates/host/src/harness_adapter.rs` 为 `HeadlessHostConfig` 与 `HostHarnessAdapter` 新增独立配置项 `harness_turn_idle_timeout`（默认 `300s`，零值最小钳制）与 `harness_suspend_timeout_during_approval`（默认 `true`），改造 `AcpSessionPump::await_turn` 与 `drain_foreground` 为有效归属更新重置且受合法待决权限审批计数挂起控制的可重置看门狗状态机，同步适配 `crates/host/tests/codex_acp_interop.rs` 缩时夹具与 `"approval-timeout"` 开关，并补充 `ACP-022`、`ACP-023` 与 `ACP-016`/`ACP-017` 回归验证；完成判据：`cargo test -p auriga-host codex_acp_interop --locked` 全部通过。
- [x] 2.2 WP2 在 `crates/host/src/harness_adapter.rs` 优化 `NativeSessionRoute::observe_delegation` 为字节级短路预筛（排除非 `"subagent_"` 且非 `"\\u"` 普通流式更新）配合 `Option<&'a RawValue>` + `serde_json::from_str::<Cow<'a, str>>` 轻量解析，补充 Unicode 转义、JSON 转义、非字符串/`null` 混合字段与畸形委派单元/集成测试及 `ACP-015` 回归；完成判据：`ACP-024` 对应单测及 `cargo test -p auriga-host --locked` 全部通过。

## 3. WP3 已转正附件块分级下行透传与安全拒绝闭环

- [x] 3.1 WP3 在 `crates/host/src/runtime.rs` 向 `HostHarnessAdapter` 注入 `blobs_dir`，在 `crates/host/src/harness_adapter.rs` 实现 `AcpHarnessSessionHandle::prompt` 邮箱投递前的 `spawn_blocking` 只读附件校验与分级组装（复用魔数安全嗅探、跨平台 RFC 8089 `file://` URI、`2 MiB` 内联阈值、`3.75 MiB` 整帧上限预算、`image`/`resource`/`resource_link` 分级组装、拒绝主动载荷伪装/`tz-*`/路径穿越/超限与不支持能力而不伤及健康会话连接），并补充 `ACP-025` 与全量宿主回归；完成判据：`ACP-025`、`cargo test -p auriga-host --locked` 与 `cargo test -p auriga-host --test workspace_dependency_rules --locked` 全部通过。

## 4. WP4 集成验收与独立交付检视

- [ ] 4.1 WP4 在开发任务（`1.x`–`3.x`）全部勾选并提交干净本地功能分支集成 `commit SHA` 后，交接不继承开发对话的独立 `tester` 与独立 `reviewer` 并行完成 `ACP-022`..`ACP-025`、`ACP-015`..`ACP-017` 与 `PV1`–`PV4` 验收及 `R1`/`R2` 交付收敛检视；完成判据：全部必需测试与工程门禁通过、有效高危问题闭环、精简摘要写入 `plan.md` `## Verification Results` 且 `## Code Review` 集成交付门禁标为 `passed`。

## Workflow follow-up

- 待 `WP4` 集成交付门禁通过并完成纯文档收尾后，按 `openspec/config.yaml` 归档原子四步在同一本地提交内收尾（本节严禁出现 checkbox）：① 同步 `specs/acp-driver/spec.md` 至 `openspec/specs/acp-driver/spec.md` → ② 将变更目录移至 `openspec/changes/archive/YYYY-MM-DD-acp-turn-watchdog-and-attachments/` 并修正相对链接层级 → ③ 将 `ACP-022`..`ACP-025` 并入 `testing/suites/acp-driver/tests.md` 并更新 `Stable IDs`、`Source definitions` 与四列 `## 需求关联` 表 → ④ 运行 `npm run check:spec` 确认全绿。
