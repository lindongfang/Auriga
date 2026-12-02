# Auriga 总体系统架构

本文定义 **Auriga**（CLI 命令：`auri`）的产品定位、跨平台单节点运行拓扑、Rust 7-Crate 模块边界与核心数据权威。已正式交付落地的产品行为以 `openspec/specs/` 长期规格为唯一权威；各专题细则拆分至以下权威文档维护（不重复定义）：

- **三平台原语、宿主运行形态与停机顺序**：[三平台原语与宿主生命周期](platform.md)
- **客户端通信协议、统一帧层与零中心推送**：[客户端协议](protocol.md)
- **威胁模型、防自我授权与安全边界**：[威胁模型与安全边界](threat-model.md)
- **数据结构迁移、日志脱敏与质量指标**：[运行与质量约定](operations-and-quality.md)
- **桌面前端两包结构与跨 WebView 样式防线**：[桌面前端与跨平台样式架构](frontend-and-styling.md)
- **能力映射与纵向切片路线图**：[能力地图与同步路线图](capability-map.md)
- **已采纳的架构决策**：[架构决策记录](decisions.md)
- **领域统一术语**：[领域术语表](../../openspec/GLOSSARY.md)

## 1. 一页摘要与核心原则

Auriga 是面向个人使用的单节点 Harness 控制面平台，支持 **Windows、macOS、Linux** 三大桌面与服务器操作系统，基于标准 ACP（Agent Client Protocol）统一管理 Codex、Pi 等 Harness 的实例生命周期、会话调度、多端无缝协同、严格权限审批、结构化历史展示快照、审计与一致性备份。

系统采用 **「跨平台单一 Rust 原生宿主 + 单一响应式共享通信入口 + Tauri v2 桌面工作台（优先收敛为独立守护进程附着模式，并支持多节点纯远程客户端模式）+ 免配证书热插拔纯协议远程网关」** 形态，严格遵循以下十大核心原则：

1. **一个完整节点，外部客户端解耦**：本仓库聚焦交付三平台原生宿主、桌面工作台与 `auri` 管理与应急 CLI（会话交互只在桌面工作台与已配对远程客户端中进行，支持无图形界面服务器部署，见 [ADR-0004](decisions.md)），**不内置网页伴侣端**。移动端 App 与推送中继作为独立外部项目通过公开协议接入；桌面工作台亦可作为远程客户端同时连接多个节点并汇总展示（[ADR-0006](decisions.md)）。远程网络可达性由用户自备，网络路径不替代应用层身份认证（[ADR-0009](decisions.md)）。
2. **不重复实现模型与工具系统**：推理由 Harness 完成；Auriga 仅通过标准 ACP 协商、调度、观测与审计其暴露的行为。
3. **原生上下文由 Harness 恢复**：平台保存显式接入来源与原生会话标识（浏览外部会话只读零副作用，发消息或恢复时自动登记），调用原生 `session/resume` 或 `session/load` 恢复上下文；绝不将展示快照文本拼回 Prompt 伪造模型上下文。
4. **双轨存储仅驻留宿主本地，远程客户端零落库**：核心控制面库（`control.db`）与结构化展示快照库（`transcript.db` 及 `Blob` 存储）统一置于运行 Harness 的**宿主节点本地应用数据目录**（标记排除系统云同步，不再置于易被系统自动抹除的临时缓存目录），两库通过独立文件与各自专用单写线程实现读写锁与故障隔离：`control.db` 以 ACID 事务保存配置、客户端身份、有界幂等命令记录、审批裁决与最小审计；`transcript.db` 将流式增量经内存窗口批量合并落盘且**永久保留用户历史对话**（不按天数或容量自动淘汰，仅随用户手动彻底删除硬删，见 [ADR-0017](decisions.md)），快照 I/O 异常绝不阻塞核心安全裁决；远程客户端仅在内存流式订阅与按页读取，不在客户端本地建立镜像数据库。
5. **首屏秒开与只读查看零进程开销**：打开未加载的历史会话直接读取宿主本地 `transcript.db` 零等待秒开首屏，**查看历史绝不拉起底层 Harness 进程**；若对端支持标准重放则按需校准外部 CLI 增量，无标准重放的 Harness 亦可永久保留已观测对话并如实标记边界。
6. **整棵主子会话树共驻单一 `SessionActor` 唯一定序**：每个活跃根主会话与其派生的整棵子 Agent 会话树共享同一个非阻塞串行化执行体（`SessionActor`），内存同步路由消除 `0ms` 子会话审批竞态。`SessionActor` 独占不可克隆的 `SessionEventSequencer`，签发 `TimelineEventStamp { generation, eventSeq, anchorSeq }`（序号上限 `2^53 - 1`）：
   - `generation` 为宿主级不透明令牌（启动随机标识 + 运行期全局单调计数），配合 `transcript.db` 的 `active_dirty_sessions` 脏表精准隔离断电缺口，无需跨库预写租约（[ADR-0003](decisions.md)）；
   - 按稳定条目键（如 ACP `toolCallId`）原位更新当前代际 `anchorSeq`，并由 `session_subagents` 侧表 O(1) 还原跨页委派卡片。
