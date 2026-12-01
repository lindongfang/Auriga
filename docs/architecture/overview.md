# Auriga 总体系统架构

本文定义 **Auriga**（CLI 命令：`auri`）的产品定位、单节点运行拓扑、模块与事务边界、跨端共享通信模型以及数据权威划分。已正式交付落地的产品行为以 `openspec/specs/` 长期规格为唯一权威，从 `v2` 存量分支向新架构同步与演进的阶段排期见 [能力地图与同步路线图](capability-map.md)，前端同核异构与跨端 WebView 样式规范见 [前端与跨端样式架构](frontend-and-styling.md)，领域术语见 [领域术语表](../../openspec/GLOSSARY.md)。

## 1. 一页摘要与核心原则

Auriga 是面向个人使用的单节点 Harness 控制面平台，基于标准 ACP（Agent Client Protocol）统一管理 Codex、Pi 等 Harness 的实例生命周期、会话调度、单会话写控制权、严格权限审批、结构化历史展示快照、审计与一致性备份。

系统采用 **「单一 Rust 原生宿主 + 单一响应式共享通信入口 + SolidJS（TypeScript）同核异构双端（Tauri v2 桌面工作台 + 热插拔同源 Web 伴侣端）」** 形态，严格遵循以下核心原则：

1. **一个完整节点**：无中心服务器与远程执行节点拆分；控制面、进程运行时与双轨存储均内聚于用户控制的单节点实例中，Tailscale 仅作为安全的网络接入路径，不替代应用层身份认证。
2. **不重复实现模型与工具系统**：推理由 Harness 完成；Auriga 仅通过标准 ACP 协商、调度、观测与审计其暴露的行为。
3. **原生上下文由 Harness 恢复**：平台保存显式接入来源与原生会话标识，调用原生 `session/resume` 或 `session/load` 恢复上下文；绝不将展示快照文本拼回 Prompt 伪造模型上下文。
4. **双轨存储物理隔离**：核心控制面库（`control.db`）仅以 ACID 事务可靠保存配置、客户端身份、幂等命令、审批裁决、最小审计与删除墓碑；物理隔离的受管展示快照库（`transcript.db`，默认 30 天滑动保留期、10 GiB 总磁盘上限）独立承接首屏秒开与离线分页阅读，快照 I/O 异常绝不阻塞核心安全裁决。
5. **混合自适应恢复与首屏秒开**：打开未加载会话命中有效展示快照时零等待秒开首屏，若对端支持标准重放则后台按容量规则自动拉取校准外部 CLI 增量（满额或异常时优雅降级保留快照阅读）；无标准重放的 Harness 亦可跨回收与重启保留已观测对话并如实标记不可恢复边界。
6. **会话接入层统一编号，顺序以 Harness 为准**：在主会话接入 ACP 事件的第一入口（`auriga-control-plane::session_hub`）统一分配单调递增的 `TimelineEventStamp { generation, eventSeq, anchorSeq }`，实时 `CursorStream` 推送、弱网帧合并、`transcript.db` 快照落盘、轮次分页与重启恢复全部按同一套编号流转；工具晚完成时仅在首次 `anchorSeq` 位置原位更新状态并分配新 `eventSeq`，不重排后续文字；快照写入失败时标记水位缺口并在重激活时推进 `generation`，绝不阻塞实时推送。
7. **允许同目录并行，单会话单端执掌写控制**：不同主会话可并行操作同一工作目录（无目录独占锁）；单个活跃主会话同一时刻至多允许 1 台受信客户端持有写控制权（`controlEpoch` 由每次宿主启动生成的启动代际与宿主单次运行内全局单调计数组成，对外为只做相等比较的不透明字符串；支持顶号式显式接管，其余受信设备共享只读观察，释放或重启后控制持有状态自动归零，且因启动代际变化与计数不重置，旧 `controlEpoch` 永不与新值相等）。
8. **窗口关闭或网络断开不停止任务**：桌面窗口关闭退驻系统托盘、移动页面关闭或网络切换均不中止正在运行的 `Run`、待决审批或 ACP 连接。
9. **不确定即明确标记**：异常中断不盲目重发输入，不伪造外部副作用成功或失败，不复用失效审批。
10. **资源受控回收与最高共同可用协议**：默认最多活跃加载 50 个主会话（子会话不单独计数），无保护任务的主会话 30 分钟无活动自动回收；每次新建 ACP 连接优先协商平台已实现的最高共同可用协议版本（ACP v2 优先，按规范回退 v1）。

## 2. 物理运行拓扑与单一共享通信入口

