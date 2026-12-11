# 演进路线图与里程碑排期

本文维护 **Auriga** 在 `main` 分支的当前工程基线、`v2 -> main` 能力向新架构模块的承接索引、按纵向切片推进的交付里程碑（含安全防线与质量基线首次验收节点），以及远期演进待办池。

- 系统目标架构与模块职责见 [总体系统架构](architecture/overview.md)、[后端模块职责](architecture/modules.md) 与 [前端模块与样式架构](architecture/frontend.md)（本文仅按模块与专题单向引用，不重复复述架构细则）；
- 已在新架构闭环验收落地的产品行为以 `openspec/specs/` 各长期规格为唯一权威。

## 1. 当前基线与待收口差距

- **存量参考基线（`v2` 分支）**：封存了上一代 Windows 单平台单包节点与同源网页伴侣端的源码及验收记录（涵盖设备信任、Codex 与 Pi 会话闭环、空闲回收、持久化展示快照库、轮次分页、子 Agent 父步骤内展开、外部原生会话接入及分组件备份恢复）。
- **当前工程基线（Stage 0 + Milestone 1～5 + Wave 4 三栏工作台收口 + Phase 2C 双生命周期与纯粹对接 + `ADR-0028` D1–D11 原生纯净与逻辑插件化收口已落地并归档至 `openspec/specs/`）**：
  1. **完整 7-Crate 工作区与单向门禁**：已落地 `auriga-platform`（三平台原语、无 Shell 进程组、带超时探测与唤醒停机的短路径本机 Owner 通道、后台分离启动、资源采样与零新依赖三平台网络变动监听 `net_watch`）、`auriga-contract`（46 类强类型指令，涵盖 `Device*`/`Remote*`/`Pairing*`、`PushTargetRegister`/`PushTargetUnregister`、`HarnessConfigList`/`HarnessConfigUpdate`/`HarnessConfigRemove`/`HarnessReloadEnv`、`StorageStats`/`StorageCompactCold`、`SessionSteer`/`SessionFork`/`SessionRevert`/`SessionReview`、`ElicitationOpenUrl`、`WorkspaceFilesList`/`WorkspaceReadFile`、`HostListDirectories`/`HostCreateDirectory` 及基础会话/备份指令，主子会话树结构化模型、`TurnIdleWarningPayload`、`PermissionOptionWire`、只读 `DiagnosticNotice`、Draft 2020-12 JSON Schema 单源导出与 `ts-rs` 契约同步）、`auriga-harness-driver`（零 `auriga-contract` 依赖、多方言 L1/L2 传输底座见 [ADR-0023](architecture/decisions.md)、Codex 原生 `codex app-server --stdio` 零私加参数单连接多会话分流/审批 JSON 原文盲透传与 `thread/unsubscribe`、`AgentInfo`/`AcpNegotiatedInfo`、多 `sessionId` 透传、标准 `session/list`/`session/delete`、ACP v2 首选与 v1 降级互操作及 Pi 外部标准 ACP `-32601` 隔离）、`auriga-transcript`（物理分置 `transcript.db` v6 + `blobs/`，含只前进迁移、冷态 L1 折叠、`PlanChecklist`、超集回退、`session_subagents` 侧表、保留脏标预刷 `flush_pending_keep_dirty`、`next_turn_index` 恢复水位、主倒序/子正序隔离轮次分页与硬删除 `incremental_vacuum` 级联回收、临时 `Blob` 单附件 `16 MiB` 上限、防覆写冲突、单事务转正与归零/TTL 清理）、`auriga-control-plane`（`ingress → app → domain → ports` 四层单向依赖守护、`ports::blob::BlobLeasePort`、`ports::snapshot::SnapshotReadSource`、`TrustGate` 唯一准入/撤销广播踢出与 `compile_fail` 边界、`TwoTierIdempotencyService`、唯一根 `SessionActor` 主子树串行定序、`0ms` 子审批、两阶段审批审计、开放模型语法校验、新建与常规回合零覆写且 `resume` 不回环观测态隔离、分级温和空闲卸载 `SessionProcess = 1800s` / `SharedServer = 7200s` + `LRU(8)` 守护保热、内存态 `TurnIdleWarning` 静默软提示（零落库）与防 TOCTOU `resume` 原代际续轮次唤醒，见 [ADR-0026](architecture/decisions.md)、[ADR-0028](architecture/decisions.md)、外部原生会话只读浏览零落库与自动登记恢复、归档与 FIFO 排空级联硬删除、`AttentionTracker` 与定长 `256 B` RFC 9180 HPKE `AttentionDigest` 加密分发、`IndexedStreamCoalescer` 跨交错合并元数据保真、多连接免顶号队列与先到唯一严格权限审批裁决）、`auriga-remote-gateway`（Direct TLS 1.3 Only 纯协议远程网关、SPKI 固定/自定义证书热开关、`/api/access/v1/blobs` 与 2A 配对窗口，传递闭包仅依赖 `auriga-contract`）及 `auriga-host`（`HeadlessHost` 五步停机、`tracing` 轮转脱敏日志、`SqliteControlStore` v6 在线备份只前进迁移，`HostSnapshotReadAdapter`、`HostHarnessAdapter` 内置通用标准 ACP 默认引擎与 `DriverPluginRegistry` 逻辑插件注册中心、声明式按需集成 + `customArgs` 防注入、Codex 节点级单进程共享守护零私加参数、取消不株连守护、双代白名单平滑换血、默认 `1800s` 全路由空置自动休眠回收、`<data_dir>/runtime/codex-attachments/` 延迟 `30s` 清理与持锁启动扫孤儿、`TurnIdleWatchdog` 600s 内存软提示不强杀、`LoginEnvProvider` 异步预热与 `harness_reload_env` 手动重载并物理清退 `DriverTrack::Auto`/静态假名单/并发池/熔断/读池、`HostBlobLeaseAdapter`、`auri daemon | status | stop | doctor | device | remote | backup create | verify | restore` 管理 CLI、`auri probe` 确定性协议探针及可选 `--features desktop-shell` 的 `auri-desktop` Tauri v2 桌面壳），配 2-Package 前端工作区（`@auriga/contract-client`、`@auriga/desktop-workbench`）及全仓供应链依赖门禁；
  2. **无头完整本机控制面全量验收与性能基线**：已在 Windows 11 上完成 M1、M2-1、M2-2、M2-3 与 D1–D11 全链路闭环验收，实测跨重启零活跃进程命中快照首屏 `SessionHistoryPage` + `SessionSubagentsList` Release 耗时 `2 ms <= 200 ms`（`PV6`）、Release 每活跃主会话额外宿主内存增量约 `0.64 MiB`（`668467 B <= 5 MB`、`DAEM-012`/`PV7`）且 `5` 会话缩时空闲卸载耗时 `296 ms` 并无感原代际 `session/resume` 唤醒、`0ms` 子审批并发抢批与按子/父隔离关闭、mid-turn `StreamLagged → SessionHistoryPage → Subscribe` 连续无缺口重续、`auri backup create | verify | restore` 非交互拒绝及跨机 `node_id` 重置与清空旧配对表。真实 Pi ACP L6 探针通过 `AURIGA_PI_ACP_CMD` 独立配置；Codex 命中 `DriverPluginRegistry` 原生插件 100% 走原生 `codex app-server --stdio`（`AURIGA_CODEX_APP_SERVER_CMD` 或 `PATH` 中 `codex`，`DAEM-007` 与 `ACP-020`），标准 ACP 通用引擎服务于声明式接入的 ACP 工具（原 `AURIGA_CODEX_DRIVER` 与 `AURIGA_CODEX_ACP_CMD` 已废止），在隔离目录中分别检查原生守护生命周期/回合或 v2 协商、真实模型增量、回合终态、停机进程树回收和日志脱敏。[真实 Codex 原生与 ACP 实机验收](test/codex-dual-track-verification.md)（Track-P3 全部 Follow-up——`#460` 标准 ACP 按需单飞前置探测与缓存、`#461` Codex 风控分类透传/运行期覆写跨卸载保持/动态 `supported_efforts`、`#462` Harness 管控 CI 静态硬护栏与错题本闭环、`#420` ACP `url` 模式网页授权安全确认卡与双轨未知反向请求只读诊断提示——均已于 `main` 闭环落地并归档）
  3. **Milestone 3、Milestone 4、Milestone 5（M5-1 / M5-2）与 Wave 4 / Phase 2C 收口**：Milestone 3（M3-1 桌面壳安全基座、M3-2 `@auriga/contract-client` 传输内核与多栏工作台、M3-3 外部原生会话/配置运维/备份向导/检查器/关窗确认与断连重连及 `AttachedOwnerPipe` 联合验收）与 **Milestone 4 全部三纵向切片（`m4-keyvault-trust-and-pairing`、`m4-remote-gateway-and-tls`、`m4-desktop-multinode-and-remote-mode`）**（[ADR-0020](architecture/decisions.md)、[ADR-0021](architecture/decisions.md)、[ADR-0022](architecture/decisions.md)）、**Milestone 5（`m5-remote-notifier-and-hpke`、`m5-probe-and-cross-client-e2e`）**（[ADR-0024](architecture/decisions.md)、[ADR-0025](architecture/decisions.md)）及 **Wave 4 / Phase 2C（`I-01` 三栏工作台根入口总装配、`FE-01`/`CP-01`/`HA-01`/`HA-02`/`CLN-01` 纯粹对接与双生命周期定型、`host_list_directories` 受控目录浏览及按驱动独立默认权限模式收敛）** 均已完成验收并归档；已在 Windows 本地完成 Rust 全工作区与 Playwright `chromium` + `webkit` 双内核全交互回归；Linux/macOS 真机屏显外观及物理硬件探针与需独立凭据的真实 Codex / Pi / `agy` L6 联合探针按规范在无物理硬件或外部凭据时记 `not-run`。

