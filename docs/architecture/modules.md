# 后端模块职责与单向依赖边界

本文定义 Auriga 后端 Rust 工作区 **7 个 Crate** 的模块职责、对外契约与单向依赖隔离边界，以及核心控制面（`auriga-control-plane`）内部的单向目录分层结构。总体拓扑见 [总体系统架构](overview.md)，桌面前端模块见 [前端模块与样式架构](frontend.md)，当前工作区落地进度与演进切片见 [演进路线图](../roadmap.md)。

## 1. 工作区划分原则与依赖方向图

后端按 **「存储事务物理隔离」**、**「平台系统调用与 `unsafe` 隔离」**、**「上下行协议解耦」** 与 **「远程暴露面最小化」** 四条边界组织为单向无环的 7-Crate Cargo Workspace。物理目录保持精简 `crates/<短名>`，Cargo `[package] name` 统一冠以 `auriga-*` 命名空间前缀，管理与应急 CLI 二进制名保持为 `auri`（见 [ADR-0018](decisions.md)，依赖方向由 [workspace_dependency_rules.rs](../../crates/host/tests/workspace_dependency_rules.rs) 基于 `cargo metadata` 在测试期强制守护）：

```mermaid
flowchart BT
  Contract["crates/contract (auriga-contract)<br/>零工作区依赖 | 纯协议契约真源"]
  Platform["crates/platform (auriga-platform)<br/>零工作区依赖 | 三平台系统原语与 unsafe 收口"]

  Driver["crates/harness-driver (auriga-harness-driver)<br/>多协议下行驱动引擎（标准 ACP v1/v2 + 原生方言）"]
  Transcript["crates/transcript (auriga-transcript)<br/>transcript.db 展示快照与 Blob 存储"]
  ControlPlane["crates/control-plane (auriga-control-plane)<br/>核心控制面与共享通信中枢"]
  RemoteGW["crates/remote-gateway (auriga-remote-gateway)<br/>免配证书纯协议远程网关"]

  Host["crates/host (auriga-host)<br/>顶层宿主装配 | Tauri 桌面壳 | auri CLI"]

  Driver --> Platform
  Transcript --> Contract
  Transcript --> Platform
  ControlPlane --> Contract
  RemoteGW --> Contract

  Host --> Contract
  Host --> Platform
  Host --> Driver
  Host --> Transcript
  Host --> ControlPlane
  Host --> RemoteGW
```

**关键依赖铁律**：
1. **`auriga-remote-gateway` 传递闭包严格仅含 `auriga-contract`**：从 Cargo 依赖图根源保证公网/局域网暴露面物理无法触碰能力令牌构造器、平台系统原语或 SQLite 数据库句柄。
2. **`auriga-control-plane` 与 `auriga-transcript` 互不依赖**：核心控制面库（`control.db`）与高频流式展示快照库（`transcript.db`）物理分置，恢复水位读取仅通过 `auriga-host` 适配注入的窄端口协作，快照慢查询或写入异常绝不拖垮控制面安全裁决。
3. **`auriga-harness-driver` 不反向依赖 `auriga-contract`**：下行 Harness 驱动面向标准 ACP 协议演进，上行客户端契约面向多端交互演进，两者在 `auriga-host` 的 `HarnessPort` 适配层转换，杜绝上下行 DTO 绑死。
4. **`auriga-platform` 独占系统调用**：除 `auriga-platform` 外，其余工作区模块禁止直接引入操作系统级 FFI 依赖（如 `windows-sys`）或散落平台条件编译原语。

## 2. 七大后端 Crate 职责详解

### 2.1 `auriga-contract`（[crates/contract](../../crates/contract/Cargo.toml)）
- **核心职责**：跨端通信协议的唯一真源（Single Source of Truth）。承载协议版本常量、首帧 `Hello` / `Welcome` 握手结构、按通道角色对称命名的客户端形态枚举 `ClientKind`（`LocalWorkbench` / `LocalAdminCli` / `RemoteSessionClient` / `RemoteNotifierRelay`，见 [ADR-0018](decisions.md)）、统一帧层判别联合（`ClientFrame` / `ServerFrame`）、强类型指令定义、四种连接权限范围（`AccessScope`：`LocalOwner` / `LocalAdmin` / `RemoteClient` / `RemoteNotifier`）、统一事件定序戳 `TimelineEventStamp`（受 `2^53 - 1` 跨语言安全整数上限约束）、结构化时间线条目模型与公开错误分类。
- **边界红线**：零工作区依赖，零异步运行时、零数据库、零网络与系统调用；通过 `serde` 定义唯一线上 JSON 格式，并在测试期由 `ts-rs` 自动导出 TypeScript 契约防漂移；反序列化忽略未知字段，安全相关枚举未知值一律失败关闭（见 [客户端协议](protocol.md)）。

