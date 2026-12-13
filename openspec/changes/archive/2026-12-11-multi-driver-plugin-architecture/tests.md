# Tests

## 共用执行条件与真实边界

- **隔离环境与数据边界**：所有单元与跨进程集成测试均在 `std::env::temp_dir()` 下独立临时随机目录中创建隔离工作区、数据目录与临时文件，不触碰用户真实 `~/.codex`、本机 `harness-config.json`、真实密钥库或外部网络；测试注入诱饵环境变量（如 `AURIGA_LOCAL_IPC_TOKEN` 与合成凭据哨兵），验证环境净化与脱敏边界。
- **可控模拟桩与真实管道边界**：跨进程协议与下行交互集成用例通过 `ManagedProcessRegistry` 拉起测试内置二进制或独立可执行模拟桩，经真实操作系统匿名管道（`stdin`/`stdout`/`stderr`）收发 JSON-RPC / ACP JSONL 字节流，断言真实出站启动参数数组与线缆 JSON 载荷；本变更为纯内部重构（`skip_specs: true`），不伪装为云端真实大模型 L6 验收。
- **确定性清理与执行留证**：每条跨进程用例结束或取消后须完成 `shutdown()` 并核验受管主/孙进程 PID 终止、`ManagedProcessRegistry` 归零及临时目录回收；集成验收阶段的详细命令日志统一保存在被忽略目录 `testing/runs/multi-driver-plugin-architecture/` 下（仅以反引号文本引用），精简结果回填至 `plan.md`。

## 需求关联

| 来源文档 | 章节 | 成功判据 | 用例 |
| --- | --- | --- | --- |
| proposal.md | Success Criteria | SC1 | DRVA-001 |
| proposal.md | Success Criteria | SC2 | DRVA-002 |
| proposal.md | Success Criteria | SC3 | DRVA-003 |
| proposal.md | Success Criteria | SC4 | DRVA-004 |
| proposal.md | Success Criteria | SC5 | DRVA-005 |
| proposal.md | Success Criteria | SC6 | DRVA-006 |

## Cases

### DRVA-001 工程格式、Clippy 零警告、零新增第三方依赖与 7-Crate 单向依赖门禁

- 用例级别：L1/L3/L5
- 操作步骤：① 在 worktree 根目录依次运行 `cargo fmt --all -- --check` 与 `cargo clippy --workspace --all-targets -- -D warnings`；② 检查 `git diff HEAD -- Cargo.lock` 及各工作区 `Cargo.toml` 第三方依赖清单确认零新增依赖；③ 运行 `cargo test -p auriga-host --test workspace_dependency_rules --locked`。
- 预期结果：① `cargo fmt` 与全工作区 `clippy` 均以退出码 `0` 零警告通过；② `Cargo.lock` 与第三方依赖零变更；③ `workspace_dependency_rules` 全部通过，证实 7-Crate 单向依赖边界完好且 `auriga-harness-driver` 传递闭包零依赖 `auriga-contract`。

### DRVA-002 auriga-harness-driver 方言物理隔离与跨进程协议回归

- 用例级别：L1/L3/L5
- 操作步骤：① 检查 `crates/harness-driver/src/elicitation.rs` 与 `crates/harness-driver/src/error.rs` 源码，核验二者已剥离 ACP/Codex 线结构、`CodexUserInput*`、`PendingReverseKind`、`ACTIVE_TURN_NOT_STEERABLE_SAFE_MESSAGE` 及 `DriverError::is_active_turn_not_steerable`（`InvalidElicitationParams` 保留在中立 `src/elicitation.rs`）；② 检查 `crates/harness-driver/src/engines/acp/elicitation.rs`、`crates/harness-driver/src/engines/codex_app_server/{elicitation.rs,error.rs}` 与 `crates/harness-driver/src/lib.rs` 兼容导出及重导出 `is_codex_active_turn_not_steerable`；③ 运行 `cargo test -p auriga-harness-driver --locked`（含单元、`acp_driver_integration` 与 `codex_app_server_mux` 全部目标）。
- 预期结果：① `src/elicitation.rs` 与 `src/error.rs` 仅含协议中立模型与错误分类，ACP 与 Codex 方言结构分别完全归位于 `engines/acp/` 与 `engines/codex_app_server/`，`lib.rs` 既有公开重导出保持可用；② `cargo test -p auriga-harness-driver --locked` 全部单测与跨进程受管模拟桩集成测试全绿通过，停机后受管进程零残留。

