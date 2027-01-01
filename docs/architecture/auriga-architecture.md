# Auriga 总架构与模块边界

状态为 Draft。

决策依据见 [001 技术选型](../decisions/001-auriga-technology-selection.md)、[003 节点自包含运行时决策](../decisions/003-node-owned-orchestration.md)、[004 架构裁剪与模块边界决策](../decisions/004-architecture-pruning-and-boundaries.md) 与 [005 统一插件 SPI、对等内置插件与节点四层底架决策](../decisions/005-plugin-spi-and-node-kernel.md)。

## 一句话架构

Auriga 由**多节点前端客户端**（1 套共享业务源码 + 2 份目标裁剪产物，严格 4 个纯净前端 npm Workspaces）与**多个自包含后台节点**（`auriga-node`，后端 7 个正交 Rust crate 单二进制装配）组成。每个节点独立托管本机的插件宿主运行时、受控会话索引、独立审批引擎、工作区与控制面事件；会话正文权威留在 Harness 原生存储中，实现终端 CLI 与 Auriga 桌面/手机的无感切换。

## 总体拓扑

```text
Desktop (Tauri 2 壳 + Desktop 产物)     Web / 手机 PWA (纯净 Web 产物)
              |                                       |
              +-------> packages/auriga-client <------+
                        多节点 NodeScope / 切换 / 双凭证 / cursor
                             /                 \
           LAN / Tailscale (HTTPS JSON + WS cursor)
                           /                     \
               Windows Node A               Windows Node B
               auriga-node.exe              auriga-node.exe
                ├── bootstrap/ (唯一插件装配 + 恢复编排)
                ├── gateway/   (API + WS + 静态 Web)
                ├── domains/   (阶段 1 仅 direct/)
                ├── kernel/    (store / events / workspace / runtime / session / approval)
                ├── auriga-harness (PluginHost / GuardedPlugin / ExternalSubprocess)
                ├── crates/plugins/
                │    ├── auriga-plugin-codex (builtin.codex 共享 daemon)
                │    └── auriga-plugin-pi    (builtin.pi + 私有 host/ 共享 SDK)
                ├── auriga-plugin-spi (零 tokio 纯契约单一真相源)
                └── auriga-platform   (唯一 unsafe / Windows OS FFI)
```

- 节点 A 与节点 B 完全独立，无节点间控制连接，不跨节点传递会话、群聊、DAG 或产物。
- 首版后台节点聚焦 Windows，后续通过 `auriga-platform` 条件编译平滑扩展 Linux 与 macOS。
- 首版网络路径仅覆盖局域网与 Tailscale/VPN（推荐 Tailscale Serve HTTPS + HTTP/2）；公网暴露与自建 Relay 明确后置。

## 后端 7 个 Rust Crate 与职责边界