## 2. 能力域 → 架构模块承接索引

| 能力域（含 `v2` 提纯与跨端演进） | 后端承接模块（[后端模块职责](architecture/modules.md)） | 前端承接模块（[前端架构](architecture/frontend.md)） | 关联设计专题 |
|---|---|---|---|
| **三平台原语、节点身份与宿主接入**<br/>（`node-access` / `client-trust`） | `auriga-platform`、`auriga-control-plane`（`domain::trust` & `ingress`）、`auriga-host`、`auriga-remote-gateway` | `@auriga/contract-client`（握手与连接状态机）、`@auriga/desktop-workbench`（连接指示、配对指纹审批、远程开关） | [平台与生命周期](architecture/platform.md)、[安全与威胁模型](architecture/security.md) |
| **标准 ACP 驱动、环境快照与进程组隔离**<br/>（`acp-platform-constraints` / `harness-management` / `pi-harness-compatibility`） | `auriga-platform`、`auriga-harness-driver`、`auriga-control-plane`（`domain::session_hub`） | `@auriga/desktop-workbench`（Harness 与工作区配置管理） | [平台与生命周期](architecture/platform.md)、[技术选型与依赖合规](dependencies.md) |
| **主子会话树串行协同与严格权限审批**<br/>（`workspace-registration` / `session-execution` / `permission-approvals`） | `auriga-control-plane`（`domain::trust`、`domain::session_hub`、`domain::ops`） | `@auriga/desktop-workbench`（`components/timeline` 审批卡与队列输入交互） | [客户端协议](architecture/protocol.md)、[安全与威胁模型](architecture/security.md) |
| **统一事件定序、永久展示快照库与历史分页**<br/>（`structured-history` / `session-transcript-cache` / `history-navigation` / `agent-session-tree`） | `auriga-control-plane`（`domain::session_hub` & `ingress`）、`auriga-transcript`、`auriga-host`、`auriga-remote-gateway` | `@auriga/contract-client`（游标续接、换代重置与 `StreamLagged` 恢复）、`@auriga/desktop-workbench`（时间线条目与子步骤展开） | [总体系统架构](architecture/overview.md)、[客户端协议](architecture/protocol.md) |
| **空闲进程卸载、归档硬删除与一致性备份**<br/>（`session-lifecycle` / `backup-recovery`） | `auriga-control-plane`（`domain::session_hub`、`domain::ops`）、`auriga-host` | `@auriga/desktop-workbench`（会话归档/删除确认、备份恢复向导） | [运行与质量基线](architecture/operations.md)、[ADR-0016 / 0017](architecture/decisions.md) |
| **免配证书远程接入、桌面多节点与零中心推送**<br/>（跨项目协同边界） | `auriga-contract`、`auriga-control-plane`（`domain::trust` & `ingress`）、`auriga-remote-gateway`、`auriga-host`（桌面远程客户端传输） | `@auriga/contract-client`（按 `nodeId` 多节点连接）、`@auriga/desktop-workbench`（多节点会话汇总、配对与 `notifier` 审批） | [客户端协议](architecture/protocol.md)、[安全与威胁模型](architecture/security.md) |

