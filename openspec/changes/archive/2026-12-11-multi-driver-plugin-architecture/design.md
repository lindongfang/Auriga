# Design

## Context

`proposal.md` 已明确本次重构的动机、成功判据（`SC1`..`SC6`）与非目标边界。在基线分支 `acp_codex_driver_split`（`de199de8`）上，静态二分选路框架已经就位：命中 `DriverPluginRegistry` 的 `harness_id` 走对应原生插件，未命中者统一走通用 `AcpBackend`，且运行期严格禁止跨轨暗中降级。但实现层面仍存在四类遗留耦合：

1. **自描述能力不完整**：`HarnessDriverPlugin` 仅暴露 `descriptor()` 与 `backend()`，导致内置清单顺序（`BUILTIN_HARNESS_IDS` / `builtin_descriptors`）、注册兜底判定（`mod.rs:493` 与 `probe_harness.rs`）、存储账单目录探测（`storage_ops.rs`）、宿主启动清理（`runtime.rs` 直接调用 `sweep_orphan_codex_attachments`）、环境变量配置（`HeadlessHostConfig.codex_daemon_idle_sleep_timeout`）与原生会话 ID 保留前缀（`spi.rs` `NATIVE_TRACK_PREFIXES`）仍硬编码散落在宿主共享层。
2. **方言实现渗漏到共享模块**：`blob_bridge.rs`（1492 行）混入 `CODEX_DEFAULT`、`CodexAttachmentTempDir`、`turn/start` 帧长校验与孤儿清扫；`crates/harness-driver/src/elicitation.rs` 混入 Codex `requestUserInput` 与 ACP 线结构；`crates/harness-driver/src/error.rs` 混入 Codex `ACTIVE_TURN_NOT_STEERABLE_SAFE_MESSAGE` 常量与判定方法。
3. **巨型单文件与重复会话骨架**：`drivers/codex_app_server_backend.rs`（5550 行）与 `drivers/acp_backend.rs`（3557 行）各自独立实现了看门狗接线、审批/提问路由、子 Agent 登记、附件校验与 `PumpFailure` 错误映射（`acp_backend.rs` 内另有 7 处 `connect_acp` 周围的取消/关闭胶水）；`watchdog.rs:232-243` 的 `TurnIdleWatchdog::timeout_error` 已失去全部调用方但仍残留在源码中。
4. **缺少反回流护栏**：仓库目前虽有防私加启动参数护栏，但尚无 CI 静态规则阻止新引入原生驱动字面量回流到宿主共享层或禁止方言模块横向耦合。

分析现有两大后端的结构差异可见，多驱动变化严格沿着两条正交轴展开：**协议方言（Protocol Dialect）**与**进程拓扑（Process Topology）**，由此决定了下面的三层组合设计。

## Goals / Non-Goals

**Goals:**

- **G1（唯一事实来源）**：通过扩展 `HarnessDriverPlugin` 与独立的 `DriverPluginRegistry`（`registry.rs`），将插件身份、原生会话前缀、宿主启动初始化钩子与通用插件运行参数全部收归插件自描述，彻底清除宿主共享层的 `"codex"` 字面量硬编码。
- **G2（正交拆解 + 组合内核）**：按桥接边界分离 `topology/`（进程获取与回收）与 `drivers/`（协议方言适配），通过 `kernel/` 抽离可组合共享会话构件，避免复制 3000+ 行会话骨架。
- **G3（物理闭合 + 死代码清零）**：将 L2 `auriga-harness-driver` 与 L3 `crates/host/src/harness_adapter` 按方言物理拆层落位，吸收 `blob_bridge.rs` 专属逻辑并清除 `TurnIdleWatchdog::timeout_error` 与旧巨型单文件。
- **G4（护栏固化 + 零行为回归）**：在 `harness_governance_rules.rs` 落地原生插件字面量隔离与同层禁横向互引静态护栏，更新架构文档，确保所有下行交互与 `docs/architecture/harness.md` 100% 回归等价。

**Non-Goals:**

