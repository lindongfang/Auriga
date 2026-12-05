# Design

## Context

`Auriga` 已在 `origin/main` 完成 Milestone 1–4 闭环及 `#270`（存储防膨胀）、`#272`（ACP 流式看门狗、审批免计时、字节级委派预筛与已转正附件透传）底座，严格遵循 7-Crate 单向依赖门禁与 `auriga-control-plane` 零依赖 `auriga-transcript` / `auriga-harness-driver` 边界（见 `proposal.md` 与 [docs/architecture/modules.md](../../../../docs/architecture/modules.md)）。

## Goals / Non-Goals

**Goals:**
1. 以 BYO-CLI（本机通过 `stdio` 拉起未修改官方 `agy acp`）主线接入 Google Antigravity，复用 `#272` 看门狗与附件透传能力。
2. 在宿主侧落地按 `harness_id` 隔离的节点级并发信号量、`list/preview` 只读 Singleflight 合并、子代理委派深度/速率限制，以及 `401`/`403`/`ToS`/`429` 风控快速熔断器。
3. 在控制面与协议层提供强类型风控错误分类、本机管理指令（`harness_config_list`/`update`/`circuit_reset`）与 `HostDoctorSummary` 明细扩展，阻断熔断态下的会话派发。
4. 在 `auri doctor` 与桌面工作台 `HostOpsPanel` 提供完整脱敏诊断、配置与熔断手动恢复闭环。

**Non-Goals:**
- 不读取、缓存、备份或校验 `~/.config/antigravity` / `~/.gemini/antigravity-cli` 中的凭证文件；
- 不实现多个人订阅账号池化或自动切换；
- 不在本变更内新建独立 `Settings Modal` 顶栏入口或右侧文件增删改行数统计面板。

## Decisions

### 1. 协议契约冻结（`crates/contract` ↔ `clients/packages/contract-client`）

- **`ContractErrorCategory` 新增风控/熔断变体**（`#[serde(rename_all = "snake_case")]`，保留 `#[serde(other)] Unknown`）：
  - `HarnessAuthRequired`（`harness_auth_required`）：官方 Harness 凭证未登录或返回 `401`/未认证；
  - `HarnessTosRestricted`（`harness_tos_restricted`）：捕获 `403` / `Terms of Service` / `restricted` / `suspended` 等风控限制语义；
  - `HarnessQuotaExhausted`（`harness_quota_exhausted`）：捕获 `429` / `quota` / `rate limit` / `exhausted` 配额耗尽语义；
  - `HarnessCircuitOpen`（`harness_circuit_open`）：目标 Harness 当前处于熔断开启态，需人工排查并显式重置。
- **前向兼容枚举**（均带 `#[cfg_attr(test, derive(ts_rs::TS))]`、`#[serde(rename_all = "snake_case")]`、`#[default] #[serde(other)] Unknown`）：
  - `HarnessCircuitStateWire`: `Closed` | `Open` | `Unknown`
  - `HarnessCircuitReasonWire`: `None` | `AuthRequired` | `TosRestricted` | `QuotaExhausted` | `Unknown`
  - `HarnessDeploymentAdvisoryWire`: `LocalSingleTenant` | `RemoteHeadlessByokRecommended` | `Unknown`
- **新增与扩展 DTO（`#[serde(rename_all = "camelCase")]`）**：
  - `HarnessDoctorEntry`:
    - `harness_id: String`, `enabled: bool`, `binary_found: bool`, `binary_path: Option<String>`, `acp_probe_ok: Option<bool>`, `version_summary: Option<String>`, `max_concurrent_processes: u32`, `active_processes: u32`, `circuit_state: HarnessCircuitStateWire`, `circuit_reason: HarnessCircuitReasonWire`, `circuit_opened_at_ms: Option<i64>`, `deployment_advisory: HarnessDeploymentAdvisoryWire`, `guardrail_notice: String`
  - `HarnessRuntimeConfigItem`:
    - `harness_id: String`, `enabled: bool`, `custom_program: Option<String>`, `detected_program: Option<String>`, `max_concurrent_processes: u32`, `min_concurrent_processes: u32`, `max_concurrent_processes_limit: u32`, `active_processes: u32`, `circuit_state: HarnessCircuitStateWire`, `circuit_reason: HarnessCircuitReasonWire`, `circuit_opened_at_ms: Option<i64>`, `circuit_detail: Option<String>`, `deployment_advisory: HarnessDeploymentAdvisoryWire`
  - `HarnessConfigListResult { pub harnesses: Vec<HarnessRuntimeConfigItem> }`
  - `HarnessConfigUpdateParams { pub harness_id: String, pub enabled: bool, #[serde(default)] pub custom_program: Option<String>, pub max_concurrent_processes: u32 }`（宿主受理时统一将 `Some("")` / 纯空白串归一化为 `None`）
  - `HarnessCircuitResetParams { pub harness_id: String }`
  - `HostDoctorSummary` 新增 `#[serde(default)] pub harnesses: Vec<HarnessDoctorEntry>`。