7. **多端免顶号串行协同，默认 1:1 进程隔离**：受信会话端（本机 `LocalOwner` 与已配对 `RemoteClient`，持有编译期防伪造 `SessionWriteToken`）无需“顶号抢锁”即可直接发送输入或提交权限审批，统一在根主会话唯一 `SessionActor` 串行邮箱内按到达顺序排队、幂等去重并执行审批先到唯一裁决（[ADR-0017](decisions.md)）。默认每个活跃根主会话树独占 1 个受管进程组，保证强杀隔离不误伤其他任务。
8. **窗口关闭或网络断开不停止任务**：桌面窗口关闭、外部客户端断连或网络切换均不中止正在运行的 `Run`、待决审批或 ACP 连接。
9. **不确定即明确标记**：异常中断不盲目重发输入，不伪造外部副作用成功或失败，不复用失效审批；本机审批面通过纵深防线对受管 Harness 隔离（[威胁模型](threat-model.md)）。
10. **透明进程级空闲卸载与连接协议握手**：不设活跃会话名额上限；人工交互会话连续空闲默认 **1 小时**（且无运行中 `Run`、无待决审批、无排队输入）时静默关闭底层进程并释放内存 `SessionActor`，再次发消息时透明唤醒；后续自动派发任务支持调度出口异步信号量限流（绑定根会话活跃 `Run`）与跑完即刻卸载进程（[ADR-0017](decisions.md)）。ACP 优先协商最高共同版本（v2 优先回退 v1）；客户端首帧强制执行 `Hello` 握手，协议发布后只做加法演进，主版本保持严格相等（[ADR-0007](decisions.md)）。

## 2. 物理运行拓扑与专题路由

```mermaid
flowchart TB
  subgraph LocalClients["本仓库交付客户端（Windows / macOS / Linux）"]
    DesktopUI["@auriga/desktop-workbench (SolidJS + TS)<br/>多栏工作台 | 安全消息组件 | 配对审批 | 远程开关 | 多节点会话汇总"]
    LocalCLI["auri CLI（管理与应急）<br/>无头启停 / 状态 / 配对审批 / 应急撤销 / 远程开关 / 备份 / 诊断"]
  end

  subgraph ExternalProjects["外部独立项目（仅通过公开标准协议接入）"]
    ExtApp["移动端 / 外部原生客户端<br/>TLS SPKI 指纹固定 | AccessScope::RemoteClient"]
    PushRelay["推送中继服务 (APNs / FCM)<br/>TLS SPKI 指纹固定 | AccessScope::RemoteNotifier"]
  end

  subgraph HostProcess["跨平台单一 Rust 原生宿主进程（auriga-host：daemon 无头模式 / 桌面壳适配）"]
    TauriShell["Tauri v2 桌面壳适配器<br/>进程内通道 / 本机附着 / 纯远程模式 + auriga-blob<br/>多节点远程客户端传输（按 nodeId 多路）"]
    LocalIPC["本机 Owner 通道（auriga-platform）<br/>Named Pipe / 短路径 UDS + 对端用户与进程核验<br/>授予 LocalAdmin（核验为桌面工作台时 LocalOwner）"]
    RemoteGW["auriga-remote-gateway：免配证书热插拔纯协议网关<br/>自签 TLS (SPKI 固定) + WSS + 设备 JWS /blobs<br/>仅依赖 auriga-contract | 定义窄端口 RemoteBackend"]

    subgraph ControlPlane["auriga-control-plane（内部单向目录：ingress → 应用服务 → domain → ports）"]
      Ingress["ingress：首帧 Hello | 统一帧层 | 连接注册表 | 跨帧索引合并"]
      Domains["domain：trust（唯一签发令牌与授权）| session_hub（SessionActor/定序/审批/空闲卸载）| ops（幂等/审计/备份）"]
      Ports["ports：ControlStore | SnapshotRecoverySource | HarnessPort"]
    end

    Transcript["auriga-transcript（本地应用数据目录 transcript.db）<br/>批量合并落盘 / 脏关闭检测 / 轮次分页 / Blob 存储"]
    Driver["auriga-harness-driver<br/>零契约耦合 ACP v1/v2 客户端与连接路由"]
    Platform["auriga-platform<br/>密钥环 / 短路径本机通道 / 文件锁 / 登录环境快照 / 受管进程组回收"]
    Contract["auriga-contract<br/>单一真源 DTO、统一帧联合、定序戳与错误分类"]
  end

  DesktopUI <==>|"进程内通道 或 本机 Owner 通道"| TauriShell
  LocalCLI <==>|"本机 Owner 通道"| LocalIPC
  ExtApp <==>|"公开协议 WSS + /blobs"| RemoteGW
  PushRelay <==>|"公开协议 WSS（仅 Watch AttentionDigest）"| RemoteGW
  PushRelay -.->|"转发 HPKE 加密提醒"| ExtApp
  TauriShell <==>|"远程客户端连接：WSS + SPKI 固定（RemoteClient）"| RemoteNodes["其他 Auriga 节点<br/>无头服务器 / 其他电脑"]

  TauriShell --> Ingress
  LocalIPC --> Ingress
  RemoteGW --> Ingress
  Ingress --> Domains
  Domains --> Ports
  Ports -.->|"由 auriga-host 适配注入"| Transcript
  Ports -.->|"由 auriga-host 适配注入"| Driver
  Driver --> Platform
  LocalIPC --> Platform
  Ingress -.-> Contract
```

