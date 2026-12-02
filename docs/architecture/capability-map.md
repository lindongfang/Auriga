# 能力地图与 `v2 -> main` 同步演进路线图

本文维护 **Auriga** 在 `main` 分支的跨平台模块归属、从存量 `v2` 分支提纯同步既有已验证能力的映射关系，以及按纵向切片推进的交付里程碑。产品总体架构以 [Auriga 总体系统架构](overview.md) 为准，桌面前端架构见 [桌面前端与跨平台样式架构](frontend-and-styling.md)；已在新架构闭环验收的能力以 `openspec/specs/` 为唯一权威。

## 1. 基线状态与范围边界

- **存量参考基线（`v2` 分支）**：封存了上一代 Windows 单平台单包节点与手写 DOM 同源网页的源码、已归档变更及验收记录（涵盖节点接入与设备信任、Codex 与 Pi 会话闭环、容量与空闲回收、单会话 `controlEpoch` 接管、持久化展示快照库、轮次历史分页、子 Agent 父步骤内展开、外部原生会话显式纳管、三态原生会话删除清理及分组件一致性备份恢复）。
- **当前代码现状（`main` 分支 Stage 0 骨架）**：已完成初始 6-Crate Rust 工作区（包名 `auriga-*`）与精简 2-Package 前端工作区（`@auriga/*`）目录、类型边界骨架（闭合枚举 `ConnectionGrant`、唯一准入入口 `domain::trust::TrustGate`（远程权限范围以信任账本配对登记为准）、`pub(in crate::domain::trust)` 能力令牌与授权凭证 `compile_fail` 文档测试、不可克隆且按稳定条目键维护原位更新的 `SessionEventSequencer`、`serde` 线上格式与 `ts-rs` 生成的 TypeScript 契约漂移门禁、宿主级不透明时间线代际与快照恢复端口、基于 `cargo metadata` 的全工作区依赖方向门禁、`auriga-control-plane` 内部 `ingress → domain → ports` 单向分层门禁、`@auriga/desktop-workbench` 内部单向分层门禁）与 `auri` CLI 空入口；**具体网络/本机传输、平台原语、数据库持久化与桌面界面均尚未实现**。
- **精简后的模块与仓库边界**：
  - **后端目标收敛为 7 个 Crate**：在现有 6 个 Crate 基础上仅于 Milestone 1 新增底层 `crates/platform`（包名 `auriga-platform`；控制面协议分发入口保持为 `auriga-control-plane` 的 `ingress` 子模块，通过 `pub(in crate::domain::trust)` 编译器隐私边界隔离令牌与授权签发，消除双 `gateway` 重名且不再多拆独立 Crate，见 [ADR-0018](decisions.md)）；
  - **前端已收敛为 2 个包**：仅维护 `@auriga/contract-client`（纯协议内核，零 DOM/Tauri 依赖）与 `@auriga/desktop-workbench`（桌面工作台，内部按 `styles → components/timeline → workbench` 单向分层）；
  - **外部项目解耦**：移动端（Android / iOS）与推送中继在独立外部项目实现，通过免配证书（节点自签 TLS + SPKI 公钥指纹固定）的公开客户端协议（`RemoteClient` 与只读 HPKE 加密提醒范围 `RemoteNotifier`）接入；
  - **桌面工作台兼作远程客户端**：桌面工作台使用同一套公开协议，同时连接多个远程节点（含无图形界面服务器），在同一界面汇总展示（见 [ADR-0006](decisions.md)）。

## 2. 能力域向新架构模块的映射矩阵

