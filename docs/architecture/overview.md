# Auriga 总体系统架构

本文定义 **Auriga**（CLI 命令：`auri`）的产品定位、跨平台单节点运行拓扑、并发与模块边界、共享通信协议以及外部客户端对接标准。已正式交付落地的产品行为以 `openspec/specs/` 长期规格为唯一权威，从 `v2` 存量分支向新架构同步与演进的阶段排期见 [能力地图与同步路线图](capability-map.md)，桌面前端与跨 WebView 样式规范见 [桌面前端与跨平台样式架构](frontend-and-styling.md)，领域术语见 [领域术语表](../../openspec/GLOSSARY.md)。

## 1. 一页摘要与核心原则

Auriga 是面向个人使用的单节点 Harness 控制面平台，支持 **Windows、macOS、Linux** 三大桌面与服务器操作系统，基于标准 ACP（Agent Client Protocol）统一管理 Codex、Pi 等 Harness 的实例生命周期、会话调度、单会话写控制权、严格权限审批、结构化历史展示快照、审计与一致性备份。

系统采用 **「跨平台单一 Rust 原生宿主 + 单一响应式共享通信入口 + Tauri v2 桌面工作台（SolidJS + TypeScript，支持进程内宿主与本机附着双模式）+ 热插拔纯协议远程网关（对外服务独立移动端与推送中继项目）」** 形态，严格遵循以下核心原则：

1. **一个完整节点，外部客户端解耦**：本仓库聚焦交付三平台原生宿主、桌面工作台与 `auri` CLI，**不内置网页伴侣端**；控制面、进程运行时与双轨存储均内聚于用户控制的单节点实例中。移动端 App（Android / iOS）与推送通知中继作为独立外部项目，仅通过公开标准客户端协议接入宿主；网络隧道（如 Tailscale）仅作传输层路径，不替代应用层身份认证。
2. **不重复实现模型与工具系统**：推理由 Harness 完成；Auriga 仅通过标准 ACP 协商、调度、观测与审计其暴露的行为。
3. **原生上下文由 Harness 恢复**：平台保存显式接入来源与原生会话标识，调用原生 `session/resume` 或 `session/load` 恢复上下文；绝不将展示快照文本拼回 Prompt 伪造模型上下文。
4. **双轨存储物理隔离**：核心控制面库（`control.db`）仅以 ACID 事务可靠保存配置、客户端身份、会话最高时间线代际、幂等命令、审批裁决、最小审计与删除墓碑；物理隔离的受管展示快照库（`transcript.db`）独立承接首屏秒开与离线分页阅读，快照 I/O 异常绝不阻塞核心安全裁决。
5. **混合自适应恢复与首屏秒开**：打开未加载会话命中有效展示快照时零等待秒开首屏，若对端支持标准重放则后台按容量规则自动拉取校准外部 CLI 增量（满额或异常时优雅降级保留快照阅读）；无标准重放的 Harness 亦可跨回收与重启保留已观测对话并如实标记不可恢复边界。
6. **单会话执行体唯一定序，防崩溃与淘汰复用**：每个活跃根主会话对应唯一串行化执行体（`SessionActor`），独占不可克隆的 `SessionEventSequencer`，在接收 ACP 事件与标准重放的第一入口统一签发 `TimelineEventStamp { generation, eventSeq, anchorSeq }`：
   - **持久代际单调性**：最高已分配 `generation` 持久化于 `control.db`（不随 `transcript.db` 容量淘汰或过期清理归零），同时 `transcript.db` 维护脏打开标记（异常崩溃未正常排空视为写入缺口，恢复时自动递增 `generation`），彻底消除崩溃或淘汰后的序号复用丢帧；
   - **按稳定条目键原位更新**：定序器内部维护当前代际的稳定条目键（如 ACP `toolCallId`）到首次 `anchorSeq` 的映射（换代自动清空），工具晚完成时按条目键分配新 `eventSeq` 并保持首次 `anchorSeq` 原位更新，禁止外部传入裸序号跨代错改。
