# 后端架构总览

本文定义 Auriga 后端 Rust 工作区 **7 个 Crate** 的模块职责、对外契约与单向依赖隔离边界，以及核心控制面（`auriga-control-plane`）内部的单向目录分层结构。总体拓扑见 [总体系统架构](../overview.md)，桌面前端模块见 [前端模块与样式架构](../frontend/overview.md)，工作区现状见 [README](../../../README.md)。

追踪请求、事务与资源释放时查[核心业务执行流程](#3-核心业务执行流程)。编写 Rust 代码时查[后端编码规范](coding.md)，处理跨平台调用、任务与进程回收时查[平台与生命周期](platform.md)，接入驱动或调整能力探测时查[Harness 管控原则](harness.md)。

## 1. 工作区划分原则与依赖方向图

后端按 **「存储事务物理隔离」**、**「平台系统调用与 `unsafe` 隔离」**、**「上下行协议解耦」** 与 **「远程暴露面最小化」** 四条边界组织为单向无环的 7-Crate Cargo Workspace。物理目录保持精简 `crates/<短名>`，Cargo `[package] name` 统一冠以 `auriga-*` 命名空间前缀，管理与应急 CLI 二进制名保持为 `auri`（见 [ADR-0018](../decisions.md)，依赖方向由 [workspace_dependency_rules.rs](../../../crates/host/tests/workspace_dependency_rules.rs) 基于 `cargo metadata` 在测试期强制守护）：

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

### 2.1 `auriga-contract`（[crates/contract](../../../crates/contract/Cargo.toml)）
- **核心职责**：跨端通信协议的唯一真源（Single Source of Truth）。承载协议版本常量、首帧 `Hello` / `Welcome` 握手结构、按通道角色对称命名的客户端形态枚举 `ClientKind`（`LocalWorkbench` / `LocalAdminCli` / `RemoteSessionClient` / `RemoteNotifierRelay`，见 [ADR-0018](../decisions.md)）、统一帧层判别联合（`ClientFrame` / `ServerFrame`）、强类型指令定义、四种连接权限范围（`AccessScope`：`LocalOwner` / `LocalAdmin` / `RemoteClient` / `RemoteNotifier`）、统一事件定序戳 `TimelineEventStamp`（受 `2^53 - 1` 跨语言安全整数上限约束）、结构化时间线条目模型与公开错误分类。
- **边界红线**：零工作区依赖，零异步运行时、零数据库、零网络与系统调用；通过 `serde` 定义唯一线上 JSON 格式，并在测试期由 `ts-rs` 自动导出 TypeScript 契约防漂移；反序列化忽略未知字段，安全相关枚举未知值一律失败关闭（见 [客户端协议](../protocol.md)）。

### 2.2 `auriga-platform`（`crates/platform`）
- **核心职责**：封装 Windows、macOS、Linux 三大操作系统的底层原语，包括宿主本地应用数据目录与日志目录解析（含排除系统云同步标记）、工作区物理路径规范化、系统密钥环与安全硬件保管（DPAPI / Keychain / Secret Service 及 Linux 无头显式 `0600` 降级）、短路径本机 Owner 通道（Named Pipe / 短路径 UDS）与对端操作系统用户/进程核验、非阻塞 `try_lock_exclusive` 文件独占锁、Unix 登录 Shell 环境 `PATH` 安全快照采集、受管子进程组无 Shell 拉起与确定性回收（Job Object / 独立进程组 `-pgid`），以及操作系统真随机启动标识生成。
- **边界红线**：零工作区依赖，不感知 ACP 协议或控制面业务模型；集中收口全仓 `unsafe` 代码块（启用 `unsafe_op_in_unsafe_fn = "deny"`），所有句柄、锁与敏感内存均须具备 RAII 释放或清零守卫（见 [三平台原语与宿主生命周期](platform.md)）。

### 2.3 `auriga-harness-driver`（[crates/harness-driver](../../../crates/harness-driver/Cargo.toml)）
- **核心职责**：按 L1 + L2 分层组织的多协议下行驱动运行时（见 [ADR-0023](../decisions.md)）：
  1. **L1 传输底座（`src/transport/{spawner,framing,router}`）**：调用 `auriga-platform` 常驻监督线程无 Shell 拉起受管子进程组（清除本机通道线索，注入生效环境快照），提供严格 `\n` 切分且 `4 MiB` 分配前硬上限的 JSONL 分帧器、`WireEnvelopeCodec`（含 `ALLOW_BLANK_LINES` 方言策略开关）、泛化 `RpcCorrelationId::{U64, Str}` 与 `RpcTimeout`、同锁在途反向审批计数 `watch` 以及读线程同步原子钩子 `OnResponseSync`；
  2. **L2 协议方言引擎（`src/engines/acp/`、`src/engines/codex_app_server/`）**：横向平铺各协议方言客户端引擎（标准 ACP v1/v2 与原生 `codex app-server` v2），各自内部物理收口专属 `elicitation.rs` 与 `error.rs` 线结构/错误判定；顶部 `src/elicitation.rs` 与 `src/error.rs` 仅维护协议中立抽象与 `DriverErrorHint`。严格遵守 [Harness 管控原则](harness.md)（[ADR-0028](../decisions.md)），实现双阶段握手、多 `threadId` 路由器、审批原生决策 JSON 原文盲透传与零私加非入口参数；
- **边界红线**：仅依赖 `auriga-platform`，不耦合上行客户端 `auriga-contract`；完整保留协议定义的结构化内容、未知扩展字段与原始大数词法，未知或不支持能力明确报错，绝不静默丢弃或降级拼接为纯文本。

### 2.4 `auriga-transcript`（[crates/transcript](../../../crates/transcript/Cargo.toml)）
- **核心职责**：管理宿主本地应用数据目录下的结构化历史展示快照库（`transcript.db`）与 `blobs/` 大载荷存储。通过独立专用系统写线程接收流式增量并执行内存时间窗批量合并落盘（Write Coalescing），同事务维护 `session_subagents` 侧表（支撑跨页 O(1) 还原委派卡片）与会话级 `active_dirty_sessions` 活跃脏表（精准隔离异常断电缺口）；提供零进程开销的历史首屏读取、轮次分页查询、手动删除硬清理（配合 `incremental_vacuum`）与受租约管理的 `Blob` 读写。
- **边界红线**：仅依赖 `auriga-contract` 与 `auriga-platform`（目录及文件原语），严禁依赖 `auriga-control-plane`；只原样消费上游签发的 `TimelineEventStamp`，绝不自行分配代际或序号；队列满或磁盘异常时通过 `has_write_gap` 标记优雅降级，不阻塞上游会话执行。

### 2.5 `auriga-control-plane`（[crates/control-plane](../../../crates/control-plane/Cargo.toml)）
- **核心职责**：Auriga 的核心业务大脑与单一响应式共享通信中枢，承载连接准入、多端会话协同调度、严格权限审批、幂等治理、最小审计与备份编排。
- **内部单向目录分层**（见 [ADR-0013](../decisions.md)、[ADR-0018](../decisions.md)，物理目录严格按 `ingress → app → domain → ports` 单向依赖，由内部源码静态导入扫描测试守护，严禁下层反向引用上层）：
  1. **协议入口层（`src/ingress/`）**：消除与边缘远程网关的重名歧义，统一受理进程内通道、本机 Owner 通道与远程 WSS 连接，强制执行首帧 `Hello` 握手、单帧上限与并发限流，维护按设备索引的连接注册表（支撑撤销主动下发 `Goodbye` 踢出），驱动 `Command` / `Watch` / `CursorStream` 分发，并内置 `IndexedStreamCoalescer` 执行待发窗口内按 `anchorSeq` 的跨交错帧 O(1) 原位合并与慢连接 `StreamLagged` 降级。
  2. **应用服务层（`src/app/`）**：协调准入校验、持久事务提交与领域状态流转，对外暴露类型安全的用例编排入口。
  3. **领域核心层（`src/domain/`，三大子域）**：
     - **`domain::trust`（信任、能力令牌与连接授权）**：维护唯一准入闸门 `TrustGate`，按对端证据或配对信任账本核验身份并推进认证代际；通过 `pub(in crate::domain::trust)` 编译器可见性边界**唯一签发**不可复制、不可伪造的五类能力令牌（`ClientReadToken`、`SessionWriteToken`、`LocalOwnerToken`、`LocalAdminToken`、`NotifierWatchToken`）与闭合连接授权凭证 `ConnectionGrant`（由 `compile_fail` 文档测试与单向目录门禁双重守护，同 Crate 的 `ingress` 等模块亦无法自行拼装授权）。
     - **`domain::session_hub`** 管理会话树。每棵树共用一个无重入的 `SessionActor`，独占不可克隆的 `SessionEventSequencer`，使用宿主级代际分配器。它在内存中路由主子会话审批，串行处理输入、审批先到裁决、回放、静默提示和卸载。生命周期规则见[会话执行规格](../../../openspec/specs/session-execution/spec.md)。
     - **写入边界**。流式输出经内存广播和展示库有界缓冲，不写 `control.db`。控制库内要求原子提交的业务变更与幂等记录应在同一事务中完成。当前通用命令路径先执行处理函数，再记录确定结果，不能由此推断业务写入、幂等记录和外部驱动调用已原子提交。具体顺序见[发送消息](#33-发送消息与增量发布)和[审批裁决](#34-权限审批与唯一裁决)。运行期幂等使用有界内存缓存，持久记录按时间或单客户端条数滑动清理。
     - **协作子域**。`domain::session_config` 校验模型语法、能力与权限模式，隔离观测值和显式覆写。`domain::elicitation` 负责结构化提问的单次裁决。`domain::attention` 与 `hpke_digest` 聚合待介入状态并生成加密摘要。
       - 私有子模块 `session_hub::supervision` 按根会话协调创建、冷恢复、驻留和退出。监督表在查找、预留、发布、绑定更新与退出裁决时短暂加锁，存储和驱动调用在锁外进行。同根请求共享一次恢复，最后一位等待者离开时释放预留。卸载保留可接续的关闭操作直至旧实例退出，硬删除、工作区清理和停机使相应的旧预留失效。
       - 共享守护的热队列按驱动记录已安装的原生绑定，独立于本地执行体和宿主操作租约。执行体收到回收通知后，在监督表内复核本次绑定、活动顺序、容量和忙闲状态。纯只读执行体按同一实例的在途挂接与订阅接收端存活，最后退订时由执行体复核退出。具体策略见[会话执行规格](../../../openspec/specs/session-execution/spec.md)。
     - **`domain::ops`（运维治理）**：执行按 `(clientId, requestId)` 隔离的两级有界命令幂等（持久结果写入 `control.db`，瞬态协调落内存有界 LRU）、不含敏感正文的最小安全审计，以及 `control.db` 一致性备份与跨机身份重置恢复规则（见 [ADR-0016](../decisions.md)）。
  4. **基础设施窄端口层（`src/ports/`）**：定义纯抽象特征——`ports::control_store::ControlStore`（`control.db` 单写线程类型化事务端口）、`ports::snapshot::SnapshotRecoverySource`（启动/唤醒时读取快照水位与脏标记端口）与 `ports::harness::HarnessPort`（下行 Harness 会话驱动端口）；领域与编排代码零直接 SQL 与零进程 I/O，支持纯内存确定性并发测试。

### 2.6 `auriga-remote-gateway`（[crates/remote-gateway](../../../crates/remote-gateway/Cargo.toml)）
- **核心职责**：宿主内可动态热插拔启停的免配证书纯协议远程接入网关。管理节点自签名 TLS 凭证（输出 SPKI 公钥指纹供客户端固定，同时支持自定义证书），承载公开协议 WSS 接入与携带设备 JWS 认证头的 `/api/access/v1/blobs`（支持 HTTP `Range` 上传与流式下载）；不托管任何前端静态网页资源。
- **边界红线**：工作区传递闭包**仅依赖 `auriga-contract`**；由自身定义极窄后端特征 `RemoteBackend`（仅暴露握手认证转交与 `Blob` 受权流接口），具体实现由顶层 `auriga-host` 绑定 `auriga_control_plane::domain::trust::TrustGate` 注入（见 [安全与威胁模型](../security.md)）。

### 2.7 `auriga-host`（[crates/host](../../../crates/host/Cargo.toml)）
宿主是汇聚后端模块的顶层二进制，负责装配适配器并管理其生命周期。

- **运行时装配**。宿主持有 `host.lock`、任务树和脱敏日志。`ControlStore` 管理控制库迁移和写线程，`SnapshotRecoverySource` 连接展示库，`RemoteBackend` 将远程网关接入控制面。启动环境和停机顺序见[平台生命周期](platform.md)。
- **驱动适配**。`HarnessPort` 由 `src/harness_adapter/` 实现。`registry` 管理驱动顺序、前缀和生命周期钩子，`spi` 与 `descriptor` 定义扩展边界。`kernel` 处理协议中立的回合、审批、子代理、附件和清理，`topology` 区分独立进程与共享守护。`drivers/acp` 和 `drivers/codex` 不相互导入。参数校验、探测合并和换代遵循[管控原则](harness.md)。
- **驱动装配**。通用 ACP 通过声明式配置接入。原生方言的协议实现归 `auriga-harness-driver`，适配器、描述符和插件注册归宿主。主 ID、别名与内置 ACP ID 共享名称空间，前缀由主项独占。别名指向已有主项，取消和停机按后端实例去重。扩展点见 [ADR-0029](../decisions.md)与[驱动接入指南](../../../testing/guides/driver-conformance.md#新驱动如何接入)。共享业务模块不得按驱动硬编码。
- **`auri` 管理与应急 CLI**：提供无头守护进程启停状态（`daemon`）、配对指纹审批与撤销（`device`）、远程网关热开关（`remote`）、一致性备份恢复（`backup`）与环境诊断（`doctor`），物理不含会话读写与权限审批入口；
- **Tauri v2 桌面壳适配**：管理桌面窗口、本机守护进程拉起与 `AttachedOwnerPipe` 附着接入（及备选进程内通道），提供强制校验主窗口 `Origin` 与安全响应头的 `auriga-blob` 自定义协议流处理器；
- **桌面多节点远程客户端传输**：在 Rust 侧代表桌面工作台向其他远程 Auriga 节点发起 WSS（TLS SPKI 固定 + 设备签名 + 断线重连）与 `/blobs` 代理连接，按 `nodeId` 多路复用转交前端界面，实现远程会话零本地落库。

`HostHarnessAdapter` 统一解析驱动描述符、实际后端与原生会话前缀。目录、诊断和下行派发使用该解析结果。宿主目录同时确定集成来源与移除权限，Pi 和 agy 由标准 ACP 后端处理并保留内置来源保护。诊断和派发传播驱动目录读取失败，停机仍排空已接管的后端。

#### 运行时附件

- **Codex 大图暂存与回收**：`localImage` 只读副本保存在受 `host.lock` 独占保护的 `<data_dir>/runtime/staged-attachments/codex/`。会话关闭时取消待执行的回合清理，等待已经开始的文件操作，再处理本会话目录。宿主持锁启动时同时清扫新版受控目录和旧版 `runtime/codex-attachments/` 的孤儿，保留符号链接目标、其他实例及 `blobs/` 正本。回合宽限和异常回收见 [下行驱动规格](../../../openspec/specs/acp-driver/spec.md)。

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

图示成功路径。首帧错误、版本不兼容或授权失败时不进入业务分发。远程权限取自账本，客户端自报类型只用于交叉校验。只有 `domain::trust` 能签发授权和能力令牌，命令执行前仍要检查授权是否有效。见[远程接入](../../../crates/host/src/remote_gateway_adapter.rs)、[统一入口](../../../crates/control-plane/src/ingress/session.rs)与[信任边界](../security.md)。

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

输出通过独立订阅到达，不能依赖它与命令响应的相对顺序。入队后仍由执行体串行派发。快照入缓冲不代表已经落盘。见[命令入口](../../../crates/control-plane/src/app/mod.rs)、[幂等实现](../../../crates/control-plane/src/domain/ops.rs)和[时间线续接](../protocol.md#cursorstream-增量定序与续接)。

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

同键同参重试先经过命令幂等层。交付未获确认时，审批卡片更新为取消，命令返回 `InvalidRequest`。不同请求竞争同一审批时，由根执行体检查待决项、有效响应通道与选项。审计预写、驱动确认和审计收尾分步完成，外部响应不在数据库事务内。见[审批规格](../../../openspec/specs/permission-approvals/spec.md)及[审计写入](../../../crates/host/src/control_store.rs)。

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

三条路径的作用范围不同。单会话取消不能终止其他会话共用的守护进程，卸载也不删除历史。完整顺序见[平台与生命周期](platform.md#3-异步运行时任务所有权与确定性停机)及[宿主停机实现](../../../crates/host/src/runtime.rs)。