- 不抽出跨驱动泛型模板 `SessionPump<D: DialectAdapter>`（遵循“三次法则”，待第三个原生驱动落地后复评）。
- 不把 `SharedCodexDaemon` 提前泛型化为通用多驱动 `SharedServerTopology`（仅在 `topology/shared_server.rs` 声明窄契约与空置休眠参数归一化，具体多路复用实现保留在 `drivers/codex/daemon.rs`）。
- `topology/session_process.rs` 不引入大泛型 trait `SessionProcessTopology` / `ProcessTopology`，改为 3 个接收闭包的普通 `pub(crate)` 组合辅助函数（`resolve_session_launch`、`open_session_or_close`、`run_ephemeral_session_op`）与 `ResolvedSessionLaunch`。
- 不引入动态库/WASM 插件、不引入 `inventory`/`linkme` 编译期自动注册依赖、不修改 `Cargo.lock`。
- 不拆分 `HarnessDriverBackend` / `HarnessSessionHandle` 可选能力 trait、不为存量 ACP 会话 ID 强加 `acp:` 前缀、不新增 Pi/Claude 真实协议实现。

## Decisions

### D1：三层设计模式组合与拒绝的备选方案

| 层次 | 采用模式 | 核心职责 | 明确拒绝的备选方案与取舍理由 |
|---|---|---|---|
| **第 1 层：选路与元数据** | **Plugin / Registry（唯一事实来源）** | 在 `builtin_plugin_registry()` 显式代码注册逻辑插件；宿主通过注册表推导内置插件集合、原生前缀与启动钩子 | 拒绝 `inventory`/`linkme` 自动注册（新增依赖、审计分散）；拒绝 dylib/WASM（无稳定 Rust ABI、扩大安全与沙箱面） |
| **第 2 层：拓扑与方言** | **Bridge（桥接模式）** | 拆开“连接生命周期（`topology/session_process.rs` 3 个闭包 helper + `topology/shared_server.rs` 窄契约）”与“协议方言”，避免 `N` 种方言 × `2` 种拓扑组合爆炸 | 拒绝继承式基类/大泛型 `ProcessTopology` trait（闭包 helper 零样板且未来外包 trait 成本极低）；拒绝责任链自动降级（严禁违反 `ADR-0028` 在原生失败时暗中切换 ACP） |
| **第 3 层：会话执行骨架** | **Anti-Corruption Layer + Composition（方言适配器 + 组合内核）** | 各方言模块负责把原生消息与扩展字段无损翻译为上行 `HarnessStreamEvent` / 审批选项；看门狗、审批归一化、子 Agent 登记、中立附件守卫与取消/关闭时序下沉到 `kernel/` 组合复用 | 暂不采用 Template Method 泛型 `SessionPump<D>`（ACP v1/v2 与 Codex 多路线程流差异仍大，两份样本硬抽易过度抽象）；暂不采用 Extension Object 拆分可选能力 trait（当前驱动数量少，`CapabilityUnsupported` 默认语义足够简洁且不惊动 `auriga-control-plane` 端口） |

### D2：冻结的 Plugin SPI、注册表与宿主启动契约（WP2）

#### 1. `spi.rs` 扩展结构与方法签名

```rust
/// 宿主持有 `host.lock` 后触发插件一次性启动准备的只读上下文。
#[derive(Clone, Copy, Debug)]
pub struct HostStartContext<'a> {
    /// 宿主实例独占的数据根目录（例如用于清扫崩溃残留的运行时临时副本）。
    pub data_dir: &'a Path,
}

/// 共享守护全路由空置自动休眠覆盖策略（用于替代含糊的嵌套 `Option`）。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum SharedDaemonIdleSleepOverride {
    /// 未提供外部覆盖，由插件自行读取其环境变量及默认策略。
    #[default]
    Inherit,
    /// 外部显式覆盖为空置指定时长后休眠（零时长在插件/拓扑归一化阶段等价关闭）。
    After(Duration),
    /// 外部显式关闭自动休眠。
    Disabled,
}

/// 宿主运行时向插件下发的通用可选选项（零厂商专属字段）。
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct PluginHostOptions {
    /// 共享守护全路由空置自动休眠阈值覆盖策略。
    pub shared_daemon_idle_sleep_timeout: SharedDaemonIdleSleepOverride,
}
```

在 `HarnessDriverPlugin` trait 中新增三个带保守默认实现的方法（保持自定义测试插件零样板成本）：

```rust
pub trait HarnessDriverPlugin: Send + Sync {
    // 既有方法：harness_id / display_name / descriptor / backend
    /// 本原生轨道签发会话 ID 的保留前缀（如 `Some("codex-thread:")`），用于跨轨隔离校验。
    fn native_session_prefix(&self) -> Option<&'static str> { None }
    /// 宿主成功获取独占 `host.lock` 且尚未装配活跃会话时执行的一次性启动清理钩子。
    fn on_host_start(&self, _ctx: &HostStartContext<'_>) {}
    /// 在构建或更新适配器阶段下发通用宿主选项（非共享守护插件直接忽略）。
    fn apply_host_options(&self, _opts: &PluginHostOptions) {}
}
```

