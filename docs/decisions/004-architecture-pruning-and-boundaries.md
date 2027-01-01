# 004 架构裁剪与模块边界决策

状态为 Partially Superseded（其中第 1 节“后端 4-crate 划分”与节点内扁平模块边界已由 [005 统一插件 SPI、对等内置插件与节点四层底架决策](005-plugin-spi-and-node-kernel.md) 演进替代为 **7 后端 Rust crate + 1 桌面壳 + `auriga-node` 四层底架**；本文确立的其余核心裁剪红线——三环开放能力模型、共享低内存双驱动、尊重原生无门禁、零正文复制三层数据所有权、HTTPS 命令 + WebSocket 事件流双凭证与局域网降级、以及 1 源码 2 产物 3 部署形态——继续生效）。

## 背景

在需求收敛完成后（见 [000 产品总纲与三阶段边界](../requirements/000-auriga-product-roadmap.md)），对照本机一线实测探针（[harness-probe-2027-01-01.md](../verification/harness-probe-2027-01-01.md)）重新审查既有架构草稿，发现原草稿存在明显过度拆分与现实失配：
- 尚未写业务代码即预设 7 个后端 crate 与 2 个独立签名插件子进程；
- 默认 mTLS WebSocket 与手机浏览器/PWA 平台限制冲突；
- 封闭式能力枚举会阉割各家 Harness 的原生特色，且未预留用户自定义插件演进通道；
- 未显式划清“会话正文留在 Harness vs 平台仅存最小控制数据”的存储红线；
- 桌面端与 Web/PWA 构建产物差异（Service Worker、Tauri SDK、CSP）与多形态部署需求未清晰收口。

本决策记录裁剪后的最小充分架构、边界纪律与未来重新拆分的显式触发条件。

## 决策内容

### 1. 后端收敛为 4 个职责正交的 Rust crate

从原 6 crate + 1 node 入口 + 2 签名插件子进程收敛为 **4 个 Rust crate**：

| Crate | 定位 | 保留/裁剪理由 |
| --- | --- | --- |
| `auriga-protocol` | 前后端唯一共享 DTO 契约（自动导出 TS 类型校验） | 零内部依赖；保障 Rust 节点与 TS 客户端单一事实源 |
| `auriga-platform` | **唯一允许 `unsafe` / OS FFI 的极薄平台原语层** | 阶段 1 第一天即有 3 个真实消费者（`auriga-harness`、`auriga-node`、`apps/desktop`）；集中封装受管进程树（本期 Windows Job Object）、路径守卫（入口拒 `..`/ADS + 节点自身文件 I/O 用 `cap-std` 目录句柄防 Junction/TOCTOU + 跨进程路径用 `soft-canonicalize` 与 `dunce::simplified()`，禁手搓 `strip_prefix`）、单实例文件锁、目录解析与 OS 密钥存储。本期仅实现 `#[cfg(windows)]`，不写空的 Linux/macOS 桩代码，未来按 `#[cfg(unix)]` 无痛扩展 |
| `auriga-harness` | 纯安全 Rust 的 Harness 运行时库 | 零 SQLite/HTTP/UI 依赖，可独立契约测试；只依赖 `auriga-platform` 进程树原语 |
| `auriga-node` | 无头/一体部署节点二进制 | 内部按清晰模块分层（`gateway/`、`session/`、`store/`、`workspace/`，阶段 2 增 `collaboration/`、阶段 3 增 `workflow/`） |

**为什么不提前拆 `auriga-gateway`、`auriga-orchestrator`、`auriga-scheduler` 为独立 crate**：
- `gateway` 是节点唯一对外入口的**逻辑边界**，完整保留为 `auriga-node::gateway` 模块（且业务模块严禁引入 HTTP/Axum 类型）；由于它没有第二个消费者且同进程运行，硬拆独立 crate 只会制造冗余转发 trait。
- 阶段 1 没有流程编排与 DAG 调度，不提前建 `auriga-orchestrator` 与 `auriga-scheduler` 空壳。
- **未来拆包触发条件**：仅当出现独立部署进程（如公网无状态 Relay 网关）、第二个真实跨仓库消费者（如独立复用纯 DAG 调度算法）或独立发布周期时，再将对应模块提取为独立 crate。

### 2. Harness 集成：共享低内存双驱动 + 三环可插拔插件模型 + 尊重原生

