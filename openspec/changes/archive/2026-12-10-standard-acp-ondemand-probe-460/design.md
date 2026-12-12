# Design: 标准 ACP 驱动按需单飞前置能力探测与缓存（#460）

## Context

动机与工程目标见 [proposal.md](proposal.md)。当前 `HostHarnessAdapter::snapshot_runtime_configs` 已在 `harness_config_list` 入口为已启用且可执行文件就绪的驱动调用 `backend.refresh_capabilities(&id, &runtime).await`：原生 `CodexAppServerBackend` 已通过共享守护与 `model/list` 实现单飞探测缓存，而通用 `AcpBackend` 仍继承 `spi.rs` 默认空实现（仅能依赖 `auri doctor --probe-acp` 或首次建会话后才填充 `discovered_caps`）。同时，`AcpBackend::probe_single_acp_handshake` 当前仍使用 `std::env::current_dir()` 作为工作目录且未接入停机取消与世代原子保护。

## Goals / Non-Goals

**Goals:**
- 为 `AcpBackend` 实现符合 [Harness 管控原则](../../../../docs/architecture/backend/harness.md) 的按需单飞、世代隔离、失败冷却与零落盘 `initialize` 能力探测缓存；
- 探针及 `doctor` 握手统一使用宿主受控中立空目录 `<data_dir>/runtime/acp-probe-cwd`（纯内存场景回退隔离临时目录并在 `AcpBackend::drop` 清理）；
- 保护同世代内通过 `session/new` 发现的更完整能力列表不被后续空 `initialize` 探针降级覆盖；
- 维持仅 `session/new` 返回候选集的驱动在底层建连（0 轮 `session/prompt`）时零覆写同步观测态。

**Non-Goals:**
- 不在宿主启动期并发拉起全部标准 ACP 进程；
- 不改变 `session_create` 零子进程契约（不在 `session_create` 中提前拉起 `session/new`）；
- 不修改 `crates/harness-driver`、`crates/control-plane` 与 `clients/**` 业务源码。

## Decisions

### D1. 统一受保护状态 `AcpHarnessProbeState` 消除跨锁竞态
- **选择**：将原 `AcpBackend::discovered_caps` 升级为单一 `Arc<RwLock<HashMap<String, AcpHarnessProbeState>>>`，每个 `harness_id` 原子承载 `generation: u64`、`cached: Option<HarnessCapabilities>`、`probed_in_generation: bool` 与 `last_failure_at: Option<Instant>`；外加独立 `probe_singleflight: Arc<SingleflightGroup<(String, u64), ()>>` 与可测试缩时的 `probe_failure_cooldown: Arc<Mutex<Duration>>`（默认 `30s`）。
- **取舍对比**：若分别维护 `generations`、`discovered_caps`、`probe_failures` 三把独立锁，写入时需要小心锁序且存在世代递增与结果写回之间的竞态窗口；合并为单一 `AcpHarnessProbeState` 映射后，`bump_harness_generation`、冷却判定与结果写入均在一次写锁内完成 `state.generation == expected_gen` 原子校验，杜绝旧世代慢探针污染新世代缓存或冷却状态。

### D2. 单飞去重键 `(harness_id, generation)` 与停机取消边界
- **选择**：`SingleflightGroup` 键为 `(String, u64)`（即 `(harness_id, current_gen)`），单次探测超时为 `runtime.request_timeout.min(Duration::from_secs(5))`。
- **关键边界**：
  1. 在 `tokio::select!` 中监听 `runtime.shutdown_token.cancelled()`；一旦宿主进入停机，立即丢弃未完成的 `connect_acp` Future（依赖 `ConnectionIo::drop` 同步终止并回收受管进程组），**不记录失败冷却**并由 `SingleflightLeaderGuard` 唤醒所有 `Follower`；
  2. 若配置解析、拉起或 `initialize` 握手在非停机条件下失败/超时，仅当当前仍处于 `expected_gen` 且 `!probed_in_generation` 时写入 `last_failure_at = Some(Instant::now())`，防止已成功探测过的世代或已被白名单淘汰的旧世代被误冷却；
  3. 仅对 `initialize` 成功完成但返回空能力集标记 `probed_in_generation = true`，使同世代重复 `harness_config_list` 秒回空集而不再拉起进程（直到白名单变更或 `harness_reload_env` 递增世代）。