`StaticDriverPlugin`（用于 `register_native_backend` 与测试）新增可选 `native_session_prefix: Option<&'static str>` 及 `with_native_session_prefix(...)` builder，不覆盖宿主/Codex 启动钩子。

#### 2. 宿主启动时序与 `HeadlessHostConfig` 通用化（`runtime.rs`）

- `HeadlessHostConfig` 将公开字段 `pub codex_daemon_idle_sleep_timeout: Option<Duration>` 替换为命名三态覆写字段：
  `pub shared_daemon_idle_sleep_timeout: SharedDaemonIdleSleepOverride`（默认 `SharedDaemonIdleSleepOverride::Inherit`，即保持各插件自行读取环境变量的既有语义；当测试或调用方传入 `After(d)` / `Disabled` 时，原样透传给 `apply_plugin_host_options`）。
- 内部 `build_harness_and_env` 接收 `SharedDaemonIdleSleepOverride`，通过 `HostHarnessAdapter::with_plugin_host_options(PluginHostOptions { shared_daemon_idle_sleep_timeout })` 统一下发；`CodexDriverPlugin` 提供纯注入构造器 `from_env_lookup(commands, lookup)`（`new(commands)` 委托读 `std::env::var` 解析 `AURIGA_CODEX_DAEMON_IDLE_SLEEP_SECS`，默认 `1800s`），并在 `apply_host_options` 收到 `After(d)` 时经 `topology::shared_server` 归一化为零时长 `None` / 非零 `Some(d)` 后调用固有方法 `CodexAppServerBackend::set_idle_sleep_timeout(...)`，收到 `Disabled` 时传入 `None`，收到 `Inherit` 时保留构造期策略不变。
- 为保持内部测试兼容性，保留 `HostHarnessAdapter::with_shared_daemon_idle_sleep_timeout(self, timeout: Option<Duration>) -> Self` 委托映射给 `with_plugin_host_options`（非零 `Some(d)` 映射为 `After(d)`，`None` 或零时长映射为 `Disabled`）。
- `runtime.rs` 启动顺序调整与安全不变量核验：
  - 原先：`init_host_persistence` 在持有 `DirectoryLock` 后立即调用 `sweep_orphan_codex_attachments(&config.paths.data_dir)`。
  - 重构后：`init_host_persistence` 仅负责目录准备、取得 `DirectoryLock` 与持久化存储初始化（不再直接引用任何 Codex 清扫函数）；随后构造 `harness_adapter`（同步完成 `with_plugin_host_options`），在**调用 `assemble_host_control_plane` 装配控制面之前**执行 `harness_adapter.notify_host_started(&HostStartContext { data_dir: &config.paths.data_dir })`。由于此时 `DirectoryLock` 已持久化锁定、尚未启动本机/远程监听端口且零控制面会话存在，严守“持锁且零活跃会话前清扫残余临时附件”的并发安全边界。

#### 3. 唯一事实来源与去硬编码

- `crates/host/src/harness_adapter/registry.rs` 承载 `DriverPluginRegistry`：
  - `unique_plugins(&self) -> Vec<Arc<dyn HarnessDriverPlugin>>`（按 `BTreeMap` 字典序遍历并用 `Arc::as_ptr(p) as *const ()` 数据地址去重，规避宽指针 metadata 差异）
  - `registered_native_prefixes(&self) -> Vec<&'static str>`（收集全部已注册插件声明的 `native_session_prefix()`，去重）
- **`HarnessDescriptor::native_storage_dir_spec()` 与 `storage_ops.rs` 解耦**：
  - `HarnessDescriptor` 新增纯元数据默认方法 `fn native_storage_dir_spec(&self) -> Option<(&'static str, &'static str)> { None }`（返回 `(环境变量名, 默认用户家目录相对子目录)`，零 IO）。`CodexDescriptor` 返回 `Some(("CODEX_HOME", ".codex"))`，`PiDescriptor` 返回 `Some(("PI_CODING_AGENT_DIR", ".pi"))`。
  - `crates/host/src/storage_ops.rs` 的 `collect_native_harness_storage_refs()` 遍历 `drivers::builtin_catalog_descriptors()` 推导全部 `(harness_id, env_var, default_subdir)`，彻底清除 `"codex"` / `"pi"` / `"CODEX_HOME"` / `".codex"` 硬编码（零生产白名单豁免）。
