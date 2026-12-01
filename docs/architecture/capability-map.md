# 能力地图与 `v2 -> main` 同步演进路线图

本文维护 **Auriga** 在 `main` 分支的跨平台模块归属、从存量 `v2` 分支提纯同步既有已验证能力的映射关系，以及三阶段交付里程碑。产品总体架构以 [Auriga 总体系统架构](overview.md) 为准，桌面前端架构见 [桌面前端与跨平台样式架构](frontend-and-styling.md)；已在新架构闭环验收的能力以 `openspec/specs/` 为唯一权威。

## 1. 基线状态与范围边界

- **存量参考基线（`v2` 分支）**：封存了上一代 Windows 单平台单包节点与手写 DOM 同源网页的源码、已归档变更及验收记录（涵盖节点接入与设备信任、Codex 与 Pi 会话闭环、容量与空闲回收、单会话 `controlEpoch` 接管、持久化展示快照库、轮次历史分页、子 Agent 父步骤内展开、外部原生会话显式纳管、三态原生会话删除清理及分组件一致性备份恢复）。
- **当前代码现状（`main` 分支 Stage 0 骨架）**：已完成初始 6-Crate Rust 工作区与精简 2-Package 前端工作区目录、类型边界骨架（闭合枚举 `ConnectionGrant`、`pub(in crate::trust)` 能力令牌与 `compile_fail` 文档测试、不可克隆且按稳定条目键维护原位更新的 `SessionEventSequencer`、`remote-gateway` 依赖隔离门禁、`desktop-workbench` 内部单向分层门禁）与 `auri` CLI 空入口；**具体网络/本机传输、平台原语、数据库持久化与桌面界面均尚未实现**。
- **精简后的模块与仓库边界**：
  - **后端目标收敛为 7 个 Crate**：在现有 6 个 Crate 基础上仅于 Milestone 1 新增底层 `crates/platform`（`gateway` 保持为 `control-plane::gateway` 子模块，通过 `pub(in crate::trust)` 编译器隐私边界隔离令牌签发，不再多拆独立网关 Crate）；
  - **前端已收敛为 2 个包**：仅维护 `@app/contract-client`（纯协议内核，零 DOM/Tauri 依赖）与 `@app/desktop-workbench`（桌面工作台，内部按 `styles → components/timeline → workbench` 单向分层）；
  - **外部项目解耦**：移动端（Android / iOS）与推送中继在独立外部项目实现，通过免配证书（节点自签 TLS + SPKI 公钥指纹固定）的公开客户端协议（`RemoteClient` 与只读 HPKE 加密提醒范围 `RemoteNotifier`）接入。

## 2. 能力域向新架构模块的映射矩阵

