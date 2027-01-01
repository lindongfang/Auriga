# Auriga 总架构与模块边界

状态为 Draft。

决策依据见 [001 技术选型](../decisions/001-auriga-technology-selection.md)、[003 节点自包含运行时决策](../decisions/003-node-owned-orchestration.md) 与 [004 架构裁剪与模块边界决策](../decisions/004-architecture-pruning-and-boundaries.md)。

## 一句话架构

Auriga 由**多节点前端客户端**（1 套共享业务源码 + 2 份目标裁剪产物）与**多个自包含后台节点**（`auriga-node`，后端 4 个 Rust crate）组成。每个节点独立托管本机的 Harness 运行时、受控会话索引、审批队列、工作区与控制面事件；会话正文权威留在 Harness 原生存储中，实现终端 CLI 与 Auriga 桌面/手机的无感切换。

## 总体拓扑

```text
Desktop (Tauri 2 壳 + Desktop 产物)     Web / 手机 PWA (纯净 Web 产物)
              |                                       |
              +-------> packages/auriga-client <------+
                        多节点目录 / 切换 / 双凭证 / cursor
                             /                 \
           LAN / Tailscale (HTTPS JSON + WS cursor)
                           /                     \
               Windows Node A               Windows Node B
               auriga-node.exe              auriga-node.exe
                ├── gateway/ (API+WS+PWA)    ├── gateway/
                ├── session/ (会话+审批)      ├── session/
                ├── store/   (SQLite+Buffer) ├── store/
                ├── workspace/ (Git/Worktree)├── workspace/
                ├── auriga-harness           ├── auriga-harness
                │    ├── codex (共享 daemon) │    ├── codex (共享 daemon)
                │    └── pi    (共享 SDK host)│   └── pi    (共享 SDK host)
                └── auriga-platform          └── auriga-platform
```

- 节点 A 与节点 B 完全独立，无节点间控制连接，不跨节点传递会话、群聊、DAG 或产物。
- 首版后台节点聚焦 Windows，后续通过 `auriga-platform` 条件编译平滑扩展 Linux 与 macOS。
- 首版网络路径仅覆盖局域网与 Tailscale/VPN（推荐 Tailscale Serve HTTPS + HTTP/2）；公网暴露与自建 Relay 明确后置。

## 后端 4 个 Rust Crate 与职责边界

| Crate | `unsafe` 策略 | 职责与边界 | 真实消费者 |
| --- | --- | --- | --- |
| `auriga-protocol` | `#![forbid(unsafe_code)]` | 前后端唯一共享 DTO 契约（`ManagedSession`、`Turn`、`ApprovalRequest`、`NodeEventEnvelope`、三环能力与开放扩展槽位、统一结构化 `TurnInput`、错误分类），自动导出 TS 类型校验 | `auriga-node`、`apps/desktop`、`packages/auriga-client` |
| `auriga-platform` | **唯一允许 OS FFI / `unsafe`** | 极薄 OS 原语隔离层：受管进程树（本期 Windows Job Object）、路径守卫（入口拒 `..`/ADS、`cap-std` 目录句柄防 Junction/TOCTOU、`soft-canonicalize` + `dunce::simplified()`）、单实例文件锁、标准目录、OS 密钥存储。本期仅实现 `#[cfg(windows)]`，不写空的 Linux/macOS 桩代码 | `auriga-harness`、`auriga-node`、`apps/desktop` |
| `auriga-harness` | `#![forbid(unsafe_code)]` | 开放 `DriverId` 注册表、三环可序列化传输契约（Core + Standard Slots + Open Extension）与结构化意图原生翻译；内置 `builtin.codex`（直连官方共享 `app-server daemon`）与 `builtin.pi`（托管单进程共享 `auriga-pi-host` Pi SDK 宿主），预留后续 `ExternalPluginDriver` 桥接。零 SQLite、零 HTTP、零 UI 依赖 | `auriga-node` |
| `auriga-node` | `#![forbid(unsafe_code)]` | 后台节点唯一部署制品，装配下列内部模块 | 独立无头/一体运行或 Tauri 桌面 sidecar |