7. **允许同目录并行，单会话单端执掌写控制**：不同主会话可并行操作同一工作目录（无目录独占锁）；单个活跃主会话同一时刻至多允许 1 台受信客户端持有写控制权（`controlEpoch` 由宿主启动代际与宿主单次运行内全局单调计数组成，对外为只做相等比较的不透明字符串）。写入指令统一在目标 `SessionActor` 串行化点原子复核 `&SessionWriteToken` 的 `controlEpoch`，支持顶号式显式接管，其余受信设备共享只读观察，释放或重启后持有状态归零。
8. **窗口关闭或网络断开不停止任务**：桌面窗口关闭退驻系统托盘（Linux 无系统托盘环境显式提示转后台运行或退出节点）、外部客户端断连或网络切换均不中止正在运行的 `Run`、待决审批或 ACP 连接。
9. **不确定即明确标记**：异常中断不盲目重发输入，不伪造外部副作用成功或失败，不复用失效审批。
10. **受控资源治理与连接协议握手**：活跃主会话容量上限、空闲自动回收阈值与快照保留配额统一通过配置结构注入；新建 ACP 连接优先协商最高共同可用协议版本（ACP v2 优先，按规范回退 v1）；客户端—宿主连接首帧强制执行 `Hello` 协议版本与能力握手，不兼容时明确返回 `ProtocolIncompatible`。

## 2. 物理运行拓扑、并发模型与外部对接

```mermaid
flowchart TB
  subgraph LocalClients["本仓库交付客户端（Windows / macOS / Linux）"]
    DesktopUI["@app/desktop-workbench (SolidJS + TS)<br/>宽屏多栏工作台 | 本地目录联动 | 配对指纹审批 | 远程热开关"]
    LocalCLI["auri CLI<br/>无头启停 / 状态查询 / 配对指纹审批 / 应急设备撤销 / 备份"]
  end

  subgraph ExternalProjects["外部独立项目（仅通过公开标准协议接入，不在本仓库）"]
    ExtApp["移动端 / 外部客户端<br/>授予 AccessScope::RemoteClient"]
    PushRelay["推送中继服务 (APNs / FCM)<br/>授予 AccessScope::RemoteNotifier（只读加密摘要）"]
  end

  subgraph HostProcess["跨平台单一 Rust 原生宿主进程（host：桌面托盘模式 / daemon 无头模式）"]
    TauriShell["Tauri v2 桌面壳适配器<br/>进程内双工通道 或 附着本机 Owner 通道 + auriga-blob<br/>授予 AccessScope::LocalOwner"]
    LocalIPC["本机 Owner 通道（platform）<br/>Win Named Pipe + SID | macOS/Linux UDS + PeerCred<br/>授予 AccessScope::LocalOwner"]
    RemoteGW["remote-gateway：热插拔纯协议远程网关 (WSS + 签名 Blob 流)<br/>Cargo 依赖图零控制面依赖 | 无网页静态资源托管<br/>定义窄后端端口 trait，由 host 绑定受限连接器注入"]

    Gateway["协议网关分发层（gateway）<br/>首帧 Hello 版本握手 | ConnectionGrant 验权 | 自适应背压合并（Append / Replace）"]

    subgraph ControlPlane["control-plane（对齐 control.db 单一 ACID 事务边界）"]
      Supervisor["会话监督者（Supervisor）与每根主会话唯一 SessionActor<br/>独占：SessionEventSequencer | controlEpoch 原子复核 | 输入队列 | 待决审批"]
      Domains["核心垂直业务域（trust 内部唯一签发 CapabilityToken）<br/>trust (身份/配对/controlEpoch) | session_hub (容量/定序/调度/审批) | ops (审计/删除/备份)"]
    end

    Transcript["transcript<br/>独立 transcript.db（脏关闭检测 / 轮次分页 / Blob 缓存）"]
    Driver["harness-driver<br/>零契约耦合 ACP v1/v2 客户端"]
    Platform["platform<br/>密钥环 / 本机通道 / 文件锁 / 进程组回收"]
    Contract["contract<br/>单一真源 DTO、Hello 握手、TimelineEventStamp 与错误分类"]
  end

  DesktopUI <==>|"进程内通道 或 附着本机 Owner 通道"| TauriShell
  LocalCLI <==>|"本机 Owner 通道"| LocalIPC
  ExtApp <==>|"公开客户端协议 WSS + 短期签名 Blob"| RemoteGW
  PushRelay <==>|"公开客户端协议 WSS（仅 Watch AttentionDigest）"| RemoteGW
  PushRelay -.->|"转发端到端加密提醒"| ExtApp

  TauriShell --> Gateway
  LocalIPC --> Gateway
  RemoteGW --> Gateway
  Gateway --> Domains
  Domains --> Supervisor
  Supervisor --> Transcript
  Supervisor --> Driver
  Driver --> Platform
  LocalIPC --> Platform
  Gateway -.-> Contract
```