### DRVA-003 自描述插件注册表唯一事实来源、动态跨轨前缀隔离与宿主启动解耦

- 用例级别：L1/L3
- 操作步骤：① 检查 `crates/harness-runtime/src/harness_adapter/registry.rs`、`spi.rs`、`mod.rs`、`descriptor.rs`、`crates/host/src/harness_guardrails.rs`、`crates/host/src/storage_ops.rs`、`crates/host/src/runtime.rs` 与 `crates/host/src/probe_harness.rs`，核验 `CodexDescriptor` 已迁出 `descriptor.rs`、`BUILTIN_HARNESS_IDS` 已删除、`mod.rs:493` 与 `probe_harness.rs` 不再硬编码 `"codex"` 插件分支、`storage_ops.rs` 改为消费 `HarnessDescriptor::native_storage_dir_spec()` 且 `runtime.rs` 不再直接导入 Codex 专属常量/清理函数；② 运行涵盖 `HostHarnessAdapter`、`storage_ops` 与 `runtime` 的单元测试（覆盖：持有独占 `host.lock` 后触发 `notify_host_started` 清扫崩溃残留临时目录；`CodexDriverPlugin::from_env_lookup` 与 `PluginHostOptions.shared_daemon_idle_sleep_timeout` 分别传 `Inherit`（按 `AURIGA_CODEX_DAEMON_IDLE_SLEEP_SECS` 默认 `1800s`）、`After(d)`（含零时长归一化）与 `Disabled` 的生效验证；自定义低字典序插件注册后目录顺序仍保持 `["codex", "pi", "agy", ...]`；运行时向测试实例注册带自定义前缀的 `HarnessDriverPlugin` 后验证动态跨轨前缀拦截；`register_native_backend` 覆盖已有原生插件后仍保留原 `native_session_prefix()` 跨轨拦截；`storage_ops::collect_native_harness_storage_refs` 由描述符元数据驱动）。
- 预期结果：① 上述全部宿主共享层源码不再出现对已注册原生插件的手工清单或分支特判，内置目录顺序仍稳定为 `["codex", "pi", "agy"]`；② `on_host_start` 在持 `host.lock` 且零活跃会话前准确清扫孤儿目录；`apply_host_options` 与环境变量默认值/覆写/关闭语义 100% 等价；自定义注册插件与覆盖注册保留的原原生会话前缀均立即被跨轨隔离拦截，且 `spi.rs` 不再保留传 `&[]` 的旧 2 参数包装。

### DRVA-004 共享内核构件、进程拓扑边界、驱动目录拆层与遗留死代码清理

- 用例级别：L1/L3
- 操作步骤：① 核查 `crates/host/src/harness_adapter/` 目录结构，确认旧单文件 `drivers/acp_backend.rs`、`drivers/codex_app_server_backend.rs`、`blob_bridge.rs` 与 `watchdog.rs` 已删除，并确认 `kernel/watchdog.rs` 已删除无调用方的 `TurnIdleWatchdog::timeout_error`；② 检查 `kernel/{mod.rs,watchdog.rs,approvals.rs,subagents.rs,attachments.rs,lifecycle.rs}`、`topology/{mod.rs,session_process.rs,shared_server.rs}`、`drivers/acp/*` 与 `drivers/codex/*` 职责边界，确认 `kernel/attachments.rs` 保留共用 `validate_and_open_claimed_attachment` 等安全校验且不含 Codex 帧长常量或 `localImage` 临时目录逻辑、`topology/session_process.rs` 3 个闭包 helper 在失败/取消路径确定性关闭连接；③ 运行 `cargo test -p auriga-host --lib harness_adapter --locked` 及相关 guardrails/runtime 单元测试。
- 预期结果：① 旧单文件与死代码 `timeout_error` 彻底清理，Codex 专属附件/TOML 解析/共享守护/描述符/插件完全收口至 `drivers/codex/`，通用内核构件与拓扑边界清晰隔离；② `auriga-host` 内部全部驱动、内核、看门狗与附件边界单元测试全绿通过。