- **内置目录顺序推导与 `descriptor.rs` 收缩**：
  - `descriptor.rs` 移除 `CodexDescriptor`、`CODEX_DESCRIPTOR` 与静态三元列表 `builtin_descriptors()`；提供 `pub fn declarative_builtin_descriptors() -> [&'static dyn HarnessDescriptor; 2]`（仅含 `PiDescriptor` 与 `AgyDescriptor`），并将 `descriptor_for` 收缩重命名为 `pub fn declarative_descriptor_for(harness_id: &str) -> Box<dyn HarnessDescriptor>`（仅解析声明式 ACP，`drivers/codex/` 内部两处命令解析直接使用 `CodexDescriptor`，避免静默退回 `GenericAcpDescriptor`）。
  - `drivers/mod.rs` 暴露 `pub fn builtin_plugin_registry(...)`、`pub fn builtin_plugin_ids() -> Vec<String>` 与 `pub fn builtin_catalog_descriptors() -> Vec<Arc<dyn HarnessDescriptor>>`（先放内置插件描述符，再按 `harness_id` 去重追加 `declarative_builtin_descriptors()`，精确保持默认顺序 `["codex", "pi", "agy"]`）。
  - `HostHarnessAdapter::catalog_harness_ids(&self)` 以 `drivers::builtin_catalog_descriptors()` 为首段，再追加 `self.plugin_registry.plugin_ids()` 中的其余 ID（防止字典序早于 `"pi"` 的自定义测试插件插队），`HarnessRegistryConfig::from_lookup`（`mod.rs:99`）同步改遍历 `drivers::builtin_catalog_descriptors()`。
- **`harness_guardrails.rs` 去重**：删除 `pub const BUILTIN_HARNESS_IDS: &[&str] = &["codex", "pi", "agy"]`；`HarnessRuntimeStore::integrated_harness_ids_in_order(&self, preferred_order: &[String])` 与 `ordered_harness_ids_in_order(&self, preferred_order: &[String])` 按调用方传入的唯一来源顺序排列，消费注册表与目录推导顺序。
- **`mod.rs:493` 与 `probe_harness.rs` 去硬编码**：
  - `HostHarnessAdapter::register_native_backend` 先查当前注册表是否已有 `existing = self.plugin_registry.get(&trimmed)`：若命中，经内部 `struct PluginDescriptorProxy(Arc<dyn HarnessDriverPlugin>)`（完整转发 `HarnessDescriptor` 全部 trait 方法，避免依赖不返回 `Arc` 的 `&dyn HarnessDescriptor`）复用描述符、读取 `existing.descriptor().native_lifecycle()`，**并强制将 `existing.native_session_prefix()` 继承写入 `StaticDriverPlugin`**（防止覆盖注册后跨轨前缀丢失）；若未命中，则回退 `CustomPluginDescriptor` 与 `declarative_descriptor_for(&trimmed).native_lifecycle()`。
  - `probe_harness.rs` 使用 `drivers::builtin_plugin_ids()` 替代第 509 行与第 570 行的 `hid == "codex"`；第 95、106–107、162、164–165、167–168、212、468–469、472、474 行分散离线模拟样本字面量全部收拢至顶部成对起止标记夹具常量区块（`// harness-governance:allow-probe-fixtures-start` .. `// harness-governance:allow-probe-fixtures-end`）并改为常量引用。
- **动态跨轨前缀隔离（`spi.rs`）**：
  - `spi.rs` 移除 `"codex-thread:"` 字面量，重命名为 `RESERVED_FOREIGN_NATIVE_PREFIXES: &[&str] = &["auriga-native:", "pi-rpc:", "claude-stream:"]`。
  - 原地替换为 `pub fn validate_native_session_track_isolation_with_prefixes(track: DriverTrack, native_session_id: &str, registered_native_prefixes: &[&str]) -> Result<(), ContractErrorCategory>`：对 `StandardAcp` 轨拒绝命中 `registered_native_prefixes` 或 `RESERVED_FOREIGN_NATIVE_PREFIXES` 的 ID；对 `Native` 轨维持拒绝显式 `"acp:"` 前缀。同步更新 `mod.rs` 全部 5 处调用，**不保留**传 `&[]` 的旧 2 参数公开包装（杜绝失败开放）。