## 3. 纵向切片里程碑与并行验证

路线图按**纵向切片**推进：每个里程碑均交付一条可在 Windows / macOS / Linux 三平台真实运行的端到端闭环（决策背景见 [ADR-0002](architecture/decisions.md)）。

```mermaid
flowchart TD
  M0["Stage 0（已完成）：工作区骨架、准入链路、契约生成与依赖门禁"] --> M1["Milestone 1（已归档）：三平台无头宿主单会话端到端闭环"]
  M0 --> S1["并行验证：三平台 Tauri v2 最小宿主原型与桌面拓扑选型"]
  M1 --> M2["Milestone 2（已归档）：完整本机控制面"]
  M2 --> M3["Milestone 3（已归档）：Tauri v2 桌面工作台"]
  S1 -.-> M3
  M3 --> M4["Milestone 4（已归档）：远程接入与桌面多节点"]
  M4 --> M5["Milestone 5（已归档）：外部移动端与推送中继对接"]
  M5 --> W4["Wave 4 & Phase 2C（已归档）：三栏工作台总装配、双生命周期与纯粹对接定型"]
```

### Milestone 1：三平台无头宿主单会话端到端闭环（M1-1 / M1-2 / M1-3 已完成并归档）
- **目标**：在三平台上，`auri daemon start | status | stop` 经本机 Owner 通道以 `LocalAdmin` 范围管理无头宿主；协议测试客户端在测试进程内装配宿主，经进程内双工通道完成 `Hello` / `Welcome` 握手，拉起真实 Codex 会话并实时接收流式输出（[ADR-0004](architecture/decisions.md)）。
- **交付范围**：
  1. 新建 `crates/platform`（包名 `auriga-platform`，达成 7-Crate 工作区并更新依赖门禁）：应用数据与日志目录解析（含 macOS 云同步排除标记）、`try_lock_exclusive` 文件独占锁、短路径本机 Owner 通道与对端用户/进程核验（产出 `domain::trust::LocalPeerEvidence`，拒绝受管 Harness 进程树连接）、Unix 登录 Shell 环境 `PATH` 快照采集、受管子进程组回收、操作系统随机启动标识；启用 `cargo-deny` 审计；
  2. `auriga-harness-driver` 移除对 `auriga-contract` 的 Stage 0 过渡依赖，实现 Codex ACP v1/v2 协商、会话创建/提示/流式更新/取消与未知字段保真，清除本机通道环境变量线索；
  3. `auriga-control-plane` 按 `ingress → app → domain → ports` 单向分层扩展（增设 `app` 用例编排层并纳入单向门禁，见 [ADR-0013](architecture/decisions.md)、[ADR-0018](architecture/decisions.md)），落地单根会话 `SessionActor`（有界内存回放环优先续传）、本机真实平台凭据接入（Milestone 3 前本机通道一律仅授 `LocalAdmin`）及 `ingress` 共享入口的 `CursorStream` 下发续接；
  4. `auriga-transcript` 落地 `transcript.db` 水位、`active_dirty_sessions` 脏表、批量合并写队列（开启 `PRAGMA auto_vacuum = INCREMENTAL`）及超阈值 `Blob` 存储，并由 `auriga-host` 适配为 `ports::snapshot::SnapshotRecoverySource`；
  5. `auriga-host` 引入 `tokio` 结构化任务树与 `tracing` 脱敏日志，实现 `ControlStore` 独占打开与单写线程批量提交（预留迁移入口），交付 `auri daemon` 与 `auri doctor`，按五步顺序停机，并建立进程内协议测试客户端；
  6. `auriga-contract` 落地完整 `ClientFrame` / `ServerFrame` 联合、首批强类型指令、未知枚举兜底与历史消息样本回归测试。