### 2.2 `auriga-platform`（`crates/platform`）
- **核心职责**：封装 Windows、macOS、Linux 三大操作系统的底层原语，包括宿主本地应用数据目录与日志目录解析（含排除系统云同步标记）、工作区物理路径规范化、系统密钥环与安全硬件保管（DPAPI / Keychain / Secret Service 及 Linux 无头显式 `0600` 降级）、短路径本机 Owner 通道（Named Pipe / 短路径 UDS）与对端操作系统用户/进程核验、非阻塞 `try_lock_exclusive` 文件独占锁、Unix 登录 Shell 环境 `PATH` 安全快照采集、受管子进程组无 Shell 拉起与确定性回收（Job Object / 独立进程组 `-pgid`），以及操作系统真随机启动标识生成。
- **边界红线**：零工作区依赖，不感知 ACP 协议或控制面业务模型；集中收口全仓 `unsafe` 代码块（启用 `unsafe_op_in_unsafe_fn = "deny"`），所有句柄、锁与敏感内存均须具备 RAII 释放或清零守卫（见 [三平台原语与宿主生命周期](platform.md)）。

### 2.3 `auriga-harness-driver`（[crates/harness-driver](../../crates/harness-driver/Cargo.toml)）
- **核心职责**：按 L1 + L2 分层组织的多协议下行驱动运行时（见 [ADR-0023](decisions.md)）：
  1. **L1 传输底座（`src/transport/{spawner,framing,router}`）**：调用 `auriga-platform` 常驻监督线程无 Shell 拉起受管子进程组（清除本机通道线索，注入生效环境快照），提供严格 `\n` 切分且 `4 MiB` 分配前硬上限的 JSONL 分帧器、`WireEnvelopeCodec`（含 `ALLOW_BLANK_LINES` 方言策略开关）、泛化 `RpcCorrelationId::{U64, Str}` 与 `RpcTimeout`、同锁在途反向审批计数 `watch` 以及读线程同步原子钩子 `OnResponseSync`；
  2. **L2 协议方言引擎（`src/engines/acp/`、`src/engines/codex_app_server/`）**：横向平铺各协议方言客户端引擎（标准 ACP v1/v2 与原生 `codex app-server` v2），各自内部物理收口专属 `elicitation.rs` 与 `error.rs` 线结构/错误判定；顶部 `src/elicitation.rs` 与 `src/error.rs` 仅维护协议中立抽象与 `DriverErrorHint`。严格遵守 [Harness 管控原则](harness.md)（[ADR-0028](decisions.md)），实现双阶段握手、多 `threadId` 路由器、审批原生决策 JSON 原文盲透传与零私加非入口参数；
- **边界红线**：仅依赖 `auriga-platform`，不耦合上行客户端 `auriga-contract`；完整保留协议定义的结构化内容、未知扩展字段与原始大数词法，未知或不支持能力明确报错，绝不静默丢弃或降级拼接为纯文本。

### 2.4 `auriga-transcript`（[crates/transcript](../../crates/transcript/Cargo.toml)）
- **核心职责**：管理宿主本地应用数据目录下的结构化历史展示快照库（`transcript.db`）与 `blobs/` 大载荷存储。通过独立专用系统写线程接收流式增量并执行内存时间窗批量合并落盘（Write Coalescing），同事务维护 `session_subagents` 侧表（支撑跨页 O(1) 还原委派卡片）与会话级 `active_dirty_sessions` 活跃脏表（精准隔离异常断电缺口）；提供零进程开销的历史首屏读取、轮次分页查询、手动删除硬清理（配合 `incremental_vacuum`）与受租约管理的 `Blob` 读写。
- **边界红线**：仅依赖 `auriga-contract` 与 `auriga-platform`（目录及文件原语），严禁依赖 `auriga-control-plane`；只原样消费上游签发的 `TimelineEventStamp`，绝不自行分配代际或序号；队列满或磁盘异常时通过 `has_write_gap` 标记优雅降级，不阻塞上游会话执行。