### 2.1 跨平台单原生宿主、桌面双模式与平台原语

Auriga 的控制面与存储收敛于当前操作系统用户的单一宿主进程（禁止以系统 `root` / 服务账户运行），底层系统差异统一封装于 `crates/platform`：

| 平台能力 | Windows | macOS | Linux |
|---|---|---|---|
| **节点身份密钥保管** | DPAPI（当前用户范围，`CRYPTPROTECT_UI_FORBIDDEN`） | Keychain | Secret Service（无桌面密钥环环境**默认拒绝启动**；仅显式指定权限为 `0600` 且属主为当前用户的密钥文件时降级放行，并在节点状态中明确标记降级保护） |
| **本机 Owner 通道** | Named Pipe + 当前用户 SID 精确校验 | Unix Domain Socket（`0700` 目录 + `LOCAL_PEERCRED` / `getpeereid` 校验） | Unix Domain Socket（`$XDG_RUNTIME_DIR` + `SO_PEERCRED` 校验） |
| **数据目录独占锁** | 操作系统文件独占锁 | `flock` 文件独占锁 | `flock` 文件独占锁 |
| **受管子进程回收** | `CREATE_SUSPENDED` 绑定 `KILL_ON_JOB_CLOSE` 作业对象 | 标准 Unix 独立进程组（`process_group(0)` + `-pgid` `SIGTERM` → `SIGKILL`） | 标准 Unix 独立进程组（`process_group(0)` + `-pgid` `SIGTERM` → `SIGKILL`） |

桌面端在三平台上统一支持两种无冲突运行模式，并**共用同一套协议帧编解码**（进程内模式走内存双工通道，后端只维护单一协议路径）：

- **进程内宿主模式（`InProcessHost`）**：本机尚无运行中宿主时，桌面进程获取数据目录文件锁、暴露本机 Owner 通道并驻留系统托盘；关闭主窗口时调用 `destroy()` 释放 WebView 渲染资源（Linux 无系统托盘桌面环境关闭窗口时，显式提示用户选择“继续后台运行”或“退出节点”）；主动退出节点前若存在活跃 `Run` 或待决审批，必须显式提醒用户确认。
- **无头守护模式（`auri daemon start`）**：跳过 Tauri GUI 初始化，以纯命令行宿主获取同一数据目录文件锁并暴露完全一致的本机 Owner 通道；若已有宿主在线则明确报告运行状态而不重复抢锁。
- **本机通道附着模式（`AttachedOwnerPipe` / 本机 Owner 通道附着）**：当后台宿主已持有目录锁且本机 Owner 通道可达、对端身份与首帧 `Hello` 协议版本核验通过时，桌面应用自动以本机客户端模式附着接入（`auriga-blob` 经本机通道转发只读流，关闭桌面窗口不影响后台宿主运行）。若附着期间后台宿主意外退出，桌面端**不静默自升格**，而是明确提示原宿主已终止并由用户确认是否启动新本地宿主；若目录锁被占且本机通道不可达，则明确报错退出，不自动删除锁文件。
- **确定性关闭顺序**：宿主收到退出指令或系统退出信号时，严格按“停止网络与本机通道新连接受理 → 排空活跃客户端连接 → 经监督者收敛全部 `SessionActor` 并按平台标准原语回收受管子进程组 → 等待双轨 SQLite 工作线程完整 `join` 并清除 `transcript.db` 脏打开标记 → 释放数据目录文件锁”的顺序停机。