| Crate（路径） | `unsafe` 策略 | 职责与边界 | 真实消费者 |
| --- | --- | --- | --- |
| `auriga-platform` (`crates/auriga-platform`) | **唯一允许 OS FFI / `unsafe`** | 极薄 OS 原语隔离层：受管进程树（Windows Job Object）与脱离启动、路径守卫（入口拒 `..`/ADS、`cap-std` 目录句柄防 Junction/TOCTOU、`soft-canonicalize` + `dunce::simplified()`、规范化 `cwd` 比对）、Windows AF_UNIX 108B `ipc` 校验、单实例文件锁、标准目录、OS 密钥存储。本期仅实现 `#[cfg(windows)]`，不写空的 Linux/macOS 桩代码 | `auriga-harness`、`auriga-plugin-codex`、`auriga-plugin-pi`、`auriga-node`、`apps/desktop` |
| `auriga-plugin-spi` (`crates/auriga-plugin-spi`) | `#![forbid(unsafe_code)]` | 零内部依赖、零 `tokio` 的纯插件契约单一事实源：`PLUGIN_SPI_VERSION`、`DriverId`、`PluginManifest`、`PluginRuntimeTopology`、`WorkspaceSecurityContext`、三环值契约、`PluginSessionEvent` 双轨枚举、`HarnessPlugin` trait 与严格 LF 切帧器 | `auriga-protocol`、`auriga-harness`、`auriga-plugin-codex`、`auriga-plugin-pi`、`auriga-node`、未来第三方 Rust 插件 |
| `auriga-protocol` (`crates/auriga-protocol`) | `#![forbid(unsafe_code)]` | 前后端唯一共享控制面 DTO 契约（依赖并重导出 `auriga-plugin-spi` 共享值类型；补齐 `ApprovalScope::Delegation`、`IntervenableTarget`、`WorkspaceRef`、`NodeCursor`、`EventStreamResetReason`），自动同步 TS 类型校验 | `auriga-node`、`apps/desktop`、`packages/auriga-client` |
| `auriga-harness` (`crates/auriga-harness`) | `#![forbid(unsafe_code)]` | 零具体品牌逻辑的通用插件宿主运行时：`PluginHost`、`PluginLifecycleState`、无差别 5 条边界守卫 `GuardedPlugin` 与 `external` 外部子进程准入/白名单环境过滤。零 SQLite、零 HTTP、零 UI 依赖 | `auriga-node` |
| `auriga-plugin-codex` (`crates/plugins/auriga-plugin-codex`) | `#![forbid(unsafe_code)]` | 内置官方 `builtin.codex` 插件：实现统一 `HarnessPlugin` SPI，声明 `ExternalSharedDaemon` 直连官方共享 `codex app-server daemon`（不入 Job Object，经 `auriga-platform::ipc` 守 108B 上限） | `auriga-node`（默认 feature，仅限 `bootstrap/plugins.rs`） |
| `auriga-plugin-pi` (`crates/plugins/auriga-plugin-pi`) | `#![forbid(unsafe_code)]` | 内置官方 `builtin.pi` 插件：实现统一 `HarnessPlugin` SPI，声明 `NodeManagedSharedHost`，托管本 crate 私有自包含的 `host/auriga-pi-host.mjs`（零第三方依赖），尊重原生无门禁并强制规范化 `cwd` 过滤与只读历史解析 | `auriga-node`（默认 feature，仅限 `bootstrap/plugins.rs`） |
| `auriga-node` (`crates/auriga-node`) | `#![forbid(unsafe_code)]` | 后台节点唯一部署制品，装配下列四层内部模块 | 独立无头/一体运行或 Tauri 桌面 sidecar |

### `auriga-node` 内部四层模块分层（横向底座稳定 + 纵向业务增量）

| 内部层次 / 模块 | 所属阶段 | 职责 | 边界纪律 |
| --- | --- | --- | --- |
| `bootstrap/` | 阶段 1 | 唯一组合根与启动诚实恢复编排器 `RecoveryCoordinator`；`bootstrap/plugins.rs` 装配启用的内置插件与外部插件 | 全节点唯一允许导入 `auriga_plugin_codex`/`auriga_plugin_pi` 的模块 |
| `gateway/` | 阶段 1 | 节点唯一对外入口：配对与双凭证/一次性 `ws-ticket` 鉴权、受控 CORS 与 `Origin` 校验、HTTP Control API、WebSocket `cursor` 推送（含 20–50ms 微批合并与 `auth.renew`）、独立大产物 HTTP GET、可选内嵌/挂载 Web/PWA 静态资源 | 唯一允许依赖 Axum/HTTP/WS 的模块；严禁直接引用 `rusqlite` 或包含领域状态机 |
| `kernel/store/` | 阶段 1 | SQLite WAL 单写入者、`WriteTx` Unit-of-Work、5 类最小控制元数据、Worktree 回收台账、`RecoveryContributor` 端口 | 唯一允许引用 `rusqlite` 写入 `node.db` 的模块；严禁囤积聊天正文与逐字 delta |
| `kernel/events/` | 阶段 1 | 节点单调复合游标 `(node_boot_id, node_sequence)` 定序中枢、控制面提交后同步入环、控制/瞬时双分区有界环形缓冲与 `RESET_REQUIRED` 判定 | 瞬时流绝不触碰 SQLite 且不挤出控制面补帧窗口 |
| `kernel/workspace/` | 阶段 1 | opaque `workspace_id` 白名单、调用 `auriga-platform::fs_guard`、Git diff（节点自调强制 `-c core.hooksPath=NUL`）、Git Worktree 生命周期台账（含 `pending_cleanup` 后台重试）与内容寻址大产物文件区 | 拒绝任意绝对路径、裸 `..`、非法 NTFS ADS 与原始 shell 字符串 |
| `kernel/runtime/` | 阶段 1 | 封装 `auriga-harness::PluginHost` 的节点门面、能力缓存与前端活跃观察者引用计数 | 严禁导入具体内置插件 crate |
| `kernel/session/` | 阶段 1 | `ManagedSession` 全生命周期、`Turn`/`Lease`、`SessionControlMode`（支持阶段 3 纠偏锁）、`BusyDispatchPolicy`（支持阶段 2 排队/纠偏）与 `SessionOwnerHook` 反转端口 | 严禁依赖 `domains/`、`gateway/` 或 HTTP 框架 |
| `kernel/approval/` | 阶段 1 | 独立 4-Scope 幂等审批引擎（`ToolCall`/`UserInput`/`Delegation`/`WorkflowGate`）、`intervenable_targets`、纠偏防撞锁、超时默认拒绝与 `ApprovalResolutionHandler` 端口 | 独立于 `session/`，横跨三阶段统一队列 |
| `domains/direct/` | 阶段 1 | 直接对话与原生会话接管业务域 | 阶段 1 唯一纵向业务域，单向依赖 `kernel/` |
| `domains/collaboration/` | 阶段 2（一期不建） | `GroupRoom`、`MemberBinding`、单调 `room_sequence` 有序消息总线、`Delegation`、Worktree 并行隔离与 `max_hops`/`Abort Room` 护栏 | 复用 `kernel/`，严禁提前创建空壳 |
| `domains/workflow/` | 阶段 3（一期不建） | `WorkflowTemplate`、不可变 `TaskPlan`、`WorkflowRun`、纯函数 DAG 调度、`fan-out`/`join`、有界 `loop`、`ApprovalGate` 与 checkpoint 回滚 | 详见 [阶段 3：节点内流程编排设计](auriga-workflow-orchestration.md)；严禁提前创建空壳 |