### DRVA-005 CI 静态硬护栏（原生插件字面量隔离与驱动/引擎禁横向互引）正负向自检与架构文档同步

- 用例级别：L1/L5
- 操作步骤：① 运行 `cargo test -p auriga-host --test harness_governance_rules --locked`；② 核查测试集是否包含并运行两条新规则——（a）`host_sources_isolate_registered_native_plugin_literals`（零业务模块豁免全量扫描白名单 `drivers/<id>/**` 与 `probe_harness.rs` 成对起止标记夹具区块之外的 `crates/host/src/` 生产代码，并包含注入插件 ID、前缀、`AURIGA_<UPPER>_*`、`native_storage_dir_spec()` 变量/目录及伪造标记的负向拦截自检）；（b）`drivers_and_engines_never_cross_import`（分别扫描 `crates/harness-runtime/src/harness_adapter/drivers/*` 与 `crates/harness-driver/src/engines/*`，并包含注入 `mod.rs` 单层 `super::<y>`、子文件 `super::super::<y>`、`drivers::<y>`/`engines::<y>` 与完整 `crate::` 路径的负向拦截自检）；（c）既有 `production_driver_sources_contain_no_unsolicited_tuning_flags` 自动覆盖拆分后的全部源码文件；③ 检查 `docs/architecture/modules.md` 与 `docs/architecture/decisions.md`（`ADR-0029` 及 `ADR-0023`/`ADR-0026`/`ADR-0028` 修订注记）是否与实现目录一致且无断链。
- 预期结果：① `harness_governance_rules` 所有正负向自检及全仓扫描测试全部通过，注入违规字面量或横向互引时负向测试均稳定触发失败拦截；② 架构文档已同步更新并与拆分后的模块结构完全吻合。

### DRVA-006 下行启动参数纯洁性、静态绝对二分选路与常规回合零覆写（含 resume/load 不回环）线缆级回归

- 用例级别：L3/L4/L5
- 操作步骤：① 运行 `cargo test -p auriga-host --test harness_governance_d1_d11_e2e --test codex_app_server_interop --test agy_acp_guardrails --test driver_model_permission_switch --test standard_acp_interop --test elicitation_barrier_e2e --locked`；② 在上述跨进程模拟桩集成断言中核验以下线缆级与进程行为：（a）子进程实际 `argv` 仅含最小协议入口（Codex `["app-server", "--stdio"]`、`agy` `["acp"]`、`pi` `[]` 或声明式显式 `customArgs`），零私加调优标志；（b）旧环境变量 `AURIGA_CODEX_DRIVER=acp` 与 `AURIGA_CODEX_ACP_CMD` 被完全忽略，原生缺失直接报错且零运行期暗中切轨至 ACP；（c）新建会话与常规回合中未改维度（`model`/`effort`/`sandboxPolicy`）严格保持 `null` 或省略，零隐式覆写，且 `HeadlessHostConfig` 默认 `Inherit` 实际生效 `1800s` 休眠阈值；（d）Codex `thread/resume` 与 `standard_acp_interop` 中标准 ACP `session/resume`/`session/load` 恢复历史会话时仅单向刷新上行观测态，后续常规回合（`turn/start` / `session/prompt`）不出现回环覆写；（e）反向权限审批原始决策对象盲透传、取消不株连同连接健康会话及测试结束后受管进程树 100% 归零。
- 预期结果：① 上述 6 套集成测试全部以退出码 `0` 通过；② 线缆级捕获日志与进程表检查均满足最小启动入口纯洁性、零隐式覆写（含 Codex 与标准 ACP 恢复不回环）、绝对二分选路与受管进程零残留约束。