- **共享单进程对称架构（避免每会话一进程内存爆炸）**：`auriga-harness` 通过统一的 `DriverRegistry` 与 `HarnessDriver` trait 管理驱动：
  - **本期内置 `builtin.codex`**：AF_UNIX WebSocket 直连本机唯一官方共享 `codex app-server daemon`（实测空闲 ~18.7 MB、2 客户端 3 轮 ~92.5 MB 私有内存），实现与官方桌面及终端 `codex` / `codex resume` 的实时双端无感同步；不把共享 daemon 塞入 Auriga `KILL_ON_JOB_CLOSE` Job Object，单会话中止走原生 `turn/interrupt` 绝不连坐其他会话。
  - **本期内置 `builtin.pi`**：`auriga-node` 托管唯一 1 个共享 `auriga-pi-host`（基于 Pi 官方 SDK，实测 5 并发会话仅比 1 会话多 ~1.4 MB 私有内存），复用 CLI 同源 `createAgentSessionServices` 保护 Prompt 缓存一致性；`list_native_sessions` 按规范化 `cwd` 过滤 `SessionManager.list` 结果防目录编码碰撞；`read_native_history` 纯只读解析 `.jsonl`（不调用会原地迁移 v2 的 `SessionManager.open`，且不依赖已删除 Worktree 目录）；顺次单活跃写入者切换 + 写前 0ms 磁盘重载 + 写后尾行父链分支检测告警；单会话中止走 `session.abort()` + 命令级子进程清理，外层 Job Object 仅负责节点退出兜底回收。
  - **后续外部插件桥接**：保留 `ExternalPluginDriver`（`plugin.<namespace>.<name>`）扩展位，未来通过 manifest 发现 + 显式信任/签名校验 + 受限环境变量白名单 + stdio JSON-RPC 接入用户自定义驱动插件，严禁插件访问节点数据库或 `gateway`。
- **尊重 Harness 原生行为**：不对原生无门禁的 Pi 强行伪造工具拦截保安；如实声明 `isolation_level = Unisolated` / `approval_mediation = Unsupported`，仅守住宿主本分（透传用户自装扩展弹窗并接管超时/中断防 `editor` 死锁；不信任工作区显式指定全局默认 `sessionDir` 覆写项目配置防路径逃逸并设 `noExtensions: true`）。
- **开放驱动身份 + 三环通用插件契约 + 结构化意图原生翻译**：
  - 协议、存储与前端使用开放的 `DriverId(String)`，禁止在控制面写死封闭品牌枚举；
  - 高频交互（Skill 胶囊、文件引用、模型/思考档位、审批卡片）在 Auriga 层以结构化意图统一，由各驱动/插件向下按各自方言原生翻译（如 Codex `$skill`、Pi `/skill:name`）；
  - 三环分层：**Core 核心契约**（必填最小对话闭环与真实安全姿态）+ **Standard Slots 标准槽位**（选填统一高频体验）+ **Open Extension 开放扩展面**（4 大槽位：`config_schema` 配字段级 `clearable` 与生效 `scope`、`actions` 区分 `structured` 与 `slash_command`、`features` 开放命名空间、`ExtensionEvent` 保真透传）。

### 3. 传输可序列化与存储零正文复制严格分离

- **传输边界 100% 可序列化**：`auriga-harness` 跨边界的实时事件与按需历史投影全部采用可 JSON 序列化值类型，确保未来外部插件子进程无缝兼容。
- **存储边界严格最小化与复合游标回源**：会话正文、Prompt、上下文与原生缓存归 Harness 权威管理，**绝不复制持久化进 `node.db`**；实时流式 delta 仅存于节点内存有界环形缓冲推送 WebSocket 事件流；游标采用复合 **`(node_boot_id, node_sequence)`**，节点重启 `boot_id` 变化或超窗时返回显式 `RESET_REQUIRED` 触发控制快照 + 原生历史回源；Codex 经共享 daemon 实时广播终端续聊，Pi 对当前被前端打开订阅的 `.jsonl` 辅以按需轻量文件监听与 `stat(mtime, size)` 兜底，实现**原生终端 CLI 与 Auriga 桌面/手机无感切换**（含接管授权工作区内的已有原生会话）。
- **并行工作区边界（Git Worktree）**：阶段 2/3 默认沿用业界标准的 Git Worktree 作为文件级并发防写冲突隔离（诚实明示不替代防恶意横向穿透的 OS 强沙箱）；节点自调 Git 强制加 `-c core.hooksPath=NUL`，在 `node.db` 维护 Worktree 回收台账（活跃锁定、清理前查未提交改动、先停关联进程、遇 Windows 占用标 `pending_cleanup` 后台重试），并明示 `git diff` 验收不含 Windows NTFS ADS。

### 4. 通信协议与“一次扫码、记住连接”双凭证认证（HTTP 命令 + WebSocket 事件流混合架构）