### 2.5 `auriga-control-plane`（[crates/control-plane](../../crates/control-plane/Cargo.toml)）
- **核心职责**：Auriga 的核心业务大脑与单一响应式共享通信中枢，承载连接准入、多端会话协同调度、严格权限审批、幂等治理、最小审计与备份编排。
- **内部单向目录分层**（见 [ADR-0013](decisions.md)、[ADR-0018](decisions.md)，物理目录严格按 `ingress → app → domain → ports` 单向依赖，由内部源码静态导入扫描测试守护，严禁下层反向引用上层）：
  1. **协议入口层（`src/ingress/`）**：消除与边缘远程网关的重名歧义，统一受理进程内通道、本机 Owner 通道与远程 WSS 连接，强制执行首帧 `Hello` 握手、单帧上限与并发限流，维护按设备索引的连接注册表（支撑撤销主动下发 `Goodbye` 踢出），驱动 `Command` / `Watch` / `CursorStream` 分发，并内置 `IndexedStreamCoalescer` 执行待发窗口内按 `anchorSeq` 的跨交错帧 O(1) 原位合并与慢连接 `StreamLagged` 降级。
  2. **应用服务层（`src/app/`）**：协调准入校验、持久事务提交与领域状态流转，对外暴露类型安全的用例编排入口。
  3. **领域核心层（`src/domain/`，三大子域）**：
     - **`domain::trust`（信任、能力令牌与连接授权）**：维护唯一准入闸门 `TrustGate`，按对端证据或配对信任账本核验身份并推进认证代际；通过 `pub(in crate::domain::trust)` 编译器可见性边界**唯一签发**不可复制、不可伪造的五类能力令牌（`ClientReadToken`、`SessionWriteToken`、`LocalOwnerToken`、`LocalAdminToken`、`NotifierWatchToken`）与闭合连接授权凭证 `ConnectionGrant`（由 `compile_fail` 文档测试与单向目录门禁双重守护，同 Crate 的 `ingress` 等模块亦无法自行拼装授权）。
     - **`domain::session_hub`（会话树串行中枢）**：监督所有活跃会话树；每棵根主会话及其派生的整棵子 Agent 树共驻唯一顺序无重入的 `SessionActor`，独占不可克隆的 `SessionEventSequencer` 与宿主级不透明代际分配器，内存同步路由子会话审批、串行处理多端免顶号输入入队与审批先到唯一裁决，维护有界内存回放环、纯内存态长静默软提示（`idleWarning` 不落 `transcript.db`）以及按驱动原生形态分流的温和空闲卸载（`SessionProcess` 默认 `1800s`，`SharedServer` 默认 `7200s` 且保持最近活跃 `LRU(8)` 常驻保热）；协同子域 `domain::session_config`（开放模型基础安全语法校验、能力驱动权限模式校验与 Observed/Override 物理隔离）、`domain::elicitation`（多子题结构化提问单次裁决屏障）与 `domain::attention` / `hpke_digest`（未决待介入聚合与 HPKE 密文摘要）。
       - 私有子模块 `session_hub::supervision` 按根会话协调创建、冷恢复、驻留和退出。监督表在查找、预留、发布、绑定更新与退出裁决时短暂加锁，存储和驱动调用在锁外进行。同根请求共享一次恢复，最后一位等待者离开时释放预留。卸载保留可接续的关闭操作直至旧实例退出，硬删除、工作区清理和停机使相应的旧预留失效。
       - 共享守护的热队列按驱动记录已安装的原生绑定，独立于本地执行体和宿主操作租约。执行体收到回收通知后，在监督表内复核本次绑定、活动顺序、容量和忙闲状态。纯只读执行体按同一实例的在途挂接与订阅接收端存活，最后退订时由执行体复核退出。具体策略见[会话执行规格](../../openspec/specs/session-execution/spec.md)。
     - **`domain::ops`（运维治理）**：执行按 `(clientId, requestId)` 隔离的两级有界命令幂等（持久副作用同事务落 `control.db`，瞬态协调落内存有界 LRU）、不含敏感正文的最小安全审计，以及 `control.db` 一致性备份与跨机身份重置恢复规则（见 [ADR-0016](decisions.md)）。
  4. **基础设施窄端口层（`src/ports/`）**：定义纯抽象特征——`ports::control_store::ControlStore`（`control.db` 单写线程类型化事务端口）、`ports::snapshot::SnapshotRecoverySource`（启动/唤醒时读取快照水位与脏标记端口）与 `ports::harness::HarnessPort`（下行 Harness 会话驱动端口）；领域与编排代码零直接 SQL 与零进程 I/O，支持纯内存确定性并发测试。

### 2.6 `auriga-remote-gateway`（[crates/remote-gateway](../../crates/remote-gateway/Cargo.toml)）
- **核心职责**：宿主内可动态热插拔启停的免配证书纯协议远程接入网关。管理节点自签名 TLS 凭证（输出 SPKI 公钥指纹供客户端固定，同时支持自定义证书），承载公开协议 WSS 接入与携带设备 JWS 认证头的 `/api/access/v1/blobs`（支持 HTTP `Range` 上传与流式下载）；不托管任何前端静态网页资源。
- **边界红线**：工作区传递闭包**仅依赖 `auriga-contract`**；由自身定义极窄后端特征 `RemoteBackend`（仅暴露握手认证转交与 `Blob` 受权流接口），具体实现由顶层 `auriga-host` 绑定 `auriga_control_plane::domain::trust::TrustGate` 注入（见 [安全与威胁模型](security.md)）。