- **`CommandPayload` 与 `CommandResponse` 新增变体**（`action` 为 `snake_case`）：
  - `HarnessConfigList(EmptyCommandParams)` ↔ `HarnessConfigList(HarnessConfigListResult)`
  - `HarnessConfigUpdate(HarnessConfigUpdateParams)` ↔ `HarnessConfigUpdate(HarnessRuntimeConfigItem)`
  - `HarnessCircuitReset(HarnessCircuitResetParams)` ↔ `HarnessCircuitReset(HarnessRuntimeConfigItem)`

### 2. 控制面端口、幂等与熔断阻断（`crates/control-plane`）

- **依赖反转**：在 `ports::harness::HarnessPort` 增加带默认返回 `CapabilityUnsupported`/`None` 兜底的方法，避免强迫所有存量假实现重构：
  - `list_harness_configs(&self) -> BoxFuture<'_, Result<Vec<HarnessRuntimeConfigItem>, ContractErrorCategory>>`
  - `update_harness_config(&self, params: HarnessConfigUpdateParams) -> BoxFuture<'_, Result<HarnessRuntimeConfigItem, ContractErrorCategory>>`
  - `reset_harness_circuit(&self, harness_id: String) -> BoxFuture<'_, Result<HarnessRuntimeConfigItem, ContractErrorCategory>>`
  - `circuit_open_error(&self, _harness_id: &str) -> Option<ContractErrorCategory>`
- **权限与幂等**：三条新指令在 `domain::ops::command_durability` 归入 `CommandDurability::Ephemeral`；在 `ControlPlaneApp::dispatch_authorized_command` 中严格绑定 `LocalAdminToken`（仅 `LocalOwner` 与 `LocalAdmin` 放行，远程连接返回 `ContractErrorCategory::Unauthorized`）。
- **前置熔断短路（精确落点与只读豁免）**：
  - 仅针对会触发或使用下行 Harness 执行/恢复/外部探测的入口执行 `harness_port.circuit_open_error(&harness_id)` 短路检查，**绝不放在** `get_or_recover_actor` / `ensure_actor_for_record` 中，确保只读 `SessionSubscribe`、`SessionHistoryPage`、`SessionSubagentsList`、`SessionList`、`SessionArchive` 与 `SessionDeleteHard` 在熔断期间仍完全可用；
  - 精确短路位置：① `SessionHub::create_session`（在规范化工作区与写 `control.db` 之前）；② `ControlPlaneApp::external_sessions_list`、`ControlPlaneApp::external_session_preview` 与 `ControlPlaneApp::external_session_prompt`（必须在 `find_or_register_external_session` 写库之前）；③ `ControlPlaneApp::session_prompt`（在 `ensure_session_ready` 与 `blob_lease.claim_for_session` 转正临时附件之前先解析会话 `harness_id` 并校验熔断态，避免失败后误转正附件）；④ `SessionActor::handle_prompt` 与 `SessionActor::handle_resume_only`（在 `ensure_harness_ready` 之前且**不依赖 `self.harness.is_none()`**，保证同 `harness_id` 已驻留内存的旧句柄会话同样被立即阻断）。

### 3. 本地 Harness 配置持久化与环境变量净化（`crates/host`）

- **持久化方案选型**：
  - 方案 A（采纳）：写入宿主私有非备份配置文件 `data_dir/harness-config.json`（临时文件 + `flush` + 原子重命名），仅保存 `harness_id -> { enabled, custom_program, max_concurrent_processes }`。理由：可执行文件路径属于本机强相关状态，放入 `control.db` 会在跨机 `auri backup restore` 时带入失效路径；`harness-config.json` 天然与节点本地目录绑定且不引入控制面库表结构迁移风险。
  - 方案 B（弃用）：扩充 `control.db` v5 表字段。跨机恢复后路径失效且需额外过滤清理。