```mermaid
flowchart TB
  subgraph Clients["客户端层（同核异构：共享通信契约与原子卡片，分离应用外壳）"]
    DesktopUI["@auriga/desktop-workbench (SolidJS + TS)<br/>宽屏多栏控制台 | 本地目录联动 | 配对指纹弹窗 | 远程热开关"]
    RemoteUI["@auriga/remote-companion (SolidJS + TS)<br/>零 Tauri 依赖 | 触屏优先单列流 | 聚焦看流、对话、接管与一键审批"]
    LocalCLI["auri CLI<br/>无头启停 / 状态查询 / 配对指纹审批 / 应急设备撤销 / 备份"]
  end

  subgraph HostProcess["单一 Rust 原生宿主进程（auriga-host：GUI 托盘模式 / --headless 模式）"]
    TauriShell["Tauri v2 桌面壳适配器<br/>进程内 IPC（或附着已有宿主管道）+ auriga-blob://<br/>授予 AccessScope::LocalOwner"]
    WebGateway["auriga-remote-gateway：热插拔同源 Web 网关 (Direct TLS + WSS)<br/>Cargo 依赖图零控制面依赖 | 编译期物理隔离本机权限<br/>固定授予 AccessScope::RemoteClient + /api/access/v1/blobs"]
    PipeServer["本机 Owner Named Pipe<br/>Windows 当前用户 SID 精确校验<br/>授予 AccessScope::LocalOwner"]

    subgraph ControlPlane["auriga-control-plane（对齐 control.db 单一 ACID 事务边界）"]
      CommEngine["单一响应式共享通信入口（gateway）<br/>所有连接统一经此入口：握手绑定 ConnectionGrant 权限范围<br/>Command 幂等指令 | Watch 状态覆盖流 | CursorStream 帧合并"]
      Domains["核心垂直业务域（CapabilityToken 编译期防越权）<br/>trust (身份/配对/controlEpoch) | session_hub (统一事件定序/容量/队列/审批) | ops (审计/删除/备份)"]
    end

    Transcript["auriga-transcript<br/>独立 10 GiB transcript.db<br/>原样消费统一事件编号 / 轮次分页 / Blob 缓存"]
    Driver["auriga-harness-driver<br/>标准 ACP v1/v2 客户端<br/>Windows Job Object 进程树沙箱"]
    Contract["auriga-contract<br/>单一真源 DTO、AccessScope、TimelineEventStamp 与错误码"]
  end

  DesktopUI <==>|"进程内 IPC 或附着 Owner Pipe + auriga-blob://"| TauriShell
  RemoteUI <==>|"弱网自适应合并 WSS + HTTPS"| WebGateway
  LocalCLI <==>|"Owner Named Pipe"| PipeServer

  TauriShell --> CommEngine
  WebGateway --> CommEngine
  PipeServer --> CommEngine
  CommEngine --> Domains
  Domains --> Transcript
  Domains --> Driver
  CommEngine -.-> Contract
```

### 2.1 单原生宿主、按需生灭 WebView2 与无冲突管道附着

因节点身份私钥采用 Windows DPAPI **当前用户范围**保护（禁止降级为机器范围密钥或以系统服务账户运行），Auriga 的控制面与存储收敛于当前用户的单一宿主进程，并通过统一的本机 Owner Named Pipe 消除桌面端与后台守护进程的并存冲突：

- **桌面托盘常驻模式（默认内嵌宿主）**：当本机尚无运行中的宿主时，桌面进程获取数据目录独占锁、驻留系统托盘并暴露本机 Owner Named Pipe；关闭主窗口时调用 `destroy()` **彻底销毁操作系统级 `WebView2` 渲染子进程组**（UI 渲染内存归零，且渲染进程任何异常均不影响宿主内的活跃 ACP 任务）；点击托盘图标或收到待授权提醒打开窗口时，动态重建 WebView 并秒级附着内存会话状态。
- **无头命令行模式（`auri daemon start`）**：跳过 Tauri GUI 与托盘初始化，以纯控制台宿主获取同一数据目录独占锁并暴露完全一致的本机 Owner Named Pipe；若检测到本机已有宿主在线则明确报告运行状态而不重复抢锁。
- **桌面端与后台进程同时运行的无冲突附着**：由于桌面端、CLI 与远程端全部走同一个共享通信入口且本机管道同样授予 `AccessScope::LocalOwner` 权限范围，当 `auri daemon start` 无头宿主已在后台运行并监听本机 Owner Named Pipe 时，启动桌面应用不再因目录锁冲突报错退出，而是自动切换为 `AttachedOwnerPipe` 本机附着客户端模式接入后台宿主（`auriga-blob://` 经管道转发只读流读取，关闭桌面窗口不影响后台无头宿主继续运行）；仅在目录锁被占用且管道不可达的异常状态下明确报错退出。
- **确定性关闭顺序**：仅在宿主收到“退出节点”或 `auri stop` / 系统退出信号时，按“停止网络与管道新连接受理 → 排空活跃客户端连接 → 收敛 ACP 实例并确认 Windows Job Object 活动进程数归零 → 等待双轨 SQLite 工作线程完整 `join` → 释放数据目录独占锁”的固定顺序停机。

