# 001 Auriga 技术选型

状态为 Draft。

本文已结合 [000 产品总纲与三阶段边界](../requirements/000-auriga-product-roadmap.md)、一线实测探针 [harness-probe-2027-01-01.md](../verification/harness-probe-2027-01-01.md)、[004 架构裁剪与模块边界决策](004-architecture-pruning-and-boundaries.md) 与 [005 统一插件 SPI、对等内置插件与节点四层底架决策](005-plugin-spi-and-node-kernel.md) 完成收敛修订。

## 目标

为 Auriga 选定轻量、可演进且匹配三阶段需求（阶段 1 直接对话与远程多步骤审批、阶段 2 多 Harness 委派与有序群聊、阶段 3 任务编排）的技术底座。前端可接入多个独立的后台节点，首版后台节点聚焦 Windows，后续经 `auriga-platform` 平滑扩展至 Linux 与 macOS。

## 选型结论

| 范围 | 选型 | 说明 |
| --- | --- | --- |
| 节点运行时 | Rust stable、Tokio、Axum、`windows-sys`、`cap-std`、`soft-canonicalize`、`dunce` | 单静态 `auriga-node.exe`；经 `auriga-platform` 封装 Win32 Job Object 及防 Junction/TOCTOU/ADS/`\\?\` 路径守卫 |
| 节点数据库 | SQLite WAL（`rusqlite` bundled）+ 单写入者 channel | 只存 5 类最小必要控制元数据、审批审计与控制面事件 journal，**不复制持久化会话正文** |
| 节点文件区 | 本地内容寻址文件区 + 工作区 Git 封装 | 存放完整工具日志、大 diff、检查点与产物原文件；大产物经独立 HTTP GET 流式读取 |
| 控制与事件协议 | **HTTPS JSON 命令 + WebSocket（复合游标 `(node_boot_id, node_sequence)` + 一次性 `ws-ticket`）事件流** | 上行命令走标准 HTTP POST（强幂等、状态码清晰、大产物独立 HTTP GET）；下行实时推送走 WS（天然绕开 PWA SW 休眠断流与 HTTP/1.1 六连接池阻塞，高频输出 20–50ms 微批合并，应用层心跳探活，`boot_id` 变化触发显式 `RESET_REQUIRED` 回源，并支持未来远程终端复用） |
| 认证与记住连接 | **一次扫码配对 + 双凭证（短期 `access_token` + 长期滚动 `refresh_token`）+ 一次性 `ws-ticket`** | 同源 Tailscale HTTPS Web/PWA 走持久化 `HttpOnly/Secure/SameSite=Strict` Cookie；桌面端（OS 密钥环）、跨站多节点、独立静态托管与局域网 HTTP 降级端走受控 CORS 的 JSON Body 续期；安全上下文用 `navigator.locks` + `BroadcastChannel` 互斥刷新，局域网明文 HTTP 降级走 `BroadcastChannel` 协调 + 服务端 10–15s 并发宽限期防多标签页自杀；到期前经 WS `auth.renew` 原地无断流续期 |
| 远程网络路径 | 局域网 + Tailscale/VPN（推荐 Tailscale Serve HTTPS + WSS；仅信任本机 `127.0.0.1` 的 `X-Forwarded-Proto`） | 首版不做公网暴露、NAT 穿透或自建公网 Relay；局域网明文 HTTP 诚实降级为非 PWA 普通网页 + Body 续期并显式提示风险 |
| Harness 运行时 | 统一纯契约 `auriga-plugin-spi` + 通用宿主 `auriga-harness`（`PluginHost` + `GuardedPlugin`）+ 对等独立内置插件 `crates/plugins/auriga-plugin-codex`（共享官方 daemon）与 `auriga-plugin-pi`（内聚私有 `host/auriga-pi-host.mjs` Pi SDK 宿主） | 开放 `DriverId` + 三环插件契约（Core + Standard Slots + Open Extension）与结构化意图原生翻译；内置与外部子进程插件 100% SPI 同构，仅在 `auriga-node::bootstrap::plugins` 静态装配 |
| 协议与类型共享 | `auriga-protocol`（Rust Serde 定义 + 自动导出 TS 类型校验） | 前后端单一事实源，防止 DTO 漂移 |
| 前端共享代码 | React、TypeScript、Vite、TanStack Query + 按节点隔离小型事件 store；`npm workspaces` | `packages/auriga-client` + `packages/auriga-ui`（1 套共享业务源码） |
| 前端产物与交付 | **2 份裁剪构建产物**：`apps/web`（纯净 Web/PWA 产物，零 Tauri 依赖）+ `apps/desktop`（Tauri 2 薄桌面壳，无 SW） | 支持前后端一体部署（`auriga-node` 内嵌/挂载 Web 产物）、后端纯无头自部署（`--no-web`）与桌面端打包；首期手机走 Web/PWA，Tauri Mobile 保持代码兼容、打包后置 |
| 观测 | `tracing` + 本地结构化日志（可选 OpenTelemetry 后置） | 诊断日志留在节点，绝不混入 Harness stdio 协议帧 |

## 硬约束

### 1. 节点自包含与单节点隔离
每个 `auriga-node` 独立拥有本节点的会话索引、审批队列、控制面事件、工作区白名单、Git Worktree、群聊（阶段 2）与流程（阶段 3）。节点之间无控制连接；`auriga-client` 按 `node_id` 严格隔离连接、凭证、缓存与 cursor。

### 2. 会话正文权威留在 Harness（零正文复制）
- 完整对话历史、Prompt、上下文压缩、工具原始上下文与原生缓存由目标 Harness 自身管理（Codex 本地 thread 存储、Pi 本地 `.jsonl` 文件）。
- Auriga **不向 `node.db` 复制持久化聊天正文**；实时流式 delta 仅经节点内存有界环形缓冲推送至 WebSocket 事件流；通过复合游标 `(node_boot_id, node_sequence)` 检测节点重启并触发显式 `RESET_REQUIRED` 控制快照 + 原生历史回源，Pi 对前端当前订阅查看的 `.jsonl` 辅以按需轻量文件监听与 `stat(mtime, size)` 兜底，确保**原生终端 CLI 与 Auriga 桌面/手机无感切换**。

### 3. 统一意图、能力不封闭与缓存保护
- 驱动采用开放 `DriverId` 与 **三环通用插件模型**（Core 核心契约 + Standard Slots 标准槽位 + Open Extension 开放扩展面），绝不以最小公分母封闭各家 Harness 特色能力；高频交互（如 Skill 选择、文件引用、模型/审批）在 Auriga 层以结构化意图统一，由驱动向下按各自方言原生翻译（如 Codex `$skill`、Pi `/skill:name`）。
- 平台不追加隐藏系统提示或隐式元数据。配置传参支持 `Unset`（不传保护默认与缓存）与 `Set(value)`，`Clear` 按字段级 `clearable: true | false` 如实声明（不强求 Codex 等粘性协议伪造清空语义）；`auriga-pi-host` 复用与原生 Pi CLI 相同的 `createAgentSessionServices` 装配管线并验证 `systemPrompt + tools` 前缀字节一致。

### 4. 安全与尊重原生审批边界
- **平台控制层审批**（阶段 2 委派/合并确认、阶段 3 `ApprovalGate`）与 **Harness 原生审批/交互透传**共用节点持久化幂等审批队列，超时或异常默认拒绝。
- **尊重 Harness 原生行为，不伪造安全门禁**：Codex 复用原生 Windows Sandbox 与审批回调；Pi 原生无工具审批与沙箱，平台**不向 Pi 强行注入工具拦截保安**，在能力声明与 UI 如实标注 `isolation_level = Unisolated` / `approval_mediation = Unsupported`，仅透传用户自装扩展弹窗（并在宿主侧兜底超时/中断防卡死）与显式指定不信任工作区的安全 `sessionDir`。
- 节点仅接受 opaque `workspace_id`，拒绝客户端传入任意路径、裸 `..`、盘符外非法 `:`（NTFS ADS）或原始 shell 字符串；`auriga-platform::fs_guard` 对节点自身文件 I/O 采用 `cap-std` 目录句柄防 Junction/TOCTOU，跨进程路径采用 `soft-canonicalize` + `dunce::simplified()`（严禁手写 `strip_prefix(r"\\?\")`）；`auriga-platform` 集中隔离全部 `unsafe` / OS FFI，其余 Rust crate 强制 `#![forbid(unsafe_code)]`。
- **并行工作区诚实边界**：阶段 2/3 默认采用 Git Worktree 作为文件树并发防写冲突隔离（非防恶意 Agent 横向穿透的 OS 强沙箱）；节点自身调用 Git 强制加 `-c core.hooksPath=NUL`，在 `node.db` 维护 Worktree 回收台账（活跃上锁、清理前查未提交改动、先停关联进程释句柄、遇 Windows 占用标 `pending_cleanup` 后台重试），并明示 `git diff` 验收不含 NTFS ADS。
- **进程所有权分离**：官方共享 `codex app-server daemon` 独立于 Auriga 生命周期，不纳入 Auriga `KILL_ON_JOB_CLOSE` Job Object（单会话中止走 `turn/interrupt`）；`auriga-pi-host` 与未来独占型外部插件纳入节点 Job Object 兜底退出清理（单会话中止走 `session.abort()` + 命令级子进程清理）。

### 5. 传输、CORS、SW 与帧安全
- Harness stdio 流严格按 LF (`\n`) 切帧，禁止使用误切 `U+2028`/`U+2029` 的通用行读取器；节点持续读取 stdout 防止管道背压阻塞。
- 节点对高频 delta / 工具输出执行 20–50ms 微批合并后经 WebSocket 推送；大日志、大 diff 与二进制附件一律走独立 HTTP GET 端点，不塞入 WS 事件流。
- 节点默认启用受控 CORS 白名单（放行 Tauri 桌面 Origin `http://tauri.localhost` / `tauri://localhost` 及已配置的多节点/静态前端源）并在 WebSocket 握手严格校验 `Origin` 白名单防跨站劫持（CSWSH）；`apps/web` 的 PWA Service Worker `fetch` 入口必须第一行直接 `return` 放行 `/api/` 与非 GET 请求。

## 明确暂缓与非目标

- Linux 与 macOS 后台节点实现（架构已通过 `auriga-platform` 条件编译预留，首版只实现 Windows）
- 默认 mTLS 认证路径与“把全部命令混跑在单一全双工 RPC WebSocket”（控制命令仍走强幂等标准 HTTP POST，WebSocket 专责事件推送、原地续期与未来终端扩展；企业原生桌面端 mTLS 可按需叠加）
- 第三方不可信插件市场（统一契约 `auriga-plugin-spi` 与 `auriga-harness::PluginHost` 已就绪本地受信任外部子进程插件桥接位，首版默认内置 `codex` 与 `pi` 双官方插件）
- Tauri 2 Mobile 原生安装包（Android APK / iOS IPA）构建与签名流水线（前端与通信层保持兼容，首期手机走 Web/PWA）
- 公网暴露、NAT 穿透、自建公网 Relay 服务与多租户云同步
- Wasmtime/WASI 扩展宿主、PostgreSQL、Kafka、NATS、Redis 与中央 `auriga-server`
- 跨节点会话、群聊或 DAG 流程编排

## 本机实测与参考资料

- 本机实测基线：`Windows 10.0.26300`、`rustc 1.101.0` / `cargo 1.101.0` (`x86_64-pc-windows-msvc`)、VS 2022 Build Tools、WebView2 `159.0.4402.78`、`Node 22.20.x`、`npm 10.9.x`、`Git 2.56.0`、`Tailscale 1.104.5`、`codex-cli 0.180.0`、`pi 1.12.0`
- [Harness 实测探针记录](../verification/harness-probe-2027-01-01.md)
- [历史技术选型审查记录](../verification/technology-selection-review-2027-01-01.md)
- [Tauri 2](https://v2.tauri.app/)
- [Tokio](https://tokio.rs/) / [Axum](https://docs.rs/axum/latest/axum/)
- [SQLite WAL](https://sqlite.org/wal.html)
- [MDN WebSocket API](https://developer.mozilla.org/en-US/docs/Web/API/WebSocket) / [MDN Web Locks API](https://developer.mozilla.org/en-US/docs/Web/API/Web_Locks_API)