| 能力域（含 `v2` 提纯与多端架构演进） | 核心业务与安全不变量 | 后端归属（7-Crate 目标） | 本仓库前端归属（2-Package 目标） |
|---|---|---|---|
| **三平台原语、节点身份与双模宿主接入**<br/>（`node-access` / `client-trust`） | 应用数据目录与标准缓存目录分置（macOS 缓存标记排除备份）、`try_lock_exclusive` 非阻塞抢锁优先 + 附着指数退避窗口、三平台密钥环（含 Linux 无头显式 `0600` 密钥文件降级标记）、短路径本机 Owner 通道（规避 macOS UDS 104 字节上限）及对端身份核验、首帧 `Hello` 握手、桌面进程内与本机通道附着双模式共用帧编解码、P-256 设备认证与撤销即时断连 | `crates/platform`（M1 新增）<br/>`control-plane::trust` & `gateway`<br/>`host` & `remote-gateway` | `contract-client`（`Hello` 握手与连接状态机）<br/>`desktop-workbench`（连接模式指示、配对指纹审批、远程开关） |
| **标准 ACP 驱动与轻量进程组回收**<br/>（`acp-platform-constraints` / `harness-management` / `pi-harness-compatibility`） | 无 Shell 直接拉起、按平台标准原语回收受管进程组（Windows Job Object / macOS & Linux 独立进程组组长生命周期守卫 + Linux `PR_SET_PDEATHSIG`）、解除下行驱动对上行 `contract` 的依赖、ACP v1/v2 最高共同版本协商、原始 JSON 与未知扩展保真、Codex 与 Pi 兼容 | `crates/platform`<br/>`harness-driver`<br/>`control-plane::session_hub` | `desktop-workbench`（Harness 与工作区配置管理） |
| **整棵主子会话树共享 `SessionActor`、两级有界幂等队列与严格审批**<br/>（`workspace-registration` / `session-execution` / `permission-approvals`） | 根主会话与整棵子 Agent 树共驻唯一 `SessionActor`（内存同步路由消除 `0ms` 子审批丢单竞态）、可配置队列槽位、`(clientId, requestId)` 两级有界幂等（持久副作用同事务落 `control.db`，瞬态运行期协调落内存 LRU）、前台/空闲取消区分、审批唯一裁决落库后交付、异常中断不盲目重发 | `control-plane::session_hub`<br/>`control-plane::ops` | `desktop-workbench`（`components/timeline` 审批卡与队列输入交互） |
| **单会话控制权接管**<br/>（`session-control-takeover`） | 按根主会话维护 `controlEpoch`（启动代际 + 运行期全局单调计数，对外为不透明字符串），在 `SessionActor` 串行化点原子复核 `&SessionWriteToken`，单端独占写与顶号平滑移交待决审批，本机桌面与外部远程客户端平等参与协调，释放或重启归零 | `control-plane::trust`<br/>`control-plane::session_hub`<br/>`control-plane::gateway` | `contract-client`<br/>`desktop-workbench`（控制权状态横幅与写门禁） |
| **防复用统一事件定序、批量合并快照库与历史分页**<br/>（`structured-history` / `session-transcript-cache` / `history-navigation` / `agent-session-tree`） | `SessionActor` 独占不可克隆定序器（上限 `2^53 - 1`）、`control.db` 预写代际租约防崩溃脑裂与淘汰回退、`transcript.db` 会话级 `active_dirty_sessions` 精准隔离断电缺口、稳定条目键原位更新、流式增量窗口批量合并落盘（Write Coalescing）、`session_subagents` 侧表 O(1) 还原跨页委派卡片、按 `anchorSeq` 索引跨交错帧合并（`Append` / `Replace`）与 `StreamLagged` 慢流上限降级、强制 `Origin` 校验及附着分流的 `auriga-blob` 与设备 JWS 鉴权 `/blobs`（支持 `Range`） | `control-plane::session_hub`<br/>`transcript`<br/>`host` & `remote-gateway` | `contract-client`（水位游标续接、换代重置与 `StreamLagged` 恢复）<br/>`desktop-workbench`（`components/timeline` 结构化条目与子步骤展开） |
| **容量治理、外部纳管、删除清理与备份恢复**<br/>（`session-resource-policy` / `native-session-import` / `session-data-lifecycle` / `backup-recovery`） | 监督者统一调度主会话容量与空闲回收（参数配置化注入）、只读浏览与显式 `session.import` 分离及回滚、三态原生删除与快照同步擦除、不含正文最小审计、排除缓存目录的一致性备份与隔离恢复 | `control-plane::session_hub`<br/>`control-plane::ops` | `desktop-workbench`（纳管、容量管理、删除审计、备份恢复向导） |
| **免配证书远程接入、协议产品化与零中心推送接口**<br/>（跨项目协同边界） | 远程网关默认节点自签 TLS + 配对码内嵌公钥指纹执行 SPKI 固定（可选自定义证书）、`specta` 单一真源导出版本化 TS 契约与 JSON Schema、本地模拟协议探针宿主、按中继隔离 `pushTargetId` 的只读 `AccessScope::RemoteNotifier`、定长填充 HPKE（RFC 9180，绑定 AAD）加密与静默抑制的 `Watch<AttentionDigest>` | `contract`<br/>`control-plane::trust` & `gateway`<br/>`remote-gateway` | `desktop-workbench`（展示配对码指纹、审批 `notifier` 设备与远程开关） |

## 3. 三阶段演进里程碑与并行验证

```mermaid
flowchart TD
  M0["Stage 0（已完成）：工作区精简骨架与编译期边界基线"] --> M1["Milestone 1：三平台原语底座、ACP 驱动与批量合并双轨存储"]
  M0 --> S1["并行验证：Win / macOS / Linux Tauri v2 最小宿主原型"]
  M1 --> M2["Milestone 2：SessionActor 控制面、免配证书远程网关与协议产品化"]
  M2 --> M3["Milestone 3：Tauri v2 桌面工作台与双模宿主闭环"]
  S1 -.-> M3
```

### Milestone 1：三平台原语底座、ACP 驱动与批量合并双轨存储
- **范围**：
  1. 新建 `crates/platform`（达成 7-Crate 完整工作区），实现三平台应用数据/标准缓存目录解析（含 macOS 排除备份标记）、`try_lock_exclusive` 文件锁与本机附着退避重连、密钥环（含 Linux 无头显式 `--key-file` `0600` 降级保护）、短路径本机 Owner 通道（规避 macOS UDS 104 字节上限）及受管子进程组回收（Windows Job Object / Unix 进程组组长生命周期守卫 + Linux `PR_SET_PDEATHSIG`），将 CI 扩展为 Windows / macOS / Ubuntu 三平台矩阵并接入 `cargo-deny` 许可证与漏洞审计；
  2. 移除 `harness-driver` 对 `contract` 的依赖，迁入 ACP v1/v2 原始 JSON 保真协议栈；
  3. 在 `control.db` 落地预写代际租约（`max_allocated_generation`），在 `transcript.db` 建立会话级 `active_dirty_sessions` 脏表、内存窗口批量合并写队列、`session_subagents` 侧表与轮次分页索引。