### 2.2 本机免证书开箱即用与远程网关热插拔

同源 Web 网关（Direct TLS + WSS）作为宿主的可动态启停子服务运行：

- **纯本机模式（`LocalOnlyDisabled`）**：未开启远程访问时无需准备 TLS 证书、不绑定任何外部 TCP 端口，本机桌面端与 CLI 直接开箱使用全部能力。
- **远程同源模式（`EnabledDirectTls`）**：本机 Owner（经桌面端或 CLI）配置受信任 TLS 证书与明确监听地址（如 Tailscale 接口 IP）并开启开关后，宿主在不中断任何活跃 ACP 会话的前提下动态拉起 HTTPS/WSS 监听；关闭开关则优雅排空远程连接并释放端口。

## 3. Rust 模块划分与编译期安全边界

后端按 **「物理存储事务边界」** 与 **「外部系统隔离边界」** 划分为根 Cargo Workspace 下的 6 个单向依赖 Crate，严禁循环依赖或跨包裸传数据库事务：

| Crate 路径 | 职责边界 | 存储与安全约束 |
|---|---|---|
| [crates/auriga-contract](../../crates/auriga-contract/Cargo.toml) | 跨端协议契约单一真源：定义公开请求/响应 DTO、三原语信封、`AccessScope`、`ControlEpoch`、`TimelineEventStamp`、流合并策略与公开错误分类。 | 零异步、零数据库、零系统调用依赖；公开错误类型严禁携带私钥、凭据或敏感正文。 |
| [crates/auriga-harness-driver](../../crates/auriga-harness-driver/Cargo.toml) | 纯粹的下行运行时：负责无 Shell 直接拉起子进程、Windows `CREATE_SUSPENDED` 挂起绑定 `KILL_ON_JOB_CLOSE` 作业对象、句柄继承白名单以及 ACP v1/v2 原始 JSON 保真通信。 | 完全不感知多客户端、配对、数据库或缓存；保留未知协议扩展字段与原始大数词法。 |
| [crates/auriga-transcript](../../crates/auriga-transcript/Cargo.toml) | 独占维护展示快照库（`transcript.db`）：原样消费会话接入层统一签发的 `TimelineEventStamp` 进行结构化投影、维护 `SnapshotWatermark`、执行 30 天滑动淘汰与 10 GiB 容量治理、轮次分页及 `Blob` 缓存读取。 | 与 `control.db` 物理隔离，不自行生成独立事件序号；慢查询或磁盘写入异常通过 `has_write_gap` 标记降级并上报，不阻断控制面与实时流执行。 |
| [crates/auriga-control-plane](../../crates/auriga-control-plane/Cargo.toml) | 独占维护核心控制面库（`control.db`）的 ACID 事务，内聚 `trust`、`session_hub`（含 `SessionEventSequencer`）、`ops` 三大业务子模块，并由 `gateway` 提供单一响应式共享通信入口。 | 所有接入路径统一经 `gateway` 在握手时签发不可伪造、不可复制的 `ConnectionGrant`：本机 `LocalOwnerConnector` 连接持有 `LocalOwnerToken`，远程 `RemoteClientConnector` 连接恒不含 `LocalOwnerToken`；业务域写方法在编译期强制校验 `ClientReadToken`、`SessionWriteToken` 或 `LocalOwnerToken`（由 `compile_fail` 文档测试守护）。 |
| [crates/auriga-remote-gateway](../../crates/auriga-remote-gateway/Cargo.toml) | 热插拔同源远程 Web 网关：承载 `remote-companion` 静态资源的 HTTPS 服务、转发至共享通信入口的 WSS 通道与 `/api/access/v1/blobs` 受鉴权旁路读取。 | **编译期依赖图物理隔离**：在 `Cargo.toml` 层级**仅依赖 `auriga-contract`**，严禁依赖 `auriga-control-plane`、`auriga-host`、`auriga-harness-driver` 或 `auriga-transcript`（由 `tests/owner_isolation.rs` 强制守护），从编译器根源杜绝触碰任何本机 Owner 令牌或控制面内部接口。 |
| [crates/auriga-host](../../crates/auriga-host/Cargo.toml) | 宿主装配入口与本机传输适配层：承载 Tauri v2 壳（进程内宿主与管道附着双模式）、`auriga-blob://` 自定义协议、本机 Owner Named Pipe、`auri` CLI 二进制及远程网关生命周期装配。 | 本机进程内通道与经当前用户 SID 核验的 Owner Named Pipe 接入 `LocalOwnerConnector`；远程网关仅注入锁定 `AccessScope::RemoteClient` 的受限远程通道。 |