- **宿主运行形态（进程内 / 无头 / 附着 / 纯远程）、`tokio` 任务树与确定性停机顺序**：见 [三平台原语与宿主生命周期](platform.md)。
- **统一帧层、强类型指令（宿主决定持久级别）、`Watch`、`CursorStream` 索引合并、`Blob` 旁路与零中心推送**：见 [客户端协议](protocol.md)。

## 3. Rust 7-Crate 模块划分与单向依赖边界

后端按 **「存储事务边界」**、**「平台系统调用隔离」** 与 **「远程暴露面隔离」** 组织为单向依赖的 **7-Crate** Cargo Workspace（目录保持 `crates/<短名>`、包名统一采用 `auriga-*` 前缀，见 [ADR-0018](decisions.md)，并由 [workspace_dependency_rules.rs](../../crates/host/tests/workspace_dependency_rules.rs) 基于 `cargo metadata` 门禁守护）：

| 模块路径（包名） | 状态 | 职责边界 | 依赖与安全约束 |
|---|---|---|---|
| [crates/contract](../../crates/contract/Cargo.toml)<br/>（`auriga-contract`） | Stage 0 已建骨架 | 跨端协议单一真源：`Hello` / `Welcome`、对称客户端形态 `ClientKind`、统一帧联合、强类型指令、四种 `AccessScope`（`LocalOwner` / `LocalAdmin` / `RemoteClient` / `RemoteNotifier`）、`TimelineEventStamp`（上限 `2^53 - 1`）、时间线条目模型与公开错误分类。 | **零工作区依赖**，零异步、零数据库、零系统调用；经 `ts-rs` 生成 TypeScript 契约并由测试防漂移；未知字段忽略、安全枚举未知值失败关闭。 |
| `crates/platform`<br/>（`auriga-platform`） | Milestone 1 新增 | 三平台系统原语：本地应用数据与日志目录解析（含排除系统云同步标记）、密钥保管、短路径本机 Owner 通道与对端用户/进程核验、`try_lock_exclusive` 文件锁、Unix 登录 Shell 环境快照采集、受管进程组回收及随机启动标识。 | **零工作区依赖**；收口全仓系统调用与 `unsafe` 边界（`unsafe_op_in_unsafe_fn = "deny"`），不感知 ACP 或业务模型。 |
| [crates/harness-driver](../../crates/harness-driver/Cargo.toml)<br/>（`auriga-harness-driver`） | Stage 0 已建骨架 | 纯粹的下行 ACP 运行时：通过 `auriga-platform` 无 Shell 直接拉起受管进程组，维护句柄白名单、连接 Actor 路由与 ACP v1/v2 原始 JSON 保真通信。 | 仅依赖 `auriga-platform`（移除 Stage 0 对 `auriga-contract` 的过渡依赖），杜绝上下行契约耦合；保留未知扩展字段与原始大数词法。 |
| [crates/transcript](../../crates/transcript/Cargo.toml)<br/>（`auriga-transcript`） | Stage 0 已建骨架 | 宿主本地应用数据目录下的独立展示快照库（`transcript.db`）：专用写线程窗口批量合并落盘、维护 `session_subagents` 侧表与 `active_dirty_sessions` 脏表、永久保留历史时间线（`incremental_vacuum` 回收已删空间）、轮次分页及 `Blob` 存储。 | 仅依赖 `auriga-contract`（及 `auriga-platform` 目录原语），不依赖 `auriga-control-plane`；不自行生成序号或代际，慢查询或写入异常通过有界通道与 `has_write_gap` 降级。 |
| [crates/control-plane](../../crates/control-plane/Cargo.toml)<br/>（`auriga-control-plane`） | Stage 0 已建骨架 | 核心控制面，物理目录按 `ingress → 应用服务 → domain（trust / session_hub / ops）→ ports（control_store / snapshot / harness）` 单向分层（[ADR-0013](decisions.md)、[ADR-0018](decisions.md)）。 | 仅依赖 `auriga-contract`；`domain::trust::TrustGate` 唯一准入，`pub(in crate::domain::trust)` 唯一签发能力令牌与 `ConnectionGrant`（`compile_fail` 与内部单向导入门禁双重守护）；领域层不直接写 SQL。 |
| [crates/remote-gateway](../../crates/remote-gateway/Cargo.toml)<br/>（`auriga-remote-gateway`） | Stage 0 已建骨架 | 免配证书热插拔纯协议远程网关：承载自签（SPKI 固定）/ 自定义 TLS 的 WSS 与设备 JWS 鉴权 `/api/access/v1/blobs`（支持 `Range`）；定义窄端口 `RemoteBackend`。 | **传递闭包仅依赖 `auriga-contract`**，物理隔离控制面令牌、平台原语与数据库句柄。 |
| [crates/host](../../crates/host/Cargo.toml)<br/>（`auriga-host`） | Stage 0 已建骨架 | 宿主装配入口与本机适配层：承载无头守护进程、Tauri v2 桌面壳、多节点远程客户端传输（零本地会话落库）、`Origin` 强校验 `auriga-blob`、`auri` 管理与应急 CLI，以及 `ControlStore`、`SnapshotRecoverySource`、`HarnessPort`、`RemoteBackend` 装配注入。 | 唯一汇聚全部工作区 Crate 的顶层装配包。 |