### 2.2 本机免配置开箱即用与纯协议远程网关热插拔

远程网关（`remote-gateway`）作为宿主的可动态启停纯协议接入子服务运行，**不托管任何前端网页静态资源**：

- **纯本机模式（`LocalOnlyDisabled`）**：未开启远程访问时免配任何证书、不绑定任何外部 TCP 端口，本机桌面端与 CLI 直接开箱使用全部能力。
- **远程协议开启模式（`EnabledDirectTls`）**：本机 Owner 配置监听地址（如 Tailscale 接口 IP）与 TLS 凭证并开启开关后，宿主在不中断任何活跃 ACP 会话的前提下动态拉起 WSS 与受鉴权 Blob 读取监听；关闭开关则优雅排空外部连接并释放端口。

### 2.3 外部客户端对接与零中心依赖推送接口

外部独立项目（移动端 App、推送中继）与本仓库之间**仅通过公开版本化客户端协议通信**，不共享内部业务 Crate：

1. **客户端协议产品化**：连接首帧通过 `Hello { protocolVersion, productVersion, clientKind, features }` 完成版本与可选能力协商；由 `contract` 单一真源自动生成 TypeScript 类型与 JSON Schema 并按协议版本分发，同时在仓库内提供本地模拟模式的**协议探针宿主**供外部项目在各自 CI 中执行兼容性回归。
2. **零中心依赖推送对接口**：
   - 宿主保持“不主动外连中心服务器、不存储 APNs/FCM 平台推送令牌”；
   - 外部推送中继通过标准设备配对流程（声明客户端类型为 `notifier`，经本机 Owner 指纹审批）获取受限范围 **`AccessScope::RemoteNotifier`**，在结构上不含会话读令牌，仅允许订阅 **`Watch<AttentionDigest>`**（待关注事项摘要流，仅含待审批计数与不透明标识、运行终态通知、控制权被接管事件及修订号，**严禁包含提示词、工具参数、路径或会话正文**）；
   - 移动端配对时额外登记独立的通知加密公钥，宿主按设备分别生成端到端加密摘要密文随 `AttentionDigest` 下发，推送中继仅按 `deviceId` 盲转密文；客户端收到提醒并打开后，必须经正常 `RemoteClient` 协议连接宿主获取权威状态方可执行审批。

## 3. Rust 模块划分与编译期安全边界

后端按 **「物理存储事务边界」**、**「平台系统调用隔离」** 与 **「协议暴露面隔离」** 组织为单向依赖的 Cargo Workspace（当前 Stage 0 已初始化 6 个骨架 Crate；Milestone 1–2 按下表补齐 `crates/platform` 与独立 `crates/gateway`，并解除 `harness-driver` 对 `contract` 的过渡依赖）：