## 依赖方向与禁止规则

```text
packages/auriga-ui    -> packages/auriga-client
apps/web              -> packages/auriga-ui + packages/auriga-client (零 Tauri 依赖)
apps/desktop          -> packages/auriga-ui + packages/auriga-client + auriga-protocol + auriga-platform

auriga-node           -> auriga-protocol + auriga-plugin-spi + auriga-platform + auriga-harness + (仅 bootstrap/plugins.rs 可选内置插件)
auriga-plugin-codex   -> auriga-plugin-spi + auriga-platform
auriga-plugin-pi      -> auriga-plugin-spi + auriga-platform
auriga-harness        -> auriga-plugin-spi + auriga-platform
auriga-protocol       -> auriga-plugin-spi
auriga-plugin-spi     -> (无内部依赖，零 tokio)
auriga-platform       -> (无内部依赖)
```

禁止出现以下依赖：
- 前端 -> 节点 SQLite、后端插件私有宿主（`crates/plugins/`）或 Harness 原生进程；前端源码严禁对特定内置 `DriverId` 编写条件硬编码分支
- `auriga-node` 非 `gateway/` 模块 -> Axum / HTTP 类型；非 `kernel/store/` 模块 -> `rusqlite`
- `auriga-node::kernel` -> `domains` / `gateway` / `bootstrap`；非 `bootstrap/plugins.rs` -> 具体内置插件 crate
- `auriga-harness` -> `auriga-protocol`、任何具体插件 crate 或节点数据库
- `auriga-plugin-codex` / `auriga-plugin-pi` -> `auriga-harness`、`auriga-protocol`、彼此或节点数据库
- `auriga-plugin-spi` / `auriga-protocol` -> `tokio`、HTTP 框架或数据库
- `auriga-platform` -> 任何业务领域模型、`auriga-plugin-spi` 或 `auriga-protocol`
- Node A -> Node B 控制连接
- 未来外部插件 -> 节点数据库或 `gateway`

## 通信协议与“一次扫码、记住连接”双凭证认证