### D3：共享内核构件 `kernel/` 与进程拓扑 `topology/` 边界（WP3）

在 `crates/host/src/harness_adapter/` 下建立两个共享内聚层：

| 子目录/文件 | 归属职责 | 来源与清理动作 |
|---|---|---|
| `kernel/watchdog.rs` | 回合流式空闲软提示看门狗（`TurnIdleWatchdog` 等） | 迁自旧 `watchdog.rs`，**删除死代码 `TurnIdleWatchdog::timeout_error`** |
| `kernel/approvals.rs` | 归一化提问转换（`driver_questions_to_wire`、`harness_decision_to_driver`）与审批/提问回调并发取消守卫辅助 | 迁自 `spi.rs` 末尾与两后端重复的路由封装辅助 |
| `kernel/subagents.rs` | 通用子 Agent 登记去重与活动状态查询辅助（保留各后端扩展字段） | 提取自两后端重复的 `SubagentRegistration` / `SubagentEntry` 登记查询逻辑 |
| `kernel/attachments.rs` | 协议中立 `BlobPromptBudget`（仅 `ACP_DEFAULT` / 通用预算）、`AttachmentAccessGuard`、`TranscriptAttachmentGuard`、`validate_and_open_claimed_attachment`、`read_bounded_inline_bytes`、`to_raw_value_block` 与 `build_text_prompt_block` 等路径/大小/安全校验辅助 | 迁自旧 `blob_bridge.rs` 协议中立部分并保留 `pub(crate)`/`pub` 供 `drivers/acp/` 与 `drivers/codex/` 复用（严禁复制到 `drivers/codex/attachments.rs`）；**不含任何 Codex 预算常量与 `localImage` 临时目录逻辑** |
| `kernel/lifecycle.rs` | `PumpFailure` 统一归一化结构、软取消后带超时宽限强杀辅助与 `ManagedProcess` 退场保护 | 提取自 `acp_backend` 与 `codex_app_server_backend` 重复的 `PumpFailure` 与进程收口辅助 |
| `topology/session_process.rs` | 提供 `ResolvedSessionLaunch` 与 3 个接收闭包的普通 `pub(crate)` 组合辅助函数（`resolve_session_launch`、`open_session_or_close`、`run_ephemeral_session_op`），内部用 `BoxFuture` + `for<'a> FnOnce(&'a mut C)` 监听 `shutdown` 并在失败/取消/完成时释放借用后确定性调用 `close` | 替代大泛型 trait，直接消除 `acp_backend.rs` 中 `connect_acp` 周围的重复取消/关闭胶水，并供后续单会话驱动零样板复用 |
| `topology/shared_server.rs` | `SharedServer` 节点级共享服务生命周期窄契约与空置休眠参数归一（`normalize_shared_daemon_idle_sleep_timeout`、`parse_shared_daemon_idle_sleep_timeout_env`、`resolve_shared_daemon_idle_sleep_override`）；具体 `SharedCodexDaemon` 实现留驻 `drivers/codex/daemon.rs` | 解耦 `runtime.rs` 与 `drivers/codex/` 的唯一中间配置归一化层 |

### D4：L2 与 L3 物理目录布局与拆层映射（WP1 & WP4）

#### 1. `crates/harness-driver/src/`（L2）

- `elicitation.rs`：仅保留协议中立归一化结构（`DriverElicitationAnswer`、`DriverElicitationDecision`、`DriverElicitationOption`、`DriverElicitationQuestion`）与共用 `pub struct InvalidElicitationParams` 及校验辅助。
- `engines/acp/elicitation.rs`：承载 `AcpElicitationParams`、`AcpElicitationParseOutcome`、`AcpElicitationRequest`、`AcpExplicitOptionWire`、`AcpExplicitQuestionWire`、`pub(crate) enum PendingReverseKind`、`parse_acp_elicitation_params`、`build_acp_elicitation_response_value` 及对应单测。
- `engines/codex_app_server/elicitation.rs`：承载 `CodexUserInputOptionWire`、`CodexUserInputParamsWire`、`CodexUserInputQuestionWire`、`CodexUserInputRequest`、`parse_codex_user_input_params`、`build_codex_user_input_response_value` 及对应单测。
- `engines/codex_app_server/error.rs`：承载 `ACTIVE_TURN_NOT_STEERABLE_SAFE_MESSAGE` 与 `is_codex_active_turn_not_steerable(&DriverError) -> bool`；`src/error.rs` 保持协议中立，移除 Codex 字面量与公开固有方法 `DriverError::is_active_turn_not_steerable`（仓内仅 `codex_app_server_backend.rs:4580` 与 `engines/codex_app_server/connection.rs` 两处调用点同步切换为方言函数，作为公开固有方法迁移唯一例外）。
- `src/lib.rs`：保持既有的 `pub use` 重导出清单不变并重导出 `is_codex_active_turn_not_steerable`，确保下游包及既有集成测试零破坏编译。