- **内置 `agy` 默认规格与路径解析**：
  - 内置已知 Harness 列表：`codex`、`pi`、`agy`。
  - `HarnessRegistryConfig::from_lookup` 支持 `AURIGA_AGY_ACP_CMD` 与 `AURIGA_AGY_ACP_ARGS`（若配置 `AURIGA_AGY_ACP_CMD` 且未显式指定 `AURIGA_AGY_ACP_ARGS`，默认参数为 `["acp"]`；若测试脚本或专用适配器覆写 `AURIGA_AGY_ACP_ARGS=""` 或具体参数则尊重显式值）。
  - 路径解析优先级：① `harness-config.json` 中非空 `custom_program` → ② 环境变量注册表（`AURIGA_AGY_ACP_CMD` 等）→ ③ 从 `LoginEnvSnapshot` 中按 `PATH` 探测标准可执行名（`agy` 自动附加固定参数 `["acp"]`）。
  - **Windows 无 Shell 原生可执行边界**：`crates/platform/src/process.rs` 严格直接以 `lpApplicationName` 调用 Win32 `CreateProcessW`（严禁经 `cmd /c` 隐式拼接）。因此在 Windows 平台，`HostHarnessAdapter` 与 `auri doctor` 统一拒斥 `.cmd` / `.bat` 批处理包装脚本：① 在 `harness_config_update`、`AURIGA_AGY_ACP_CMD` 与运行时启动前若目标路径扩展名为 `.cmd`/`.bat`（不区分大小写）明确返回 `ContractErrorCategory::InvalidRequest`（提示须配置原生 `.exe` 二进制）；② 在基于 `LoginEnvSnapshot::probe_paths` 执行 `PATH` 自动发现时，宿主与 `auri doctor` 在 Windows 下仅认可原生可执行文件（过滤掉 `.cmd`/`.bat`），确保 `doctor` 的 `binary_found` 与实际可拉起能力严格一致、不出现误报可用。
  - **零凭证与环境净化**：`ManagedProcessSpec` 仅继承已过滤掉本机 IPC 线索的 `LoginEnvSnapshot`；`harness-config.json` 严格禁止写入任何 Token/Cookie/认证路径字段；任何代码路径绝不打开 `~/.config/antigravity` 或 `~/.gemini/antigravity-cli`。

### 4. 下行错误采集、并发门控、只读 Singleflight、熔断器与子代理护栏

- **驱动层错误与 `stderr` 尾缓冲采集（`crates/harness-driver/src/connection.rs`）**：
  - 在 `Transport` 中将原有 `stderr_seen: AtomicBool` 升级为受 `std::sync::Mutex` 保护的有界 `stderr_tail: VecDeque<u8>`（硬上限 `4096` 字节，超限丢弃头部最旧字节只留尾部诊断）以及 `stderr_done: AtomicBool` 完成标志；`spawn_stderr_reader_thread` 读取非空字节流追加进 `stderr_tail`，退出循环前更新完成标志。
  - `acp-stdout-reader` 在退出读循环后、调用 `transport.fail_pending()` 前，若 `stderr` 尚未完成，通过有界短等待（例如最多 `50ms` 短间隔自旋/等待完成标志）排空 `stderr` 尾缓冲，避免“子进程向 `stderr` 输出 `401`/`403`/`429` 后立即退出导致的 `stderr` 摘要丢失竞态”。
  - `map_rpc_error` 仅在驱动内存态检查对端 `error.message`（或由 `fail_pending` 读取短等待排空后的 `stderr_tail`），结合 `rpc_code` 提取结构化风险枚举 `Option<AcpRiskSignal>`（`AuthRequired` / `TosRestricted` / `QuotaExhausted`）并附着归一化安全标签；原始自由文本随即丢弃，绝不存入 `AcpDriverError` 可格式化字段或透出至 `Display`/`Debug`，从源头防止无固定前缀的合成机密（如 `ACP-006` 回归用例）外泄。