## 4. 单一响应式共享通信层与旁路大载荷通道

三条接入路径（桌面 IPC、本机 Owner Named Pipe、远程同源 WSS）全部汇入同一个共享通信入口，统一承载 **3 类标准响应式原语 + 1 条大载荷旁路流**，本机与远程的差异仅由连接握手绑定的 `AccessScope` 与 `CoalescePolicy` 决定：

1. **`Command<Req, Res>`（幂等指令）**：统一承载对等会话指令（会话创建、输入入队、`controlEpoch` 接管/释放、严格审批裁决、显式纳管与原生删除）以及本机宿主管控指令（配对发起与公钥指纹审批、远程网关热开关、宿主路径配置、备份恢复、停机）；绑定客户端稳定 `requestId` 在 `control.db` 执行幂等去重，宿主管控指令在通信引擎内强制校验当前连接持有 `AccessScope::LocalOwner`（`&LocalOwnerToken`）。
2. **`Watch<State>`（状态快照覆盖流）**：承载容量水位、可信设备清单、待审批配对请求（按 `LocalOwner` 范围开放，使 `auri device` CLI 与桌面弹窗共用同一审批通道）、工作区/配置目录及单主会话 `SessionControlSnapshot`（`controlEpoch`）。订阅即获最新完整状态，未消费的中间旧状态在服务端自动覆盖丢弃。
3. **`CursorStream<Delta>`（带统一事件编号的有序游标增量流 + 自适应帧合并）**：专用于对话时间线与子 Agent 步骤流，每帧携带 `session_hub` 会话接入层统一签发的 `TimelineEventStamp { generation, eventSeq, anchorSeq }`：
   - **本机通道（Tauri IPC `Channel` 与本机 Owner Named Pipe）**：采用 `MicroBatch16Ms` 策略按 60fps 帧率低延迟推送；
   - **远程同源通道（WSS）**：采用 `AdaptiveBackpressure` 策略，当检测到对端发送缓冲积压时，服务端在内存自动将同一 `anchorSeq` 条目的连续增量折叠合并为保留最新 `eventSeq` 的单帧状态后下发，防止慢连接拖垮内存或引发移动端集中重绘发热。
4. **大体积 `Blob` 零拷贝旁路流**：图片附件、大型工具输出与长文件 Diff 不塞入主消息 JSON 流，仅在时间线条目中传递元数据与内容摘要引用；桌面端通过只读自定义协议 `auriga-blob://localhost/<blob-id>` 流式读取（附着后台宿主时经本机管道转发只读流），同源 Web 端通过受鉴权路径 `/api/access/v1/blobs/<blob-id>` 按需分片拉取。

## 5. 核心领域对象与数据权威边界

| 领域事实 | 权威来源 | Auriga 平台职责 |
|---|---|---|
| 原生会话列表、消息、工具记录、父子关系与上下文恢复 | **Harness 原生权威** | 按标准 ACP 能力发现、重放或轻量 `session/resume` 恢复；在 `transcript.db` 维护受控淘汰的结构化展示快照，绝不解析厂商私有文件或回灌文本上下文。 |
| 会话时间线事件定序（`TimelineEventStamp`） | **`session_hub` 会话接入层唯一签发** | 在接收 ACP 事件与标准重放的第一入口统一分配 `(generation, eventSeq, anchorSeq)`，实时流推送与 `transcript.db` 快照持久化共用同一编号；无缺口重启从快照最大 `eventSeq + 1` 续接，外部历史改写重放或快照写入缺口恢复时推进 `generation`。 |
| 节点身份、客户端信任、命令受理去重、严格审批裁决与最小审计 | **`control.db` 持久权威** | 关键控制动作在事务提交后方视为生效或向 Harness 交付；不将提示词或工具输出正文永久写入控制面库。 |
| 单主会话客户端写控制权（`SessionControlState`） | **宿主运行期内存权威** | 按根主会话维护当前 `controllerClientId` 与 `controlEpoch`（启动代际 + 运行期全局单调计数，计数不随会话释放或重新加载重置）；能力令牌只证明签发时核验通过，写入时须在会话串行化点重新校验当前 `controlEpoch`。本机桌面窗口与远程同源浏览器平等参与显式接管协调，随会话释放或宿主重启将控制持有关系归零。 |
| 活跃进程与前台/后台工作状态 | **运行时实时观测** | 由 `auriga-harness-driver` 与 `session_hub` 按协议生命周期及作业对象实时判定；未知结果如实标记，不伪装成功或空闲。 |