#### 2. `crates/host/src/harness_adapter/`（L3）

```
crates/host/src/harness_adapter/
  mod.rs              # HostHarnessAdapter 门面、PluginDescriptorProxy 与 HarnessPort 实现（纯委托注册表/kernel/默认 ACP）
  spi.rs              # DriverTrack, HostStartContext, SharedDaemonIdleSleepOverride, PluginHostOptions, HarnessDriverBackend, HarnessDriverPlugin
  registry.rs         # DriverPluginRegistry（唯一事实来源）
  descriptor.rs       # HarnessDescriptor（含 native_storage_dir_spec）, NativeLifecycle, PiDescriptor, AgyDescriptor, GenericAcpDescriptor
  kernel/             # mod.rs, watchdog.rs, approvals.rs, subagents.rs, attachments.rs, lifecycle.rs
  topology/           # mod.rs, session_process.rs, shared_server.rs
  drivers/
    mod.rs            # pub builtin_plugin_registry(), pub builtin_plugin_ids(), pub builtin_catalog_descriptors()
    acp/              # mod.rs, backend.rs, session.rs, dialect.rs, preview.rs, approvals.rs
    codex/            # mod.rs, plugin.rs, descriptor.rs, config_toml.rs, daemon.rs, session.rs,
                      # attachments.rs (含 CODEX_DEFAULT, CodexAttachmentTempDir, sweep_orphan_codex_attachments),
                      # approvals.rs, preview.rs
```

旧单文件 `drivers/acp_backend.rs`、`drivers/codex_app_server_backend.rs`、`blob_bridge.rs` 与 `watchdog.rs` 全部移除，仓内测试直接更新至上述新模块路径（不留长期转发垫片，防止形成双重路径漂移）。

### D5：CI 静态硬护栏规则与白名单（WP5）

在 `crates/host/tests/harness_governance_rules.rs` 中复用既有词法剥离器（`strip_rust_comments`、`strip_cfg_test_items`、`extract_rust_string_literals`）追加两条独立静态测试及各自正负向自检：

1. **`host_sources_isolate_registered_native_plugin_literals`**：
   - 调用公开工厂 `auriga_host::harness_adapter::drivers::builtin_plugin_registry(...)` 动态收集已注册原生插件（当前为 `["codex"]`），并对每个插件生成禁止逃逸字面量特征集：
     - 精确插件 ID 字面量（大小写不敏感精确匹配，如 `"codex"` / `"Codex"`，避免误杀无关英文复合词）；
     - 插件声明的 `native_session_prefix()`（子串/前缀匹配，如 `"codex-thread:"`）；
     - 对应专属环境变量前缀（`format!("AURIGA_{}_", id.to_ascii_uppercase())` 前缀/子串匹配，如 `"AURIGA_CODEX_"`）；
     - `descriptor().native_storage_dir_spec()` 返回的 `(env_var, dot_dir)` 精确匹配（如 `"CODEX_HOME"` 与 `".codex"`）。
   - 扫描 `crates/host/src/**/*.rs` 经 `extract_rust_string_literals` 提取的生产字符串字面量（跳过注释与 `#[cfg(test)]`；`drivers/mod.rs` 仅含 Rust 模块/类型标识符，无需豁免），**零业务模块白名单，白名单仅限**：
     - `crates/host/src/harness_adapter/drivers/<id>/**`（该驱动独占实现目录）；
     - `crates/host/src/probe_harness.rs` 中严格成对出现且闭合的 `// harness-governance:allow-probe-fixtures-start` .. `// harness-governance:allow-probe-fixtures-end` 模拟探针夹具常量区块（任何其他文件出现该标记或未成对闭合均直接报错）。