- **判据**：Windows / macOS / Ubuntu 三平台 CI 全绿，通过深层路径下短路径 UDS 启动测试、并发冷启动退避附着测试、本机通道越权拒绝测试、子进程组回收（含组长句柄守卫）测试、崩溃/淘汰不复用序号且不误伤冷会话快照测试、跨页子 Agent 还原测试及双轨 SQLite 关闭收敛测试。
- **编码前必须在本阶段变更设计中定案**：
  1. **Harness 进程与连接复用粒度**：每个主会话独占进程组，还是按启动配置与接入来源复用 ACP 连接承载多会话。
  2. **展示快照库空间回收、大载荷存储与合并落盘窗口**：增量 vacuum 策略、超阈值 `Blob` 存放与淘汰呈现，以及批量合并写窗口（如 250ms）与有界队列上限。

### 并行验证：三平台 Tauri v2 最小宿主原型
- **范围**：在独立验证分支于 Windows（`WebView2`）、macOS（`WKWebView`）、Linux（`WebKitGTK`）搭建最小 Tauri v2 宿主原型：系统托盘（含 Linux 无托盘环境检测与回退交互）、关窗 `destroy()`、强制 `Origin` 核验与 `nosniff` 响应头的平台差异化 `auriga-blob` 自定义协议流式响应（含附着模式只读文件直读/专用旁路连接验证，确保不阻塞控制流管道），以及进程内双工通道与本机 Owner 通道共用同一套帧编解码链路。验证代码不直接合入 `main`，实测结论回写 Milestone 3 设计。
- **判据**：记录三平台关窗后的内存释放表现、重建窗口附着耗时、`http://auriga-blob.localhost/` 与 `auriga-blob://localhost/` 在严格 CSP 与跨源拦截下的流式读取表现；任一平台假设不成立时先修订架构再进入 Milestone 3。

### Milestone 2：SessionActor 控制面、免配证书远程网关与协议产品化
- **范围**：
  1. 在 `control-plane` 落地监督者与整棵主子会话树共驻唯一 `SessionActor` 串行化模型，闭环 `trust`（`controlEpoch` 串行化点复核、绑定 `notifier` 的 `pushTargetId` 与 HPKE 公钥登记及级联撤销）、`session_hub`（容量、空闲回收、队列、执行、`0ms` 无竞态子会话审批、显式纳管）与 `ops`（`(clientId, requestId)` 两级有界幂等治理、三态删除、最小审计、一致性备份恢复）；
  2. 在 `control-plane::gateway` 实现首帧 `Hello` 版本握手、按 `anchorSeq` 索引跨主子交错帧合并（文本 `Append` / 状态 `Replace`）、慢连接字节硬上限与 `StreamLagged` 降级通知、`AccessScope::RemoteNotifier` 作用域过滤及定长填充 HPKE 加密 `Watch<AttentionDigest>`；
  3. 在 `remote-gateway` 实现窄后端端口 `RemoteBackend` 的网络绑定、默认节点自签 TLS（配对码输出 SPKI 指纹供对端固定，支持可选自定义证书）与设备 JWS 请求头鉴权的 `/blobs` `Range` 流读取，并将依赖隔离测试升级为基于 `cargo metadata` 的完整传递依赖门禁；
  4. 引入 `specta` 自动生成版本化 TS 契约与 JSON Schema，交付三平台 `auri` CLI 无头守护（含 `auri device` 配对审批）及供外部移动端/推送项目联调的**本地模拟协议探针宿主**。
- **判据**：三平台通过 CLI 与协议探针完成真实 Codex / Pi 主子会话闭环（含 `0ms` 连发子会话审批不丢单）、多子 Agent 交错输出弱网索引合并与 `StreamLagged` 恢复验证、免配证书 SPKI 指纹固定握手与篡改拒绝、跨版本 `Hello` 拦截、`RemoteNotifier` 中继隔离与定长 HPKE 摘要验证、两级幂等清理及备份恢复端到端验证。

### Milestone 3：Tauri v2 桌面工作台与双模宿主闭环
- **范围**：在精简两包前端工作区引入 SolidJS、`@kobalte/core` 与 `eslint-plugin-solid`，完整实现 `@app/desktop-workbench` 多栏工作台；在 `host` 闭环三平台 Tauri v2 桌面托盘宿主（免配置冷启动、自动经本机 Owner 通道无冲突退避附着后台宿主、附着模式 `auriga-blob` 旁路分流、后台宿主异常退出确认提示、进程内宿主退出活跃任务提醒、免配证书远程网关热启停）。
- **判据**：通过 Playwright `chromium`（Blink）+ `webkit`（WebKit）双内核门禁，完成三平台桌面冷启动、与 `auri daemon start` 并存附着、免配证书远程热启停、外部模拟远程客户端与桌面端 `controlEpoch` 顶号接管及真实 Codex / Pi 联合验收。
