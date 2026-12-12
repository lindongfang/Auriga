# Proposal

## Why

M4-1 与 M4-2 已交付三平台 P-256 密钥保管、1A 设备 JWS 验签、签名信任账本及免配证书 Direct TLS 1.3 单端口远程网关，但桌面工作台目前仅能经本机 `AttachedOwnerPipe` 连接单一本机宿主，尚未落地桌面多节点远程客户端消费能力、`ADR-0010` 定义的纯远程客户端模式、以及配套的远程配对与宿主远程运维图形界面。现按演进路线图推进 Milestone 4 最终切片 `m4-desktop-multinode-and-remote-mode`，在 Windows / macOS / Linux 三平台上正式收官远程接入与桌面多节点闭环。

## Success Criteria

- **SC1（首次启动模式引导、纯远程零本机痕迹与按需启用本机）**：
  - 全新首次启动（`<data_dir>` 下既无客户端配置文件也无既有 `control.db`）时进入待选模式，向用户提供「本机 + 远程宿主」与「纯远程客户端」二选一引导；若已存在 `control.db` 则自动默认进入本机宿主模式（同时支持启动参数 `--mode local-host | remote-only` 显式覆写且不破坏既有 `--smoke-exit-after-ready` 回归）。
  - 纯远程客户端模式下 **MUST** 绝不抢占 `host.lock`、绝不创建 `control.db` / `transcript.db` / `blobs/`、绝不暴露本机 Owner 通道、绝不自动拉起 `auri daemon`；仅维护独立客户端配置、设备私钥与桌面日志，并支持用户在界面一键启用并无缝附着切换至本机宿主模式。
- **SC2（独立设备身份、2A 配对客户端与多节点 SPKI 固定接入及自连防环）**：
  - 桌面端独立使用 `KeyPurpose::DesktopDevice` 保管自身 P-256 私钥并持久化仅含非敏感节点元数据的客户端配置；支持解析 `auriga-pair:v1:` 配对码、向远端提交 `POST /api/access/v1/pair` 并轮询待审状态；
  - 经 Direct TLS 1.3 Only + SPKI 公钥固定 + 1A ES256 JWS 单次 `Hello` 同时直连至少两个已配对无头远程节点并与本机宿主并存隔离，依据 `Welcome.nodeId` 校验身份并拦截与本机宿主相同 `nodeId` 的自连回环；
  - 远程连接失败严格区分“网络不可达”、“TLS/SPKI 指纹不匹配”与“未授权/设备已撤销/重配对失效”，并在远程设备被撤销后实时断连清理。
- **SC3（多节点 `auriga-blob` 安全下行代理与上行旁路按节点分流）**：
  - `auriga-blob` 支持按目标 `nodeId` 读取远端 `GET /api/access/v1/blobs/<id>`（同时完全兼容既有本机 `/<id>` 请求），保持主窗口 `Origin` 强校验、禁止缓存/嗅探安全响应头与主动载荷（SVG/HTML）降级 `text/plain`，且在远端节点断开或被撤销后立即拒绝拉取而不缓存明文落盘；
  - 上行临时附件按目标 `nodeId` 分流至本机旁路或远端设备 JWS 鉴权 `POST /api/access/v1/blobs` 并遵守 `16 MiB` 单附件上限。
- **SC4（休眠唤醒与高频切 VPN 死连接快速探测与自动重连 — 方案 A+）**：
  - 在 `auriga-platform` 落地三平台零新增外部依赖的纯同步网络路由/接口变动监听器（Windows `NotifyRouteChange2` / `NotifyIpInterfaceChange`、Linux `AF_NETLINK`、macOS `PF_ROUTE`），带 `300 ms` 防抖合并与最佳努力初始化降级（异常时记脱敏告警而不阻塞启动）；
  - 叠加 Rust 墙钟跳变检测、前端 `window.online`/切回前台事件与 15 秒常规心跳，全部信号统一触发对活跃远程连接的 2 秒短超时 `Ping` 探测；识别半开死连接后立即执行有界退避重连并按 `(generation, lastEventSeq)` 无缺口补齐状态与时间线。
