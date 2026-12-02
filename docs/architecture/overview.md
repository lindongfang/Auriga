# Auriga 总体系统架构

本文定义 **Auriga**（CLI 命令：`auri`）的产品定位、跨平台单节点运行拓扑、并发与模块边界、共享通信协议以及外部客户端对接标准。已正式交付落地的产品行为以 `openspec/specs/` 长期规格为唯一权威，从 `v2` 存量分支向新架构同步与演进的阶段排期见 [能力地图与同步路线图](capability-map.md)，已确认的架构决策见 [架构决策记录](decisions.md)，桌面前端与跨 WebView 样式规范见 [桌面前端与跨平台样式架构](frontend-and-styling.md)，领域术语见 [领域术语表](../../openspec/GLOSSARY.md)。

## 1. 一页摘要与核心原则

Auriga 是面向个人使用的单节点 Harness 控制面平台，支持 **Windows、macOS、Linux** 三大桌面与服务器操作系统，基于标准 ACP（Agent Client Protocol）统一管理 Codex、Pi 等 Harness 的实例生命周期、会话调度、单会话写控制权、严格权限审批、结构化历史展示快照、审计与一致性备份。

系统采用 **「跨平台单一 Rust 原生宿主 + 单一响应式共享通信入口 + Tauri v2 桌面工作台（SolidJS + TypeScript，支持进程内宿主与本机附着双模式，并可作为远程客户端同时连接多个节点）+ 免配证书热插拔纯协议远程网关（对外服务独立移动端与推送中继项目）」** 形态，严格遵循以下核心原则：

1. **一个完整节点，外部客户端解耦**：本仓库聚焦交付三平台原生宿主、桌面工作台与 `auri` 管理与应急 CLI（会话交互只在桌面工作台与已配对远程客户端中进行，支持无图形界面服务器部署，见 [ADR-0004](decisions.md)），**不内置网页伴侣端**；控制面、进程运行时与双轨存储均内聚于用户控制的单节点实例中。移动端 App（Android / iOS）与推送通知中继作为独立外部项目，仅通过公开标准客户端协议接入宿主；桌面工作台除管理本机节点外，也作为远程客户端同时连接多个节点（含无图形界面服务器）并汇总展示（见 [ADR-0006](decisions.md)）；远程可达性由用户自备（局域网、VPN、Tailscale 等网络隧道或端口转发），Auriga 不提供中继与自动发现；网络路径不替代应用层身份认证（见 [ADR-0009](decisions.md)）。
2. **不重复实现模型与工具系统**：推理由 Harness 完成；Auriga 仅通过标准 ACP 协商、调度、观测与审计其暴露的行为。
3. **原生上下文由 Harness 恢复**：平台保存显式接入来源与原生会话标识，调用原生 `session/resume` 或 `session/load` 恢复上下文；绝不将展示快照文本拼回 Prompt 伪造模型上下文。
4. **双轨存储物理隔离与系统目录分置**：核心控制面库（`control.db`）置于操作系统标准**应用数据目录**，仅以 ACID 事务保存配置、客户端身份、会话最高时间线代际、有界幂等命令记录、审批裁决、最小审计与删除墓碑；可重建的展示快照库（`transcript.db`）与 `Blob` 缓存置于系统标准**缓存目录**（macOS 标记排除系统备份），流式增量经内存窗口批量合并落盘，快照 I/O 异常绝不阻塞核心安全裁决。
5. **混合自适应恢复与首屏秒开**：打开未加载会话命中有效展示快照时零等待秒开首屏，若对端支持标准重放则后台按容量规则自动拉取校准外部 CLI 增量（满额或异常时优雅降级保留快照阅读）；无标准重放的 Harness 亦可跨回收与重启保留已观测对话并如实标记不可恢复边界。
6. **整棵主子会话树共驻单一 `SessionActor` 唯一定序**：每个活跃根主会话与其派生的整棵子 Agent 会话树**共享同一个串行化执行体（`SessionActor`）**，下行分发器在内存同步维护 `subagentId -> rootSessionId` 映射并按原始顺序串行投递事件与子会话权限审批（从根源消除 `0ms` 子会话审批路由竞态）。`SessionActor` 独占不可克隆的 `SessionEventSequencer`，统一签发 `TimelineEventStamp { generation, eventSeq, anchorSeq }`（全部序号收紧在跨语言 JSON 安全整数上限 `2^53 - 1` 内）：
   - **不透明代际与会话级活跃脏表**：`generation` 是由宿主级分配器签发的不透明令牌（“本次宿主启动随机标识 + 运行期全局单调计数”，与 `controlEpoch` 同构，只做相等比较），跨重启、跨展示快照缓存丢失都不会复用，**无需在 `control.db` 预写任何代际租约**；`transcript.db` 按活跃主会话维护轻量 `active_dirty_sessions` 表（会话挂载写通道时登记，空闲回收排空落盘或优雅停机时移除），仅当快照存在、干净关闭且无写入缺口时沿用原代际续接，其余情况（含快照库不可用）一律分配新代际，冷态历史快照零误伤；
   - **按稳定条目键原位更新与子 Agent 侧表**：定序器按稳定条目键（如 ACP `toolCallId`）维护当前代际 `anchorSeq` 映射（换代自动清空），禁止外部传入裸序号跨代错改；`transcript.db` 同事务维护轻量侧表 `session_subagents`，分页读取任意历史轮次时 O(1) 还原委派卡片。