- **验收判据**：
  - **功能与韧性**：三平台 CI 全绿；真实 Codex 会话流式输出；`auri daemon stop` 后受管进程组归零；强杀重启后脏会话换新代际、干净会话原代续接；深层路径短路径 UDS 正常启动；无桌面 Linux 环境可无头运行。
  - **安全门禁启用**：本机通道拒绝非所有者用户与受管 Harness 进程树连接且只授 `LocalAdmin`；`control.db` 运行期独占打开；日志与诊断包脱敏断言通过（见 [安全与威胁模型](architecture/security.md)）。
  - **质量基线首次验收**：无头启动可连 ≤ 500 ms、本机流式增量 p95 ≤ 50 ms、空闲常驻内存 ≤ 50 MB、空闲 CPU < 1%、正常停机 ≤ 5 s / 不响应子进程强杀回收 ≤ 10 s（见 [运行与质量基线](architecture/operations.md)）。

### 并行验证：三平台 Tauri v2 最小宿主原型与桌面拓扑选型
- **范围**：S1 在独立分支搭建三平台最小 Tauri v2 验证原型，实验代码作为 M3 的参考保留。实测关窗 `destroy()`、严格 CSP 下平台差异化 `auriga-blob` 流式读取（含附着模式只读直读/专用旁路分流），以及**“单一独立守护进程 + 桌面自动拉起并始终附着”**目标模式（核验对端桌面程序身份获取 `LocalOwner` 的三平台可行性与桌面重启零中断表现）。
- **判据**：输出三平台关窗内存释放、附着耗时与 `auriga-blob` 跨源拦截实测结论，敲定 Milestone 3 是否可移除备选 `InProcessHost` 分支。
- **验证记录**：[S1 三平台实测与 M3 拓扑裁决](s1-tauri-topology-evidence.md)。

