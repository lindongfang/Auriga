# Auriga

**Auriga**（CLI 命令：`auri`）是面向个人使用的跨平台（**Windows、macOS、Linux**）单节点 Harness 控制面平台，围绕用户控制的宿主节点统一管理会话调度、多端无缝协同、严格权限审批、永久保留的结构化历史展示快照、审计与一致性备份。

Harness 是实际运行模型推理与工具调用的程序；Auriga 通过多方言与双生命周期声明式驱动规范（见 [ADR-0023](docs/architecture/decisions.md)、[ADR-0026](docs/architecture/decisions.md)）接入外部 Harness，重点支持 Codex（默认直连官方 `codex app-server` 原生共享守护，可选标准 ACP）、Pi 与 Google Antigravity（`agy` BYO-CLI 零凭证触碰与无锁协议直通）；其中 ACP（Agent Client Protocol）是 Auriga 与兼容标准协议的程序交互的标准通道。系统采用 **跨平台单一 Rust 原生宿主 + 单一响应式共享通信入口 + Tauri v2 桌面工作台（SolidJS + TypeScript）+ 免配证书热插拔纯协议远程网关** 架构：桌面工作台优先附着本机独立守护进程，亦可作为纯内存流式远程客户端同时连接多个节点；移动端 App 与推送服务在独立外部项目通过公开客户端协议接入，本仓库不内置网页伴侣端。架构总览见 [Auriga 总体系统架构](docs/architecture/overview.md)，演进排期见 [演进路线图](docs/roadmap.md)（完整文档与目录索引见下方 [仓库导航](#仓库导航)）。

## 当前状态

工作区已完成 **Milestone 1（M1-1、M1-2、M1-3）**、**Milestone 2（M2-1 多端协同、幂等与审批、M2-2 单根主子会话树与 Pi 兼容、M2-3 空闲静默卸载、外部原生会话、`session_delete_hard` 级联硬删除与 `auri backup`）**、**Milestone 3（M3-1 Tauri v2 桌面壳安全基座、M3-2 `@auriga/contract-client` 传输与时间线投影内核、M3-3 外部原生会话零落库浏览/登记、权限裁剪宿主运维/诊断/一致性备份向导、`RawInspector`、活跃关窗拦截确认与断连受控重连及桌面管道联合验收）**、**Milestone 4-1（三平台 P-256 密钥保管与 Linux 显式降级校验、持久化带签名信任账本、ES256 JWS 远程设备验签防重放、`device_*`/`PairedDevices` 协议扩展与 `auri device list | approve | revoke` 强交互审批 CLI）**、**Milestone 4-2（Direct TLS 1.3 Only 单端口远程纯协议网关、节点自签 SPKI 固定与自定义证书热开关、`/api/access/v1/blobs` JWS 鉴权旁路与 `16 MiB` 流式上限、2A 短期在线配对窗口与 `auri remote` / `auri device pending` CLI）**、**Milestone 4-3（三平台零新依赖网络路由变动监听 `net_watch`、`auri-desktop` 首次启动二选一引导与 `--mode remote-only | local-host` 纯远程零本机状态分支、`RemoteNodePool` 多节点 Direct TLS 1.3 SPKI 固定连接与方案 A+ 探活、跨节点 `auriga-blob` / 附件分流、`MultiNodeSessionManager` 及多节点/纯远程/宿主远程运维工作台）**、**Milestone 5-1（`push_target_register` / `push_target_unregister` 推送目标自绑定与随机不透明 `pt_<32hex>`、`control.db` v5 `push_targets` 签名账本与同事务双向级联擦除、`AttentionTracker` 差分聚合与 `RemoteNotifier` 作用域过滤/静默抑制、定长 `256 B` 填充 + AAD 绑定 RFC 9180 HPKE `DHKEM(P-256)` + `ChaCha20Poly1305` 加密 `Watch<AttentionDigest>`、`auri device list` / 日志 / 诊断 HPKE 密钥全路径脱敏及 `ADR-0024`）**、**Milestone 5-2（`auriga-contract` 单一真源 Draft 2020-12 JSON Schema `schemas/protocol/v1/auriga-protocol.v1.schema.json` 导出与零漂移校验、`ProbeHarnessPort` 进程内零凭据模拟驱动与隔离 `auri probe` CLI 子命令、桌面工作台 `RemoteNotifier` 2A 角色审批警示/推送绑定脱敏摘要/分级撤销 UI 及 `ADR-0025`）**，以及 **Wave 4（`I-01` 正式三栏 IDE 桌面工作台根入口 `/` 全栈总装配与旧面板物理清退、`auri probe` 8 剧本能力矩阵/`PlanChecklist`/`Elicitation`/隔离示例工作区扩展及 `i01_workbench_full_stack_e2e` 全栈联调闭环）**；并完成多方言驱动底座（`ADR-0023`）、纯粹对接清理与双生命周期 `HarnessDescriptor` 规范定型（`ADR-0026`，物理清退已下线并发池/熔断/后台预热契约与模拟逻辑）及冷态存储折叠/账单指令（`storage_stats`/`storage_compact_cold`）。Windows 本地已完成 Rust 全工作区检查、`m4_keyvault_trust_and_pairing`、`m4_remote_gateway_and_tls`、`m4_desktop_multinode_and_remote_mode`、`agy_acp_guardrails`、`m5_remote_notifier_and_hpke`、`m5_probe_and_cross_client_e2e`、`i01_workbench_full_stack_e2e` 全链路端到端测试、`cargo deny` 与 Playwright `chromium` + `webkit` 双内核全交互回归；Linux/macOS 真机密钥保管/路由监听/屏显及物理安全硬件探针与真实 Codex / Pi / `agy` L6 探针在缺失对应环境或凭据时按规范如实记 `not-run`：

- **Rust 工作区（7 Crates；目录 `crates/<短名>`，包名 `auriga-*`）**：
  - `auriga-platform`：Windows / macOS / Linux 三平台目录与云同步排除、非特权校验、非阻塞目录锁、无 Shell 受管进程组拉起与回收（含 `ProcessStdio::Piped` 受管 `stdin` 双向管道与写端关闭 EOF 投递）、分离启动 `spawn_detached_daemon`、跨平台资源采样 `sample_process_metrics`、登录环境有界采样、短路径本机 Owner 通道（含超时探测读取、停机唤醒与受管进程树拦截）及零新依赖三平台网络接口与路由变动监听 `net_watch`；
  - `auriga-contract`：`ClientFrame`/`ServerFrame` 顶层判别联合（含 `SubscriptionRejected`、`SubscriptionClosed(SessionDeleted)` 与 `WelcomeFrame.nodeId`）、256 KiB 硬上限长度前缀同步编解码、43 类强类型指令（含 `PushTargetRegister` / `PushTargetUnregister`、`HarnessConfigList`/`HarnessConfigUpdate`、`StorageStats`/`StorageCompactCold` 与 `HostListDirectories`/`HostCreateDirectory`）、`attention_digest_hpke_v1` / `push_target_binding_v1` 能力标记与 `AttentionDigestEnvelope.revision` / `AttentionDigestPlaintext` / `PairedDeviceSummary` 推送绑定汇总字段、`PermissionOptionWire` 双轨词法透传与审批卡载荷（含 `subagentSessionId`）、主子会话树结构化模型（`SubagentStatus`、`TurnPageDirectionWire`、`SubagentDelegationPayload`、`SubagentIndexEntry`、`TimelineHistoryItem`）、`SessionSummary.queuedInputs` / `SessionSummary.archived`、安全枚举 `Unknown` 失败关闭与 v1 线上样本回归；
  - `auriga-harness-driver`（零 `auriga-contract` 依赖，已收紧 7-Crate 依赖门禁）：常驻拉起监督线程、三线程管道桥接、单行 `4 MiB` 防 OOM、ACP v2/v1 协商与专用可扩展 `AgentInfo`/`AcpNegotiatedInfo`、多 `sessionId` 会话调度与反向权限审批透传、标准 `session/list` 与 `session/delete`（`-32601` 能力不支持透传）、Pi 外部标准 ACP 无版本绑定兼容与未知委托 `-32601` 隔离、非 ACP 进程树确定性回收、`Box<RawValue>` 大数与扩展保真及诊断脱敏；
  - `auriga-transcript`：物理分置本地 `transcript.db` v5（`auto_vacuum = INCREMENTAL`、WAL、`v1→v5` 只前进迁移补齐 `PlanChecklist`、冷态 L1 折叠与超集回退，高版本只读零字节拒启、`session_subagents` 侧表同事务维护、专用单写线程时间窗合并、保留脏标预刷屏障 `flush_pending_keep_dirty`、过载零阻塞 `has_write_gap`、会话级 `active_dirty_sessions` 脏表、恢复水位 `next_turn_index` 计算、主倒序/子正序隔离轮次分页 `query_turns_page_scoped` 与 `list_subagents`、审批卡持久化与旧库补列兼容）与 `blobs/` 原子大载荷存储（含临时 `Blob` 默认 `16 MiB` 硬上限、防覆写冲突拦截、单事务归属校验转正、幂等释放与按连接归零/TTL 清理）、路径防穿越及含侧表与 `incremental_vacuum` 级联的硬删除空间回收；
  - `auriga-control-plane` 与 `auriga-host`：`auriga-control-plane` 按 `ingress → app → domain → ports` 四层单向门禁（零依赖 `auriga-transcript`，通过 `ports::blob::BlobLeasePort` 与 `ports::snapshot::SnapshotReadSource` 窄端口协作）落地 `ControlPlaneApp`（含零进程 `Ephemeral` 历史分页、子表查询与外部原生会话只读浏览编排）、`TwoTierIdempotencyService`（权威 `clientId` + `requestId` 同步原子占位防 TOCTOU、`Ephemeral` LRU 与 `Persistent` 24h/512 条窗口）、单根主子 `SessionActor` 串行定序（`0ms` 子审批零丢单、按子/父隔离关闭、多连接免顶号队列、先到唯一严格权限审批裁决与失败关闭、默认 `600s` 空闲静默卸载与防 TOCTOU `session/resume` 原代际续轮次唤醒、外部发消息自动登记恢复及 `session_archive`/`session_delete_hard` FIFO 排空级联清理）、`AttentionTracker` 差分追踪与定长 `256 B` 填充 RFC 9180 HPKE `AttentionDigest` 端到端加密分发（中继作用域隔离、零帧静默抑制与 `silent` 消角标）、`IndexedStreamCoalescer` 跨交错合并元数据保真、连接注册表撤销/重配对主动 `Goodbye` 踢出与动态 `WatchUpdate`；`auriga-host` 落地 `HeadlessHost` 五步停机、`tracing` 轮转脱敏日志（含 HPKE 密钥正则遮罩）、独占单写 `SqliteControlStore`（v6 在线备份只前进迁移、`node_identity`/`paired_devices`/`push_targets`、`command_idempotency`、含 `subagent_session_id` 的保留性 `approval_audit` 最小审计、`sessions` Git Worktree 元数据列与在线热备导出）、`HostSnapshotReadAdapter`、`HostHarnessAdapter`（基于声明式 `HarnessDescriptor` 与 `NativeLifecycle::{SharedServer, SessionProcess}` 双生命周期模型，含 Codex 节点级单进程共享守护与全路由空置默认 `1800s` 自动休眠回收、`AURIGA_PI_ACP_CMD` 与 `session/load` 并发排空消费）、`HostBlobLeaseAdapter`、`TrustGate` 唯一准入与 `compile_fail` 能力令牌边界、`auri daemon | status | stop | doctor | device | remote | backup create | backup verify | restore`（强交互终端防绕过隔离恢复）真实管理 CLI，以及可选 `--features desktop-shell` 交付的 `auri-desktop` Tauri v2 桌面壳（支持 `--mode local-host | remote-only` 与首次二选一引导、零本机状态纯远程分支与热切换 `OptionalLocalClientSlot`、`RemoteNodePool` 多节点 Direct TLS 1.3 SPKI 固定客户端与方案 A+ 四源单飞探活、`AttachedOwnerPipe` 自动拉起与双向 `ServerFrame` 锁内原子排空推送、`desktop_bootstrap_state` 预握手复用、`DesktopCloseController` 活跃关窗拦截确认与保活、`DesktopClientSlot` 异常断连受控重连不删锁、多节点 `auriga-blob` 安全代理与主窗口 `Origin` 强校验、最小权限白名单、`x-auriga-node-id` 附件分流及 `16 MiB` 原始字节上传）。
  - `auriga-remote-gateway`：Direct TLS 1.3 Only 单端口纯协议远程网关（`SelfSignedSpkiPinned` 节点不可导出私钥签名 + `CustomCertificate` 自定义 PEM 校验、`hyper` HTTP/1.1 + WSS 控制通道 + `/blobs` 设备 JWS 鉴权旁路与 `16 MiB` 流式上传 + `/pair` 2A 在线配对窗口、404/405 零静态网页与热插拔启停排空；传递闭包严格仅依赖 `auriga-contract`）；
  - 仓库全量启用 `cargo metadata` 单向依赖与传递依赖禁令门禁、根目录 [deny.toml](deny.toml) 与 CI `cargo-deny` 合规门禁以及 `ts-rs` 契约漂移门禁；Tauri v2 SolidJS 桌面界面与远程网络接入按 Milestone 3~4 演进。
- **前端工作区（精简 2 Packages，包名 `@auriga/*`）**：已落地纯协议传输/恢复/多节点协调与时间线投影内核 `@auriga/contract-client`（[clients/packages/contract-client](clients/packages/contract-client/package.json)，`ES2023` 零 DOM / 零 `@tauri-apps/*` 绑定，含 `FrameSessionTransport`、`recoverLaggedStream`、`MultiNodeSessionManager` 与双向类型断言校验）与 SolidJS 三栏 IDE 多节点桌面工作台 `@auriga/desktop-workbench`（[clients/apps/desktop-workbench](clients/apps/desktop-workbench/package.json)，`styles → components → workbench` 单向分层、零 `innerHTML` 与 `@kobalte/core` 无头控件、默认 `obsidian` 主题与精简顶栏、`topBanner` 断连/只读横幅槽、首次二选一引导、纯远程一键开启本机、按 `nodeId → workspacePath → session` 三级会话树与按需懒加载外部原生会话只读预览/接管、`NewSessionModal` 基于 `HarnessCapabilities`、按驱动独立持久化的 `defaultPermissionMode` 与 `resolveEffectivePermissionModeForHarness` 动态选择模型与安全权限模式、能力矩阵驱动输入区、受控安全时间线与多选项严格审批/`PlanChecklist`/`Elicitation`、工作区双源只读 `CodeReviewModal` 与 `206 Range` UTF-8 分片解码、子 Agent LIFO `EscapeStack` 弹窗栈、纯文本 `RawInspector`、六标签 `SettingsModal` 与 `⌘K`/`Ctrl+K` 命令中心、`CloseGuard` 关窗拦截、断连显式重连、`RemoteNotifier` 受限分流及 Playwright `chromium` + `webkit` 双内核全交互回归）。
- **演进排期**：上一代单平台实现封存于 `v2` 分支；后续按 [演进路线图](docs/roadmap.md) 的纵向切片里程碑（Milestone 1 为三平台无头宿主单会话端到端闭环），经标准 OpenSpec 流程逐步实现并独立验收归档至 `openspec/specs/`。

## 开始参与

Node.js 版本以 [.nvmrc](.nvmrc) 为准，Rust 工具链以 [rust-toolchain.toml](rust-toolchain.toml) 为准。

安装仓库开发与前端工作区工具依赖：

```sh
npm ci
npm ci --prefix clients
```

执行全仓规范、前端类型检查/测试/构建与 Rust 格式/Clippy/测试门禁：

```sh
npm run check
```

也可按模块单独执行开发与构建脚本：

- `npm run check:spec`：OpenSpec 规范、文档相对链接、编译期路径与套件结构校验
- `npm run check:web`：`clients/` 全工作区 TypeScript Project References 类型检查、单元测试、安全边界源码扫描与构建
- `npm run check:rust`：Rust 全工作区 `rustfmt`、`clippy -D warnings`、单元测试与文档测试（含能力令牌与连接授权 `compile_fail` 边界、`auriga-control-plane` 内部目录单向导入门禁、基于 `cargo metadata` 的全工作区依赖方向门禁及 Rust/TS 契约漂移门禁）
- `npm run build:web`：编译 `clients/` 前端工作区 TypeScript 产物
- `npm run build:rust`：先构建 `clients/` 前端工作区，再编译 Rust 全工作区（含 `auriga-host` 与 `auri` CLI 二进制）

修改 `crates/contract`（`auriga-contract`）的公开协议类型后，重新生成 TypeScript 契约与公开 JSON Schema 并一同提交：

- Bash / zsh：`AURIGA_UPDATE_TS_BINDINGS=1 AURIGA_UPDATE_JSON_SCHEMA=1 cargo test -p auriga-contract`
- PowerShell：`$env:AURIGA_UPDATE_TS_BINDINGS="1"; $env:AURIGA_UPDATE_JSON_SCHEMA="1"; cargo test -p auriga-contract`

使用 `auri` 管理、应急与隔离联调 CLI（如查看帮助、离线/在线环境诊断、指定隔离目录启停守护进程或启动确定性协议探针）：

```sh
cargo run -p auriga-host --bin auri -- --help
cargo run -p auriga-host --bin auri -- probe
cargo run -p auriga-host --bin auri -- doctor --json
cargo run -p auriga-host --bin auri -- daemon start --data-dir ./tmp-auri/data --log-dir ./tmp-auri/logs
cargo run -p auriga-host --bin auri -- status --data-dir ./tmp-auri/data --json
cargo run -p auriga-host --bin auri -- stop --data-dir ./tmp-auri/data
cargo run -p auriga-host --bin auri -- device --help
cargo run -p auriga-host --bin auri -- remote status --data-dir ./tmp-auri/data
cargo run -p auriga-host --bin auri -- backup --help
```

依赖准入原则、技术栈选型与许可证边界见 [技术选型与依赖合规](docs/dependencies.md)。

### 真实 Codex 双轨验收

`CodexDescriptor` 在建连前静态选定运行轨道，选轨后运行期严禁静默跨轨回退：

- **默认原生轨（`DriverTrack::Native`）**：优先直连官方 `codex app-server --stdio` 节点级共享守护进程（`NativeLifecycle::SharedServer`，默认附带 `-c thread_unload_delay_secs=5` 并支持全路由空置默认 `1800s` 自动休眠回收）；可通过环境变量 `AURIGA_CODEX_APP_SERVER_CMD` 显式指定原生可执行文件绝对路径，否则从生效登录环境 `PATH` 静态发现 `codex`。
- **可选标准 ACP 轨（`DriverTrack::StandardAcp`）**：仅当显式设置 `AURIGA_CODEX_DRIVER=acp`，或仅提供 `AURIGA_CODEX_ACP_CMD`（第三方 `codex-acp` 适配器）且未配置原生命令时静态选定；Auriga 在连接时优先请求 ACP v2，外部 Harness 同时支持 v1 和 v2 时使用 v2，服务端选择 v1 时按 v1 交互，返回不支持的版本时拒绝连接。

#### 1. 原生 `codex app-server` 实机 L6 验收

运行前确认本机 `PATH` 可见 `codex`（或已通过 `AURIGA_CODEX_APP_SERVER_CMD` 指定绝对路径）；回合探针额外要求 `codex login status` 已完成认证登录。缺少已认证的 CLI 或模型服务时，记录为 `not-run` 并注明原因。

```sh
cargo test -p auriga-host --locked --test codex_app_server_interop -- --ignored --exact acp_038_real_codex_app_server_lifecycle_probe
cargo test -p auriga-host --locked --test codex_app_server_interop -- --ignored --exact acp_038_real_codex_app_server_turn_probe
```

分别核对官方 `codex app-server --stdio` 的 `thread/list`、`thread/start`、`thread/read`、`thread/delete` 生命周期闭环与已认证真实模型回合流式输出，以及宿主机停机后受管进程树完全归零。

#### 2. 可选标准 ACP 轨实机 L6 验收（`DAEM-007`）

`DAEM-007` 是单独运行的标准 ACP 轨真实模型验收。运行前确认 `AURIGA_CODEX_ACP_CMD` 指向已核对固定版本的 `codex-acp` 适配器绝对可执行路径（并可通过 `AURIGA_CODEX_DRIVER=acp` 显式锁定标准 ACP 轨）。可用 `CODEX_PATH` 固定 Codex CLI 路径，再用该 CLI 的 `login status` 确认登录。参考组合为 `codex-acp` 2.13.0 和 Codex CLI 0.172.0。Windows 的 JavaScript 入口可由工作区外的原生启动器直接调用 `node.exe`。缺少已认证的 CLI、适配器或模型服务时，记录为 `not-run` 并注明原因。

```sh
cargo test -p auriga-host --locked --test headless_session_loop -- --ignored --exact daem_007_real_codex_acp_e2e
```

用例在临时数据、日志和工作区内经 `LocalOwner` 协议通道提交无工具提示，核对 ACP v2 协商、助手文本 `OK`、严格递增的事件序号、唯一 `end_turn` 及日志脱敏。无论观测成功、失败或超时，用例均等待宿主完成停机，再通过操作系统进程列表核对适配器及子进程已退出。日常三平台测试使用仓库内的确定性 ACP 与模拟 `codex app-server` 子进程。

## 仓库导航

| 位置 | 用途 |
|---|---|
| [Cargo.toml](Cargo.toml) / `crates/` | Rust 工作区（目录 `crates/<短名>`，包名 `auriga-*`；7 Crates）：契约真源、三平台系统原语、ACP 驱动、展示快照库、核心控制面、免配证书纯协议远程网关及 `auriga-host`（含 `auri` 管理与应急 CLI） |
| [deny.toml](deny.toml) | Rust 供应链安全漏洞、宽松许可证白名单、多版本冲突与官方 crates.io 来源门禁策略 |
| [clients/](clients/package.json) | 桌面前端两包工作区：纯协议传输/恢复/投影内核 `@auriga/contract-client` 与 SolidJS 多栏桌面工作台 `@auriga/desktop-workbench`（含 `eslint-plugin-solid`、边界门禁与 Playwright 双内核回归） |
| `docs/architecture/` | 项目架构与模块职责：[总体系统架构](docs/architecture/overview.md)、[后端模块职责](docs/architecture/modules.md)、[前端架构](docs/architecture/frontend.md)、[平台与生命周期](docs/architecture/platform.md)、[客户端协议](docs/architecture/protocol.md)、[安全与威胁模型](docs/architecture/security.md)、[运行与质量基线](docs/architecture/operations.md) 与 [架构决策记录](docs/architecture/decisions.md) |
| `docs/governance/` | 研发复盘与审查治理：[强制硬规则](docs/governance/hard-rules.md) 与 [踩坑观察池](docs/governance/pitfalls.md) |
| [docs/dependencies.md](docs/dependencies.md) | 技术选型、第三方依赖准入原则与许可证合规边界 |
| [docs/upstream-tracking.md](docs/upstream-tracking.md) | Harness 上游 PR、验证范围和待跟进事项 |
| [docs/roadmap.md](docs/roadmap.md) | 演进路线图：Stage 0 基线、能力→模块承接索引、纵向切片里程碑与演进待办池 |
| [docs/glossary.md](docs/glossary.md) | 领域术语表：全仓核心领域概念统一定义与反面混用约束 |
| `openspec/` | OpenSpec 变更流程与门禁配置（[config.yaml](openspec/config.yaml)）、产物模板（`schemas/`）、独立角色职责（`role/`）与长期行为规格（`specs/`） |
| `testing/` | 规范、文档链接与套件结构校验器（[verify-suite.mjs](testing/suites/verify-suite.mjs)）、CI 辅助脚本（`testing/ci/`）及归档沉淀的长期验收套件目录 |
| [AGENTS.md](AGENTS.md) | 编码 Agent 的工作方式、安全红线与权威文档路由 |
| [.github/workflows/ci.yml](.github/workflows/ci.yml) | 跨平台持续集成、供应链依赖审计、密钥扫描与提交规范检查 |

## 许可证

[Apache-2.0](LICENSE)。
