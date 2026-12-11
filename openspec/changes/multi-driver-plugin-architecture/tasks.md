# Tasks

## 1. L2 驱动引擎方言物理隔离

- [x] 1.1 WP1 将 `crates/harness-driver/src/elicitation.rs` 中的 ACP（含 `PendingReverseKind`）与 Codex `requestUserInput` 线结构分别拆入 `engines/acp/elicitation.rs` 与 `engines/codex_app_server/elicitation.rs`（保留共用 `InvalidElicitationParams`），将 `ACTIVE_TURN_NOT_STEERABLE_SAFE_MESSAGE` 与 `is_codex_active_turn_not_steerable` 迁入 `engines/codex_app_server/error.rs` 并同步更新 `crates/host/src/harness_adapter/drivers/codex_app_server_backend.rs:4580` 调用（保留 `src/lib.rs` 既有兼容导出并重导出新方言辅助函数，同步单测与模块注释）；完成判据：`src/elicitation.rs` 与 `src/error.rs` 零 Codex 专属符号残留且 `cargo test -p auriga-harness-driver --locked` 全部通过（覆盖 `DRVA-002`）。

## 2. L3 自描述插件 SPI、注册表唯一事实来源与宿主启动解耦

- [x] 2.1 WP2 在 `crates/host/src/harness_adapter/spi.rs` 新增 `HostStartContext`、`SharedDaemonIdleSleepOverride`、`PluginHostOptions` 与 `HarnessDriverPlugin::{native_session_prefix, on_host_start, apply_host_options}` 默认钩子，抽离 `registry.rs` 统一管理 `DriverPluginRegistry`，原地替换为接收动态前缀的 `validate_native_session_track_isolation_with_prefixes`（不保留旧 2 参数包装），并经 `PluginDescriptorProxy` 实现覆盖注册继承原前缀与基于注册表的动态跨轨前缀隔离（补充单测）；完成判据：`spi.rs` 与 `mod.rs:493` 不再硬编码 `"codex"` / `"codex-thread:"` 且 `cargo test -p auriga-host --lib harness_adapter --locked` 通过（覆盖 `DRVA-003`）。
- [x] 2.2 WP2 移除 `harness_guardrails.rs` 中重复的 `BUILTIN_HARNESS_IDS`、`descriptor.rs` 中的 `CodexDescriptor`（暂迁入 `drivers/codex_app_server_backend.rs` 并将 `descriptor_for` 收缩为 `declarative_descriptor_for`）、`probe_harness.rs` 的 `hid == "codex"` 插件判定（模拟样本收拢至顶部成对标记区块）以及 `watchdog.rs` 死代码 `TurnIdleWatchdog::timeout_error`；在 `HarnessDescriptor` 新增 `native_storage_dir_spec()` 并切换 `storage_ops.rs` 无硬编码采集，将 `runtime.rs` 的 `HeadlessHostConfig` 改为通用 `shared_daemon_idle_sleep_timeout: SharedDaemonIdleSleepOverride` 与在 `DirectoryLock` 持有后触发 `notify_host_started`（同步补充 `CodexDriverPlugin::from_env_lookup`、宿主启动时序、排序防插队与存储元数据单测）；完成判据：`runtime.rs`/`storage_ops.rs` 零 Codex 硬编码与直接依赖、目录顺序保持 `["codex", "pi", "agy"]` 且 `cargo test -p auriga-host --lib --locked` 通过（覆盖 `DRVA-003`、`DRVA-004`）。

## 3. 共享会话内核构件与进程拓扑边界抽取

- [x] 3.1 WP3 通过组合抽取 `crates/host/src/harness_adapter/kernel/{mod.rs,watchdog.rs,approvals.rs,subagents.rs,attachments.rs,lifecycle.rs}` 与 `topology/{mod.rs,session_process.rs,shared_server.rs}`（其中 `session_process.rs` 仅含 `ResolvedSessionLaunch` 与 3 个闭包 helper：`resolve_session_launch`、`open_session_or_close`、`run_ephemeral_session_op`），移除旧 `watchdog.rs` 并同步更新 `spi.rs`/`blob_bridge.rs`/两后端导入，确保 `kernel/attachments.rs` 保留共用安全校验供复用且剥离全部 Codex 预算与 `localImage` 逻辑（同步补充内核构件与闭包拓扑单测及模块文档注释）；完成判据：共享内核与拓扑边界单向可编译且 `cargo test -p auriga-host --lib --locked` 通过（覆盖 `DRVA-004`）。