7. **允许同目录并行，单会话单端执掌写控制**：不同主会话可并行操作同一工作目录（无目录独占锁）；单个活跃主会话同一时刻至多允许 1 台受信客户端持有写控制权（`controlEpoch` 由宿主启动代际与运行期全局单调计数组成，对外为只做相等比较的不透明字符串）。写入指令统一在目标 `SessionActor` 串行化点原子复核 `&SessionWriteToken` 的 `controlEpoch`，支持顶号式显式接管，其余受信设备共享只读观察，释放或重启后持有状态归零。
8. **窗口关闭或网络断开不停止任务**：桌面窗口关闭退驻系统托盘（Linux 无系统托盘环境显式提示转后台运行或退出节点）、外部客户端断连或网络切换均不中止正在运行的 `Run`、待决审批或 ACP 连接。
9. **不确定即明确标记**：异常中断不盲目重发输入，不伪造外部副作用成功或失败，不复用失效审批。
10. **受控资源治理与连接协议握手**：活跃主会话容量上限、空闲自动回收阈值与快照保留配额统一通过配置结构注入；新建 ACP 连接优先协商最高共同可用协议版本（ACP v2 优先，按规范回退 v1）；客户端—宿主连接首帧强制执行 `Hello` 协议版本与能力握手，不兼容时明确返回 `ProtocolIncompatible`；协议发布后只做加法演进，主版本保持严格相等（见 [ADR-0007](decisions.md)）。

## 2. 物理运行拓扑、并发模型与外部对接