### 1. HTTPS JSON 命令 + WebSocket (`cursor`) 事件流（各取所长）
- **上行控制命令**：HTTPS POST JSON，携带 `Idempotency-Key`、`node_id` 与 `Authorization: Bearer <access_token>`，标准 HTTP 状态码表达成功、认证失败（`401/403`）、冲突/已决（`409`）与参数校验错误（`422`）。
- **下行实时推送**：WebSocket（`GET /api/v1/events/ws?ticket=<wsTicket>&cursor=...`）：
  - 建连前通过受认证的 `POST /api/v1/auth/ws-ticket` 兑换单次有效（30–60 秒）票据 `wsTicket`，桌面端、跨站 Web 端与同源 PWA 走完全一致的建连鉴权，绝不在 URL 暴露长期 token；服务端严格校验 `Origin` 白名单防跨站劫持（CSWSH）。
  - 服务端对高频 token delta 与工具日志做 20–50ms 微批合并后推送，并维持应用层 ping/pong 心跳探活；短期 `access_token` 到期前客户端静默刷新后发送 WS `auth.renew` 帧**原地无断流续期**（到期未续期服务端强制断开）。
  - 天然绕开 PWA Service Worker 空闲回收误杀长连接，且不挤占局域网 HTTP/1.1 同源 6 连接池去阻塞紧急审批 POST；同时 `apps/web` 的 SW `fetch` 入口硬性规定第一行直接 `return` 放行 `/api/` 与非 GET 请求。
- **大产物分离**：完整日志原文、大 diff、图片与附件走独立 HTTP GET 端点（原生二进制 + 分页/`Range` 缓存），不塞入 WebSocket 事件流。
- **受控 CORS 与反代识别**：节点默认启用受控 CORS 白名单（自动放行 Tauri 桌面 Origin `http://tauri.localhost` / `tauri://localhost` 及已配置的多节点/静态前端源）；仅信任来自本机回环 `127.0.0.1` 的 `X-Forwarded-Proto: https`（适配 Tailscale Serve 反代）。
- **未来扩展**：若后续新增远程交互式 PTY 终端，直接复用同一 WebSocket 认证与推送底座。

### 2. 一次扫码配对，长期记住连接（含局域网降级与多标签页防自杀）
1. Windows 节点生成短有效期（如 3 分钟）、单次消费的配对码/二维码。
2. 桌面端或手机浏览器扫码兑换设备身份（记录于 `node.db` 的 `paired_devices` 表），签发：
   - **短期 `access_token`**（如 15–60 分钟）：用于 HTTP 命令、换取 `ws-ticket` 与 WS `auth.renew`；
   - **长期滚动 `refresh_token`**（如 30–90 天滑动有效，数据库仅存安全哈希）：
     - **同源 Tailscale HTTPS Web/PWA**：通过持久化 `HttpOnly + Secure + SameSite=Strict` Cookie 保存；
     - **Tauri 桌面端**：存入 OS 密钥环（经 `auriga-platform::secrets`），经 POST JSON Body 递交刷新；
     - **跨站多节点 / 独立静态托管 / 局域网明文 HTTP 降级模式**：在受控 CORS 下经 POST JSON Body 递交刷新，绕开 `SameSite=Strict` 与局域网 `SecureOnly` 丢弃问题（局域网明文 HTTP 不装 PWA，以普通网页运行并显式提示安全降级）。
3. **多标签页并发防自杀（兼容非安全上下文降级）**：前端先做特征检测——在安全上下文（Tailscale HTTPS / `localhost`）使用 `navigator.locks` 对同节点刷新加互斥锁并经 `BroadcastChannel` 广播新 `access_token`；在局域网明文 HTTP 非安全上下文（浏览器不提供 `navigator.locks`）中严禁裸调，改由 `BroadcastChannel` 协调刷新中状态并由服务端 `previous_refresh_hash` + **10–15 秒并发宽限期**兜底（宽限期内并发重交上一代 token 幂等返回同一新凭证，**超窗或更早代次重放才触发盗用吊销熔断**）。
4. 节点侧支持查看全部已配对设备并**一键吊销**（立即作废凭证并踢断活跃 WebSocket）。

## 三层数据所有权（零会话正文复制）