| 能力域（含 `v2` 提纯与多端架构演进） | 核心业务与安全不变量 | 后端归属（7-Crate 目标） | 本仓库前端归属（2-Package 目标） |
|---|---|---|---|
| **三平台原语、节点身份与宿主接入**<br/>（`node-access` / `client-trust`） | 宿主本地应用数据目录下双库物理分置（`control.db` 与 `transcript.db` 独立写锁，macOS 排除系统云同步）、`try_lock_exclusive` 非阻塞抢锁优先 + 附着指数退避窗口、三平台密钥环（含 Linux 无头显式 `0600` 密钥文件降级标记）、短路径本机 Owner 通道（规避 macOS UDS 104 字节上限）及对端身份核验、首帧 `Hello` 握手、单一协议帧编解码、P-256 设备认证与撤销即时断连 | `auriga-platform`（M1 新增）<br/>`auriga-control-plane`（`domain::trust` & `ingress`）<br/>`auriga-host` & `auriga-remote-gateway` | `@auriga/contract-client`（`Hello` 握手与连接状态机）<br/>`@auriga/desktop-workbench`（连接模式指示、配对指纹审批、远程开关） |
| **标准 ACP 驱动、环境快照与进程组隔离**<br/>（`acp-platform-constraints` / `harness-management` / `pi-harness-compatibility`） | 无 Shell 直接拉起、Unix 登录 Shell 环境 `PATH` 安全快照采集与刷新、默认 1 活跃根主会话 : 1 受管进程组隔离并按平台标准原语回收（Windows Job Object / macOS & Linux 独立进程组组长生命周期守卫 + Linux `PR_SET_PDEATHSIG`）、解除下行驱动对上行 `auriga-contract` 的依赖、ACP v1/v2 最高共同版本协商、原始 JSON 与未知扩展保真、Codex 与 Pi 兼容 | `auriga-platform`<br/>`auriga-harness-driver`<br/>`auriga-control-plane`（`domain::session_hub`） | `@auriga/desktop-workbench`（Harness 与工作区配置管理） |
| **整棵主子会话树共享 `SessionActor`、多端免顶号协同与严格审批**<br/>（`workspace-registration` / `session-execution` / `permission-approvals`） | 根主会话与整棵子 Agent 树共驻唯一 `SessionActor`（内存同步路由消除 `0ms` 子审批丢单竞态）、受信会话端（持有 `SessionWriteToken`）免顶号直连串行入队与审批先到唯一裁决（原样透传标准 ACP `PermissionOption` 选项列表并回传 `optionId`，按需透传 `session/set_mode`，不压扁为布尔开关、不自研权限规则引擎）、可配置队列槽位、`(clientId, requestId)` 两级有界幂等（持久副作用同事务落 `control.db`，瞬态运行期协调落内存 LRU）、前台/空闲取消区分、异常中断不盲目重发 | `auriga-control-plane`（`domain::trust`、`domain::session_hub`、`domain::ops`） | `@auriga/desktop-workbench`（`components/timeline` 审批卡与队列输入交互） |
| **防复用统一事件定序、永久保留快照库与历史分页**<br/>（`structured-history` / `session-transcript-cache` / `history-navigation` / `agent-session-tree`） | `SessionActor` 独占不可克隆定序器（序号上限 `2^53 - 1`）、宿主级不透明代际（启动随机标识 + 运行期计数，跨重启不复用）、`transcript.db` 会话级 `active_dirty_sessions` 精准隔离断电缺口、稳定条目键原位更新、流式增量窗口批量合并落盘（Write Coalescing）、永久保留用户历史时间线（不设自动淘汰，查看历史零进程开销）、`session_subagents` 侧表 O(1) 还原跨页委派卡片、按 `anchorSeq` 索引跨交错帧合并（`Append` / `Replace`）与 `StreamLagged` 慢流上限降级、强制 `Origin` 校验及附着分流的 `auriga-blob` 与设备 JWS 鉴权 `/blobs`（支持 `Range`） | `auriga-control-plane`（`domain::session_hub`）<br/>`auriga-transcript`<br/>`auriga-host` & `auriga-remote-gateway` | `@auriga/contract-client`（水位游标续接、换代重置与 `StreamLagged` 恢复）<br/>`@auriga/desktop-workbench`（`components/timeline` 结构化条目与子步骤展开） |
| **1 小时空闲卸载、归档硬删除与备份恢复**<br/>（`session-lifecycle` / `backup-recovery`） | 人工会话默认连续空闲 1 小时（`3600s`）静默卸载底层进程与内存 `SessionActor`（后续自动派发扩展按根会话活跃 `Run` 信号量限流且跑完即卸）、外部原生会话只读浏览与发消息自动登记恢复、会话归档隐藏与手动彻底硬删除（`incremental_vacuum` 空间回收）、不含正文最小审计、仅对内部幂等/孤儿临时 `Blob` 静默清理、默认排除 `transcript.db` 的 `control.db` 一致性备份与隔离恢复 | `auriga-control-plane`（`domain::session_hub`、`domain::ops`） | `@auriga/desktop-workbench`（会话归档/删除确认、备份恢复向导） |
| **免配证书远程接入、桌面多节点、协议产品化与零中心推送接口**<br/>（跨项目协同边界） | 远程网关默认节点自签 TLS + 配对码内嵌公钥指纹执行 SPKI 固定（可选自定义证书）、远程客户端零本地会话落库、`auriga-contract` 单一真源（`serde` 线上格式 + `ts-rs` 生成 TS 契约，Stage 0 已落地）与 JSON Schema 导出、本地模拟协议探针宿主、按中继隔离 `pushTargetId` 的只读 `AccessScope::RemoteNotifier`、定长填充 HPKE（RFC 9180，绑定 AAD）加密与静默抑制的 `Watch<AttentionDigest>` | `auriga-contract`<br/>`auriga-control-plane`（`domain::trust` & `ingress`）<br/>`auriga-remote-gateway`<br/>`auriga-host`（桌面远程客户端传输） | `@auriga/contract-client`（按 `nodeId` 多路的多节点连接）<br/>`@auriga/desktop-workbench`（多节点会话汇总视图、远程节点配对、展示配对码指纹、审批 `notifier` 设备与远程开关） |