## 4. ACP 与 Codex 驱动目录拆层落位

- [x] 4.1 WP4 将 `drivers/codex_app_server_backend.rs`、`CodexDescriptor` 及原 `blob_bridge.rs` 的 Codex 专属预算、帧长校验、`localImage` 临时目录与孤儿清扫逻辑拆分为 `crates/host/src/harness_adapter/drivers/codex/{mod.rs,plugin.rs,descriptor.rs,config_toml.rs,daemon.rs,session.rs,attachments.rs,approvals.rs,preview.rs}`（直接复用 `kernel/attachments.rs` 共用校验函数），删除旧 `drivers/codex_app_server_backend.rs` 与 `blob_bridge.rs` 并挂载 `CodexDriverPlugin` 的自描述钩子（同步更新 `runtime.rs`/`mod.rs` 并迁移与补充模块单测）；完成判据：`drivers/codex/` 各子模块单测全部通过且无任何 Codex 代码留在 `kernel/attachments.rs`（覆盖 `DRVA-004`、`DRVA-006`）。
- [x] 4.2 WP4 将 `drivers/acp_backend.rs` 拆分为 `crates/host/src/harness_adapter/drivers/acp/{mod.rs,backend.rs,session.rs,dialect.rs,preview.rs,approvals.rs}`（复用 `topology/session_process.rs` 3 个闭包 helper），彻底删除旧单文件 `drivers/acp_backend.rs`，同步更新 `crates/host/tests/` 中全部受影响导入路径与 `SharedDaemonIdleSleepOverride` 调用并在 `standard_acp_interop.rs` 新增标准 ACP `session/resume`/`session/load` 恢复零回环跨进程测试（保留模块文档）；完成判据：旧单文件已移除、`cargo test -p auriga-host --lib --locked` 与 `cargo test -p auriga-host --test codex_app_server_interop --test agy_acp_guardrails --test standard_acp_interop --locked` 全部通过（覆盖 `DRVA-004`、`DRVA-006`）。

## 5. CI 静态硬护栏、架构文档同步与工程预检

- [x] 5.1 WP5 在 `crates/host/tests/harness_governance_rules.rs` 新增 `host_sources_isolate_registered_native_plugin_literals`（零业务模块白名单）与 `drivers_and_engines_never_cross_import`（拦截 `mod.rs` 单层 `super::<y>`、子文件 `super::super::<y>`、`drivers::<y>`/`engines::<y>` 与 `crate::` 完整路径）两条 CI 静态硬护栏并配齐各自正负向拦截自检单测；完成判据：`cargo test -p auriga-host --test harness_governance_rules --locked` 全绿且注入违规字面量/横向 `use` 均稳定触发拦截（覆盖 `DRVA-005`）。
- [x] 5.2 WP5 同步更新 `docs/architecture/modules.md` 与 `docs/architecture/decisions.md`（登记 `ADR-0029` 含新增原生驱动最小触点清单，并交叉标注对 `ADR-0023`、`ADR-0026`、`ADR-0028` L3 结构的修订），并执行全套开发自测检查；完成判据：`PV2`、`PV3`、`PV4`、`PV5`（含 6 套集成测试）全部退出码 `0` 通过且 `Cargo.lock` 零新增第三方依赖（覆盖 `DRVA-001`、`DRVA-005`、`DRVA-006`）。

## 6. 集成交付验收与独立代码检视

- [ ] 6.1 WP1 WP2 WP3 WP4 WP5 按两阶段勾选规则在此停手交接：开发者完成 `1.1`–`5.2` 后提交本地分支干净集成 `commit SHA`（本项保持未勾选），交由不继承开发对话的独立 `tester` 与独立 `reviewer` 并行完成 `DRVA-001`..`DRVA-006` 验收与靶向收敛检视；完成判据：全部用例通过、有效高危问题达成两步收敛闭环、`plan.md` 回填摘要后在纯文档收尾 commit 中勾选本项。

## Workflow follow-up

- 按 `openspec/config.yaml` 归档原子四步在同一本地提交内完成收尾（本变更为 `skip_specs: true`，无增量规格与长期套件合并）：① 跳过 `openspec/specs/` 合并并核查 `docs/governance/pitfalls.md` 无满 3 次复发需晋升项 → ② 将变更目录移至 `openspec/changes/archive/YYYY-MM-DD-multi-driver-plugin-architecture/` 并复核相对链接 → ③ 跳过长期套件合并 → ④ 运行 `npm run check:spec` 确保全绿并验证纯文档归档提交零代码改动。