| 模块路径 | 状态 | 职责边界 | 存储与安全约束 |
|---|---|---|---|
| [crates/contract](../../crates/contract/Cargo.toml) | Stage 0 已建骨架 | 跨端协议契约单一真源：定义 `Hello` 版本握手、公开请求/响应 DTO、三原语信封、三种 `AccessScope`（`LocalOwner` / `RemoteClient` / `RemoteNotifier`）、`ControlEpoch`、`TimelineEventStamp`、增量合并语义（`Append` / `Replace`）与公开错误分类。 | 零异步、零数据库、零系统调用依赖；64 位序号在跨语言序列化时明确安全边界；公开错误严禁携带私钥、凭据或敏感正文。 |
| `crates/platform` | Milestone 1 新增 | 跨平台系统原语封装层：统一定义并按 `cfg` 实现三平台密钥保管、本机 Owner 通道与对端凭据核验、数据目录文件锁及受管子进程组回收（Windows Job Object / Unix 进程组）。 | 收口全仓底层系统调用与 `unsafe` 边界（启用 `unsafe_op_in_unsafe_fn = "deny"`）；不感知 ACP 协议或上层业务模型。 |
| [crates/harness-driver](../../crates/harness-driver/Cargo.toml) | Stage 0 已建骨架 | 纯粹的下行 ACP 运行时：通过 `platform` 无 Shell 直接拉起受管子进程组，负责句柄白名单与 ACP v1/v2 原始 JSON 保真通信。 | Milestone 1 移除对 `contract` 的依赖，杜绝上下行契约耦合；保留未知协议扩展字段与原始大数词法。 |
| [crates/transcript](../../crates/transcript/Cargo.toml) | Stage 0 已建骨架 | 独占维护展示快照库（`transcript.db`）：原样消费统一 `TimelineEventStamp` 批量投影落盘、维护 `SnapshotWatermark` 与脏打开标记、执行滑动淘汰与容量治理、轮次分页及 `Blob` 缓存读取。 | 与 `control.db` 物理隔离，不自行生成事件序号；慢查询或写入异常通过有界通道与 `has_write_gap` 标记降级，不阻断控制面与实时流。 |
| [crates/control-plane](../../crates/control-plane/Cargo.toml) | Stage 0 已建骨架 | 独占维护核心控制面库（`control.db`）的 ACID 事务，内聚 `trust`、`session_hub`（含监督者、`SessionActor` 与 `SessionEventSequencer`）、`ops` 三大领域模块，定义平台无关的 `NodeKeyVault` 端口。 | **令牌唯一签发点**：能力令牌构造函数收紧为 `pub(in crate::trust)`，仅允许经 `trust` 核验函数签发不可伪造、不可复制的 `ClientReadToken`、`SessionWriteToken`、`LocalOwnerToken` 与通知订阅凭证；写入方法在 `SessionActor` 串行化点强制复核 `controlEpoch`。 |
| `crates/gateway` | Milestone 2 独立（现暂驻 `control-plane::gateway`） | 传输无关的共享协议分发引擎：执行首帧 `Hello` 版本握手、管理连接生命周期与 `ConnectionGrant`、分发 `Command` / `Watch`（含加密 `AttentionDigest`）/ `CursorStream` 并按通道背压执行自适应增量合并。 | 与 `control.db` 内部表及令牌私有字段编译期隔离，无法自行铸造任何 `CapabilityToken`，仅可调用 `control-plane` 暴露的受控领域接口。 |
| [crates/remote-gateway](../../crates/remote-gateway/Cargo.toml) | Stage 0 已建骨架 | 热插拔纯协议远程接入网关：承载 Direct TLS WSS 接入通道与 `/api/access/v1/blobs` 短期签名旁路流读取；由自身定义窄异步后端端口 `RemoteBackend` trait。 | **编译期依赖图物理隔离**：仅依赖 `contract`（Milestone 2 升级为基于 `cargo metadata` 的完整传递依赖门禁），严禁依赖 `control-plane`、`gateway`、`host`、`platform`、`harness-driver` 或 `transcript`。 |
| [crates/host](../../crates/host/Cargo.toml) | Stage 0 已建骨架 | 跨平台宿主装配入口与本机适配层：承载 Tauri v2 壳（进程内与本机附着双模式）、`auriga-blob` 自定义协议、本机 Owner 通道服务、`auri` CLI 二进制及 `RemoteBackend` 装配注入。 | 将 `platform` 实现注入 `control-plane`，并将 `RemoteClientConnector` / 通知连接器作为 `remote-gateway` 后端实现的唯一受限入口绑定。 |

## 4. 单一响应式共享通信层与旁路大载荷通道

本机进程内通道、本机 Owner 通道（CLI 及附着模式桌面端）与远程 WSS 通道全部汇入同一个协议网关入口，在通过首帧 **`Hello` 版本与能力握手**后，统一承载 **3 类标准响应式原语 + 1 条受鉴权大载荷旁路流**：

