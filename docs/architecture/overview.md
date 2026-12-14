# Auriga 总体系统架构

本文定义 **Auriga**（CLI 命令：`auri`）的产品定位、十大核心架构原则、跨平台单节点物理运行拓扑与核心领域数据权威。已正式交付落地的产品行为以 `openspec/specs/` 长期规格为唯一权威；模块职责与各专题细则拆分至以下权威文档维护（不重复定义）：

- **Rust 工作区 模块职责与内部单向边界**：[后端架构](backend/overview.md)、[Rust 编码规范](backend/coding.md)
- **Harness 管控原则与原生纯净不变量**：[Harness 管控原则](backend/harness.md)
- **桌面前端两包职责与跨 WebView 样式防线**：[前端架构](frontend/overview.md)、[状态管理与数据流](frontend/state.md)、[编码规范](frontend/coding.md)、[设计系统](frontend/design-system.md)
- **三平台原语、宿主运行形态与停机顺序**：[三平台原语与宿主生命周期](backend/platform.md)
- **客户端通信协议、统一帧层与零中心推送**：[客户端协议](protocol.md)
- **威胁模型、防自我授权与安全隔离**：[安全与威胁模型](security.md)
- **数据结构迁移、日志脱敏与质量基线**：[运行与质量基线](operations.md)
- **历史架构取舍依据**：[架构决策记录](decisions.md)
- **第三方依赖准入**：[依赖准入与许可证边界](dependencies.md)
- **后续规划**：[后端模块重构](../plans/backend-refactor/overview.md)、[前端重构](../plans/frontend-refactor/overview.md)与[待规划事项](../plans/backlog.md)
- **领域统一术语**：[领域术语表](glossary.md)

## 1. 一页摘要与十大核心原则

Auriga 是面向个人使用的单节点 Harness 控制面平台，支持 **Windows、macOS、Linux** 三大桌面与服务器操作系统，基于通用标准 ACP 引擎与按需原生驱动插件统一管理 Codex、Pi、Antigravity（`agy`）等 Harness 的实例生命周期、会话调度、多端无缝协同、严格权限审批、结构化历史展示快照、审计与一致性备份。

系统采用 **「跨平台单一 Rust 原生宿主 + 单一响应式共享通信入口 + Tauri v2 桌面工作台 + 免配证书热插拔纯协议远程网关」** 形态，严格遵循以下十大核心原则：