- **按 `harness_id` 单一并发门控状态（`HarnessConcurrencyGate`）**：
  - `agy` 默认并发上限 `2`，配置输入强钳制至 `1..=3`（`codex`/`pi` 默认 `8`，可配 `1..=16`）。
  - 每个 `harness_id` 对应单一共享 `Arc<HarnessLimiterState>`（内含 `std::sync::Mutex<GateState { limit: u32, active: u32 }>` 与 `Arc<tokio::sync::Notify>`），**禁止通过替换新 `Semaphore` 实例来动态调限**。
  - 申请准入时循环创建 `Notified` 并检查 `state.active < state.limit`；若满足则原子递增 `state.active` 并颁发绑定该 `Arc<HarnessLimiterState>` 的 RAII `ConcurrencyPermit`（`Drop` 时在锁内递减 `active` 并调用 `notify.notify_waiters()`）。动态通过 `harness_config_update` 调高或调低 `limit` 时，仅更新锁内 `limit` 并唤醒等待者，保证任意时刻在途真实受管进程数严格满足 `active <= limit`（调低时在旧会话退出归还前绝不再准入超额新进程）。
  - **生命周期绑定**：只读操作在 `conn.shutdown().await` 完成后释放 `ConcurrencyPermit`；长生命周期活跃会话必须将 `ConcurrencyPermit` 移动到 `AcpSessionPump` 内部并在 `close_connection(&pump_conn).await` 彻底回收进程树之后才释放，确保 `active_processes` 真实反映存活子进程数。
  - 获取门控许可带有限超时（复用 `request_timeout`），超时则返回 `ContractErrorCategory::InternalUnavailable`，防止永久死锁。
- **只读 `ReadOnlySingleflight`**：
  - 分别对 `(ListExternal, harness_id, workspace_path, cursor)` 与 `(PreviewExternal, harness_id, workspace_path, native_session_id)` 建表；使用 `tokio::sync::watch::channel<Option<Result<T, ContractErrorCategory>>>` 在 `std::sync::Mutex` 内原子查找/插入，Leader 带 `Drop` 守卫以防取消/panic 时卡死全部 Follower（Leader 失败或取消时广播错误并清理槽位）。
  - 只读操作完成后立即关闭底层 `AcpConnection` 并回收受管进程树后再释放并发许可；`HeadlessHost::shutdown()` 的 `CancellationToken` 与适配器的只读超时并行取消。
- **风控熔断器（`HarnessCircuitBreaker`）与白名单脱敏输出**：
  - 在宿主层将 `AcpDriverError` 文本先经 `crate::logging::redact_sensitive_text` 脱敏，再送入 `classify_risk_signal(rpc_code: Option<i64>, text: &str)` 判定：
    - `AuthRequired`：`rpc_code == Some(401)` 或匹配 `401`、`unauthorized`、`unauthenticated`、`not logged in`、`auth required`；
    - `TosRestricted`：`rpc_code == Some(403)` 或匹配 `403`、`terms of service`、`tos`、`restricted`、`suspended`、`forbidden`、`account disabled`；
    - `QuotaExhausted`：`rpc_code == Some(429)` 或匹配 `429`、`quota`、`rate limit`、`too many requests`、`resource_exhausted`、`exhausted`；
    - 显式排除 `-32601`（`CapabilityUnsupported`）、`ProtocolIncompatible`、普通超时或用户取消，避免误熔断。
  - **零自由文本泄漏铁律**：原始 `error.message` / `stderr_summary` 仅在宿主内存内用于上述枚举分类后即丢弃；`HarnessRuntimeConfigItem.circuit_detail`、上行 `CommandOutcome::Err.message` 与 `tracing` 日志**仅写入归一化白名单安全描述**（如 `"检测到未认证错误 (401)，已开启风控熔断"` / `"检测到条款或账号限制 (403/ToS)，已开启风控熔断"` / `"检测到配额或速率限制 (429)，已开启风控熔断"`），绝不将未脱敏或无固定前缀的自由文本透出到外部接口或日志。
  - 触发熔断时切换为 `Open` 状态并记录 `opened_at_ms`，仅能通过本机管理员调用 `harness_circuit_reset` 恢复 `Closed`。