1. **`Command<Req, Res>`（强类型幂等指令）**：统一承载对等会话指令（会话创建、输入入队、`controlEpoch` 接管/释放、严格审批裁决、显式纳管与原生删除）以及本机宿主管控指令（配对发起与公钥指纹审批、远程网关热开关、宿主路径配置、备份恢复、停机）；绑定客户端稳定 `requestId` 在 `control.db` 执行幂等去重，宿主管控指令强制校验当前连接持有 `&LocalOwnerToken`，所有命令在 `RemoteNotifier` 范围下全部拒绝。
2. **`Watch<State>`（状态快照覆盖流）**：承载容量水位、可信设备清单、待审批配对请求（仅 `LocalOwner` 范围开放，桌面端与 `auri device` 共用）、工作区/配置目录、单主会话 `SessionControlSnapshot`（`controlEpoch`）以及面向 `RemoteNotifier` 的端到端加密 **`AttentionDigest`**。订阅即获最新完整状态，未消费的中间旧状态在服务端自动覆盖丢弃。
3. **`CursorStream<Delta>`（带游标续接与语义合并的有序增量流）**：专用于对话时间线与子 Agent 步骤流（`RemoteNotifier` 无权订阅），客户端订阅时可携带上次已知 `(generation, lastEventSeq)` 水位无缝续接，若服务端代际已推进则首帧下发显式换代重置通知引导重拉快照。增量合并与权限范围解耦，所有连接统一采用自适应背压：无积压时低延迟直推；出现发送缓冲积压时，服务端按载荷显式合并语义折叠同一 `anchorSeq` 连续增量——文本流执行 **`Append` 拼接**，工具/运行状态执行 **`Replace` 覆盖**，并保留最新 `eventSeq`，杜绝弱网折叠丢字。
4. **大体积 `Blob` 零拷贝旁路流**：图片附件、大型工具输出与长文件 Diff 不塞入主消息 JSON 流，仅在时间线条目中传递元数据与内容摘要引用；桌面端通过 `HostPlatformPort` 构造平台匹配的 `auriga-blob` 只读协议 URL 流式读取（进程内直读缓存，附着模式经本机 Owner 通道流式转发），外部远程客户端通过绑定会话与客户端身份、随设备撤销即时失效的短期签名令牌访问 `/api/access/v1/blobs/<blob-id>` 按需分片拉取。

## 5. 核心领域对象与数据权威边界

| 领域事实 | 权威来源 | Auriga 平台职责 |
|---|---|---|
| 原生会话列表、消息、工具记录、父子关系与上下文恢复 | **Harness 原生权威** | 按标准 ACP 能力发现、重放或轻量 `session/resume` 恢复；在 `transcript.db` 维护受控淘汰的结构化展示快照，绝不解析厂商私有文件或回灌文本上下文。 |
| 会话时间线事件定序（`TimelineEventStamp`）与最高代际 | **`SessionActor` 唯一签发 + `control.db` 持久最高代际** | 在 `SessionActor` 入口独占定序器统一分配 `(generation, eventSeq, anchorSeq)`，按稳定条目键维护当前代际原位更新锚点；最高已分配 `generation` 持久化于 `control.db` 防淘汰回退，配合 `transcript.db` 脏打开标记拦截异常崩溃缺口。 |
| 节点身份、客户端信任、命令受理去重、严格审批裁决与最小审计 | **`control.db` 持久权威** | 关键控制动作在事务提交后方视为生效或向 Harness 交付；不将提示词或工具输出正文永久写入控制面库。 |
| 单主会话客户端写控制权（`SessionControlState`） | **`SessionActor` 运行期内存权威** | 按根主会话独占维护当前 `controllerClientId` 与 `controlEpoch`（启动代际 + 运行期全局单调计数，不随会话释放重置），在 `SessionActor` 串行化点原子复核 `&SessionWriteToken`。本机桌面窗口与外部受信客户端平等参与显式接管协调，随会话释放或宿主重启归零。 |
| 活跃进程与前台/后台工作状态 | **运行时实时观测** | 由 `harness-driver`、`platform`（Windows Job Object / Unix 进程组）与 `SessionActor` 按协议生命周期实时判定；未知结果如实标记，不伪装成功或空闲。 |