- **通信分工（各取所长）**：放弃默认 mTLS 与“将命令和事件混跑在单一 WS RPC”的旧方案，也放弃浏览器原生 `EventSource` SSE，采用 **HTTPS JSON 控制命令 + WebSocket (`cursor`) 事件流 + 一次性 `ws-ticket`**（参考 T3 Code / codex-host 等同类产品实战经验并经本机 Edge 159 实测验证）：
  - **上行命令与大产物走标准 HTTP**：POST JSON 携带 `Idempotency-Key`、`node_id` 与 `Authorization: Bearer <access_token>`，天然具备标准状态码（`200/401/403/409/422`）与 TanStack Query Mutation 对齐；完整日志、大 diff、附件走独立 HTTP GET 端点。
  - **下行实时推送走 WebSocket**：建连前先通过受认证的 `POST /api/v1/auth/ws-ticket` 兑换单次有效（30–60 秒）票据 `wsTicket`，以 `wss://.../api/v1/events/ws?ticket=<wsTicket>&cursor=...` 建连，桌面端、跨站 Web 端与同源 PWA **100% 统一鉴权逻辑**，不在 URL 暴露长期 token；服务端严格校验 `Origin` 白名单防跨站劫持（CSWSH）。
  - **规避浏览器实测硬坑**：WebSocket 天然不被 PWA Service Worker 拦截（彻底消灭 SW 空闲回收误杀长连接），且升级后不挤占局域网 HTTP/1.1 同源 6 连接池去阻塞紧急审批 POST；同时 `apps/web` 的 SW `fetch` 入口硬性规定第一行直接 `return` 放行 `/api/` 与非 GET 请求。
  - **流控与原地续期**：节点对高频输出做 20–50ms 微批合并，维持应用层 ping/pong 探活；短期 `access_token` 临近到期前，客户端静默刷新后直接经 WS 发送 `auth.renew` 帧**原地无断流续期**（到期未续期服务端强制断开）；未来若增加远程交互式终端，直接复用同一 WS 底座。
- **认证、局域网降级与多标签页防自杀**：
  - 首次通过节点短时一次性配对码/二维码登记至 `node.db` 的 `paired_devices` 表，签发短期 `access_token`（15–60 分钟）+ 长期滚动 `refresh_token`（30–90 天滑动有效，库内仅存哈希）；
  - **受控 CORS 与双递交续期**：节点默认开启受控 CORS 白名单（自动放行 Tauri 桌面 Origin `http://tauri.localhost` / `tauri://localhost` 及已配置的多节点/静态源）；`/api/v1/auth/refresh` 支持双递交——同源 Tailscale HTTPS Web/PWA 走持久化 `HttpOnly + Secure + SameSite=Strict` Cookie（节点仅信任本机 `127.0.0.1` 的 `X-Forwarded-Proto: https`）；Tauri 桌面端（存 OS 密钥环）、跨站多节点、独立静态托管与局域网明文 HTTP 降级端走受控 CORS 的 POST JSON Body 提交 `refresh_token`，彻底绕开 `SchemefulSameSiteStrict` 与局域网 `SecureOnly` 丢弃问题（局域网明文 HTTP 不装 PWA，诚实作普通网页并显式提示风险）；
  - **多标签页并发防自杀与一键吊销**：前端按上下文特征检测——安全上下文（Tailscale HTTPS / `localhost`）使用 `navigator.locks` 对同节点刷新加互斥锁并经 `BroadcastChannel` 广播新 `access_token`；局域网明文 HTTP 非安全上下文不调用 `navigator.locks`，降级以 `BroadcastChannel` 协调刷新状态并由服务端 `previous_refresh_hash` + **10–15 秒并发宽限期**兜底（宽限期内并发重交上一代刷新令牌幂等返回同一新凭证，**超窗或更早代次重放才触发盗用吊销熔断**）；节点侧支持按设备一键吊销并即时踢断活跃 WebSocket。

### 5. 前端：1 套共享业务代码，2 份目标裁剪产物，3 种部署形态

- **共享代码**：`packages/auriga-client`（纯 TS 多节点 SDK）+ `packages/auriga-ui`（共享 React 业务工作台，通过极薄 `Host` 接口注入平台差异；按阶段增量建业务域，不预建阶段 2/3 空壳）。
- **两份干净构建产物**：
  - `apps/web`：纯净 Web/PWA 构建产物（含 `manifest.webmanifest`、PWA Service Worker、Web 持久化认证适配，**零 Tauri 依赖**）；
  - `apps/desktop`：Tauri 2 薄桌面壳构建产物（**无 Service Worker 防缓存污染**，注入 `@tauri-apps/api`、本机 sidecar 启停、OS 密钥环、托盘与桌面 CSP）。
- **首期多端范围与三种部署形态**：
  - 首期正式支持 **Windows Tauri 桌面端 + Web 网页端 + 手机 Web/PWA**；前端与通信层保持对 Tauri 2 Mobile 100% 兼容，Android/iOS 原生打包后置（不在 V0.1 引入 NDK/macOS 构建门槛）。
  - 支持自由切换三种部署形态：**前后端一体部署**（默认，`auriga-node` 内嵌或 `--web-dir` 挂载 `apps/web` 产物）、**后端纯无头自部署**（`auriga-node --no-web`）、以及**桌面端 / 独立静态托管**。

## 风险与回滚方式

- **若单节点 `auriga-node` 内部模块膨胀**：因内部已按 `gateway / session / store / workspace / collaboration / workflow` 严格隔离依赖方向，可低成本按触发条件提取独立 crate。
- **若外部插件需要强 OS 沙箱**：本决策不把“插件进程隔离”与“OS 沙箱”混为一谈，后续引入 `ExternalPluginDriver` 时单独补齐签名/信任策略与平台沙箱准入规范。
- **精简文档治理**：将 `docs/architecture/` 下高度重叠的 7 篇旧草稿合并清理，收敛为 3 篇正交的权威架构文档，消除文档漂移。