### Milestone 2：完整本机控制面（M2-1 / M2-2 / M2-3 已完成并归档）
- **交付范围**：
  1. `auriga-control-plane`：整棵主子会话树共驻唯一 `SessionActor`（`0ms` 无竞态子会话审批）、连接注册表、默认 1 小时空闲进程静默卸载（后续先后由 `CP-01`/[ADR-0026](architecture/decisions.md) 收敛为 `600s` 并由 [ADR-0028](architecture/decisions.md) 演进为分级温和保活：`SessionProcess = 1800s` / `SharedServer = 7200s` + `LRU(8)`）与发消息透明唤醒、共享输入队列与上行临时 `Blob` 租约旁路、多连接免顶号串行排队与严格权限审批（先到唯一裁决，原样透传 ACP `PermissionOption` / `optionId`）、`(clientId, requestId)` 两级有界幂等、外部原生会话只读浏览与发消息自动登记恢复、会话归档与彻底硬删除、审批来源最小审计，以及 `auri backup` 一致性备份与隔离恢复（跨机或丢硬件密钥自动换新节点身份并清空旧配对表，见 [ADR-0016](architecture/decisions.md)）；
  2. `auriga-transcript`：`session_subagents` 侧表、轮次分页与硬删除级联空间回收；
  3. `auriga-harness-driver`：Pi Harness 兼容与子 Agent 相关 ACP 能力。
- **验收判据**：
  - **功能与安全**：三平台真实 Codex / Pi 主子会话闭环（`0ms` 子审批不丢单）、并发审批先到唯一生效、多子 Agent 交错输出索引合并与 `StreamLagged` 恢复、两级幂等与孤儿临时 `Blob` 清理、审批来源最小审计落库，以及 `auri backup` 恢复交互式真人确认（非交互环境拒绝恢复）。
  - **质量基线首次验收**：命中有效快照会话首屏 ≤ 200 ms（零进程拉起）、每活跃主会话额外宿主内存 ≤ 5 MB、3600 s 空闲自动卸载与无感恢复（后续先后由 `CP-01`/[ADR-0026](architecture/decisions.md) 收敛为 `600s` 并由 [ADR-0028](architecture/decisions.md) 演进为分级温和保活 `1800s` / `7200s + LRU(8)`，见 [运行与质量基线](architecture/operations.md)）。