### 2.7 `auriga-host`（[crates/host](../../crates/host/Cargo.toml)）
- **核心职责**：唯一汇聚全部后端 Crate 的顶层宿主二进制与适配装配包，承担四项职责：
  1. **依赖注入与生命周期根监督**：初始化 `tokio` 结构化任务树、`tracing` 脱敏轮转日志与 `host.lock` 选主锁，实现并组装 `ControlStore`（驱动 `control.db` 专用写线程与版本迁移）、`SnapshotRecoverySource`（桥接 `auriga-transcript`）、`HarnessPort`（经 `src/harness_adapter/` 按「`registry`（`DriverPluginRegistry` 唯一目录顺序、动态原生前缀与插件自描述生命周期钩子 `on_host_start`/`apply_host_options`）+ `spi` + `descriptor` + 协议中立 `kernel/{watchdog,turn_wait,approvals,subagents,attachments,lifecycle}` + 拓扑边界 `topology/{session_process,shared_server}` + 互不横引的 `drivers/{acp,codex}`」分层组织：`DriverTrack::{StandardAcp, Native}` 静态绝对二分选路与动态跨轨前缀隔离、`NativeLifecycle::{SessionProcess, SharedServer}`、`TurnIdleWatchdog` 默认 `600s` 内存态静默软提示、`drivers/codex/attachments` 延迟 `30s` 清理与启动持 `host.lock` 钩子扫孤儿、`harness_guardrails` 声明式按需集成 + `customArgs` 防注入、`SingleflightGroup` 与白名单换代，以及 `login_env.rs` `LoginEnvProvider` 3s 异步预热与 `harness_reload_env` 手动重载）桥接 `auriga-harness-driver` 与 `auriga-transcript`，零并发上限门控与跨会话熔断，见 [ADR-0023](decisions.md)、[ADR-0026](decisions.md)、[ADR-0028](decisions.md) 与 [ADR-0029](decisions.md)）与 `RemoteBackend`（桥接 `auriga-control-plane` 与 `auriga-remote-gateway`），按确定性五步顺序停机（Step 3 同步排空会话与多驱动后端）。后续扩展新下行驱动统一遵循**「通用 ACP 默认引擎 + 自描述 `DriverPluginRegistry` 插件扩展」范式**（最小触点清单见 [ADR-0029](decisions.md)）：标准 ACP 工具直接经声明式配置（`declarative_acp` + `customArgs`）零代码接入；仅非 ACP 原生方言需按三步扩展：① 在 `auriga-harness-driver/src/engines/<id>/` 实现纯下行协议与方言线型；② 在 `auriga-host/src/harness_adapter/drivers/<id>/` 实现 `HarnessDriverBackend`、`HarnessDescriptor`（含 `native_storage_dir_spec()`）与 `HarnessDriverPlugin`（自描述前缀与启动/选项钩子）并组合复用 `kernel/` 与 `topology/`；③ 在 `drivers::builtin_plugin_registry` 注册唯一插件实例并传播装配错误。原生主 ID、显式别名与内置 ACP ID 共用名称空间，前缀由主项独占。别名通过 `register_alias` 引用已有主项，启动和选项按插件通知，取消与停机按后端实例去重。接入新驱动时，共享业务模块（`runtime.rs`、`storage_ops.rs`、`spi.rs`、`harness_guardrails.rs` 等）零硬编码改动；
  2. **`auri` 管理与应急 CLI**：提供无头守护进程启停状态（`daemon`）、配对指纹审批与撤销（`device`）、远程网关热开关（`remote`）、一致性备份恢复（`backup`）与环境诊断（`doctor`），物理不含会话读写与权限审批入口；
  3. **Tauri v2 桌面壳适配**：管理桌面窗口、本机守护进程拉起与 `AttachedOwnerPipe` 附着接入（及备选进程内通道），提供强制校验主窗口 `Origin` 与安全响应头的 `auriga-blob` 自定义协议流处理器；
  4. **桌面多节点远程客户端传输**：在 Rust 侧代表桌面工作台向其他远程 Auriga 节点发起 WSS（TLS SPKI 固定 + 设备签名 + 断线重连）与 `/blobs` 代理连接，按 `nodeId` 多路复用转交前端界面，实现远程会话零本地落库。

`HostHarnessAdapter` 统一解析驱动描述符、实际后端与原生会话前缀。目录、诊断和下行派发使用该解析结果。宿主目录同时确定集成来源与移除权限，Pi 和 agy 由标准 ACP 后端处理并保留内置来源保护。诊断和派发传播驱动目录读取失败，停机仍排空已接管的后端。