2. **`drivers_and_engines_never_cross_import`**：
   - 扫描 `crates/host/src/harness_adapter/drivers/<x>/**/*.rs`：禁止引用兄弟驱动路径 `drivers::<y>`、`crate::harness_adapter::drivers::<y>`、子文件 `super::super::<y>` 与 `mod.rs` 单层 `super::<y>`（`x != y`）。
   - 扫描 `crates/harness-driver/src/engines/<x>/**/*.rs`：禁止引用兄弟引擎路径 `engines::<y>`、`crate::engines::<y>`、子文件 `super::super::<y>` 与 `mod.rs` 单层 `super::<y>`（`x != y`）。
   - 配套正负向自检单测，注入覆盖上述全部 4 种形式的跨模块 `use` 源码字符串验证拦截精确生效。

### D6：架构文档同步（WP5）

- 更新 `docs/architecture/modules.md` 中 L2 `auriga-harness-driver` 与 L3 `crates/host/src/harness_adapter/` 模块结构与职责说明。
- 在 `docs/architecture/decisions.md` 登记 `ADR-0029`（记录三层组合架构、唯一事实来源、组合内核、3 个 `session_process.rs` 闭包 helper、`native_storage_dir_spec()`、静态护栏规则及「新增原生驱动最小触点清单」），并在 `ADR-0023`、`ADR-0026` 与 `ADR-0028` 状态/修订说明中双向互链。

## Risks / Trade-offs

- **`on_host_start` 清理时机从 `init_host_persistence` 微移至 `build_harness_and_env` 后** → 在 `runtime.rs` 中仍处于持有 `DirectoryLock`（`host.lock`）之后、`assemble_host_control_plane` 与网络/IPC 监听接收请求之前，零活跃会话前置不变，且完全消除 `runtime.rs` 对 Codex 模块的编译耦合。
- **过度拆分造成过碎模块或循环可见性** → 强制单向内部依赖：`drivers/* -> {kernel, topology, spi, descriptor}`，`topology -> spi`，`kernel -> spi`，`registry -> {spi, descriptor}`，各子模块仅暴露最小 `pub(super)` / `pub(crate)` 接口，禁止 `kernel` 反向引用 `drivers`。
- **CI 静态字面量护栏误报或遗漏环境变量** → 白名单精确收敛到 `drivers/<id>/` 与 `probe_harness.rs` 探针模拟区块；对于跨层公共错误文本或路径名通过 `plugin_ids()` 与声明前缀动态构建检查列表，并以正负向自检单测防止规则失效或误杀。
- **大量模块搬移导致仓内测试与可见性编译失败** → 保持 `auriga-harness-driver/src/lib.rs` 既有公开 `pub use` 兼容，仅在 `crates/host` 内部同步更新测试导入路径，按 `WP1 -> WP2 -> WP3 -> WP4 -> WP5` 顺序每步独立跑通包级单测后才进入下一步。
- **ACP 会话 ID 无统一 `acp:` 前缀的存量约束** → `StandardAcp` 侧原生会话 ID 格式由外部 CLI 决定且存量数据库无此强制前缀，故维持 `validate_native_session_track_isolation_with_prefixes` 对 `Native` 轨仅拦截显式 `acp:` 前缀、对 `StandardAcp` 轨全量拦截已注册原生前缀与保留前缀的既有设计，不强改存量格式。
- **`SharedServer` 暂不泛型化的未来微调成本** → 在 `topology/shared_server.rs` 先固定空置休眠归一化与状态边界，待第二个需要共享守护进程的原生驱动出现时再抽通用多路池，避免当前只有一个消费者时凭空过度设计。

## 出站启动参数与线缆 JSON 对照表

本变更为纯内部重构，所有下行交互阶段必须对照 `docs/architecture/harness.md` 与重构前基线保持 100% 等价：