## 4. 核心领域对象与数据权威边界

| 领域事实 | 权威来源 | Auriga 平台职责 |
|---|---|---|
| 原生会话列表、消息、工具记录、父子关系与上下文恢复 | **Harness 原生权威** | 按标准 ACP 能力发现、重放或轻量 `session/resume` 恢复；在宿主本地 `transcript.db` 永久维护结构化展示快照与 `session_subagents` 侧表（仅随用户手动彻底删除硬删），绝不解析厂商私有文件或回灌文本上下文。 |
| 会话时间线事件定序（`TimelineEventStamp`）与代际 | **主子会话树共享 `SessionActor` + 宿主级不透明代际分配器** | 整棵根主会话与子 Agent 树共驻同一 `SessionActor` 串行分配 `(generation, eventSeq, anchorSeq)` 并按稳定条目键原位更新；配合 `active_dirty_sessions` 与写入缺口标记决定续接或换代，优先经内存有界回放环续传。 |
| 节点身份、客户端信任、持久命令幂等、严格审批裁决与最小审计 | **`control.db` 持久权威（宿主本地应用数据目录）** | 经 `ControlStore` 单写线程提交事务后方视为生效或向 Harness 交付（纯内存协调命令由有界 LRU 去重）；信任账本记录以节点密钥签名防离线篡改，审批裁决按先到唯一生效并记录来源通道与设备，不存敏感正文。 |
| 活跃进程、空闲卸载与运行并发状态 | **运行时实时观测** | 默认每棵活跃根主会话树独占 1 个受管进程组，查看历史只读本地快照不拉起进程；人工会话连续空闲 1 小时静默卸载进程（后续自动派发任务按活跃 `Run` 信号量限流且跑完即卸），未知结果如实标记，不伪装成功或空闲。 |