## 3. 纵向切片里程碑与并行验证

路线图按**纵向切片**推进：每个里程碑都交付一条可在三平台真实运行的端到端能力，避免各层分别做完后到最后才集成（决策背景见 [架构决策记录](decisions.md) ADR-0002）。

```mermaid
flowchart TD
  M0["Stage 0（已完成）：工作区骨架、准入链路、契约生成与依赖门禁"] --> M1["Milestone 1：三平台无头宿主单会话端到端闭环"]
  M0 --> S1["并行验证：三平台 Tauri v2 最小宿主原型与桌面拓扑选型"]
  M1 --> M2["Milestone 2：完整本机控制面"]
  M2 --> M3["Milestone 3：Tauri v2 桌面工作台"]
  S1 -.-> M3
  M3 --> M4["Milestone 4：远程接入与桌面多节点"]
  M4 -.-> M5["Milestone 5：外部移动端与推送中继对接（外部项目启动时触发）"]
```

### Milestone 1：三平台无头宿主单会话端到端闭环
- **目标**：在 Windows / macOS / Linux 上，`auri daemon start | status | stop` 经本机 Owner 通道以 `LocalAdmin` 范围管理无头宿主；协议测试客户端在测试进程内装配宿主，经进程内双工通道完成 `Hello` / `Welcome` 握手，拉起一个真实 Codex 会话并实时接收流式输出（验收方式见 [ADR-0004](decisions.md)）。
- **范围**（只做闭环必需的部分）：
  1. 新建 `crates/platform`（包名 `auriga-platform`，达成 7-Crate 工作区并在依赖方向门禁中登记）：宿主本地应用数据与日志目录解析（含 macOS 排除系统云同步标记）、`try_lock_exclusive` 数据目录锁、短路径本机 Owner 通道与对端操作系统用户核验（产出 `domain::trust::LocalPeerEvidence`）、对端进程标识与受管进程树查询（拒绝 Harness 进程树发起的连接，见 [ADR-0005](decisions.md)）、Unix 登录 Shell 环境 `PATH` 安全快照采集、受管子进程组回收（Windows Job Object / Unix 进程组组长守卫 + Linux `PR_SET_PDEATHSIG`）、以操作系统随机源生成宿主启动标识；接入 `cargo-deny` 许可证与漏洞审计；
  2. `auriga-harness-driver` 移除对 `auriga-contract` 的过渡依赖，实现 Codex 所需的 ACP v1/v2 最高共同版本协商、会话创建、提示、流式更新与取消，保留原始 JSON 与未知扩展字段；拉起 Harness 时清除指向本机 Owner 通道的环境变量；
  3. `auriga-control-plane` 按 `ingress → app → domain → ports` 单向分层扩展（源码单向门禁已于 Stage 0 落地，见 [ADR-0013](decisions.md)、[ADR-0018](decisions.md)），落地 `HarnessPort` / `ControlStore` 端口、监督者与单个根会话 `SessionActor`（数据结构不得排斥后续子 Agent 共驻）、`TrustGate::admit_local` 接入平台证据并区分 `LocalOwner` / `LocalAdmin`（Milestone 3 前本机 Owner 通道只授予 `LocalAdmin`）、`ingress` 共享入口的 `CursorStream` 下发（复用 `IndexedStreamCoalescer`）与续接；
  4. `transcript.db`（宿主本地应用数据目录）建立会话水位、`active_dirty_sessions` 脏表与批量合并写队列，并由 `auriga-host` 适配为 `auriga_control_plane::ports::snapshot::SnapshotRecoverySource`；
  5. `auriga-host` 引入 `tokio` 结构化任务树（见 [ADR-0012](decisions.md)）与 `tracing` 脱敏日志（见 [ADR-0015](decisions.md)），交付 `auri daemon start | status | stop` 与 `auri doctor`（含生效 `PATH` 与 Harness 探测诊断，不含会话命令），按确定性顺序停机；建立协议测试客户端（测试支撑代码，不新增工作区成员，不随发行版分发）；
  6. `auriga-contract` 落地统一帧层（见 [ADR-0011](decisions.md) 与 [客户端协议](protocol.md)）、强类型指令（宿主按指令类型决定幂等持久级别，见 [ADR-0008](decisions.md)），以及未知枚举值兜底与旧版本线上消息样本测试（见 [ADR-0007](decisions.md)）。