| 数据层级 | 权威位置 | 存储与同步策略 |
| --- | --- | --- |
| **第 1 层：会话正文、Prompt、上下文压缩、Tool 原始上下文与原生缓存** | **所属节点上的 Harness 原生存储**（Codex 本地 thread 存储；Pi 本地 `.jsonl` 文件） | **严禁复制到 `node.db`**；浏览历史或长离线时由节点按需向 Harness 原生接口回源投影，保障**原终端 CLI 与 Auriga 桌面/手机无感切换**（含接管授权工作区内已有原生会话） |
| **第 2 层：实时流式 delta 与命令输出块** | **运行期瞬时流** | **不落盘 `node.db`**，仅在节点内存维护有界环形缓冲推送 WebSocket 事件流；采用复合游标 `(node_boot_id, node_sequence)`，短断线且 `boot_id` 相同未超窗时按序号补帧，`boot_id` 变化（节点重启）或超窗时下发 `RESET_REQUIRED` 触发控制快照 + 第 1 层原生历史回源；Pi 对活跃查看的 `.jsonl` 辅以按需轻量文件监听与 `stat` 兜底 |
| **第 3 层：Auriga 最小必要控制元数据** | **节点 `node.db`（SQLite WAL 单写入者）** | 只持久化 5 类最小必要控制数据：1) 节点配置、授权工作区白名单与配对/吊销设备表；2) `ManagedSession` 索引与运行态；3) `Turn` 控制状态（`idempotency_key`、`lease_epoch`、终态与用量摘要）；4) `ApprovalRequest` 与审批审计记录；5) 阶段 2 群聊路由元数据与阶段 3 流程模板/计划/运行/检查点索引。大日志/diff 原文放本地文件区，DB 仅存引用 |

## 前端结构：1 套共享业务源码 + 2 份裁剪产物

```text
packages/
  auriga-client/      # 纯 TS：多节点 HTTP Control API + WS cursor + 双凭证互斥续期 + 按节点隔离缓存
  auriga-ui/          # 共享 React 工作台（95%+ 业务 UI 只写一遍，通过极薄 Host 接口隔离端差异）
                      #   阶段 1 只建 nodes / sessions / approvals / workspace，不预建阶段 2/3 空壳

apps/
  web/                # 极薄 Web/PWA 入口 -> 产出纯净 Web/PWA dist（带 manifest + SW，零 Tauri 依赖）
  desktop/            # 极薄 Tauri 2 桌面壳 -> 产出桌面产物（无 SW，接入 sidecar/OS 密钥环/托盘）
                      #   桌面专属逻辑隔离在 #[cfg(desktop)]，保持未来 Tauri Mobile 兼容
```

### 仓库总目录骨架

```text
Auriga/
├── Cargo.toml                        # Rust workspace（7 个后端 crate + desktop Tauri 壳）
├── package.json                      # 严格 4 个纯净前端 npm workspaces + 统一门禁 (npm run verify)
├── crates/
│   ├── auriga-platform/
│   ├── auriga-plugin-spi/
│   ├── auriga-protocol/
│   ├── auriga-harness/
│   ├── plugins/
│   │   ├── auriga-plugin-codex/
│   │   └── auriga-plugin-pi/         # 内聚私有 host/auriga-pi-host.mjs
│   └── auriga-node/
├── packages/
│   ├── auriga-client/                # src/{protocol,auth/refresh-lock.ts,transport,nodes}/
│   └── auriga-ui/                    # src/{host,query,shell,harness-renderer,features/{nodes,sessions,approvals,workspace}}/
├── apps/
│   ├── web/
│   └── desktop/
└── docs/
```

## 三种部署形态

| 部署形态 | 组成与启动方式 | 适用场景 |
| --- | --- | --- |
| **前后端一体部署（默认）** | `auriga-node.exe` 内嵌或通过 `--web-dir` 挂载 `apps/web` 构建产物，单进程同源提供 HTTP Control API + WebSocket + Web/PWA（仍默认开启受控 CORS 白名单以支持多节点切换与桌面壳直连） | 个人电脑或远程 Windows 节点开箱即用；手机经 Tailscale HTTPS 享满血 PWA，局域网明文 HTTP 自动降级为普通网页 |
| **后端纯无头自部署** | `auriga-node.exe --no-web` 关闭内置静态页，仅提供 HTTP Control API 与 WebSocket 事件流 | 后台纯执行节点，由桌面端或其它统一前端远程接入 |
| **桌面端 / 独立静态托管** | `apps/desktop`（Tauri 2 桌面产物，可选内置本机 `auriga-node` sidecar）；或将 `apps/web` 产物独立部署至内网静态服务器并配置节点允许源 | 桌面主力多节点工作台或集中静态托管 |

## 相关专题文档

- [Harness 运行时、平台边界与三环开放插件模型](auriga-harness-runtime.md)
- [阶段 3：节点内流程编排设计](auriga-workflow-orchestration.md)