### Milestone 3：Tauri v2 桌面工作台（M3-1 / M3-2 / M3-3 已完成并归档；后续经 Wave 4 I-01 / FE-01 升级为正式三栏 IDE 工作台并按 [ADR-0026](architecture/decisions.md) 精简）
- **交付范围**：在前端工作区引入 SolidJS、`@kobalte/core` 与 `eslint-plugin-solid`，构建 `@auriga/desktop-workbench` 跨 WebView 样式防线与多栏工作台；在 `auriga-host` 落地三平台 Tauri v2 桌面壳（`AttachedOwnerPipe` 自动拉起/附着守护进程并经桌面可执行程序路径白名单核验授予 `LocalOwner`、`LocalBlobIngressEndpoint` 上行旁路与 `auriga-blob` 安全下行、双向控制帧定向主窗口推送、`DesktopCloseController` 活跃任务关窗拦截与确认保活、以及 `DesktopClientSlot` 异常断连受控重连且遇孤立 `host.lock` 绝不删锁）；并由 `@auriga/desktop-workbench` 交付完整多栏会话工作台、外部原生会话零落库浏览/只读预览/一键登记续聊面板、按 `grantedScope` 裁剪的宿主运维/常用预设/脱敏诊断/一致性备份向导（明示终端 `auri backup restore`）与停机确认面板、受控纯文本 `RawInspector` 原始载荷抽屉，以及确定性 `AttachedOwnerPipe` 全链路测试与独立 `#[ignore]` 真实 Codex/Pi L6 探针（`DESK-009`）。
- **验收判据**：
  - **功能与安全**：通过 Playwright `chromium`（Blink）+ `webkit`（WebKit）双内核门禁；桌面重启不中断后台运行中 `Run`；非桌面程序经本机通道无法获取 `LocalOwner`；严格 CSP、`innerHTML` 零注入、`auriga-blob` 主窗口 `Origin` 强校验及四处最小权限白名单校验通过；真实 Codex / Pi L6 联合探针（`DESK-009`）由 `AURIGA_CODEX_APP_SERVER_CMD`（历史 M3 曾使用 `AURIGA_CODEX_ACP_CMD`，后续 Codex 已收口为原生 `app-server`） / `AURIGA_PI_ACP_CMD` 独立配置驱动（缺凭据时显式失败防假阳性，未配置环境下如实记 `not-run`）；Linux/macOS 真机屏显依赖对应物理设备否则记 `not-run`。
  - **质量基线首次验收**：桌面冷启动到可交互 ≤ 1.5 s、宿主已就绪时桌面附着握手 ≤ 300 ms（见 [运行与质量基线](architecture/operations.md)）。

### Milestone 4：远程接入与桌面多节点（M4-1 / M4-2 / M4-3 已完成并归档）
- **前置条件**：Milestone 3 交付后推进（在此之前远程准入保持 `RejectAllDeviceSignatures` 失败关闭，不绑定任何外部端口）。
- **交付范围**：
  1. `auriga-platform`：三平台密钥环与安全硬件不可导出密钥保管（TPM / CNG / Secure Enclave，含 Linux 无头显式 `0600` 密钥文件降级与状态标记）；
  2. `auriga-control-plane`（`domain::trust`）：信任账本持久化至 `control.db` 并以节点密钥签名验签，接入 `p256` 签名核验器，交付 `auri device` 配对指纹审批/应急撤销与 `auri remote` 热开关（配对与开启远程强制要求交互式终端真人确认）；
  3. `auriga-remote-gateway`：免配证书自签 TLS（配对码携带 SPKI 指纹，支持自定义证书）、WSS 准入后将会话句柄转交 `auriga-control-plane` 的 `ingress` 入口，以及设备 JWS 鉴权 `/blobs` `Range` 流；
  4. `auriga-host` & `clients`：桌面 Rust 侧多节点远程连接（SPKI 固定、设备签名、断线重连与 `/blobs` 代理）、`@auriga/contract-client` 多节点连接与 `@auriga/desktop-workbench` 多节点会话汇总视图（原纯远程模式与首次引导后续已由 [ADR-0027](architecture/decisions.md) 收敛移除，统一默认直启本机宿主 + 多远程节点）。