1. **一个完整节点，外部客户端解耦**：本仓库聚焦交付三平台原生宿主、桌面工作台与 `auri` 管理与应急 CLI（会话交互只在桌面工作台与已配对远程客户端中进行，支持无图形界面服务器部署，见 [ADR-0004](decisions.md)），**不内置网页伴侣端**。移动端 App 与推送中继作为独立外部项目通过公开协议接入；桌面工作台亦可作为远程客户端同时连接多个节点并汇总展示（[ADR-0006](decisions.md)）。远程网络可达性由用户自备，网络路径不替代应用层身份认证（[ADR-0009](decisions.md)）。
2. **不重复实现模型与工具系统**。Auriga 可通过插件协助用户准备输入、发起已授权的任务。任务执行期间，Auriga 通过标准 ACP 引擎或原生驱动插件协商能力、观测进展并执行权限检查，不干预 Harness 的原生推理循环。详见 [Harness 管控原则](backend/harness.md)。
3. **原生上下文归 Harness**。平台保存接入来源和原生会话标识。恢复取决于原驱动能力，禁止把历史展示文本拼回提示词。详见 [Harness 边界](backend/harness.md)。
4. **双轨存储仅驻留宿主本地，远程客户端零落库**：核心控制面库（`control.db`）与结构化展示快照库（`transcript.db` 及 `Blob` 存储）统一置于宿主节点本地应用数据目录（排除系统云同步），两库物理分置并由各自专用单写线程实现锁与故障隔离：`control.db` 以 ACID 事务保存配置、客户端信任、有界幂等记录、审批裁决与最小审计；`transcript.db` 批量合并落盘且**永久保留用户历史对话**（仅随用户手动彻底删除硬删，见 [ADR-0017](decisions.md)），快照 I/O 异常绝不阻塞核心安全裁决；远程客户端仅在内存流式订阅与按页读取，不在本地建立镜像库。
5. **历史查看不唤醒进程**。已纳管会话从本地展示快照读取，区分已观测内容与原生记录。首屏目标见[质量基线](operations.md#3-性能与资源质量基线)。
6. **整棵主子会话树共驻单一 `SessionActor` 唯一定序**：每个活跃根主会话与其派生的整棵子 Agent 会话树共享同一个非阻塞串行化执行体（`SessionActor`），内存同步路由消除 `0ms` 子会话审批竞态；由其独占签发受跨语言安全整数上限约束的 `TimelineEventStamp`（含宿主级不透明代际、单调事件序号与稳定条目锚点序号），精准隔离异常断电写入缺口并支撑跨页委派卡片还原（模块细则见 [后端模块职责](backend/overview.md)，决策见 [ADR-0003](decisions.md)）。
7. **多端协同与故障隔离**。持有会话写权限的客户端无需抢占控制权。宿主统一处理幂等和审批，单会话取消不得牵连共享进程中的其他会话。详见[协议](protocol.md)与[驱动边界](backend/harness.md)。
8. **窗口关闭或网络断开不停止任务**：桌面窗口关闭、外部客户端断连或网络切换均不中止正在运行的 `Run`、待决审批或 ACP 连接。
9. **不确定即明确标记**：异常中断不盲目重发输入，不伪造外部副作用成功或失败，不复用失效审批；本机审批面通过纵深防线对受管 Harness 隔离（[安全与威胁模型](security.md)）。
10. **会话生命周期与连接独立**。不设活跃会话名额上限。宿主按驱动形态回收空闲资源，续聊遵循[会话执行规格](../../openspec/specs/session-execution/spec.md#L78)。客户端接入与版本兼容见[连接与握手](protocol.md#1-连接与握手)。

## 2. 物理运行拓扑与模块总览

### 三个模块的职责

[ADR-0042](decisions.md#adr-0042-统一节点服务与入站传输) 按应用、访问能力和节点服务划分职责。三者是功能边界，允许各自使用多个工程包。`auriga-protocol` 继续定义共享通信契约。各包分工见[模块职责与依赖方向](backend/overview.md#41-模块职责与依赖方向)，驱动、业务扩展、独立客户端和工作台输入扩展的接入选择见[后端扩展边界](backend/overview.md#43-后端扩展边界)。

Desktop 通过 Client 访问 Node 描述的是运行时通信方向。生产编译依赖中，Client 与 Node 各自依赖协议和必要的平台能力，互不链接。依赖闭包按[客户端解耦验收](../plans/backend-refactor/overview.md#客户端解耦验收)检查。

| 模块 | 拥有的状态与职责 | 边界 |
|---|---|---|
| [Desktop](frontend/overview.md#2-两包边界与目录) | 工作台与 Tauri 原生壳共同管理窗口、系统集成、界面偏好、节点选择及本机守护进程拉起与附着 | 通过 Client 访问业务。退出释放桌面资源，独立节点和后台任务继续运行 |
| [Client](backend/overview.md#客户端访问边界) | 为应用提供连接、认证交互、请求匹配、订阅恢复和附件传输，按节点隔离连接状态 | 不依赖界面、节点内部实现或业务数据库。提交身份凭据，不能授予权限或裁决业务 |
| [Node](backend/overview.md#46-统一节点服务) | 统一准入、会话执行、审批和事件发布，决定所属节点的业务状态变化并协调持久化 | 可独立无头运行。通过授权接口服务各端，不持有窗口状态或第三方平台交互逻辑 |

这三个模块对应[两种运行形态](backend/platform.md#交付与运行形态)。服务器可单独运行 Node。Windows 桌面一次安装，启动后由 Desktop 和 Node 两个主进程协作。Client 是应用内的库，无需单独部署。WebView 辅助进程和按需启动的 Harness 子进程不计入这两个主进程。

按 [ADR-0043](decisions.md#adr-0043-控制库与展示库独立存储边界)，Node 在本机进程内装配两个独立存储包。`control-store` 保存信任账本、会话登记和命令回执，`transcript-store` 保存展示历史与大载荷。两者各自管理数据库，无需独立部署。Desktop 与 Client 只通过所属节点访问业务数据。

以审批为例，Desktop 展示待办并收集选择，Client 将请求发往原节点，Node 复核授权与审批状态并串行裁决。连接中断时，界面不能把已发送当作已批准。恢复后向原节点核对结果。

移动 App 和飞书渠道在外部项目通过 Client 或公开协议接入，无需启动 Desktop。平台身份关联、消息格式与卡片交互归渠道应用。现有 `RemoteNotifier` 只能接收授权的加密提醒信封，不能读取正文或审批。飞书交互所需的用户授权及数据披露范围须另行确认。

### 节点与客户端运行拓扑

下图展示各端与节点的通信关系，跨端验证见[整合顺序](../plans/backend-refactor/overview.md#三个模块的整合顺序)。

```mermaid
flowchart TB
  subgraph LocalClients["本仓库交付客户端（Windows / macOS / Linux）"]
    DesktopUI["@auriga/desktop-workbench (SolidJS 现行 / Vue 3 目标)<br/>多栏工作台 | 安全消息组件 | 配对审批 | 远程开关 | 多节点会话汇总"]
    LocalCLI["auri CLI（管理与应急）<br/>无头启停 / 状态 / 配对审批 / 应急撤销 / 远程开关 / 备份 / 诊断"]
  end

  subgraph ExternalProjects["外部独立项目（仅通过公开标准协议接入）"]
    ExtApp["移动端 / 外部原生客户端<br/>TLS SPKI 指纹固定 | AccessScope::RemoteClient"]
    PushRelay["推送中继服务 (APNs / FCM)<br/>TLS SPKI 指纹固定 | AccessScope::RemoteNotifier"]
  end

  TauriShell["Tauri v2 桌面壳适配器<br/>默认本机附着 / 进程内备选 + auriga-blob<br/>多节点远程客户端传输（按 nodeId 多路）"]
  subgraph HostProcess["auriga-node 无头节点"]
    LocalIPC["本机 Owner 通道（auriga-platform）<br/>Named Pipe / 短路径 UDS + 对端用户与进程核验<br/>授予 LocalAdmin（核验为桌面工作台时 LocalOwner）"]
    RemoteGW["Node transport::remote：免配证书热插拔纯协议网关<br/>自签 TLS (SPKI 固定) + WSS + 设备 JWS /blobs<br/>工作区仅导入 auriga-protocol | 定义窄端口 RemoteBackend"]

    subgraph ControlPlane["Node 控制面（内部单向目录：ingress → app → domain → ports）"]
      Ingress["ingress：首帧 Hello | 统一帧层 | 连接注册表 | 跨帧索引合并"]
      Domains["domain：trust（唯一签发令牌与授权）| session_hub（SessionActor/定序/审批/空闲卸载）| ops（幂等/审计/备份）"]
      Ports["ports：ControlStore | SnapshotRecoverySource | HarnessPort"]
    end

    ControlStore["auriga-control-store<br/>control.db 独占写入与备份"]
    Transcript["auriga-transcript-store（本地应用数据目录 transcript.db）<br/>批量合并落盘 / 脏关闭检测 / 轮次分页 / Blob 存储"]
    DriverApi["auriga-harness-api<br/>驱动开发接口"]
    Driver["auriga-harness-protocol<br/>多协议下行驱动底座（标准 ACP v1/v2 + 原生方言引擎）"]
    Workspace["auriga-workspace<br/>Git 工作树 / 受限文件访问"]
    Platform["auriga-platform<br/>密钥环 / 短路径本机通道 / 文件锁 / 登录环境快照 / 受管进程组回收"]
    Contract["auriga-protocol<br/>单一真源 DTO、统一帧联合、定序戳与错误分类"]
  end

  DesktopUI <==>|"本机 Owner 通道 或 进程内通道"| TauriShell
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
  Ports -.->|"由 auriga-node 适配注入"| ControlStore
  Ports -.->|"由 auriga-node 适配注入"| Transcript
  Ports -.->|"由 auriga-node 适配注入"| DriverRuntime
  Ports -.->|"由 auriga-node 适配注入"| Workspace
  Workspace --> Platform
  TauriShell --> Client["auriga-client<br/>本机与远程传输、独立 Rust 协议调用"]
  Client --> Contract
  Client --> Platform
  Ports -.->|"宿主适配器复用轨道与生命周期"| DriverApi
  DriverRuntime["auriga-harness-runtime<br/>驱动运行库"]
  DriverRuntime --> DriverApi
  DriverRuntime --> Driver
  DriverRuntime --> Platform
  Driver --> Platform
  LocalIPC --> Platform
  Ingress -.-> Contract
```

- **当前 12 个 Rust 包（`auriga-protocol` / `auriga-platform` / `auriga-client` / `auriga-workspace` / `auriga-harness-api` / `auriga-harness-runtime` / `auriga-control-store` / `auriga-harness-protocol` / `auriga-transcript-store` / `auriga-extension` / `auriga-node` / `auriga-desktop`）各模块职责与单向依赖图**：见 [后端模块职责](backend/overview.md)。
- **前端 2-Package（`@auriga/contract-client` / `@auriga/desktop-workbench`）职责与样式防线**：见 [前端模块与样式架构](frontend/overview.md)。
- **宿主运行形态、`tokio` 任务所有权树与确定性停机顺序**：见 [三平台原语与宿主生命周期](backend/platform.md)。
- **统一帧层、强类型指令、`Watch`、`CursorStream`、`Blob` 旁路与零中心推送**：见 [客户端协议](protocol.md)。

## 3. 核心领域对象与数据权威边界

### 节点间的数据边界

按 [ADR-0040](decisions.md#adr-0040-节点业务数据留在所属节点)，数据归属取决于哪个节点管理该业务。桌面 A 同时连接节点 B、C 时，遵循以下规则。

- **写入与恢复**　B 的工作区、会话登记、驱动配置、信任账本和历史快照由 B 管理。桌面将针对 B 的命令发给 B。断连后不得改写 A 的本机库、转交 C 或把未确认的写入显示为成功。重连后向 B 核实结果。
- **读取与展示**　客户端只按授权获取当前操作所需的数据。列表、路径、会话内容和附件按来源节点在内存中隔离，同名会话按 `(nodeId, sessionId)` 区分。不得自动转发给 C，也不得借最近使用记录、日志、诊断包或磁盘缓存留存远程业务副本。
- **连接与偏好**　桌面可保存重连所需的节点标识、地址、证书公钥指纹、本机标签和添加时间。设备私钥由本机密钥设施保管。B 独立维护配对授权。阅读宽度等界面偏好归桌面本机，远程工作目录不属于此类偏好。
- **受控例外**　备份与恢复、推送、扩展投递分别遵循各自的授权、字段与清理规则。新增跨节点持久化前须说明用途、接收方、最少字段、保留期限和撤权或删除后的处理方式。普通读取权限不授予同步权限。

### 各类数据的权威来源

| 领域事实 | 权威来源 | Auriga 平台职责 |
|---|---|---|
| 原生会话列表、消息、工具记录、父子关系与上下文恢复 | **Harness 原生权威** | 按标准 ACP 或原生协议能力发现、重放或轻量 `resume / load` 恢复；在宿主本地 `transcript.db` 永久维护结构化展示快照与子 Agent 索引（仅随用户手动彻底删除硬删），绝不解析厂商私有文件或回灌文本上下文。 |
| 会话时间线事件定序（`TimelineEventStamp`）与代际 | **主子会话树共享 `SessionActor` + 宿主级不透明代际分配器** | 整棵根主会话与子 Agent 树共驻同一 `SessionActor` 串行分配 `(generation, eventSeq, anchorSeq)` 并按稳定条目键原位更新；配合脏关闭与写入缺口状态决定续接或换代，优先经内存有界回放环续传。 |
| 节点身份、客户端信任、持久命令幂等、严格审批裁决与最小审计 | **`control.db` 持久权威（宿主本地应用数据目录）** | 经 `ControlStore` 单写线程提交事务后方视为生效或向 Harness 交付（纯内存协调命令由有界 LRU 去重）；信任账本记录以节点密钥签名防离线篡改，审批裁决按先到唯一生效并记录来源通道与设备，不存敏感正文。 |
| 活跃进程、空闲卸载与运行状态 | **运行时实时观测** | 按驱动进程形态执行分级温和空闲卸载，查看历史只读本地快照不拉起进程，未知结果如实标记，不伪装成功（详见 [Harness 管控原则](backend/harness.md)）。 |