- **SC5（多节点纯协议内核与完整远程/运维图形界面 — 一步到位）**：
  - `@auriga/contract-client` 新增零 DOM / 零 Tauri 的多节点连接调度器与 `(nodeId, sessionId)` 严格隔离存储；
  - `@auriga/desktop-workbench` 提供首次启动引导弹窗、纯远程空态/切回本机入口、多节点会话树侧栏、添加与配对远程节点向导、按 `Welcome.grantedScope` 隐藏远程节点管理入口；并在 `HostOpsPanel` 提供本机远程网关开关确认（回显监听地址/TLS 模式/SPKI 指纹）、短期配对码生成复制、2A 待审请求核对指纹审批/拒绝与已配对设备列表撤销操作（`RemoteNotifier` 推送中继配对 UI 依路线图留至 Milestone 5）。
- **SC6（最小权限白名单、前端安全红线与零新增外部密码学依赖）**：
  - 全部新增 Tauri 命令强制校验主窗口标签并同步登记至 `build.rs` 与 `capabilities/main.json`；全前端保持零 `innerHTML`、零原生 `<select>`、`@auriga/contract-client` 零 DOM/Tauri、`styles -> components -> workbench` 单向分层与 Blink + WebKit 双内核防溢出零退化；
  - `auriga-remote-gateway` 传递闭包保持仅依赖 `auriga-contract`；无头 `auri` 保持零 GUI 依赖；仅由 `auriga-platform` 直接依赖 `windows-sys`/`libc`；复用 M4-2 已锁入工作区的 TLS/WS/HTTP 客户端依赖，全仓六大目标保持零 `option-ext`/零 `MPL-2.0` 运行时依赖与 `cargo deny check --locked` 全绿。
- **SC7（真实端到端与脱敏验收）**：
  - 全链路扫描桌面日志、客户端配置文件及桌面错误消息确保绝不泄漏设备私钥、`auriga-pair:v1:`、`pairingToken`、`pollToken` 与 ES256 JWS 断言原文。

## What Changes

- **平台原语扩展（`auriga-platform`）**：新增同步跨平台网络路由/接口变动监听器及可唤醒安全关闭句柄，零新增外部 crate 与异步依赖；补充 `windows-sys` `Win32_NetworkManagement_IpHelper`（及关联类型所需的 `Ndis` / `WinSock`）特征。
- **桌面壳多节点远程接入与纯远程分支（`auriga-host` `desktop-shell`）**：
  - 新增桌面端独立配置持久化（`<data_dir>/desktop_client.json`）与 `DesktopDevice` 密钥管理；
  - 重构 `auri-desktop` 冷启动流程支持 `pending_mode_choice` / `remote_only` / `local_host` 与运行中启用本机守护，确保纯远程模式零本机库/锁/进程副作用；
  - 落地 `RemoteNodePool`（Direct TLS 1.3 SPKI 固定 WSS 客户端池、2A 配对客户端、1A ES256 JWS 签发、本机自连防环、方案 A+ 多源探活重连与大载荷读写代理）及扩展多节点 `auriga-blob` / 上行旁路协议，严格更新桌面最小命令白名单。
- **纯协议客户端内核（`@auriga/contract-client`）**：新增传输无关的多节点连接管理内核 `MultiNodeSessionManager`（复用 `FrameSessionTransport`、`createStreamWithRecovery` 与连接断线分类语义）。
- **桌面工作台界面（`@auriga/desktop-workbench`）**：更新 `workbench-store`、`DesktopWorkbenchApp`、`HostOpsPanel` 及新增模式引导、多节点侧栏节点分组与远程配对/运维面板；保留已有本机行为与 Playwright 双内核回归全绿。
- **无线上协议破坏变更**：直接复用 M4-1/M4-2 在 `auriga-contract` 与 `@auriga/contract-client/generated/contract.ts` 已落地并冻结的全部帧、远程管理指令与 2A 配对契约，**不新增或修改任何线上协议字段**。