- **判据**：三平台 CI 全绿；三平台真实 Codex 会话经协议测试客户端流式输出；`auri daemon stop` 后受管进程组归零；强杀宿主再启动时脏会话分配新代际、干净会话续接；本机通道拒绝其他操作系统用户与 Harness 进程树发起的连接，且只授予 `LocalAdmin`；深层路径下短路径 UDS 可启动；无图形界面的 Linux 环境可运行无头宿主。
- **编码前必须在本阶段变更设计中定案**：
  1. **Harness 进程装配**：保持连接 Actor 与 `SessionActor` 分离（见 [ADR-0013](decisions.md)、[ADR-0017](decisions.md)），首版固定采用 1 个活跃根主会话 : 1 个独立受管进程组隔离装配。
  2. **续传数据源**：每个 `SessionActor` 维护有界内存回放环（按条数与字节双上限），续传与 `StreamLagged` 恢复优先读回放环，覆盖不到时再读 `transcript.db`，必要时先强制刷盘到请求水位，保证读到刚写入的数据。
  3. **`control.db` 写入与迁移模型**：经 `ControlStore` 端口访问单个专用写线程批量提交（group commit），`SessionActor` 处理低频持久命令时直接经 `oneshot` 异步等待写线程提交确认（附超时兜底）后再取下一条消息，零重入竞态（见 [ADR-0012](decisions.md)）；持久级幂等记录与业务变更在同一事务内写入；宿主运行期间以独占方式打开 `control.db`（见 [ADR-0005](decisions.md)），并预留只前进版本化迁移入口（见 [运行与质量约定](operations-and-quality.md)）。
  4. **展示快照库合并落盘窗口与已删页回收**：批量合并写窗口（如 250ms）与有界队列上限、开启 `PRAGMA auto_vacuum = INCREMENTAL` 回收手动删会话释放的空间、超阈值 `Blob` 存放与引用清理。
  5. **安全与质量门禁对齐**：对照 [威胁模型与安全边界](threat-model.md) 与 [运行与质量约定](operations-and-quality.md) 落实本阶段防线、日志脱敏断言与初始性能指标测量。

### 并行验证：三平台 Tauri v2 最小宿主原型与桌面拓扑选型
- **范围**：在独立验证分支于 Windows（`WebView2`）、macOS（`WKWebView`）、Linux（`WebKitGTK`）搭建最小 Tauri v2 原型：关窗 `destroy()`、强制 `Origin` 核验与 `nosniff` 响应头的平台差异化 `auriga-blob` 自定义协议流式响应（含附着模式只读文件直读/专用旁路连接验证，确保不阻塞控制流管道），以及与本机 Owner 通道共用同一套帧编解码链路。验证代码不直接合入 `main`，实测结论回写 Milestone 3 设计。
- **桌面拓扑选型**：**优先验证“单一独立守护进程 + 桌面自动拉起并始终附着”目标模式**（见 [ADR-0017](decisions.md)），实测附着延迟、各平台守护进程自动拉起与退出提示体验、附着模式下核验对端为桌面工作台程序的可行性（决定附着桌面能否获得 `LocalOwner`，见 ADR-0005）、桌面升级或崩溃时运行中任务零中断表现；三平台核验成立则 Milestone 3 直接删除 `InProcessHost` 双模式路径与选主逻辑（仅在某平台核验确不可行时才保留进程内宿主回退）。
- **判据**：记录三平台关窗后的内存释放表现、重建窗口附着耗时、`http://auriga-blob.localhost/` 与 `auriga-blob://localhost/` 在严格 CSP 与跨源拦截下的流式读取表现，并给出桌面拓扑结论；任一平台假设不成立时先修订架构再进入 Milestone 3。