- **验收判据**：SPKI 指纹固定握手与篡改拒绝、跨版本 `Hello` 与伪报角色拒绝、撤销主动发 `Goodbye` 即时断连、离线篡改信任账本作废告警、非交互环境拒绝配对与开启远程；无图形界面服务器仅凭 CLI 完成配对开启；桌面同时连接本机与至少两个远程节点（含无头服务器）隔离运行。

### Milestone 5：外部移动端与推送中继对接（M5-1 / M5-2 已完成并归档）
- **触发条件**：独立外部移动端或推送中继项目正式启动。
- **交付范围**：
  - **M5-1（控制面、存储与 HPKE 零中心推送，已完成并归档）**：登记 `RemoteClient` 移动端的 `pushTargetId`（`pt_<32hex>`）与 65B 未压缩 P-256 HPKE 公钥（绑定活跃 `notifier`）并支持同事务双向级联撤销；落地 `control.db` v5 `push_targets` 签名账本；落地 `RemoteNotifier` 中继作用域过滤、静默抑制与 `256 B` 定长填充 RFC 9180 HPKE（`DHKEM(P-256)` + `ChaCha20Poly1305`）加密 `Watch<AttentionDigest>`（`AttentionDigestEnvelope.revision` + `AttentionDigestPlaintext`）；按 [ADR-0007](architecture/decisions.md) 完成跨端协议升级策略复评（`ADR-0024`）。
  - **M5-2（跨仓 Schema、协议探针与桌面审批 UI，已完成并归档）**：导出对外标准 Draft 2020-12 JSON Schema（`schemas/protocol/v1/auriga-protocol.v1.schema.json`，`schemars` 仅位于 `dev-dependencies`）并提供仓库内本地确定性模拟**协议探针宿主** `auri probe`（复用真实网关与控制面，覆盖常规/子审批/失败/超缓冲滞后/外部会话 5 类剧本）；补齐桌面端 `RemoteNotifier` 2A 角色审批警示、脱敏推送绑定摘要与分级撤销界面（[ADR-0025](architecture/decisions.md)）。
- **验收判据**：`RemoteNotifier` 中继隔离、静默抑制与定长 HPKE 摘要防篡改/防重放验证通过；外部移动端、`RemoteNotifier` 与桌面工作台同时接入同一节点免顶号串行协同、并发抢批互斥与停机零泄露。

## 4. 后续演进待办池（Backlog）

以下能力已明确设计约束，不阻塞 Milestone 1～3 核心闭环，按需排入后续变更：

1. **活跃任务与待决审批期间防系统自动休眠（Keep Awake）**
   - **目标**：防止个人电脑空闲睡眠挂起 CPU 与网卡导致运行中 `Run` 中断或远程端无法连入审批。
   - **约束**：在 `crates/platform`（`auriga-platform`）封装三平台防空闲睡眠 RAII 守卫（Windows `SetThreadExecutionState(ES_SYSTEM_REQUIRED)`、macOS `IOPMAssertion` `PreventUserIdleSystemSleep`、Linux DBus / `systemd-inhibit`），仅阻止系统与网络休眠、允许正常熄屏锁屏；存在活跃 `Run` 或未决审批时自动持有，归零即释放，并提供全局开关。
2. **自动任务派发（Cron / 队列调度）与并发守卫**
   - **人工直通与出口信号量限流**：人工交互直通不排队；仅在自动调度器出口设置异步信号量（如默认 `Semaphore(4)`），未获许可前绝不提前拉起子进程，许可绑定根会话活跃 `Run` 生命周期并由 RAII 自动归还。
   - **防死锁与审批挂起让槽**：整棵根主会话与子 Agent 树合算父会话 1 个槽位，子 Agent 不额外申请全局槽位；自动任务若触发需真人确认的审批且超时未决，自动转入挂起态并让出调度槽位。
   - **跑完即卸、配额冷却与目录隔离**：`Run` 结束且无待决审批后立即（或短宽限期）卸载子进程；识别上游 `429` 或配额耗尽时暂停冷却队列；同物理 `cwd` 并发写任务自动串行或启用独立 Git Worktree（Windows 下须确认 Job Object 进程归零释放句柄后再清理目录）。