| 交互阶段 | 出站启动参数 / 线缆 JSON 载荷 | Observed / Override 隔离与零隐式覆写核验 |
|---|---|---|
| Codex 原生子进程启动 | `["app-server", "--stdio"]`（`CodexDescriptor::default_args`，支持 `AURIGA_CODEX_APP_SERVER_ARGS` 或用户显式非空 `custom_args` 覆盖，拒绝空切片清空最小入口） | 仅含协议最小入口或用户显式非空 `custom_args`，严禁私加 `-c` / `--config` / `--model` / `--sandbox` 等调优或覆写标志 |
| 内置声明式 ACP 子进程启动 | `agy`: `["acp"]`；`pi`: `[]`（支持声明式 `customArgs` 显式覆盖） | 仅含协议最小入口与用户显式配置的 `customArgs`，严禁宿主私加隐藏参数 |
| 自定义声明式 ACP 子进程启动 | `[]`（或用户显式 `customArgs`） | 无默认隐藏标志；原生轨道不接受空 `customArgs` 清空最小入口 |
| 按需前置能力探测 | Codex: 受控中立空工作目录 `<data_dir>/runtime/codex-empty-cwd`（`inherit_parent_env = false`）复用共享守护完成 `initialize`/`initialized` 后单飞 `model/list`（`2s` 超时、`30s` 世代失败冷却）；标准 ACP: 受控中立空工作目录 `<data_dir>/runtime/acp-probe-cwd` 单次 `initialize`（`AURIGA_*` 本机通道环境变量已剥离） | 仅写入只读观测能力缓存，零落盘、不创建空白会话、不污染用户工作区 |
| 新建会话（`start_session_with_config`） | 传入一次绑定的目标 `cwd` 及用户显式非默认初始覆写；未改项与选回默认项一律传 `null` 或省略 | 观测态仅用于 UI 展示，严禁自动转化为建连覆写参数 |
| 常规回合（`turn/start` / `session/prompt`） | 未改维度（`model`、`effort`、`sandboxPolicy`、`approvalPolicy` 等）一律传 `null` 或省略；Codex 附件按预算小光栅图内联 `image` Data URL、超预算光栅图落受控只读 `localImage`、UTF-8 纯文本转为 `[附件 {blob_id}]` `text` 块，且 `TurnStartParams` 的 `cwd`/`approval_policy` 固定为 `None` | 常规回合零隐式覆写，绝不回读本地 `config.toml` 或观测默认值回传下发 |
| 恢复会话（`thread/resume` / `session/resume` / `session/load`） | 仅传目标 `native_session_id`（Codex 剥离 `codex-thread:` 前缀）及 `cwd` 等协议必填定位参数，不带配置覆写字段 | 底层恢复返回的活跃模型/权限仅单向刷新上行 Observed 观测态，严禁回写为 Override 在后续回合回环下发 |
| 反向权限审批与提问卡 | Codex: 原文保留 `availableDecisions` 任意 JSON 决策对象及大整数词法盲透传；ACP: 透传 `PermissionOption` 与规范化 `elicitation` 答案 | 零丢项、不改写底层选项语义、取消/停机安全回写取消响应 |
| Codex 原生线程卸载 | `{"id":<u64>,"method":"thread/unsubscribe","params":{"threadId":...}}`（严格省略 `"jsonrpc"` 头） | 保持无头 JSON-RPC 方言与单会话路由隔离退订，不株连同连接健康会话 |

## Migration Plan

- **运行时与存储**：零数据库迁移、零配置格式升级、零线上契约版本号变化；全部既有环境变量（`AURIGA_CODEX_APP_SERVER_CMD`、`AURIGA_CODEX_APP_SERVER_ARGS`、`AURIGA_CODEX_DAEMON_IDLE_SLEEP_SECS` 及 `AURIGA_<UPPER>_ACP_*`）与历史禁用环境变量忽略行为（`AURIGA_CODEX_DRIVER`、`AURIGA_CODEX_ACP_CMD`）保持 100% 向后兼容。
- **仓内调用迁移**：按 `WP1`→`WP5` 依次切换模块位置并同步更新 `crates/host/src/` 与 `crates/host/tests/` 中的路径与 `HeadlessHostConfig.shared_daemon_idle_sleep_timeout`（`SharedDaemonIdleSleepOverride`）引用，全仓同步一次切换，不留跨多个版本的遗留转发垫片。
- **回滚策略**：本变更为单分支纯代码组织与内部边界重构，零外部状态迁移，若发现回归可直接通过单个 `git revert` 完整回退至基线，无数据损坏风险。

## Open Questions

- 第三个原生驱动（如 Pi `--mode rpc` 或 Claude `stream-json`）接入时，依据三份后端实现评估是否将事件泵抽象为泛型 `SessionPump<D: DialectAdapter>`。
- 第二个需要节点级单进程多路复用的驱动出现时，依据实际共享状态与路由需求将 `drivers/codex/daemon.rs` 中的连接单飞与空置休眠调度提升为通用 `topology/shared_server.rs` 泛型实现。