### Milestone 2：完整本机控制面
- **范围**：
  1. `control-plane`：整棵主子会话树共驻唯一 `SessionActor`（`0ms` 无竞态子会话审批）、连接注册表（为 Milestone 4 撤销主动踢出打底，见 [ADR-0011](decisions.md)）、人工会话默认 1 小时无活动静默卸载进程（查看历史零进程唤醒，发消息透明恢复）、共享输入队列（含上行临时 `Blob` 附件旁路与租约回收，见 [客户端协议](protocol.md)）、多连接免顶号串行排队与严格权限审批（先到唯一裁决，原样透传标准 ACP `PermissionOption` / `optionId` 及 `session/set_mode`，重复提交幂等返回已处理，见 [ADR-0017](decisions.md)）、`(clientId, requestId)` 两级有界幂等、外部原生会话只读浏览与发消息自动登记恢复、会话归档与彻底硬删除、最小审计（审批裁决记录来源通道、本机对端程序或远程设备，见 ADR-0005）与一致性备份恢复（`auri backup` 恢复需交互式终端确认，跨机或丢失硬件密钥恢复时自动换新节点身份并清空旧配对表，见 [ADR-0016](decisions.md)）；
  2. `transcript`：`session_subagents` 侧表、轮次分页、`Blob` 存储与删除级联硬清理（开启 `incremental_vacuum`，不做自动过期淘汰）；
  3. `harness-driver`：Pi 兼容与子 Agent 相关 ACP 能力。
- **判据**：三平台通过协议测试客户端完成真实 Codex / Pi 主子会话闭环（含 `0ms` 连发子会话审批不丢单）、多连接并发提交同一审批先到唯一生效、1 小时空闲进程卸载与发消息无感恢复、多子 Agent 交错输出索引合并与 `StreamLagged` 恢复、两级幂等与孤儿临时 `Blob` 清理、审批来源审计及 `auri backup` 备份恢复（含非交互环境拒绝恢复）端到端验证。

### Milestone 3：Tauri v2 桌面工作台
- **范围**：在精简两包前端工作区引入 SolidJS、`@kobalte/core` 与 `eslint-plugin-solid`，完整实现 `@auriga/desktop-workbench` 多栏工作台；在 `auriga-host` 按并行验证得出的桌面拓扑闭环三平台 Tauri v2 桌面客户端（自动拉起或附着后台宿主并经桌面程序核验获得 `LocalOwner`，附着模式 `auriga-blob` 旁路分流、后台宿主异常退出确认提示、关闭宿主前活跃任务提醒）。
- **判据**：通过 Playwright `chromium`（Blink）+ `webkit`（WebKit）双内核门禁，完成三平台桌面冷启动、附着后台守护进程（桌面重启不中断运行中 `Run`）、桌面工作台与协议测试客户端多连接并发串行输入与审批协同、非桌面程序经本机通道无法获得 `LocalOwner` 及真实 Codex / Pi 联合验收。

### Milestone 4：远程接入与桌面多节点
- **前置条件**：Milestone 3 交付后推进（见 [ADR-0006](decisions.md)）；在此之前远程准入保持失败关闭（`RejectAllDeviceSignatures`），不绑定任何外部端口。
- **范围**：
  1. `auriga-platform` 节点身份密钥与桌面设备密钥保管（DPAPI / Keychain / Secret Service，含 Linux 无头 `0600` 密钥文件降级标记；节点身份密钥与桌面设备私钥优先存入系统安全硬件且不可导出（如 Windows TPM、macOS Secure Enclave），无安全硬件时降级并在界面标记，见 ADR-0005）；
  2. `auriga-control-plane`（`domain::trust`）信任账本改由 `control.db` 持久化（记录以节点密钥签名，启动时校验，签名无效即作废并提醒），交付 `auri device` 配对审批（交互式终端确认）与应急撤销、`auri remote` 远程网关开关（开启需交互式终端确认，支撑无图形界面服务器部署），以 `p256` 等经审计实现替换失败关闭核验器；
  3. `auriga-remote-gateway` 网络绑定（监听地址与端口可配置，网络可达性由用户自备，见 [ADR-0009](decisions.md)）：默认节点自签 TLS（配对码输出 SPKI 指纹供对端固定，可选自定义证书）、WSS 准入后把会话句柄交给 `auriga-control-plane` 的 `ingress` 入口、设备 JWS 请求头鉴权的 `/blobs` `Range` 流读取；
  4. 桌面远程客户端：`auriga-host` 在 Rust 侧建立远程连接（SPKI 固定、设备签名、断线重连），经进程内通道按 `nodeId` 多路转给界面，并经 `auriga-blob` 代理远程 `/blobs`；`@auriga/contract-client` 支持多节点连接，`@auriga/desktop-workbench` 交付远程节点配对、多节点会话汇总视图，以及本机节点的配对指纹审批与远程热开关界面；支持纯远程客户端模式（不启动本机节点，见 [ADR-0010](decisions.md)），连接失败时区分网络不可达与认证失败。