```mermaid
flowchart TB
  subgraph LocalClients["本仓库交付客户端（Windows / macOS / Linux）"]
    DesktopUI["@app/desktop-workbench (SolidJS + TS)<br/>宽屏多栏工作台 | 内聚样式与安全消息组件 | 配对指纹审批 | 远程热开关 | 多节点会话汇总"]
    LocalCLI["auri CLI（管理与应急）<br/>无头启停 / 状态 / 配对审批 / 应急撤销 / 远程开关 / 备份 / 诊断"]
  end

  subgraph ExternalProjects["外部独立项目（仅通过公开标准协议接入，不在本仓库）"]
    ExtApp["移动端 / 外部原生客户端<br/>TLS SPKI 指纹固定 | 授予 AccessScope::RemoteClient"]
    PushRelay["推送中继服务 (APNs / FCM)<br/>TLS SPKI 指纹固定 | 授予 AccessScope::RemoteNotifier"]
  end

  subgraph HostProcess["跨平台单一 Rust 原生宿主进程（host：桌面托盘模式 / daemon 无头模式）"]
    TauriShell["Tauri v2 桌面壳适配器<br/>进程内双工通道 或 附着本机 Owner 通道 + auriga-blob<br/>授予 AccessScope::LocalOwner<br/>多节点远程客户端传输（按 nodeId 多路）"]
    LocalIPC["本机 Owner 通道（platform）<br/>Win Named Pipe + SID | macOS/Linux 短路径 UDS + PeerCred<br/>授予 AccessScope::LocalAdmin（核验为桌面工作台时 LocalOwner）"]
    RemoteGW["remote-gateway：免配证书热插拔纯协议网关<br/>默认节点自签 TLS (SPKI 固定) + WSS + 设备 JWS 鉴权 /blobs<br/>Cargo 依赖图仅依赖 contract | 定义窄后端 RemoteBackend trait"]

    subgraph ControlPlane["control-plane（对齐 control.db 单一 ACID 事务边界）"]
      Gateway["共享通信入口子模块（control-plane::gateway）<br/>首帧 Hello 握手 | ConnectionGrant 验权 | 自适应背压合并（Append / Replace）"]
      Supervisor["会话监督者与每棵主子会话树唯一 SessionActor<br/>独占：SessionEventSequencer | controlEpoch 原子复核 | 队列 | 待决审批"]
      Domains["核心垂直业务域（pub(in crate::trust) 唯一签发 CapabilityToken）<br/>trust (身份/配对/controlEpoch) | session_hub (容量/定序/调度/审批) | ops (有界幂等/审计/删除/备份)"]
    end

    Transcript["transcript（系统标准缓存目录）<br/>独立 transcript.db（批量合并落盘 / 脏关闭检测 / session_subagents 侧表 / Blob 缓存）"]
    Driver["harness-driver<br/>零契约耦合 ACP v1/v2 客户端"]
    Platform["platform<br/>密钥环 / 短路径本机通道 / 文件锁 / 进程组回收"]
    Contract["contract<br/>单一真源 DTO、Hello 握手、TimelineEventStamp 与错误分类"]
  end

  DesktopUI <==>|"进程内通道 或 附着本机 Owner 通道"| TauriShell
  LocalCLI <==>|"本机 Owner 通道"| LocalIPC
  ExtApp <==>|"公开协议 WSS + 设备 JWS 鉴权 Blob"| RemoteGW
  PushRelay <==>|"公开协议 WSS（仅 Watch HPKE AttentionDigest）"| RemoteGW
  PushRelay -.->|"按 urgency 转发 HPKE 加密提醒"| ExtApp
  TauriShell <==>|"远程客户端连接：WSS + SPKI 固定 + 设备 JWS（RemoteClient）"| RemoteNodes["其他 Auriga 节点<br/>无头服务器 / 开启远程访问的其他电脑"]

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
| **应用数据与缓存目录分置** | `%LOCALAPPDATA%`（`control.db`）与 `Cache` 子目录（`transcript.db`） | `~/Library/Application Support`（`control.db`）与 `~/Library/Caches`（`transcript.db`，标记 `NSURLIsExcludedFromBackupKey`） | `$XDG_DATA_HOME`（`control.db`）与 `$XDG_CACHE_HOME`（`transcript.db`） |
| **节点身份密钥保管** | DPAPI（当前用户范围，`CRYPTPROTECT_UI_FORBIDDEN`） | Keychain | Secret Service（无桌面密钥环环境**默认拒绝启动**；仅显式指定权限为 `0600` 且属主为当前用户的密钥文件时降级放行，并在节点状态中明确标记降级保护） |
| **本机 Owner 通道与短路径约束** | Named Pipe + 当前用户 SID 精确校验 | 用户专属 `0700` 短临时目录 Unix Domain Socket（规避 `sun_path` **104 字节**内核上限，锁文件记录实际地址）+ `LOCAL_PEERCRED` / `getpeereid` 校验 | `$XDG_RUNTIME_DIR/auriga/` 短路径 Unix Domain Socket（规避 108 字节上限）+ `SO_PEERCRED` 校验 |
| **数据目录独占锁** | 操作系统文件独占锁（`LockFileEx`） | `flock` 文件独占锁 | `flock` 文件独占锁 |
| **受管子进程回收** | `CREATE_SUSPENDED` 绑定 `KILL_ON_JOB_CLOSE` 作业对象 | 标准 Unix 独立进程组（`process_group(0)` + 组长未 `wait` 前 `-pgid` `SIGTERM` → `SIGKILL` + `stdin` EOF） | 标准 Unix 独立进程组（同 macOS，额外挂载 `PR_SET_PDEATHSIG(SIGTERM)` 防宿主强杀孤儿化） |

桌面端在三平台上统一支持两种无冲突运行模式，并**共用同一套协议帧编解码**（进程内模式走内存双工通道，后端只维护单一协议路径）：

- **确定性选主与进程内宿主模式（`InProcessHost`）**：启动第一步对 `host.lock` 执行非阻塞 `try_lock_exclusive()`；抢锁成功说明无存活宿主（可安全清理残留短路径 UDS 文件），桌面进程直接暴露本机 Owner 通道并驻留系统托盘。关闭主窗口时调用 `destroy()` 释放 WebView 渲染资源（Linux 无系统托盘桌面环境关闭窗口时，显式提示用户选择“继续后台运行”或“退出节点”）；主动退出节点前若存在活跃 `Run` 或待决审批，必须显式提醒用户确认。
- **无头守护模式（`auri daemon start`）**：跳过 Tauri GUI 初始化，以纯命令行宿主执行相同的非阻塞抢锁并暴露一致的本机 Owner 通道；若已有宿主在线则明确报告运行状态而不重复抢锁。该形态用于无图形界面服务器部署：会话交互由已配对远程客户端完成，本机 CLI 只做管理与应急（见 [ADR-0004](decisions.md)）。
- **本机通道附着模式（`AttachedOwnerPipe` / 本机 Owner 通道附着）**：当 `try_lock_exclusive()` 返回内核锁冲突（说明有存活宿主持有文件描述符）时，桌面端在有界指数退避窗口（总计 `500ms~1s`，规避守护进程刚抢到锁尚未完成 Socket `listen` 的冷启动竞态）连接本机 Owner 通道，核验对端身份与首帧 `Hello` 协议版本后自动以本机客户端模式附着接入（`auriga-blob` 旁路读取不与控制流混用同一条管道连接，优先由同用户桌面壳凭控制面只读定位元数据直接按 `Range` 只读打开本机缓存文件——Windows 启用 `FILE_SHARE_READ | FILE_SHARE_DELETE` 兼容后台并发淘汰，或走专用短连接旁路，根除大载荷队头阻塞）。若附着期间后台宿主意外退出，桌面端**不静默自升格**，而是明确提示原宿主已终止并由用户确认是否启动新本地宿主；若内核锁确认被占且退避重试后通道仍不可达，则明确报错退出，不自动删除锁文件。
- **纯远程客户端模式**：只用于连接远程节点的电脑可以不启动本机节点：不抢占 `host.lock`，不创建双轨数据库，不暴露本机 Owner 通道，也不拉起 Harness，只经 Rust 侧远程客户端传输连接已配对节点；用户可随时开启本机节点切换为宿主模式（见 [ADR-0010](decisions.md)）。
- **确定性关闭顺序**：宿主收到退出指令或系统退出信号时，严格按“停止网络与本机通道新连接受理 → 排空活跃客户端连接 → 经监督者收敛全部 `SessionActor` 并按平台标准原语回收受管子进程组（Unix 严禁在完成 `-pgid` 信号发送与组排空前释放根子进程句柄，防止内核复用 PGID）→ 等待双轨 SQLite 工作线程完整 `join` 并清空 `transcript.db` 的 `active_dirty_sessions` 记录 → 释放数据目录文件锁”的顺序停机。

### 2.2 免配证书开箱即用与纯协议远程网关热插拔

远程网关（`remote-gateway`）作为宿主的可动态启停纯协议接入子服务运行，**不托管任何前端网页静态资源**：

- **纯本机模式（`LocalOnlyDisabled`）**：未开启远程访问时不绑定任何外部 TCP 端口，本机桌面工作台使用全部能力，CLI 使用管理与应急能力。
- **免配证书远程开启模式（`EnabledDirectTls`）**：因外部接入端均为原生客户端或推送中继进程（无浏览器证书限制），宿主默认使用节点身份自动生成自签名 TLS 凭证，并在配对码中内嵌**节点公钥指纹（SPKI SHA-256）**供对端在 TLS 握手时执行公钥指纹固定（Public Key Pinning），实现**零外部证书配置开箱即用**且无公网证书过期断连风险（同时保留可选配置自定义 TLS 证书的能力）；关闭开关则优雅排空外部连接并释放端口。

### 2.3 外部客户端对接与零中心依赖推送接口

外部独立项目（移动端 App、推送中继）与本仓库之间**仅通过公开版本化客户端协议通信**，不共享内部业务 Crate；桌面工作台连接远程节点时同样只使用这套公开协议，是仓库内第一个远程协议消费方（见 [ADR-0006](decisions.md)）：

1. **客户端协议产品化**：连接首帧通过 `Hello { protocolVersion, productVersion, clientKind, features }` 完成版本与可选能力协商，宿主准入后回送 `Welcome { protocolVersion, productVersion, grantedScope, acceptedFeatures }`；远程连接另随首帧提交设备签名断言 `DeviceAssertion`，权限范围只以信任账本中的配对登记为准，`clientKind` 为对端自报，仅作交叉校验。线上 JSON 格式由 `contract` 单一真源（`serde`）定义，并经 `ts-rs` 自动生成 TypeScript 类型（`cargo test` 逐字比对生成文件作为漂移门禁）；协议发布后只做加法：新增字段可选、未知字段忽略、未知枚举值兜底、新能力经 `features` 协商，并以旧版本线上消息样本测试守护（见 [ADR-0007](decisions.md)）；JSON Schema 与仓库内供外部项目在各自 CI 中执行兼容性回归的本地模拟**协议探针宿主**随 Milestone 5（外部移动端与推送中继对接）补齐。
2. **零中心依赖推送对接口（中继作用域隔离 + HPKE 定长填充加密 + 投递紧急度）**：
   - 宿主保持“不主动外连中心服务器、不存储 APNs/FCM 平台推送令牌”；
   - 外部推送中继通过标准设备配对流程（声明客户端类型为 `notifier`，经本机 Owner 指纹审批）获取受限范围 **`AccessScope::RemoteNotifier`**，`ConnectionGrant` 在编译期枚举结构上物理不含会话读令牌，仅允许订阅 **`Watch<AttentionDigest>`**；
   - 移动端配对时额外登记独立的通知加密公钥、绑定所属 `notifier` 并生成独立于真实 `deviceId` 的随机不透明路由标识 `pushTargetId`（撤销移动设备时同事务级联擦除通知公钥并停发摘要）。每个 `RemoteNotifier` 仅能观测显式委托给它的目标条目信封 `{ pushTargetId, notificationId, urgency: "alert" | "silent", ciphertext }`：外层仅暴露不透明路由标识、去重标识与投递紧急度（新增待批或异常中断标 `alert` 响铃弹窗，桌面端已处理完毕需撤回先前未读提醒时标 `silent` 静默消角标，本身无需提醒时直接静默抑制不下发网络帧，防止电脑操作导致手机误震动或向中继泄漏活跃节拍）；内层摘要（仅含待批计数与不透明标识、运行终态、控制权接管事件，**严禁含提示词、参数、路径或正文**）统一填充（Padding）至固定块长度（如 `256B`）消除密文长度侧信道，采用标准 **HPKE（RFC 9180）** 加密并将 `(nodeId, pushTargetId, revision, urgency)` 绑定为关联认证数据（AAD）防止中继篡改紧急度或重放旧密文。客户端点开提醒后，必须经正常 `RemoteClient` 协议连接宿主获取权威状态方可执行审批。

## 3. Rust 模块划分与编译期安全边界

后端按 **「物理存储事务边界」**、**「平台系统调用隔离」** 与 **「远程暴露面隔离」** 组织为单向依赖的 **7-Crate** Cargo Workspace（当前 Stage 0 已初始化 6 个骨架 Crate；Milestone 1 新增 `crates/platform` 并解除 `harness-driver` 对 `contract` 的过渡依赖，`gateway` 保持为 `control-plane` 内部子模块并由 `pub(in crate::trust)` 编译器隐私边界隔离令牌铸造）：

| 模块路径 | 状态 | 职责边界 | 存储与安全约束 |
|---|---|---|---|
| [crates/contract](../../crates/contract/Cargo.toml) | Stage 0 已建骨架 | 跨端协议契约单一真源：定义 `Hello` 版本握手、公开请求/响应 DTO、三原语信封、四种 `AccessScope`（`LocalOwner` / `LocalAdmin` / `RemoteClient` / `RemoteNotifier`，其中 `LocalAdmin` 随 Milestone 1 新增）、`ControlEpoch`、`TimelineEventStamp`（限定 `2^53 - 1` 安全边界）、增量合并语义（`Append` / `Replace`）、`StreamLagged` 降级控制帧、`AttentionDigest` 信封与公开错误分类（含 `ProtocolIncompatible`）。 | 零异步、零数据库、零系统调用依赖；64 位序号在定序源头收紧至 `MAX_SAFE_TIMELINE_SEQ`（`2^53 - 1`）消除 JS/JSON 精度丢失；公开错误严禁携带私钥、凭据或敏感正文。 |
| `crates/platform` | Milestone 1 新增 | 跨平台系统原语封装层：统一定义并按 `cfg` 实现系统应用数据/缓存目录解析、密钥保管、短路径本机 Owner 通道与对端凭据及对端进程核验（拒绝受管 Harness 进程树，见 [ADR-0005](decisions.md)）、`try_lock_exclusive` 数据目录文件锁及受管子进程组回收（Windows Job Object / Unix 进程组组长守卫 + Linux `PR_SET_PDEATHSIG`）。 | 收口全仓底层系统调用与 `unsafe` 边界（启用 `unsafe_op_in_unsafe_fn = "deny"`）；不感知 ACP 协议或上层业务模型。 |
| [crates/harness-driver](../../crates/harness-driver/Cargo.toml) | Stage 0 已建骨架 | 纯粹的下行 ACP 运行时：通过 `platform` 无 Shell 直接拉起受管子进程组，负责句柄白名单与 ACP v1/v2 原始 JSON 保真通信。 | Milestone 1 移除对 `contract` 的依赖，杜绝上下行契约耦合；保留未知协议扩展字段与原始大数词法。 |
| [crates/transcript](../../crates/transcript/Cargo.toml) | Stage 0 已建骨架 | 独占维护系统缓存目录下的展示快照库（`transcript.db`）：接收 `TimelineEventStamp` 执行内存窗口批量合并落盘（Write Coalescing）、同事务维护 `session_subagents` 侧表、会话落盘水位与会话级活跃脏表 `active_dirty_sessions`，执行滑动淘汰、轮次分页及 `Blob` 缓存读取。 | 与 `control.db` 物理隔离，不自行生成事件序号或代际；与 `control-plane` 互不依赖，恢复依据由 `host` 适配为 `control_plane::snapshot::SnapshotRecoverySource` 注入；慢查询或写入异常通过有界通道与 `has_write_gap` 标记降级，不阻断控制面与实时流。 |
| [crates/control-plane](../../crates/control-plane/Cargo.toml) | Stage 0 已建骨架 | 独占维护核心控制面库（`control.db`）的 ACID 事务，内聚 `trust`、`session_hub`（含监督者、整棵主子会话树共享的 `SessionActor`、宿主级不透明代际分配器与不可克隆 `SessionEventSequencer`）、`snapshot`（展示快照库恢复端口）、`ops`（含两级有界幂等治理）三大领域模块及 `gateway` 共享通信入口子模块。 | **子模块级编译期防伪造与唯一准入入口**：`trust::TrustGate` 是唯一连接准入入口（本机连接比对平台对端操作系统用户与节点所有者，远程连接按信任账本配对登记确定角色并核验设备签名，撤销或重新配对推进认证代际使既有授权失效）；能力令牌私有字段与签发函数严格限定为 `pub(in crate::trust)`（由 `compile_fail` 测试守护），`ConnectionGrant` 按枚举隔离 `RemoteNotifier` 无读令牌；会话写入统一在 `SessionActor` 串行化点复核 `controlEpoch`。 |
| [crates/remote-gateway](../../crates/remote-gateway/Cargo.toml) | Stage 0 已建骨架 | 免配证书热插拔纯协议远程网关：承载节点自签（SPKI 固定）/ 自定义 TLS 的 WSS 接入通道与设备 JWS 请求头鉴权的 `/api/access/v1/blobs`（支持 HTTP `Range` 分片）；由自身定义传输层窄后端端口 `RemoteBackend`（只做 `authenticate(Hello, DeviceAssertion)` 准入并返回对网关不透明的会话句柄，之后的命令与流统一交给 `control-plane::gateway`，不在端口上逐个镜像业务指令）。 | **编译期依赖图物理隔离**：仅依赖 `contract`（由 [workspace_dependency_rules.rs](../../crates/host/tests/workspace_dependency_rules.rs) 基于 `cargo metadata` 校验全工作区依赖方向与远程网关传递闭包），严禁依赖 `control-plane`、`host`、`platform`、`harness-driver` 或 `transcript`。 |
| [crates/host](../../crates/host/Cargo.toml) | Stage 0 已建骨架 | 跨平台宿主装配入口与本机适配层：承载 Tauri v2 壳（进程内与本机附着双模式，以及在 Rust 侧连接远程节点的多节点客户端传输）、强制 `Origin` 核验的 `auriga-blob` 自定义协议、本机 Owner 通道服务、`auri` 管理与应急 CLI 二进制及 `RemoteBackend` 装配注入。 | 将 `platform` 实现注入 `control-plane`，并把控制面唯一准入闸门 `trust::TrustGate` 绑定为 `remote-gateway` 的后端实现（会话句柄即 `ConnectionGrant`）。 |

## 4. 单一响应式共享通信层与旁路大载荷通道

本机进程内通道、本机 Owner 通道（CLI 及附着模式桌面端）与远程 WSS 通道全部汇入 `control-plane::gateway` 共享入口，在通过首帧 **`Hello` 版本与能力握手**后，统一承载 **3 类标准响应式原语 + 1 条受鉴权大载荷旁路流**：

1. **`Command<Req, Res>`（两级有界幂等强类型指令）**：统一承载对等会话指令与本机宿主管控指令，按 **`(clientId, requestId)` 复合作用域**执行幂等去重并比对请求参数摘要（同键异参返回 `InvalidRequest` 冲突）；指令为强类型判别联合，幂等记录的持久级别由宿主按指令类型静态确定，客户端不在线上声明（见 [ADR-0008](decisions.md)）。为消除 SQLite 单写锁争用实行两级存储：涉及 `control.db` 持久状态或向 Harness 派发外部副作用的指令，与业务变更在**同一个 `control.db` 事务**内原子写入幂等记录并按滑动窗口（如 24 小时或单客户端有界条数）自动清理；权威仅在 `SessionActor` 运行期内存且重启归零的瞬态协调指令（如 `controlEpoch` 接管/释放、临时槽位释放），在内存有界环形表（Bounded LRU）内去重，不触碰 `control.db` 写锁。宿主管控指令强制校验本机管理凭证（`LocalOwner` 与 `LocalAdmin` 均持有）；会话写入、权限审批与控制权接管只对 `LocalOwner` 与 `RemoteClient` 开放，`LocalAdmin` 一律拒绝；所有命令在 `RemoteNotifier` 范围下全部拒绝。
2. **`Watch<State>`（状态快照覆盖流）**：承载容量水位、可信设备清单、待审批配对请求（仅本机 `LocalOwner` / `LocalAdmin` 范围开放）、工作区/配置目录、单主会话 `SessionControlSnapshot`（`controlEpoch`）以及面向 `RemoteNotifier` 按中继作用域过滤、定长填充且 HPKE 端到端加密的 **`AttentionDigest`**（含外层 `urgency` 投递提示）。订阅即获最新完整状态，中间旧态自动覆盖。
3. **`CursorStream<Delta>`（带游标续接、跨交错帧索引合并与有界降级的有序增量流）**：专用于对话时间线与子 Agent 步骤流（`RemoteNotifier` 无权订阅），支持携带 `(generation, lastEventSeq)` 水位续接与换代重置通知。所有连接统一采用自适应背压：无积压时直推；出现积压时，单连接待发缓冲通过“有序队列 + `anchorSeq` 槽位索引”**跨主子交错帧 O(1) 原位合并**仍在待发窗口内的同一锚点增量（文本流执行 **`Append` 拼接**，工具/运行状态执行 **`Replace` 覆盖**；窗口内出现过 `Replace` 的合并帧保持 `Replace` 下发，避免客户端把完整状态再次追加；并将合并槽位移至待发队尾、更新为最新 `eventSeq` 以严格保持线上序号单调递增，线上 `eventSeq` 因此**不保证连续**）。时间线换代时丢弃旧代待发帧并向调用方返回显式换代重置信号，由流层先下发重置通知。单流待发缓冲设置字节硬上限（如 `4 MiB`）：仅当已有积压且总量触顶时判定为慢连接（空闲连接上的单个超限帧照常下发，超大载荷应由上游改走 `Blob` 旁路），立即清空该连接积压缓冲并下发 `StreamLagged { generation, watermark }` 控制帧引导客户端分页补齐重续，绝不反压阻塞 `SessionActor` 或无限膨胀内存。
4. **大体积 `Blob` 零拷贝旁路流**：图片附件、大型工具输出与长文件 Diff 仅在时间线传递元数据与摘要引用；桌面端通过 `HostPlatformPort` 构造平台匹配的 `auriga-blob` 只读协议 URL 流式读取（宿主处理器强制校验请求 `Origin` 精确等于桌面主窗口 Origin，固定返回 `Cache-Control: no-store`、`X-Content-Type-Options: nosniff`、`Cross-Origin-Resource-Policy: same-site`，非安全位图一律以 `text/plain` 或 `application/octet-stream` 返回；附着模式下走本机只读文件直读或独立旁路短连接，不阻塞主控制管道），外部原生客户端直接在 `GET /api/access/v1/blobs/<blob-id>`（支持 HTTP `Range`）请求头携带**现有设备 JWS 签名认证头**流式拉取（随设备撤销即时失效，无需额外短期签名 URL 机制）。

## 5. 核心领域对象与数据权威边界

| 领域事实 | 权威来源 | Auriga 平台职责 |
|---|---|---|
| 原生会话列表、消息、工具记录、父子关系与上下文恢复 | **Harness 原生权威** | 按标准 ACP 能力发现、重放或轻量 `session/resume` 恢复；在系统缓存目录 `transcript.db` 维护受控淘汰的结构化展示快照与 `session_subagents` 侧表，绝不解析厂商私有文件或回灌文本上下文。 |
| 会话时间线事件定序（`TimelineEventStamp`）与代际 | **主子会话树共享 `SessionActor` + 宿主级不透明代际分配器** | 整棵根主会话与子 Agent 树共驻同一 `SessionActor` 串行分配 `(generation, eventSeq, anchorSeq)`（序号上限 `2^53 - 1`，代际为不透明令牌）并按稳定条目键维护原位更新锚点；代际由启动随机标识保证跨重启不复用，配合 `transcript.db` 会话级 `active_dirty_sessions` 与写入缺口标记决定续接或换代。 |
| 节点身份、客户端信任、持久命令幂等、严格审批裁决与最小审计 | **`control.db` 持久权威（应用数据目录）** | 关键控制动作与持久级幂等记录在同一事务提交后方视为生效或向 Harness 交付（纯内存协调命令由有界内存 LRU 幂等处理）；幂等表按 `(clientId, requestId)` 滑动窗口清理；不将提示词或工具输出正文永久写入控制面库。 |
| 单主会话客户端写控制权（`SessionControlState`） | **`SessionActor` 运行期内存权威** | 按根主会话独占维护 `controllerClientId` 与 `controlEpoch`（启动代际 + 运行期全局单调计数），在 `SessionActor` 串行化点原子复核 `&SessionWriteToken`。本机桌面窗口与外部受信客户端平等参与显式接管协调，随会话释放或宿主重启归零。 |
| 活跃进程与前台/后台工作状态 | **运行时实时观测** | 由 `harness-driver`、`platform`（Windows Job Object / Unix 进程组）与 `SessionActor` 按协议生命周期实时判定；未知结果如实标记，不伪装成功或空闲。 |