## Capabilities

### New Capabilities

无

### Modified Capabilities

- `host-platform`: 新增 Windows / macOS / Linux 三平台网络接口与路由变动只读监听器及优雅停机与降级行为。
- `desktop-shell`: 扩展桌面首次启动模式引导、纯远程零本机状态分支与切换本机、桌面设备身份与多节点 Direct TLS 1.3 接入/2A 配对客户端/自连回环拦截、多节点 `auriga-blob` 代理与按节点分流上行旁路、方案 A+ 探活重连及桌面命令白名单。
- `desktop-workbench`: 扩展多节点纯协议状态机、首次启动二选一与纯远程界面、多节点分组会话侧栏、远程配对向导、权限裁剪下的多节点协同，以及本机远程网关开关/配对码/2A 审批/设备撤销运维界面。

## Impact

- **受影响仓库路径（实施阶段）**：
  - `Cargo.toml`（仅为 `windows-sys` 补充 `IpHelper`/`Ndis`/`WinSock` feature）、`crates/platform/`（`NetworkChangeWatcher`）、`crates/host/`（`Cargo.toml` `desktop-shell` 可选依赖映射、`build.rs`、`capabilities/main.json`、`src/desktop/`、`src/bin/auri_desktop.rs`、`tests/`）；
  - `clients/packages/contract-client/`、`clients/apps/desktop-workbench/`、`clients/tests/`；
  - `docs/architecture/decisions.md`（新增 `ADR-0022`）、`docs/architecture/frontend.md`、`docs/architecture/platform.md`、`docs/dependencies.md`、`docs/roadmap.md`、`README.md`。
- **物理隔离与不变量守护**：`auriga-contract` 与 `auriga-remote-gateway`（除已有边界外）无任何变更；无头 `auri` 二进制与默认特性构建零新增 GUI 或桌面远程客户端传递依赖；`docs/architecture/` 与 `openspec/specs/` 严格保持单一权威。

## Exploration

- **用户明确确认的三项关键决策**：
  1. **首次启动默认模式（`ADR-0010`）**：全新首次启动（无客户端偏好文件且无既有 `control.db`）弹窗二选一（本机 + 远程 vs 纯远程）；存在既有 `control.db` 时自动进入本机宿主模式；支持 `--mode local-host | remote-only` 覆写与运行中随时启用本机宿主。
  2. **死连接探测深度（`ADR-0011` 第 8 条）**：采纳 **方案 A+**——Rust 墙钟跳变检测（>5s）+ `auriga-platform` 零新增外部依赖的三平台路由变动监听（Win `NotifyRouteChange2` / `NotifyIpInterfaceChange`、Linux `AF_NETLINK`、macOS `PF_ROUTE`，300ms 防抖与初始化失败静默降级）+ 前端 `online`/回前台触发 + 15s 常规心跳，统一发 2s 短超时 `Ping` 探测半开死连接并触发快连恢复。
  3. **远程运维 UI 范围**：一步到位同时交付桌面多节点/纯远程消费侧与本机宿主远程网关开关、配对码签发、2A 待审审批及设备撤销界面；`RemoteNotifier` 推送中继配对 UI 依 `docs/roadmap.md` 留至 Milestone 5。
- **领域术语复核**：核对 [docs/glossary.md](../../../../docs/architecture/glossary.md) 与 [docs/architecture/decisions.md](../../../../docs/architecture/decisions.md)（`ADR-0006`、`ADR-0009`、`ADR-0010`、`ADR-0011`、`ADR-0020`、`ADR-0021`），沿用既有术语（`LocalOwner`、`RemoteClient`、`SPKI`、`2A 配对`、纯远程客户端模式），仅需在实施结尾按惯例新增记录桌面多节点拓扑与方案 A+ 探测决策的 `ADR-0022`。