### D3. 受控中立空目录解析策略（零业务目录污染）
- **选择**：在 `HarnessRuntimeStore` 新增只读 `data_dir(&self) -> Option<&Path>`（从 `config_path.parent()` 解析）；`AcpBackend::resolve_or_create_probe_cwd` 按顺序解析：
  1. `runtime.blobs_dir`（相对路径先拼 `current_dir`）的父目录 `<data_dir>/runtime/acp-probe-cwd`；
  2. `runtime.runtime_store.data_dir()`（相对路径先拼 `current_dir`）拼接 `runtime/acp-probe-cwd`；
  3. 回退 `OnceLock<PathBuf>` 分配的 `<temp_dir>/auriga-acp-probe-cwd-<pid>-<seq>`（在 `AcpBackend::drop` 自动 `remove_dir_all`）。
- **取舍对比**：`HostHarnessAdapter::snapshot_runtime_configs` 在未调用 `with_blobs_dir` 但已调用 `with_data_dir` 的宿主配置下仍需定位到 `<data_dir>`，因此同时支持 `blobs_dir` 与 `runtime_store.data_dir()` 两级推导，彻底避免依赖进程工作目录或业务项目目录。

### D4. 同世代非降级合并与仅 `session/new` 返回候选集驱动衔接
- **选择**：`merge_capabilities_preserving_richer` 在同世代写入时，若新探测 `models` 为空而已有 `cached.models` 非空则保留既有 `models`/`default_model`；同理保留既有非空 `permission_modes`/`default_permission_mode`。
- **依据**：对于只在 `session/new` 响应 `extra` 中返回候选集的 ACP CLI（`initialize` 仅返回空能力），当用户先新建或建连（0 轮 `session/prompt`）发现模型与模式后，若后续执行 `auri doctor --probe-acp` 或同世代空 `initialize` 检查，不应把已发现的可用列表冲回空数组。建连阶段通过 `OpenedHarnessSession::session_capabilities`、`initial_model`、`initial_permission_mode` 经既有 `SessionActor::ensure_harness_ready_with_target_config` 立即推送到 `SessionsSummary` Watch，保持前端零隐式覆写。

## Risks / Trade-offs

- `[现有标准 ACP 模拟桩或 CLI 在无会话时被 harness_config_list 拉起执行 initialize]` → 通过 `Singleflight` + `30s` 失败冷却 + `min(request_timeout, 5s)` 有界超时 + 中立空目录零 `session/new` 隔离风险，且在 `enabled == false` 或未检测到二进制时不拉起任何进程。
- `[Windows 下目录被进程短期占用导致临时兜底目录清理失败]` → 先调用 `close_connection(&conn).await` 确定性等待进程退出并 join I/O 线程，主路径复用持久 `<data_dir>/runtime/acp-probe-cwd` 无需每次删除，仅纯内存回退目录在 `AcpBackend::drop` 执行尽力清理。
- `[不同世代并发触发 refresh_capabilities 时新世代误等老世代]` → `SingleflightGroup` 键包含 `generation`，老世代探测结果写入时校验 `state.generation == expected_gen` 不一致直接丢弃，新世代可直接并发发起独立探针。

## 出站启动参数与线缆 JSON 对照表

| 交互阶段 | 出站启动参数 / 线缆 JSON 载荷 | Observed / Override 隔离与零隐式覆写核验 |
|---|---|---|
| 前置能力探测子进程启动（`AcpBackend::refresh_capabilities` / `probe_single_acp_handshake`） | 仅传协议最小入口（如 `agy` 为 `["acp"]`、其余声明式 ACP 为空或显式 `customArgs`），`cwd` 固定为 `<data_dir>/runtime/acp-probe-cwd` | 零私加 `-c` / `--model` / `--sandbox` 等调优或覆写标志；严格剥离 `AURIGA_LOCAL_IPC_*` 内部线索并原样透传 `LoginEnvSnapshot` |
| 前置探测线缆请求 | 仅发送标准 `initialize`（`protocolVersion: 2`, `info`/`clientInfo`），提取能力后立即关闭 `stdin` 并优雅回收进程组 | **零 `session/new`、零 `session/prompt`**（0 Token 消耗、零原生幽灵会话落盘）；提取值仅写入只读 `discovered_caps` 观测缓存 |
| 常规新建会话与首轮 `session/prompt`（含仅 `session/new` 返回候选集的驱动） | `session/new { cwd, mcpServers? }` 之后若用户未显式偏离探测默认值，零发送 `session/set_model` 与 `session/set_mode`，直接发送 `session/prompt` | 观测态 `initial_model` / `initial_permission_mode` 仅刷新 `SessionsSummary` 与 UI 选择器（`Observed`），`session_create` 等于默认项归 `None`，绝不自动转化为下行覆写参数 |
| 运行期/建连前显式配置切换（`session_config_update`） | 仅针对用户显式更改且非空的维度按单维 Delta 发送 `session/set_model { sessionId, modelId }` 或 `session/set_mode { sessionId, modeId }` | 未修改维度零下发、零回环；`resume / load` 恢复仅反向更新观测态 |