### `auriga-node` 内部模块分层（按三阶段增量生长）

| 内部模块 | 所属阶段 | 职责 | 边界纪律 |
| --- | --- | --- | --- |
| `gateway/` | 阶段 1 | 节点唯一对外入口：配对与双凭证/一次性 `ws-ticket` 鉴权、受控 CORS 与 `Origin` 校验、HTTP Control API、WebSocket `cursor` 推送（含 20–50ms 微批合并与 `auth.renew`）、独立大产物 HTTP GET、可选内嵌/挂载 Web/PWA 静态资源 | 唯一允许依赖 Axum/HTTP/WS 的模块；不含领域状态机 |
| `session/` | 阶段 1 | `ManagedSession` 全生命周期（直聊 / 群聊成员 / 流程步骤底座）、`Turn` 调度、统一幂等 `ApprovalQueue`、原生历史回源编排 | 严禁依赖 HTTP/Axum；只通过 `DriverRegistry` 与 `HarnessHandle` 交互 |
| `store/` | 阶段 1 | SQLite WAL 单写入者 actor/channel、5 类最小控制元数据、Worktree 回收台账、控制面事件 journal（复合游标 `(node_boot_id, node_sequence)`）、内存有界实时流环形缓冲、节点崩溃重启诚实恢复 | 唯一写入 `node.db` 的模块；严禁囤积聊天正文与逐字 delta |
| `workspace/` | 阶段 1 | opaque `workspace_id` 白名单、调用 `auriga-platform::fs_guard`（`cap-std`/`soft-canonicalize`/`dunce`）、Git diff（节点自调强制 `-c core.hooksPath=NUL`）与 Git Worktree 生命周期管理（活跃上锁、清理前查未提交改动、Windows `pending_cleanup` 后台重试） | 拒绝客户端任意绝对路径、裸 `..`、非法 NTFS ADS 与原始 shell 字符串；明示 Worktree 仅作防并发写冲突而非 OS 强沙箱 |
| `collaboration/` | 阶段 2 | `GroupRoom`、`MemberBinding`、单调 `room_sequence` 有序消息总线、`Delegation`、Worktree 并行隔离与 `max_hops`/`Abort Room` 护栏 | 复用 `session/`、`store/` 与 `workspace/` |
| `workflow/` | 阶段 3 | `WorkflowTemplate`、不可变 `TaskPlan`、`WorkflowRun`、DAG 调度、`fan-out`/`join`、有界 `loop`、`ApprovalGate` 与 checkpoint 回滚 | 详见 [阶段 3：节点内流程编排设计](auriga-workflow-orchestration.md)；未来出现外部复用需求再抽独立 `auriga-scheduler` crate |

## 依赖方向与禁止规则

```text
packages/auriga-ui    -> packages/auriga-client
apps/web              -> packages/auriga-ui + packages/auriga-client (零 Tauri 依赖)
apps/desktop          -> packages/auriga-ui + packages/auriga-client + auriga-protocol + auriga-platform

auriga-node           -> auriga-protocol + auriga-platform + auriga-harness
auriga-harness        -> auriga-platform
auriga-protocol       -> (无内部依赖)
auriga-platform       -> (无内部依赖)
```

禁止出现以下依赖：
- 前端 -> 节点 SQLite 或 Harness 原生进程
- `auriga-node::{session, store, workspace, collaboration, workflow}` -> Axum / HTTP 类型
- `auriga-harness` -> `auriga-protocol` 或节点数据库
- `auriga-platform` -> 任何业务领域模型或 `auriga-protocol`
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
├── Cargo.toml                        # Rust workspace（4 个后端 crate + desktop Tauri 壳）
├── package.json                      # npm workspaces + 统一门禁 (npm run verify)
├── crates/
│   ├── auriga-protocol/
│   ├── auriga-platform/
│   ├── auriga-harness/
│   └── auriga-node/
├── packages/
│   ├── auriga-client/
│   └── auriga-ui/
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