- **判据**：免配证书 SPKI 指纹固定握手与篡改拒绝、跨版本 `Hello` 拦截、账本角色与自报形态不符拒绝、撤销即时断连、被篡改的信任账本记录作废、非交互环境下配对审批与开启远程被拒绝；无图形界面服务器只凭 CLI 即可完成配对与远程开启；桌面同时连接本机节点与至少两个远程节点（含一台无头服务器）并汇总展示，单个节点断线不影响其他节点，远程节点可做会话交互与审批但不显示管理入口；纯远程客户端模式下不创建本机数据库、不暴露本机 Owner 通道。

### Milestone 5：外部移动端与推送中继对接（外部项目启动时触发）
- **触发条件**：外部移动端或推送中继项目正式启动。
- **范围**：登记 `notifier` 的 `pushTargetId` 与 HPKE 公钥并级联撤销；`RemoteNotifier` 作用域过滤与定长填充 HPKE 加密 `Watch<AttentionDigest>`；对外 JSON Schema 导出与供外部项目联调的**本地模拟协议探针宿主**；桌面端补齐 `notifier` 设备审批界面；按 ADR-0007 重新评估是否需要协议版本区间协商。
- **判据**：`RemoteNotifier` 中继隔离与定长 HPKE 摘要验证；外部移动端与桌面工作台同时接入同一节点并平等参与多端免顶号串行输入与审批协同。

## 4. 后续演进待办池（Backlog）

以下能力已确认设计边界与防踩坑约束，暂不阻塞 Milestone 1～3 核心闭环，按需在后续里程碑排期落地：

1. **活跃任务与待决审批期间防系统自动休眠（Keep Awake）**
   - **背景**：宿主运行在个人电脑或笔记本上时，若用户离开工位期间操作系统触发自动空闲睡眠（OS Idle Sleep），CPU 与网卡被挂起会导致运行中 `Run` 中断且外部远程客户端无法连入审批。
   - **约束**：在 `crates/platform` 封装三平台防空闲睡眠 RAII 守卫（Windows `SetThreadExecutionState(ES_SYSTEM_REQUIRED)`、macOS `IOPMAssertion` `PreventUserIdleSystemSleep`、Linux DBus / `systemd-inhibit`），**仅阻止操作系统挂起系统与网络，允许屏幕正常熄灭和锁屏**；当宿主存在活跃 `Run` 或未决权限审批时自动持有，计数归零即自动释放，并提供全局配置开关。
2. **自动任务派发（Cron / 队列调度）与并发守卫**
   - **人工直通与调度出口信号量限流**：人工主动发起的交互直通放行、绝不排自动队列的队；仅在自动任务调度器派发出口设置异步计数信号量（如默认 `Semaphore(4)`，可配置），未拿到许可的任务仅留在队列中、**绝不提前拉起底层子进程**，许可直接绑定 `ActiveRun` 并在结束时由 RAII 自动归还。
   - **精确并发单位识别与防死锁**：严格绑定标准 ACP 一次 `session/prompt` 请求生命周期（即根主会话活跃 `Run`）作为唯一计槽单位，查看历史与空闲保活不占槽；整棵根主会话及其派生的全部子 Agent 树合算父会话 1 个槽位，子 Agent 绝不额外申请全局槽位（防止父等子死锁）；自动任务须显式配置会话权限模式，若运行期触发需真人确认的权限审批且超时未决，自动转入待人工处理挂起态并让出调度槽位，防止卡死后续队列。
   - **跑完即卸、限流冷却与 Worktree 清理顺序**：自动任务在 `Run` 结束且无待决审批后立即（或短宽限期）卸载底层子进程，避免高频短任务堆积闲置进程；识别上游配额耗尽或速率限制（如 `429` 或滚动窗口上限）时暂停冷却队列至窗口重置或人工恢复，避免连续盲发将排队任务刷成失败；指向同一物理目录（`cwd`）的并发写任务自动串行执行，或启用可选独立 Git Worktree 隔离（禁止使用跨平台脆弱的目录软链接共享依赖，Windows 下严格在确认受管进程组 Job Object 归零释放文件句柄后再清理目录）。