- **子代理委派深度与速率限制**：
  - 在 `NativeSessionRoute` 为单根会话树维护 `subagent_parents: HashMap<String, String>`、默认最大深度 `MAX_SUBAGENT_DELEGATION_DEPTH = 3` 与固定时间窗委派计数（例如每 `10s` 至多 `16` 次新子代理委派）。超过深度或速率的 `subagent_update` 通知立即拒绝建立子会话路由并写入脱敏 `tracing::warn!`，不触发错误流污染或破坏根会话。

### 5. `auri doctor` 与前端工作台扩展

- **`auri doctor`（`crates/host/src/bin/auri.rs` & `crates/host/src/runtime.rs`）**：
  - 默认探测列表为 `["codex", "pi", "agy"]`；在线模式合并 `HostDoctor` 返回的完整 `harnesses` 数组，离线模式按相同结构生成纯本地静态探测与部署合规建议（远程网关未开或本机命令行默认为 `LocalSingleTenant`；当检测到远程无头环境标识如 `SSH_CONNECTION`/`SSH_TTY` 且无本机显式覆盖或宿主已开启 `remote_gateway` 时提示 `RemoteHeadlessByokRecommended`）。
  - 支持 `--probe-acp` 显式单次握手探针：熔断开启态直接跳过并标记 `acp_probe_ok = Some(false)`；否则以有界超时拉起 `initialize` 采集 `agentInfo` 版本摘要并立即 `shutdown()` 回收进程树。
- **桌面工作台（`clients/apps/desktop-workbench`）**：
  - 在 `DesktopWorkbenchApp.tsx` 与 `ExternalSessionsPanel.tsx` 与 `HostOpsPanel.tsx` 的预设下拉列表增加 `{ value: "agy", label: "Antigravity (agy)" }`。
  - 在 `HostOpsPanel.tsx`（由 `canManage()` 守卫，确保 `remote_client`/`remote_notifier` 不可见）新增「本地节点 Harness 与风控护栏」卡片：
    - 列出 `codex`、`pi`、`agy` 状态与 `agy` 配置表单（启用复选框、自定义二进制路径输入框、并发上限受控 `SelectField`（仅 `1` / `2` / `3`）、保存按钮）；
    - 展示合规提示（零凭证读取、官方 `agy` CLI 独立登录说明，以及 `remoteStatus()?.enabled` 或 `deploymentAdvisory === "remote_headless_byok_recommended"` 时的商业 API Key BYOK 引导）；
    - 当任意 Harness 处于 `circuitState === "open"` 时，在 `HostOpsPanel` 与本机主工作台顶部区域展示风控熔断警告横幅及受控「手动重置熔断」按钮（点击调用 `harness_circuit_reset` 并通过共享信号/回调同步刷新 `DesktopWorkbenchApp` 与 `HostOpsPanel` 状态）；顶部横幅与 `harness_config_list` 查询必须严格守卫 `canManage() && localHostTransport() !== null`，防止多节点切至远程 `remote_client` 时泄露入口或误发指令。
  - 扩展 `HostOpsPanel` 中 `host_doctor` 输出区域与 `ops-helpers.ts`，将 `harnesses` 及嵌套 `HarnessDoctorEntry` 字段纳入 `ALLOWED_DOCTOR_KEYS` 白名单校验与格式化展示，保持 `validateDoctorRedaction` 全量通过。

## Risks / Trade-offs

- **[本机缺少真实 `agy` 二进制导致未知协议方言细微差异] → 缓解措施**：严格遵循标准 ACP v2/v1 协议解析并保留 `Box<RawValue>` 未知扩展字段与原始能力；预留 `#[ignore]` 真实 `agy acp` L6 探针测试，待用户本地安装 `agy` 后可直接运行核验。
- **[Windows 命令行包装脚本（`.cmd`/`.bat`）无法由原生 `CreateProcessW` 拉起] → 缓解措施**：严守无 Shell 红线（绝不经 `cmd /c` 拼接），在路径配置校验、环境变量注册表与 `auri doctor` Windows 探测过滤中一致拒斥 `.cmd`/`.bat` 并提示提供原生 `.exe` 可执行路径，杜绝 `doctor` 报可用而运行时失败的假阳性。
- **[`HostOpsPanel` 增加 Harness 配置卡片后在窄视口触发垂直/水平溢出] → 缓解措施**：沿用现有 `.ops-card` 与 `.ops-kv-list` 响应式布局并控制文案换行，通过 Playwright `chromium` + `webkit` 窄视口像素级溢出门禁硬校验。
