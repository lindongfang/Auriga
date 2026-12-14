# 后端架构总览

第 1 至 3 节记录现行实现，第 4 节定义[分层复用与扩展边界](#4-分层复用与扩展边界)。实施安排见[后端模块迁移计划](../../plans/backend-refactor/overview.md)。

合包目标见[统一节点服务](#46-统一节点服务)。第 1 至 3 节记录合包前 Rust 工作区 **14 个 Crate** 的模块职责、对外契约与单向依赖隔离边界，以及核心控制面（`auriga-control-plane`）内部的单向目录分层结构。总体拓扑见 [总体系统架构](../overview.md)，桌面前端模块见 [前端模块与样式架构](../frontend/overview.md)，工作区现状见 [README](../../../README.md)。

追踪请求、事务与资源释放时查[核心业务执行流程](#3-核心业务执行流程)。编写 Rust 代码时查[后端编码规范](coding.md)，处理跨平台调用、任务与进程回收时查[平台与生命周期](platform.md)，接入驱动或调整能力探测时查[Harness 管控原则](harness.md)。

## 1. 工作区划分原则与依赖方向图

后端按 **「存储事务物理隔离」**、**「平台系统调用与 `unsafe` 隔离」**、**「上下行协议解耦」** 与 **「远程暴露面最小化」** 四条边界组织为单向无环的 14-Crate Cargo Workspace。物理目录保持精简 `crates/<短名>`，Cargo `[package] name` 统一冠以 `auriga-*` 命名空间前缀，管理与应急 CLI 二进制名保持为 `auri`（见 [ADR-0018](../decisions.md)，依赖方向由 [workspace_dependency_rules.rs](../../../crates/node/tests/workspace_dependency_rules.rs) 基于 `cargo metadata` 在测试期强制守护）：

```mermaid
flowchart BT
  Contract["crates/protocol (auriga-protocol)<br/>零工作区依赖 | 纯协议契约真源"]
  Platform["crates/platform (auriga-platform)<br/>零工作区依赖 | 三平台系统原语与 unsafe 收口"]

  Driver["crates/harness-protocol (auriga-harness-protocol)<br/>多协议下行驱动引擎（标准 ACP v1/v2 + 原生方言）"]
  Transcript["crates/transcript-store (auriga-transcript-store)<br/>transcript.db 展示快照与 Blob 存储"]
  ControlPlane["crates/control-plane (auriga-control-plane)<br/>核心控制面与共享通信中枢"]
  RemoteGW["crates/remote-gateway (auriga-remote-gateway)<br/>免配证书纯协议远程网关"]

  Host["crates/node (auriga-node)<br/>节点装配 | auri CLI"]
  Host --> Extension["crates/extension (auriga-extension)<br/>可信只读扩展接口及可选运行管理"]
  Desktop["crates/desktop (auriga-desktop)"] --> Client
  Desktop --> Platform
  Desktop --> Contract
  Desktop -.->|"仅 in-process"| Host

  Workspace["crates/workspace (auriga-workspace)<br/>工作树与受限文件访问"]
  Workspace --> Platform
  Client["auriga-client<br/>本机与远程传输、独立 Rust 协议调用"]
  Client --> Contract
  Client --> Platform
  Host --> Workspace
  DriverApi["crates/harness-api (auriga-harness-api)<br/>驱动接口与运行事件"]
  Host --> DriverApi
  ControlStore["crates/control-store (auriga-control-store)<br/>控制库事务与快照"]
  Host --> ControlStore
  ControlStore --> Contract
  DriverRuntime["auriga-harness-runtime<br/>驱动运行库"]
  DriverRuntime --> DriverApi
  DriverRuntime --> Driver
  DriverRuntime --> Platform
  Driver --> Platform
  Transcript --> Contract
  Transcript --> Platform
  ControlPlane --> Contract
  RemoteGW --> Contract

  Host --> Contract
  Host --> Platform
  Host --> DriverRuntime
  Host --> Driver
  Host --> Transcript
  Host --> ControlPlane
  Host --> RemoteGW
```

**关键依赖铁律**：
1. **`auriga-remote-gateway` 传递闭包严格仅含 `auriga-protocol`**：从 Cargo 依赖图根源保证公网/局域网暴露面物理无法触碰能力令牌构造器、平台系统原语或 SQLite 数据库句柄。
2. **`auriga-control-plane` 与 `auriga-transcript-store` 互不依赖**：核心控制面库（`control.db`）与高频流式展示快照库（`transcript.db`）物理分置，恢复水位读取仅通过 `auriga-node` 适配注入的窄端口协作，快照慢查询或写入异常绝不拖垮控制面安全裁决。
3. **`auriga-harness-protocol` 不反向依赖 `auriga-protocol`**：下行 Harness 驱动面向标准 ACP 协议演进，上行客户端契约面向多端交互演进，两者在 `auriga-node` 的 `HarnessPort` 适配层转换，杜绝上下行 DTO 绑死。
4. **`auriga-platform` 独占系统调用**：除 `auriga-platform` 外，其余工作区模块禁止直接引入操作系统级 FFI 依赖（如 `windows-sys`）或散落平台条件编译原语。

## 2. 后端 Crate 职责详解

### 2.1 `auriga-protocol`（[crates/protocol](../../../crates/protocol/Cargo.toml)）
- **核心职责**：跨端通信协议的唯一真源（Single Source of Truth）。承载协议版本常量、首帧 `Hello` / `Welcome` 握手结构、按通道角色对称命名的客户端形态枚举 `ClientKind`（`LocalWorkbench` / `LocalAdminCli` / `RemoteSessionClient` / `RemoteNotifierRelay`，见 [ADR-0018](../decisions.md)）、统一帧层判别联合（`ClientFrame` / `ServerFrame`）、强类型指令定义、四种连接权限范围（`AccessScope`：`LocalOwner` / `LocalAdmin` / `RemoteClient` / `RemoteNotifier`）、统一事件定序戳 `TimelineEventStamp`（受 `2^53 - 1` 跨语言安全整数上限约束）、结构化时间线条目模型与公开错误分类。
- **边界红线**：零工作区依赖，零异步运行时、零数据库、零网络与系统调用；通过 `serde` 定义唯一线上 JSON 格式，并在测试期由 `ts-rs` 自动导出 TypeScript 契约防漂移；反序列化忽略未知字段，安全相关枚举未知值一律失败关闭（见 [客户端协议](../protocol.md)）。

### 2.2 `auriga-platform`（`crates/platform`）
- **核心职责**：封装 Windows、macOS、Linux 三大操作系统的底层原语，包括宿主本地应用数据目录与日志目录解析（含排除系统云同步标记）、工作区物理路径规范化、系统密钥环与安全硬件保管（DPAPI / Keychain / Secret Service 及 Linux 无头显式 `0600` 降级）、短路径本机 Owner 通道（Named Pipe / 短路径 UDS）与对端操作系统用户/进程核验、非阻塞 `try_lock_exclusive` 文件独占锁、Unix 登录 Shell 环境 `PATH` 安全快照采集、受管子进程组无 Shell 拉起与确定性回收（Job Object / 独立进程组 `-pgid`），以及操作系统真随机启动标识生成。
- **边界红线**：零工作区依赖，不感知 ACP 协议或控制面业务模型，不选择数据库文件、审批策略或 Git 工作树布局；集中收口全仓 `unsafe` 代码块（启用 `unsafe_op_in_unsafe_fn = "deny"`），所有句柄、锁与敏感内存均须具备 RAII 释放或清零守卫（见 [三平台原语与宿主生命周期](platform.md)）。

### 2.3 `auriga-harness-protocol`（[crates/harness-protocol](../../../crates/harness-protocol/Cargo.toml)）

`harness-protocol` 提供可独立使用的原生协议客户端。工作区依赖仅限 `platform`。按 [ADR-0023](../decisions.md#adr-0023-非对称混合双轨控制面与多方言驱动底座) 和 [ADR-0038](../decisions.md#adr-0038-后端分层复用与扩展边界) 分为两层。

- **通用传输层**（`transport`）负责管道读写、JSONL 分帧、请求与响应关联、超时、在途反向请求计数和连接关闭。逐块读取时执行单行 `4 MiB` 硬上限，保留读线程同步回调，避免响应到达与路由登记之间丢失通知。
- **原生协议层**（`engines`）负责标准 ACP v1/v2 和 Codex App Server v2 的握手、版本协商、原生能力读取、消息编解码、通知分流、交互答复和错误分类。原生内容块、消息信封及编码长度计算由同一套协议实现维护。遵守 [Harness 管控原则](harness.md)，保留结构化内容、未知扩展和大整数原始词法。原始载荷不得随调试输出泄漏，不支持的操作明确报错。

#### 原生协议客户端的职责边界

| 场景 | 协议客户端负责 | 其他模块负责 |
|---|---|---|
| 进程与连接 | 按调用方提供的启动规格请求受管进程，接管管道、握手和连接清理。握手失败释放本次连接资源。单路注销不得关闭共享连接。 | `platform` 封装创建线程存活约束、进程组启动与回收。`harness-runtime` 选择驱动，决定独占或共享、复用、换代与释放时机。会话树是否允许卸载由控制面复核。 |
| 多会话分流 | 在当前连接内校验原生委派，维护 `threadId` 到路由的唯一映射。同步登记、冲突拒绝和注销均在这一层完成。 | 运行库只依据已确认的路由归属转换事件，维护委派发布顺序与终态去重。控制面决定业务会话树归属及授权。 |
| 审批与提问 | 解析原生选项并保留原文，关联请求、取消和答复提交结果。无有效路由、重复请求或格式错误按协议安全结束，绝不代用户同意。 | 运行库转换为 `harness-api` 交互事件，关联选项与原始决策。控制面复核答复者权限、请求有效性和选择范围，作出业务裁决。 |
| 错误与授权链接 | 校验协议输入，隔离敏感原文，输出结构化错误与稳定原因码。 | 运行库适配脱敏诊断，面向用户的文案和展示截断规则由上层维护。 |

**当前实现与迁移目标**　[启动监督池](../../../crates/harness-protocol/src/transport/spawner.rs)仍在协议包内。目标由平台提供可关闭的池类型，运行库实例持有并向协议层注入启动能力。预算与回收见[常驻进程启动监督](../../plans/backend-refactor/harness-protocol-runtime.md#31-常驻进程启动监督)。[Codex 分流器](../../../crates/harness-protocol/src/engines/codex_app_server/mux.rs)和[运行库适配器](../../../crates/harness-runtime/src/harness_adapter/drivers/codex/session.rs)目前分别登记子线程。迁移时应验证跨树冲突不会产生委派事件，合法委派后的首个审批仍能正确送达。运行库中剩余的原生字段解析与帧长度计算、协议层中剩余的展示逻辑也需按上表归位。

外部授权链接被拒绝时，[ACP 协议层](../../../crates/harness-protocol/src/engines/acp/external_auth.rs)只提供结构化错误和稳定原因码。[运行时审批适配器](../../../crates/harness-runtime/src/harness_adapter/drivers/acp/approvals.rs)根据错误枚举生成脱敏中文提示，按主子会话归属投递诊断事件。提示转换不接收原始链接。

### 2.4 `auriga-transcript-store`（[crates/transcript-store](../../../crates/transcript-store/Cargo.toml)）

**核心职责**　独占管理所属节点的 `transcript.db` 和大载荷目录 `blobs/`，负责结构化会话历史与执行记录的有序持久化、完整性标识、受限查询、引用一致性与存储生命周期维护。查看已纳管会话的历史无须启动或唤醒 AI 驱动。遵守[节点间的数据边界](../overview.md#节点间的数据边界)，不为其他节点建立历史或附件镜像。

**记录粒度**　按 [ADR-0041](../decisions.md#adr-0041-会话历史与执行记录的粒度及生命周期) 的目标，按回合组织稳定条目，区分公开推理文本与摘要，分别保存工具调用元数据、有界输入参数和输出。新增字段、分层读取和保留规则的实施差距见[调整方案](../../plans/backend-refactor/transcript-store.md)。

- **时间线写入**　通过有界队列和专用单写线程接收增量，按上游签发的 `TimelineEventStamp` 定序信息，在有限时间窗内合并同一代际、同一锚点的更新。保持正文追加顺序和原位替换语义，在事务内维护时间线与子 Agent 委派索引（`session_subagents`）。
- **历史查询与完整性**　提供主会话和子 Agent 的分轮分页、委派索引和回合锚点查询。记录写入水位（已保存的事件进度）、写入缺口（`has_write_gap`）和活跃会话的未正常关闭状态（`active_dirty_sessions`）。队列满或写盘失败时标记受影响会话的缺口，不阻塞实时会话执行。快照不可读时向控制面报告不可用。
- **附件与大载荷**　管理用户附件、外置文本、媒体及文件差异的存储和读取。校验对象类别、租约、归属及引用关系，执行临时附件转正、释放、过期清理和共享对象回收。解除一条会话引用时须保留其他会话仍在使用的对象。驱动使用的临时副本见[运行时附件](#运行时附件)。
- **维护与回收**　负责库结构迁移、完整性检查、容量统计、压缩及增量空间回收。按控制面指令执行展示历史回退裁剪和彻底删除，并维护关联索引与附件引用。遵循[展示快照规格](../../../openspec/specs/session-transcript/spec.md)，不得自行按时间或容量淘汰用户历史。

**职责边界**　工作区内仅依赖 `auriga-protocol` 和 `auriga-platform`，由 `auriga-node` 适配存储端口。遵循 [Harness 历史采集与独立分析边界](harness.md#历史采集与独立分析)，只处理获准记录的数据副本。存储缺口不得触发驱动补采或重试原任务，压缩、截断和维护不得改变原生载荷、实时审批、输入或驱动生命周期。

- `control-plane` 负责访问授权、事件定序及回退和删除决策，并根据存储报告判断时间线能否续接。展示库不自行分配代际或序号，不管理客户端连接、网络传输或界面布局。
- `control-store` 保存工作区与会话登记、原生会话绑定、设备信任和审批审计。展示库不直接读写 `control.db`，也不参与审批裁决。
- Harness 掌握原生会话与模型上下文。展示库不启动驱动，不把本地历史拼成提示词或摘要回灌模型。原生会话不可恢复时，已保存的历史仍可查看，续聊能力以[原生恢复结果](#35-历史读取与原生恢复)为准。
- 控制面判定历史分析资格。展示库不制定历史保留策略，不调用模型或向外发送历史。

### 2.5 `auriga-control-plane`（[crates/control-plane](../../../crates/control-plane/Cargo.toml)）
- **核心职责**：Auriga 的核心业务大脑与单一响应式共享通信中枢，承载连接准入、多端会话协同调度、严格权限审批、幂等治理、最小审计与备份编排。
- **内部单向目录分层**（见 [ADR-0013](../decisions.md)、[ADR-0018](../decisions.md)，物理目录严格按 `ingress → app → domain → ports` 单向依赖，由内部源码静态导入扫描测试守护，严禁下层反向引用上层）：
  1. **协议入口层（`src/ingress/`）**：消除与边缘远程网关的重名歧义，统一受理进程内通道、本机 Owner 通道与远程 WSS 连接，强制执行首帧 `Hello` 握手、单帧上限与并发限流，维护按设备索引的连接注册表（支撑撤销主动下发 `Goodbye` 踢出），驱动 `Command` / `Watch` / `CursorStream` 分发，并内置 `IndexedStreamCoalescer` 执行待发窗口内按 `anchorSeq` 的跨交错帧 O(1) 原位合并与慢连接 `StreamLagged` 降级。
  2. **应用服务层（`src/app/`）**：协调准入校验、持久事务提交与领域状态流转，对外暴露类型安全的用例编排入口。命令由 `dispatch` 分派，`devices`、`operations`、`workspace`、`sessions`、`external` 与 `snapshots` 分别处理设备、运维、工作空间、会话、外部接管和订阅快照。
  3. **领域核心层（`src/domain/`，三大子域）**：
     - **`domain::trust`（信任、能力令牌与连接授权）**：维护唯一准入闸门 `TrustGate`，按对端证据或配对信任账本核验身份并推进认证代际；通过 `pub(in crate::domain::trust)` 编译器可见性边界**唯一签发**不可复制、不可伪造的五类能力令牌（`ClientReadToken`、`SessionWriteToken`、`LocalOwnerToken`、`LocalAdminToken`、`NotifierWatchToken`）与闭合连接授权凭证 `ConnectionGrant`（由 `compile_fail` 文档测试与单向目录门禁双重守护，同 Crate 的 `ingress` 等模块亦无法自行拼装授权）。
     - **`domain::session_hub`** 管理会话树。每棵树共用一个无重入的 `SessionActor`，独占不可克隆的 `SessionEventSequencer`，使用宿主级代际分配器。它在内存中路由主子会话审批，串行处理输入、审批先到裁决、回放、静默提示和卸载。生命周期规则见[会话执行规格](../../../openspec/specs/session-execution/spec.md)。
     - **写入边界**。流式输出经内存广播和展示库有界缓冲，不写 `control.db`。控制库内要求原子提交的业务变更与幂等记录应在同一事务中完成。当前通用命令路径先执行处理函数，再记录确定结果，不能由此推断业务写入、幂等记录和外部驱动调用已原子提交。具体顺序见[发送消息](#33-发送消息与增量发布)和[审批裁决](#34-权限审批与唯一裁决)。运行期幂等使用有界内存缓存，持久记录按时间或单客户端条数滑动清理。
     - **协作子域**。`domain::session_config` 校验模型语法、能力与权限模式，隔离观测值和显式覆写。`domain::elicitation` 负责结构化提问的单次裁决。`domain::attention` 与 `hpke_digest` 聚合待介入状态并生成加密摘要。
       - 同一执行体的 `input`、`interaction`、`events`、`replay` 和 `binding` 方法分别处理输入、交互、驱动事件、回放和原生绑定，共用原事件循环。私有子模块 `session_hub::supervision` 按根会话协调创建、冷恢复、驻留和退出。监督表在查找、预留、发布、绑定更新与退出裁决时短暂加锁，存储和驱动调用在锁外进行。同根请求共享一次恢复，最后一位等待者离开时释放预留。卸载保留可接续的关闭操作直至旧实例退出，硬删除、工作区清理和停机使相应的旧预留失效。
       - 共享守护的热队列按驱动记录已安装的原生绑定，独立于本地执行体和宿主操作租约。执行体收到回收通知后，在监督表内复核本次绑定、活动顺序、容量和忙闲状态。纯只读执行体按同一实例的在途挂接与订阅接收端存活，最后退订时由执行体复核退出。具体策略见[会话执行规格](../../../openspec/specs/session-execution/spec.md)。
     - **`domain::ops`（运维治理）**：执行按 `(clientId, requestId)` 隔离的两级有界命令幂等（持久结果写入 `control.db`，瞬态协调落内存有界 LRU）、不含敏感正文的最小安全审计，以及 `control.db` 一致性备份与跨机身份重置恢复规则（见 [ADR-0016](../decisions.md)）。
  4. **基础设施窄端口层（`src/ports/`）**：定义纯抽象特征——`ports::control_store::ControlStore`（`control.db` 单写线程类型化事务端口）、`ports::snapshot::SnapshotRecoverySource`（启动/唤醒时读取快照水位与脏标记端口）与 `ports::harness::HarnessPort`（下行 Harness 会话驱动端口）；领域与编排代码零直接 SQL 与零进程 I/O，支持纯内存确定性并发测试。

### 2.6 `auriga-remote-gateway`（[crates/remote-gateway](../../../crates/remote-gateway/Cargo.toml)）
- **核心职责**：宿主内可动态热插拔启停的免配证书纯协议远程接入网关。管理节点自签名 TLS 凭证（输出 SPKI 公钥指纹供客户端固定，同时支持自定义证书），承载公开协议 WSS 接入与携带设备 JWS 认证头的 `/api/access/v1/blobs`（支持 HTTP `Range` 上传与流式下载）；不托管任何前端静态网页资源。
- **边界红线**：工作区传递闭包**仅依赖 `auriga-protocol`**；由自身定义极窄后端特征 `RemoteBackend`（仅暴露握手认证转交与 `Blob` 受权流接口），具体实现由顶层 `auriga-node` 绑定 `auriga_control_plane::domain::trust::TrustGate` 注入（见 [安全与威胁模型](../security.md)）。

### 2.7 `auriga-node`（[crates/node](../../../crates/node/Cargo.toml)）
节点库装配后端适配器并管理其生命周期，管理二进制 `auri` 负责命令入口。

两个入口共用私有的 [internal](../../../crates/node/src/internal.rs)。[runtime](../../../crates/node/src/runtime.rs) 持有监听器、取得对端凭据并调用统一准入。[transport](../../../crates/node/src/transport/mod.rs) 中的 local 处理本机控制帧读写和取消排空，embedded 只接受创建未握手通道的回调，停机期间返回已关闭的通道。[adapters](../../../crates/node/src/adapters.rs) 组织存储、密钥、驱动、扩展和网关等适配器。库仅在 `test-support` 下列举测试导出。控制面及远程网关仍分包，网关管理与入站回调的拆分见[统一节点服务](#46-统一节点服务)。

- **运行时装配**。宿主持有 `host.lock`、任务树和脱敏日志。宿主将 `ControlStore` 端口适配到本地控制库，`SnapshotRecoverySource` 连接展示库，`RemoteBackend` 将远程网关接入控制面。启动环境和停机顺序见[平台生命周期](platform.md)。
- **驱动适配**。宿主负责配置文件、附件授权与读取、运行库装配和 `HarnessPort` 类型转换。
- **驱动装配**。通用 ACP 通过声明式配置接入。原生方言的协议实现归 `auriga-harness-protocol`，适配器、描述符和插件注册归宿主。主 ID、别名与内置 ACP ID 共享名称空间，前缀由主项独占。别名指向已有主项，取消和停机按后端实例去重。扩展点见 [ADR-0029](../decisions.md)与[驱动接入指南](../../../testing/guides/driver-conformance.md#新驱动如何接入)。共享业务模块不得按驱动硬编码。
- **`auri` 管理与应急 CLI**：提供无头守护进程启停状态（`daemon`）、配对指纹审批与撤销（`device`）、远程网关热开关（`remote`）、一致性备份恢复（`backup`）与环境诊断（`doctor`），物理不含会话读写与权限审批入口；
- 嵌入方通过 `NodeConfig`、`Node` 管理节点，使用端点或未握手的进程内通道连接。管理命令经 `auri` 入口运行。集成夹具仅对 `test-support` 开放。

`HostHarnessAdapter` 调用运行库统一解析驱动描述符、实际后端与原生会话前缀。目录、诊断和下行派发使用该解析结果。宿主目录同时确定集成来源与移除权限，Pi 和 agy 由标准 ACP 后端处理并保留内置来源保护。诊断和派发传播驱动目录读取失败，停机仍排空已接管的后端。

#### 运行时附件

- **Codex 大图暂存与回收**：`localImage` 只读副本保存在受 `host.lock` 独占保护的 `<data_dir>/runtime/staged-attachments/codex/`。会话关闭时取消待执行的回合清理，等待已经开始的文件操作，再处理本会话目录。宿主持锁启动时同时清扫新版受控目录和旧版 `runtime/codex-attachments/` 的孤儿，保留符号链接目标、其他实例及 `blobs/` 正本。回合宽限和异常回收见 [下行驱动规格](../../../openspec/specs/acp-driver/spec.md)。

### 2.8 `auriga-workspace`（[crates/workspace](../../../crates/workspace/Cargo.toml)）

[工作树操作](../../../crates/workspace/src/worktree.rs)负责仓库探测、分支校验、受管创建、重试及边界内清理。[文件操作](../../../crates/workspace/src/files.rs)在调用方给定的根内执行相对路径检查、文件遍历、Git 变更统计与有界读取，另提供目录浏览和单级创建。两者仅依赖平台包，进程组、系统错误分类与物理路径规范化集中于平台层。

控制面按连接授权和会话绑定决定访问范围、创建补偿与清理时机。宿主传入登录环境中的 Git 搜索路径和受管进程登记表，将结果转换为客户端类型并执行序列化预算和只读附件登记。文件库不接收会话令牌或数据库连接。

### 2.9 `auriga-control-store`（[crates/control-store](../../../crates/control-store/Cargo.toml)）

独占管理本地控制库的连接、迁移、单写线程、事务和在线备份。提供归档统计及备份校验的只读入口。存储记录与控制面端口由[宿主适配器](../../../crates/node/src/control_store.rs)转换，签名回调在原写事务内执行。备份封装、身份处理与安装由宿主负责。

### 2.10 `auriga-harness-api`（[crates/harness-api](../../../crates/harness-api/Cargo.toml)）

`harness-api` 定义 AI 驱动如何声明原生能力和使用限制，以及 Auriga 如何调用驱动、接收结果。第三方驱动和测试替身在 Auriga 工作区内只需依赖本包，见[独立驱动示例](../../../crates/harness-api/examples/independent.rs)。

驱动契约按以下三类职责组织和演进。接口缺口、迁移步骤与验收条件见[驱动契约调整方案](../../plans/backend-refactor/harness-api.md)。

| 类别 | 定义范围 |
|---|---|
| 基础契约 | 保持最小且稳定。定义驱动身份、构造、生命周期和资源归属，以及能力声明、创建会话、发送文本、接收运行事件、取消回合、关闭会话与驱动、报告错误的接口。 |
| 标准可选能力 | 按实际需求逐项定义可跨驱动复用的语义、支持范围、调用参数和结果。涵盖模型与配置、原生恢复与分叉、结构化输入输出、受限附件读取、交互请求与答复等。驱动只声明真实支持的范围。例如，分叉能力需要区分仅从末尾分叉和从指定历史回合分叉。 |
| 驱动自定义能力 | 通过受控声明表达驱动特有选项，明确作用域和取值约束。已有标准语义优先复用。自定义能力同样受原生流程、配置和授权边界约束。 |

**能力声明原则**　开发时能确定的支持范围由驱动静态声明。只有依赖原生环境、连接或会话的部分才需要协商。`Unknown` 只表示协商结果尚未确定。运行库结合声明和适用的原生观测计算有效能力，控制面另行判断本次操作是否获准。详见[能力声明与调用方案](../../plans/backend-refactor/harness-api.md#3-能力如何声明和调用)。

**职责边界**　本包定义能力的表达方式。读取静态描述或已有能力快照不得构造驱动实例、触发探测或唤醒进程。观测值与用户显式覆写分离，不通过拼接提示词或回灌历史模拟原生能力，详见[Harness 管控原则](harness.md)。

驱动注册、探测调度和实例管理归 `harness-runtime`，内置协议通信归 `harness-protocol`，底层进程操作归 `platform`，业务授权和审批裁决归 `control-plane`。具体分工见[驱动接入与状态归属](#驱动接入与状态归属)。

**当前实现**　[能力声明](../../../crates/harness-api/src/capability.rs)区分旧工厂和新契约。旧工厂不提供声明，保留旧能力判断。新工厂未声明的可选项一律不支持，固定项不额外探测，协商项按作用域确认。[历史接口](../../../crates/harness-api/src/history.rs)分别提供末尾分叉、列举、预览和原生删除。仅归档与未删除在详细接口中分开表示，旧布尔接口仅在确实删除时返回真。

[会话接口](../../../crates/harness-api/src/session.rs)将控制句柄和有界事件通道分开，交互答复另有提交确认。新消费者通过 `reported_health()` 区分未报告与已就绪。独占句柄负责回收进程组，共享句柄仅解绑目标路由。[结构化内容](../../../crates/harness-api/src/content.rs)通过可选入口和有界通道传递，未接入时调用方明确拒绝。原始扩展不自动进入客户端或展示库。

**配置迁移**　最小驱动沿用 [independent 示例](../../../crates/harness-api/examples/independent.rs)。直接打开且配置为空时可继续使用 [registered 示例](../../../crates/harness-runtime/examples/registered.rs)的 `open`。非空配置改用 `open_reported` 并实现 `Driver::start_reported`，否则明确拒绝。新契约通过句柄的 `delivered_initial_config()` 返回剔除已知默认值后的实际交付补丁，旧驱动未报告切片时沿用原补丁。返回未消费时由调用方只应用该切片一次。原生恢复不带覆写，建连消费项和运行期修改分别由 `requires_initial_config_reapply_on_resume` 与 `requires_runtime_config_reapply_on_resume` 指明是否随句柄丢失。观测和单轮配置不参与维持。

### 2.11 `auriga-client`（[crates/client](../../../crates/client/Cargo.toml)）

本机通道和远程固定公钥的 TLS 1.3 WebSocket 每次连接各握手一次。桌面接管已握手传输，保留 TypeScript 请求匹配和订阅管理。独立应用使用 `Client`，调用方提供签名、重连与分页补齐，只确认已应用的时间线位置。断线后未回执命令结果未知，不自动重发。客户端不接入宿主数据库。

[设备认证](../../../crates/client/src/device_auth.rs)按设备契约组织紧凑 JWS 并提供公开指纹分组，私钥保管、字节签名、SPKI 指纹和节点标识派生留在平台。[宿主存储布局](../../../crates/node/src/host_paths.rs)由 Node 管理。桌面通过[应用根目录](../../../crates/desktop/src/paths.rs)准备日志与用户配置，仅在附着时短暂试锁、在主窗口校验后只读访问附件。

### 2.12 驱动运行库（`auriga-harness-runtime`）

`harness-runtime` 负责驱动接入、运行资源管理和统一调用。内置适配器将 `harness-api` 定义的操作映射到原生协议客户端，将原生结果和事件转换回统一契约。第三方驱动可直接实现 `harness-api` 并自行选择协议。运行库内部接口只补充装配和运行管理所需的信息，标准能力、操作与事件定义沿用 `harness-api`。

#### 驱动运行库的职责边界

| 场景 | 运行库负责 | 相邻模块负责 |
|---|---|---|
| 注册与启动 | 管理驱动标识、别名和原生前缀，校验描述符与后端，选择原生插件或标准 ACP。依据配置快照和登录环境发现程序、确定入口参数。原生轨失败不得改走 ACP。 | 节点提供配置快照。`platform` 采集登录环境并安全启动受管进程。协议客户端建立连接并握手。 |
| 能力管理 | 合并并发探测，管理冷却和世代失效。区分创建前的目录候选与当前绑定的有效能力，结合驱动声明和适用观测判断操作是否受支持。读取静态描述和已有快照不得唤醒驱动。 | 协议客户端读取原生声明。控制面独立判断本次调用是否获准。 |
| 实例与回合 | 管理独占进程和共享守护的创建、复用、换代、排空与释放。监测回合活动，长静默只发软提示。协调定向取消，单路故障不得终止共享守护。 | 根会话的 `SessionActor` 串行复核会话树是否允许卸载。协议客户端注销目标路由。平台执行进程组回收。 |
| 会话与交互 | 适配创建、恢复、分叉、外部会话列举及有界预览等操作。按已确认的路由转换事件，协调委派发布与终态去重，关联审批选项与原生答复并传递提交结果。 | 协议实现负责原生编解码及连接内路由归属。控制面负责业务会话树、事件定序、审批与提问裁决。 |
| 配置 | 校验原生参数和能力适配性，传递实际交付的显式补丁及驱动报告的生效范围。原生观测只读传递，恢复请求不携带历史覆写。 | 控制面认定用户意图，维护待应用和需保留的显式覆写。运行库不访问节点配置文件或业务数据库。 |
| 附件与临时目录 | 通过调用方提供的受限接口按根会话和预算读取附件，选择发送形式，管理暂存副本及延迟清理。指定中立目录用途与空目录要求。 | `platform` 提供物理路径、目录权限和安全清理原语。协议客户端构造原生内容块。`transcript-store` 管理附件正本与引用。 |

**实现分工**　`registry` 与 `factory` 负责登记和独立驱动接入，`topology` 区分独占进程与共享守护，`kernel` 仅放跨驱动共用的运行逻辑。`drivers/acp` 和 `drivers/codex` 分别实现适配，不相互导入。具体策略见 [Harness 管控原则](harness.md)和[驱动接入与状态归属](#驱动接入与状态归属)。

**待迁移与验证**　以下为审查发现的实现差距。

- 按[原生协议客户端的职责边界](#原生协议客户端的职责边界)收口消息编码、帧长度计算、原生事件与审批选项解析。运行库只使用协议层确认的子线程归属，保留事件发布顺序与终态去重。
- 将[附件暂存](../../../crates/harness-runtime/src/harness_adapter/kernel/attachments.rs)中的平台特有权限和路径操作下沉。核验 ACP 探针及 Codex 守护的中立目录真实、受控且为空，禁止清空来源不明的目录。为[启动配置和注册表](../../../crates/harness-runtime/src/harness_adapter/mod.rs)补齐调试输出脱敏。
- 在[独立驱动适配器](../../../crates/harness-runtime/src/harness_adapter/factory/session.rs)校验部分成功报告的字段和值属于本次交付补丁。明确的能力否定只收窄对应绑定，参数错误不得导致整项能力失效。复核直接获取驱动实例的入口，避免绕过统一校验。

### 2.13 桌面原生包（`auriga-desktop`）

- **Tauri v2 桌面壳适配**：管理桌面窗口、本机守护进程拉起与 `AttachedOwnerPipe` 附着接入（及备选进程内通道），提供强制校验主窗口 `Origin` 与安全响应头的 `auriga-blob` 自定义协议流处理器；
- **桌面多节点远程客户端传输**：在 Rust 侧代表桌面工作台向其他远程 Auriga 节点发起 WSS（TLS SPKI 固定 + 设备签名 + 断线重连）与 `/blobs` 代理连接，桌面桥接按 `nodeId` 和连接代际双向分流，前端等待监听安装完成后才复用握手结果，实现远程会话零本地落库。

默认依赖 `client`、`protocol` 与 `platform`。显式 `in-process` 仅提供备选连接入口，同样经过首帧握手。

### 2.14 只读扩展（`auriga-extension`）

[开发接口](../../../crates/extension/src/api.rs) 仅依赖标准库。[运行管理](../../../crates/extension/src/runtime.rs) 通过 `runtime` 特性引入异步任务，由节点接通控制面的授权与投递端口。范围和故障语义见[独立注册](#驱动与业务扩展的独立注册)。

## 3. 核心业务执行流程

下图按职责合并调用，箭头表示请求、通知或返回。存储参与者包含端口和宿主适配器，控制面通过端口访问存储。命令响应、驱动执行完成和展示快照落盘是三个不同的时点。

### 3.1 建立连接与授权

```mermaid
sequenceDiagram
    participant C as 客户端
    participant E as 接入层
    participant T as TrustGate
    participant I as 统一入口 ingress
    C->>E: 首帧 Hello
    alt 本机通道
        E->>I: Hello 与平台证据
        I->>T: 核验本机身份与版本
        T-->>I: 准入成功后签发 ConnectionGrant
    else 远程通道
        E->>T: 校验设备断言和配对账本
        T-->>E: 准入成功后签发 ConnectionGrant
        E->>I: Hello 与预授权凭证
    end
    I->>T: 复核授权有效性
    I-->>C: 通过后返回 Welcome 和 grantedScope
```

图示成功路径。首帧错误、版本不兼容或授权失败时不进入业务分发。远程权限取自账本，客户端自报类型只用于交叉校验。只有 `domain::trust` 能签发授权和能力令牌，命令执行前仍要检查授权是否有效。见[远程接入](../../../crates/node/src/remote_gateway_adapter.rs)、[统一入口](../../../crates/control-plane/src/ingress/session.rs)与[信任边界](../security.md)。

### 3.2 创建会话

```mermaid
sequenceDiagram
    participant C as 客户端
    participant H as 会话管理与监督
    participant S as 控制库
    participant A as SessionActor
    participant D as 驱动适配器
    C->>H: 经授权提交 session_create
    H->>D: 检查所选接入可用性与配置能力
    H->>H: 校验工作区和配置，预留实例
    H->>S: 登记工作区，创建无原生 ID 的逻辑会话
    S-->>H: 返回会话记录
    alt 初始化成功
        H->>A: 发布根会话执行体
        H-->>C: 返回逻辑会话标识与代际
    else 初始化失败
        H->>S: 尝试回滚新会话记录
        H-->>C: 返回创建失败
    end
    opt 已创建的会话首次需要原生执行
        A->>D: 打开原生会话
        D-->>A: 返回句柄及可用的原生身份
        opt 驱动返回原生 ID
            A->>S: 登记原生绑定并等待结果
        end
    end
```

普通新建先完成逻辑登记。初始化失败还需清理本次新建的工作树。原生打开后的配置或绑定失败时关闭新句柄，不能把逻辑创建成功当成原生执行成功。接管已有外部会话另按[会话执行规格](../../../openspec/specs/session-execution/spec.md)核对归属。见[会话创建与绑定](../../../crates/control-plane/src/domain/session_hub.rs)和[实例监督](../../../crates/control-plane/src/domain/session_hub/supervision.rs)。

### 3.3 发送消息与增量发布

```mermaid
sequenceDiagram
    participant C as 客户端
    participant P as 应用服务与幂等层
    participant A as 根 SessionActor
    participant D as 驱动
    participant S as 展示快照缓冲
    C->>P: session_prompt 与 requestId
    P->>P: 复核授权，按客户端和请求标识比对参数
    alt 重复请求或键冲突
        P-->>C: 同参等待或复用结果，异参拒绝
    else 首次请求
        P->>A: 校验写权限后提交输入
        alt 允许排队且已有活跃运行
            A->>A: 加入共享队列，轮到时再派发
        else 可立即执行
            A->>D: 确保原生上下文就绪，提交本次输入
        end
        A-->>P: 返回受理结果
        P->>P: 按命令级别记录可复用结果
        P-->>C: CommandResult
    end
    opt 驱动产生输出
        D-->>A: 原生事件
        A->>A: 按会话树定序
        A->>S: 提交带定序戳的增量
        A-->>C: 经回放缓冲和订阅通道发布
    end
```

输出通过独立订阅到达，不能依赖它与命令响应的相对顺序。入队后仍由执行体串行派发。快照入缓冲不代表已经落盘。见[命令入口](../../../crates/control-plane/src/app/dispatch.rs)、[幂等实现](../../../crates/control-plane/src/domain/ops.rs)和[时间线续接](../protocol.md#cursorstream-增量定序与续接)。

### 3.4 权限审批与唯一裁决

```mermaid
sequenceDiagram
    participant C as 多端客户端
    participant A as 根 SessionActor
    participant S as 控制库
    participant D as 驱动
    D->>A: 主会话或子代理提出审批
    A-->>C: 发布同一待决项
    C->>A: 首个有效裁决
    A->>S: 预写最小审计记录并等待确认
    alt 写入成功
        A->>A: 移除待决项，清除待关注状态
        A->>D: 通过原响应通道交付一次裁决
        D-->>A: 响应提交确认或失败
        A->>S: 按交付结果发起审计收尾
        A-->>C: 更新审批卡片，交付失败记为取消
    else 预写失败
        A-->>C: 返回错误，不向驱动交付
    end
    opt 待决项已移除后另一端再裁决
        C->>A: 不同请求竞争同一审批
        A-->>C: 返回 InvalidRequest，不再次交付
    end
```

同键同参重试先经过命令幂等层。交付未获确认时，审批卡片更新为取消，命令返回 `InvalidRequest`。不同请求竞争同一审批时，由根执行体检查待决项、有效响应通道与选项。审计预写、驱动确认和审计收尾分步完成，外部响应不在数据库事务内。见[审批规格](../../../openspec/specs/permission-approvals/spec.md)及[审计写入](../../../crates/control-store/src/lib.rs)。

### 3.5 历史读取与原生恢复

```mermaid
sequenceDiagram
    participant C as 客户端
    participant H as 控制面
    participant S as 展示快照库
    participant D as 原驱动
    alt 只读历史
        C->>H: 请求历史分页
        H->>S: 读取展示条目、水位和缺口
        S-->>H: 返回本地历史
        H-->>C: 返回历史页，不启动原生工具
    else 卸载后续聊已有原生会话
        C->>H: 提交新输入
        H->>H: 按根会话协调恢复
        H->>S: 核对代际、持久化水位与缺口
        H->>H: 核对原生归属与恢复能力
        opt 归属有效且可恢复
            H->>D: 以原 ID 恢复上下文
            D-->>H: 返回恢复结果
        end
        alt 恢复成功
            H->>D: 仅提交本次输入一次
        else 不支持或恢复失败
            H-->>C: 报告不可继续或恢复失败，保留历史
        end
    end
```

时间线订阅只接续本地展示数据。展示代际与原生上下文分开判断，干净且水位有效、无缺口时可延续原代际，需要换代时以 `StreamReset` 通知订阅者。不能把旧历史拼成新提示，也不能在恢复失败后偷偷新建会话。见[原生恢复](harness.md#三驱动生命周期与资源归属)与[会话执行规格](../../../openspec/specs/session-execution/spec.md#L107)。

### 3.6 取消、卸载与宿主停机

```mermaid
sequenceDiagram
    participant H as 宿主与控制面
    participant A as 会话执行体
    participant D as 驱动适配器
    participant S as 存储与目录锁
    alt 取消当前运行
        H->>A: session_cancel
        A->>A: 关闭待决审批和提问，取消排队输入
        A->>D: 有活动句柄时取消目标会话
    else 空闲卸载
        H->>A: 串行复核空闲条件
        A->>D: 释放独立进程树或注销共享路由
        A-->>H: 结束该实例
    else 宿主整体停机
        H->>H: 停止受理，通知并排空连接
        H->>A: 收敛全部会话执行体
        H->>D: 关闭适配器及共享守护
        H->>S: 排空展示缓冲，关闭展示库与控制库
        H->>S: 最后释放目录锁
    end
```

三条路径的作用范围不同。单会话取消不能终止其他会话共用的守护进程，卸载也不删除历史。完整顺序见[平台与生命周期](platform.md#3-异步运行时任务所有权与确定性停机)及[宿主停机实现](../../../crates/node/src/runtime.rs)。

## 4. 分层复用与扩展边界

根据 [ADR-0038](../decisions.md#adr-0038-后端分层复用与扩展边界)，合包前的 Rust 工作区共 **14 个包**，其中 13 个承担后端及共享能力，另 1 个为桌面原生应用。

### 4.1 模块职责与依赖方向

目录使用短名，Cargo 包名统一加 `auriga-` 前缀。按 [ADR-0038](../decisions.md#adr-0038-后端分层复用与扩展边界) 选择领域名或角色名，仅在区分职责或标明架构边界时增加限定词。

最后一列为合包前的工作区直接依赖上限，运行时调用可以通过接口注入反转。跨包适配归宿主，能力库不得反向引用宿主。合包后按[统一节点服务](#46-统一节点服务)核对内部调用方向。

| 模块 | 独立职责 | 可直接依赖 |
|---|---|---|
| `platform` | 系统调用、进程组、本机通道、路径、密钥保管与资源释放 | 无 |
| `protocol` | 客户端握手、命令、订阅、错误及跨语言通信模型 | 无 |
| `harness-api` | 独立驱动的基础契约、标准可选能力和受控自定义能力声明 | 无 |
| `harness-protocol` | 原生协议连接、分帧、请求关联与无损解析，可独立用作协议客户端 | `platform` |
| `harness-runtime` | [驱动注册与选路、有效能力计算、实例与资源管理、统一调用及事件转换](#驱动运行库的职责边界) | `harness-api`、`harness-protocol`、`platform` |
| `workspace` | 受限文件访问、仓库探测、工作树创建和清理 | `platform` |
| `control-store` | 独占管理所属节点的 `control.db`，提供[类型化读写与库内事务](#控制库存储边界)、迁移和一致性备份 | `protocol`、`platform` |
| `transcript-store` | 独占管理所属节点的 `transcript.db` 和 `blobs/`，负责展示历史、执行记录、完整性、附件引用及空间回收 | `protocol`、`platform` |
| `client` | 连接已有节点的 Rust SDK，提供本机与远程传输、认证和授权范围内的协议操作 | `protocol`、`platform` |
| `remote-gateway` | 远程监听、加密传输与受权附件转交，工作区传递依赖也仅允许 `protocol` | `protocol` |
| `control-plane` | 统一准入、信任授权、业务用例、会话树定序、审批和跨资源协调 | `protocol` |
| `extension` | 宿主管理的扩展声明、注册、生命周期、权限申请与已授权事件分发。运行时系统操作由宿主通过受限接口提供 | `protocol` |
| `node` | 提供 Auriga 节点 SDK 与 `auri`，装配上述组件并实现跨包适配 | 上述 12 个包，按需引入 |
| `desktop` | 桌面原生应用，消费客户端能力，保留现行进程内宿主通道备选 | `client`、`protocol`、`platform`，备选装配可依赖 `node` |

#### 协议定义与连接职责

`protocol` 只定义 Auriga 线上数据模型、帧格式、确定性编解码和格式校验。可以对调用方提供的字节或读写接口处理单帧，不建立连接、不调度请求、不持有协议会话状态。保持零工作区依赖，不引入异步运行时、数据库、网络传输、日志或平台系统调用实现。客户端连接与请求关联归 `client`，远程传输归 `remote-gateway`，服务端统一准入与分发归 `control-plane::ingress`。

`harness-protocol` 提供可独立使用的下行原生协议客户端。除模型和编解码外，它还负责建连、握手、双向请求关联和协议状态，工作区传递依赖仅限 `platform`。

### 4.2 组合与资源归属

- **嵌入节点**。节点 SDK 位于 `crates/node`，与 CLI 共用 `auriga-node` 包。库管理节点实例、目录锁、组件装配、启动失败回收和有序停机。二进制负责参数、进程信号、全局日志初始化和退出码。无头构建保持零图形依赖。嵌入调用仍遵守统一准入和同一数据目录单实例约束。
- **装配与裁决**。`node` 适配器只绑定端口、转换类型和错误、传递资源。业务重试、授权、会话状态迁移与清理许可归 `control-plane`。沿用 `ingress → app → domain → ports`，工作区与扩展规则在包内组织。只有 `domain::trust` 能签发授权。审批规则即使分文件，也只能由同一棵会话树的唯一 `SessionActor` 串行裁决。替换等价适配器后，授权结果、审批结果和业务顺序应保持一致。
- **工作空间**。`platform` 提供物理路径规范化、文件句柄、锁和安全进程启动。`workspace` 负责仓库探测、工作树创建与移除。工作空间库还负责目录范围检查、枚举和读取。控制面决定谁可访问、会话绑定和清理时机。平台能力按需引入。
- **连接节点**。`client` 分为底层传输与上层协议。独立 Rust 应用可使用完整 SDK，中继仅获准订阅受限摘要。桌面沿用[现行通信分工](../frontend/overview.md)，可只消费传输接口。每条新连接都要独立握手一次，核验节点身份并获取本连接授权。仅同一条已握手通道可在层间传递该结果，撤权即失效。重连按[客户端协议](../protocol.md)重新订阅 Watch 获取完整快照，时间线仅用同一节点、同一流的有效已应用游标续接。网络重连、请求匹配、订阅恢复和去重各由一处负责。进程内节点装配限显式可选构建，普通客户端不得引入 `node`。

#### 驱动接入与状态归属

1. 第三方驱动在工作区内只需依赖 `harness-api`。驱动接口覆盖驱动描述与构造、能力、会话句柄、运行事件、交互请求与答复、受限附件读取和错误。接口不能要求提供宿主配置、数据库句柄、控制面类型或客户端协议帧。
2. 应用将驱动实现交给 `harness-runtime` 注册。运行库检查标识、别名与原生前缀冲突，依据登记结果选路。内置适配器使用 `harness-protocol` 的协议客户端，向统一事件转换时保留结构化内容与必要原始扩展。第三方驱动可以自行实现协议。
3. 宿主实现控制面的 `HarnessPort`。原生交互请求经适配器进入控制面核验权限和有效性，裁决结果沿原路返回。驱动实现与通用扩展框架均无裁决权。

| 状态 | 唯一归属 |
|---|---|
| 模型上下文、原生历史与提示词缓存 | 外部原生 Harness |
| 原生连接、连接内消息路由与请求关联 | 对应协议实现，内置协议归 `harness-protocol` |
| 活跃驱动实例、会话与实例及原生路由句柄的绑定 | `harness-runtime`，实例存在不能证明会话可恢复 |
| 会话登记、接入来源与持久原生标识 | 控制面定义绑定规则，`control-store` 保存记录。按 [ADR-0041](../decisions.md#adr-0041-会话历史与执行记录的粒度及生命周期) 的目标，控制面依据会话来源筛选分析对象，展示库不跨库查证 |
| 会话树、输入队列、事件定序与审批 | `control-plane` |
| 展示时间线、子代理索引、附件及写入缺口 | `transcript-store` |

驱动遵守 [Harness 管控原则](harness.md)。观测值与显式覆写分离，常规回合零隐式覆写，恢复不回填。能力探测按需合并并发请求，驱动出错不跨协议回退，长静默只提示，取消共享实例中的单个会话不得影响其他会话。

#### 存储、事务与备份

`protocol` 定义线上通信模型，`control-plane` 定义业务模型、存储端口与原子性要求，`control-store` 定义库内记录、查询条件与事务输入。宿主按需转换。两库各自封装 SQL、连接、事务和写线程，互不依赖，不向上层暴露通用事务句柄。配置是否持久化以规格和字段定义为准，不把运行期观测值自动写成会话配置。

#### 双库存储边界

按 [ADR-0043](../decisions.md#adr-0043-控制库与展示库独立存储边界)，两库只驻留所属宿主。业务层决定写入内容、顺序和失败后的处理，两个存储包互不依赖，各自持有连接、写线程、迁移与事务。

| 归属 | 负责 | 限制 |
|---|---|---|
| Node 的 `ports` 和 `adapters` | 端口描述业务所需操作，适配器实现端口，转换记录和错误并调用对应存储包。运行时装配真实实现或测试替身 | 不执行 SQL，不向业务层透传数据库句柄。仅消除语义相同的重复转换 |
| [control-store](../../../crates/control-store/) | 管理 `control.db`，执行控制记录的原子变更、迁移与一致性备份 | 不裁决业务权限，不保存展示正文 |
| [transcript-store](../../../crates/transcript-store/) | 管理 `transcript.db` 和 `blobs/`，按[展示历史规格](../../../openspec/specs/session-transcript/spec.md)批量写入、分页读取、记录缺口与回收大载荷 | 沿用上游事件定序戳，不自行定序或根据历史推断执行结果 |

例如，命令已生效而对应展示记录写入失败时，Node 按展示缺口规则处理，不能为了补齐历史再次执行命令。两库之间不建立分布式事务。

#### 控制库存储边界

`control-store` 只管理[所属节点的控制记录](../overview.md#节点间的数据边界)。即使桌面同时连接其他节点，本机控制库也不登记那些节点的工作区、会话或信任账本。远程设备与本节点建立的配对关系属于本节点。

- **持久记录**　保存节点身份记录、设备信任与推送绑定、工作区和会话登记、原生会话绑定、Worktree 元数据、扩展授权与投递状态。私钥、桌面偏好、活跃进程状态、时间线正文与附件不入控制库。
- **最少留存**　持久幂等记录只在规定范围内保留判重和返回既有结果所需的数据，审批审计只保留追溯裁决所需的字段。新增可序列化结果时逐项核对内容，避免把完整请求、敏感正文或凭据写进结果字段。
- **事务与裁决**　控制面决定谁可操作、如何处理审批和会话生命周期。存储层通过有界队列和专用单写线程执行类型化事务，校验库内约束。需要一起生效的变更由一个操作提交，例如设备撤销和对应推送绑定清除。事务不覆盖外部驱动调用、文件操作或历史库。当前命令结果记录顺序见[发送消息](#33-发送消息与增量发布)。

备份通过 [HostBackupPort](../../../crates/control-plane/src/ports/control_store.rs) 协作。控制面定义在线授权、备份范围和恢复身份规则，控制存储负责一致性快照、迁移前备份和库内校验，宿主负责停启协调、输出路径、封包及离线恢复装配。按[现行备份范围](../../../crates/node/src/backup.rs)，控制库备份不含 `transcript.db` 和 `blobs/`。展示库独立维护和恢复。

跨资源故障由能力库报告实际完成范围和可重试性，控制面决定业务结果、重试或补偿，不引入跨库分布式事务。

### 4.3 后端扩展边界

| 接入方式 | 适用能力 | 管理边界 |
|---|---|---|
| 驱动接口 | 标准 ACP 配置、原生驱动 | 运行库注册和管理，基础驱动无需加载通用扩展框架 |
| 独立客户端 | 移动端、外部通知中继、第三方应用 | 调用方管理自身进程，服务端依据[客户端协议](../protocol.md)核验授权 |
| 宿主管理的扩展 | 通知、只读业务事件、双向消息、自动化工作流、工作空间集成、历史导出与分析 | 宿主连接扩展框架和控制面。扩展申请能力，控制面裁决。各扩展点按需实现 |

业务事件按授权范围异步只读投递。控制面决定可见范围，框架只分发获准内容。慢消费者和扩展故障不得阻塞会话执行。`RemoteNotifier` 仅能接收获授权的加密信封，不能读取正文或执行审批。

#### 接口与授权

| 接口 | 使用者与承诺 |
|---|---|
| 节点 SDK | 提供节点构建与配置、明确支持的驱动注册选项、启动、状态查询、建立受控连接和关闭 |
| 扩展开发接口 | `extension` 包内的 `api`，可独立编译使用，无需初始化扩展管理器或编译其运行管理与任务调度依赖 |
| 内部装配端口 | `ControlStore`、`HarnessPort`、快照、工作空间、网关与备份端口供宿主和测试注入。跨包可见的 `pub` 类型不自动纳入 SDK 兼容承诺 |

嵌入应用通过 `node` 创建和关闭节点，通过 `client` 连接节点后使用会话、审批等业务能力。进程内连接同样经过 `ingress` 首帧握手及 `TrustGate` 授权。节点 SDK 不向调用者返回控制面、数据库、信任闸门、会话执行体、审批裁决器或进程注册表等内部句柄。

#### 驱动与业务扩展的独立注册

同一提供者可以同时实现 `harness-api` 驱动和 `extension::api` 业务扩展。两者可记录共同来源，但分别登记标识、校验权限和管理生命周期。驱动由 `harness-runtime` 注册，不能据此订阅业务事件。业务扩展由 `extension` 注册，不能据此控制原生进程。停用或故障的业务扩展不得连带终止同一提供者的驱动或会话。

业务扩展的授权与分发按以下步骤执行。

1. 框架校验扩展声明、标识和版本兼容性，经宿主适配器把能力申请交给控制面。注册或启用本身不授予访问权。
2. 控制面核定范围并筛选可披露事件，框架按授权异步投递。停用或撤权后停止分发，防止队列中的旧授权内容继续送达。
3. 框架管理启停、释放、有界队列、超时、故障隔离和脱敏诊断。系统操作由宿主提供限定用途的内部接口。扩展对象不接收整套宿主、控制面或数据库句柄。限制包依赖无法隔离不可信进程内代码。

不对外提供数据库、信任签发、审批裁决、会话调度或平台密钥系统替换接口，也不允许扩展自动改写原生输入。工作空间集成、自动化和历史导出须先明确访问范围。新增产品行为或安全边界须另行确认并更新规格。

#### 事件转换与交付

| 事件层次 | 产生与消费边界 |
|---|---|
| 原生协议 | `harness-protocol` 或第三方协议实现保留原生结构、交互选项和必要扩展字段 |
| 统一运行 | `harness-api` 定义模型，内置适配器在 `harness-runtime` 转换，宿主经端口转交控制面 |
| 业务领域 | `control-plane` 处理业务状态。只有会话树的 `SessionActor` 签发时间线定序戳，展示库按原戳保存 |
| 对外披露 | 控制面按接收者授权筛选，经 `protocol` 或 `auriga_extension::api` 分发。扩展不得直接订阅原生流、读取未筛选的历史或重新分配业务序号 |

首批内置扩展采用[按接收者独立确认](../decisions.md#adr-0039-可信只读扩展的接收确认与持久化去重)的广播机制。会话执行体只在实时完成、失败、进入待审批时发布。控制面固定当时在线且授权订阅的受众和授权世代，节点经控制存储在本机 `control.db` v7 事务内复核世代并去重入队。没有渠道则跳过。入队失败报告错误并保留会话进展。已提交的事件保留至确认或授权失效，不根据后续审批状态改写。常规重启恢复有效待发记录，显式从备份恢复清除扩展授权和积压。每个接收者最多一个在途回调，5 秒超时后按 1 至 60 秒退避重试。外部服务是否成功由扩展负责。

每个扩展独立限制队列和投递时间。分发前复核授权有效性，撤权后清除失效积压并阻止重试。已交给外部接收者的数据无法保证收回。事件标识用于去重，不替代业务定序。客户端协议、驱动接口、扩展开发接口与扩展自身分别版本化，注册时按所用接口判断兼容性。

### 4.4 资源所有权与配置隔离

上层决定操作范围，持有方负责释放并报告完成。创建中途失败由创建方回收已取得的资源，明确移交后由接收方负责。节点关闭遵循[确定性停机顺序](platform.md#3-异步运行时任务所有权与确定性停机)。

| 资源 | 创建、持有与回收 |
|---|---|
| 节点与目录锁 | `node` 创建节点，通过 `platform` 获取锁，完成停机后才释放锁 |
| 数据库连接与写线程 | `control-store`、`transcript-store` 各自打开、排空、关闭，不共享写线程 |
| 客户端通道与服务端监听 | `client` 管理客户端连接，`remote-gateway` 管理远程监听和传输，控制面管理连接授权和订阅 |
| 会话树执行体 | `control-plane` 监督创建、恢复、卸载与退出，等待旧实例关闭并拒绝失效的恢复结果 |
| 原生实例、连接与进程组 | `harness-runtime` 持有驱动实例，协议实现关闭连接，实例通过 `platform` 回收其受管进程组 |
| 受管工作树 | 控制面决定创建和清理，`workspace` 执行。清理前排除其他会话引用并等待相关进程退出 |
| 附件 | `transcript-store` 持有正本和引用，`harness-runtime` 通过受限暂存接口管理临时副本 |
| 扩展实例与队列 | `extension` 管理启停、停止分发并释放队列，宿主按节点范围协调关闭 |

取消只针对目标回合。卸载释放目标会话运行期绑定并保留历史，硬删除仅清理指定会话允许删除的资源。驱动重载按受影响的配置代际换代，运行库关闭排空本实例管理的驱动，节点关闭覆盖本节点资源。任何单会话操作都不得终止其他会话仍需使用的共享守护进程。

#### 附件读取与暂存

控制面核验调用方、租约和目标根会话，`transcript-store` 校验该根会话的引用、附件类别及存储元数据。`node` 将校验后的访问能力适配为 `harness-api` 定义的受限读取接口。调用方显式提供暂存空间，运行库控制内联预算、格式选择和临时副本释放，协议实现负责编码。运行库不持有数据库句柄，也不从附件路径推导宿主目录或锁位置。

节点内仍执行[驱动附件规格](../../../openspec/specs/acp-driver/spec.md)和[运行时附件清理规则](#运行时附件)。宿主持锁处理异常退出遗留的受管副本，运行库不得清理正本或其他实例的文件。

#### 配置与实例

`node` 装配启动参数、数据目录和监听配置，通过 `platform` 使用密钥保管能力。扩展声明与运行状态归框架，访问授权归控制面。

驱动配置变更由 `control-plane` 核验权限、业务规则和用户显式覆写意图。`harness-runtime` 结合驱动实现校验原生参数与能力适配性。驱动返回的原生观测值只读传递，不自动转为覆写。

| 状态 | 持有方与更新边界 |
|---|---|
| 持久配置 | `node` 内部配置适配器是 [`harness-config.json`](../../../crates/node/src/harness_guardrails.rs) 的唯一写入方，负责读取、格式校验、版本兼容、串行提交和异常恢复协调。`platform` 提供文件原子替换原语 |
| 生效配置 | `harness-runtime` 持有实际用于创建实例的配置和代际，仅消费已校验的配置值，不访问节点配置文件 |
| 实例快照 | 每个驱动实例持有创建时的配置快照。按[驱动规格](../../../openspec/specs/acp-driver/spec.md)平滑换代时，仍在执行的旧实例继续使用自己的快照 |

持久化成功只确认文件已提交。运行库分别报告配置应用与实例启动结果，不能以保存成功推断新实例可用，也不能用旧实例的观测值覆盖已保存的配置。

可共享不可变的内置驱动描述。节点身份、会话路由、动态注册、探测缓存、关闭信号和扩展状态按实例隔离。嵌入库不得通过改变进程工作目录、全局环境或日志设置来切换节点。

### 4.5 错误与外部副作用

各能力库保留自身错误类型，跨层转换保留错误类别、已发生或可能发生的副作用、重试安全性和必要的脱敏诊断。客户端只接收允许披露的错误。平台和存储仅重试可证明安全的局部操作，展示缺口按展示库规则处理。协议层和运行库不得自动重发可能产生副作用的请求。宿主只转换错误，客户端按协议恢复连接，业务重试与补偿由控制面统一决策。

[提交输入与记录结果](#33-发送消息与增量发布)之间存在故障窗口。幂等记录缺失不能证明原生操作未执行，单库事务也不能保证外部操作恰好执行一次。下表用于内部恢复判断，不新增线上错误枚举。

| 可确认的结果 | 控制面处理原则 |
|---|---|
| 未执行 | 确认没有外部副作用后按业务规则判断能否重试 |
| 已完成 | 核对请求身份和参数，复用可确认的结果 |
| 已失败 | 返回确定失败，识别部分完成的步骤，按规则补偿 |
| 结果未知 | 优先核对原生状态和持久记录，无法确认时保留不确定性，禁止仅凭超时、断线或缺少完成记录再次派发 |

### 客户端访问边界

**编译依赖**　同包管理命令使用本机平台流和协议，Node 仅在测试和示例中引用 Client。两包生产依赖互不可达。Node 管理数据库、锁和大载荷路径，平台提供系统目录、密钥存取与本机通信原语。客户端仅解析附着所需的端点，不掌握宿主数据库布局。协议层只共享消息和纯契约定义。

**应用入口**　[节点命令](../../../crates/node/src/logging.rs)与[桌面入口](../../../crates/desktop/src/logging.rs)各自解析过滤器、安装日志订阅器并释放写入句柄。[平台文件轮转](../../../crates/platform/src/rotation.rs)只执行显式传入的路径、大小和保留参数。节点与桌面各自取得密钥策略来源，通过平台操作密钥。SDK 不安装订阅器，也不读取应用的密钥配置。旧调用方需移除 `auriga_client::logging` 和 `auriga_client::keyvault` 引用，在应用中配置日志和密钥保管，远程调用按[客户端协议](../protocol.md)提供签名回调。

**传输组合**　Client 核心提供请求匹配和事件处理，默认启用 `local` 和 `remote`。设置 `default-features = false` 后，`local` 提供本机通信、上传与平台密钥工具，`remote` 提供 TLS、WSS 与 HTTPS，纯远程应用只需提供签名回调。[节点访问操作](../../../crates/client/src/remote/access.rs)负责配对、断言构造和远程附件读写。桌面保管密钥、管理配对会话，并按当前节点和连接代际处理结果。兼容特性 `native` 仅启用两种传输。远程连接的读写和心跳由 [Client](../../../crates/client/src/remote/pump.rs) 执行，桌面负责节点选择、回调和重连调度。

Client 面向调用节点的应用，节点 SDK 面向创建和管理节点实例的宿主。前者通过[客户端协议](../protocol.md)访问业务，后者只提供实例创建、启动、打开未握手通道与停机等操作，不能取得内部业务、存储或授权对象。

| 调用路径 | Client 负责 | 应用负责 |
|---|---|---|
| 桌面 | Rust 侧建立本机或远程连接并完成握手，TypeScript 协议客户端接管已握手通道，匹配请求、管理订阅和恢复进度 | Tauri 提供原生桥接与签名能力，工作台选择目标节点、绑定窗口生命周期并展示结果 |
| 独立 Rust 应用 | `auriga-client` 校验握手结果，提供协议调用与事件接收 | 调用方提供签名、重连策略、分页补齐与已应用位置，按自身生命周期释放连接 |
| 其他语言应用 | 按同一协议实现连接、请求和订阅语义 | 自行适配平台身份、界面及交互，不依赖 Tauri |

会话、审批、工作空间、节点管理与附件调用按公开能力逐步封装。每条通道只有一个握手方和一套请求、订阅状态。恢复位置按节点与会话隔离，只确认已应用事件。未收到回执的命令结果未知，不自动重发或切换节点重试。

### 4.6 统一节点服务

按 [ADR-0042](../decisions.md#adr-0042-统一节点服务与入站传输)，原 `control-plane` 拆入准入、应用、领域及端口，`remote-gateway` 在隔离检查通过后归入远程传输。两项合包完成后，按当前基线计算，Rust 工作区由 14 个包减至 12 个，包含两个独立存储包和移入前端目录的桌面原生壳。以下为 `crates/node/src/` 的目标职责。

| 模块 | 状态和操作 | 约束 |
|---|---|---|
| `runtime` | 配置、目录锁、组件装配、监听器生命周期、任务排空与停机 | 不转发日常业务请求 |
| `transport::{embedded,local,remote}` | 进程内通道、本机 IPC、远程 WSS 与 HTTPS，管理连接、帧限制与心跳 | 控制通道转交首帧 `Hello` 与相应凭据。HTTPS 经受限接口转交附件请求及断言或配对参数，不消费 `Hello`。传输层不裁决权限，不持有本机文件目录 |
| `ingress` | 统一握手、连接登记、请求分发、订阅、背压和撤权断连 | 调用信任闸门，远程角色仅取自账本 |
| `app` | 会话、设备、工作空间、附件和运维用例，组织跨资源操作与补偿 | 通过端口调用外部能力，不持有监听器或数据库连接 |
| `domain` | 信任、审批、事件定序、幂等和会话树规则 | 仅 `domain::trust` 签发授权，每棵主子会话树由唯一 `SessionActor` 串行裁决 |
| `ports` 与 `adapters` | 前者定义受限接口，后者接入[两个独立存储包](#双库存储边界)、驱动、平台、工作空间和扩展 | 实现依赖接口，由运行时注入，领域层不依赖具体实现 |

**入站请求**　每条控制连接只消费一次 `Hello`，传输将首帧与相应对端凭据交给统一入口，准入后返回 `Welcome`。重连须重新准入。HTTPS 附件与配对沿用[网关规格](../../../openspec/specs/remote-gateway/spec.md)的逐请求鉴权和配对窗口规则，上传提交前复核授权。

**网关管理**　运行时创建受限管理通道，应用核验管理权限后提交启停请求。管理器串行启停唯一活动实例，按实际绑定与排空结果发布统一状态。网关只持有入站接口，无需回绑完整应用。关闭远程访问只排空远程连接并释放监听端口，本机连接与会话继续运行。
