# 能力地图与 `v2 -> main` 同步演进路线图

本文维护 **Auriga** 在 `main` 分支的能力模块归属、从存量 `v2` 分支提纯同步既有已验证能力的映射关系，以及四阶段交付里程碑。产品总体架构以 [Auriga 总体系统架构](overview.md) 为准，前端架构见 [前端与跨端样式架构](frontend-and-styling.md)；已在新架构闭环验收的能力以 `openspec/specs/` 为唯一权威。

## 1. 基线状态说明

- **存量参考基线（`v2` 分支）**：已完整封存上一代单包节点与手写 DOM 同源 Web 的全部源码、10 项已归档变更记录及对应真实验收证据（涵盖 Windows 节点接入与设备信任、Codex 与 Pi 会话闭环、50 容量与 30 分钟空闲回收、单会话 `controlEpoch` 控制权接管、10 GiB 持久化展示快照库、轮次历史分页、子 Agent 父步骤内展开、外部原生会话显式纳管、三态原生会话删除清理及分组件一致性备份恢复）。
- **新架构净室基线（当前 `main` 分支）**：已完成 `auriga-*` Rust 5-Crate 工作区、`@auriga/*` 前端 5-Package 工作区骨架、`auri` CLI 入口基线及全套架构与工程规范初始化。尚未迁入的业务能力不在 `openspec/specs/` 预填伪装为已落地能力，后续按下方里程碑通过标准 OpenSpec 变更逐批提纯迁入并独立验收归档。

## 2. 存量能力向新架构模块的映射矩阵

| 存量能力域（`v2` 参考来源） | 核心业务不变量（迁入时保持不变） | 新后端归属 Crate / 子模块 | 新前端归属包 / 应用 |
|---|---|---|---|
| **节点身份、本机管道与设备信任**<br/>（`node-access` / `client-trust`） | 数据目录独占锁、当前用户 DPAPI 私钥、Owner-only Named Pipe SID 校验、配对码与 P-256 JWS 认证、设备撤销即时断连 | `auriga-control-plane::trust`<br/>`auriga-host`（管道、托盘、热插拔 TLS） | `desktop-workbench`（配对指纹弹窗、远程开关）<br/>`remote-companion`（WebCrypto 保险库与配对页） |
| **标准 ACP 驱动与进程树沙箱**<br/>（`acp-platform-constraints` / `harness-management` / `pi-harness-compatibility`） | 无 Shell 直接拉起、`CREATE_SUSPENDED` 绑定 Windows Job Object 整树归零、ACP v1/v2 最高共同版本协商、原始 JSON 与未知扩展保真、Codex 与 Pi 无版本锁定兼容 | `auriga-harness-driver`<br/>`auriga-control-plane::session_hub` | `desktop-workbench`（Harness 与工作区配置管理） |
| **会话执行、共享队列与严格审批**<br/>（`workspace-registration` / `session-execution` / `permission-approvals`） | 3 槽位共享队列、请求幂等去重、前台取消与空闲取消区分、审批唯一裁决落库后交付、异常中断不盲目重发 | `auriga-control-plane::session_hub` | `timeline-kit`（审批卡片）<br/>双端应用（队列与输入交互） |
| **单会话控制权接管**<br/>（`session-control-takeover`） | 按根主会话维护单调递增 `controlEpoch`、单客户端独占写与顶号平滑移交待决审批、其余客户端只读观察、释放或重启归零 | `auriga-control-plane::trust`<br/>`auriga-control-plane::gateway`（`Watch` 推送） | `contract-client`<br/>双端应用（三态控制权横幅与写门禁） |
| **展示快照库、历史分页与子 Agent 树**<br/>（`structured-history` / `session-transcript-cache` / `history-navigation` / `agent-session-tree`） | 物理隔离 10 GiB / 30 天滑动快照库、冷会话首屏秒开 + 后台单飞重放校准、父倒序/子正序默认 10 轮分页、跨页子身份种子保留、大块 `Blob` 旁路读取 | `auriga-transcript`<br/>`auriga-host`（`auriga-blob://` 与 `/blobs`） | `timeline-kit`（结构化条目与子步骤展开卡片） |
| **容量治理、外部纳管、删除生命周期与备份恢复**<br/>（`session-resource-policy` / `native-session-import` / `session-data-lifecycle` / `backup-recovery`） | 50 主会话名额与 30 分钟空闲回收、只读浏览与显式 `session.import` 分离及四步回滚、三态原生删除与快照同步擦除、最小不含正文审计、排除快照库的一致性备份与隔离恢复 | `auriga-control-plane::session_hub`<br/>`auriga-control-plane::ops` | `desktop-workbench`（全量纳管、删除审计、备份恢复向导）<br/>`remote-companion`（轻量容量释放与基础会话管理） |

## 3. 四阶段演进里程碑与依赖关系

```mermaid
flowchart TD
  M0["Stage 0（已完成）：Auriga 净室工作区骨架与架构规范基线"] --> M1["Milestone 1：底层沙箱驱动与双轨存储引擎同步"]
  M1 --> M2["Milestone 2：核心控制面业务与响应式共享通信中枢"]
  M2 --> M3["Milestone 3：跨端样式底座、原子卡片与同源 Web 伴侣端闭环"]
  M2 --> M4["Milestone 4：Tauri v2 桌面托盘宿主与多栏工作台闭环"]
  M3 --> M4
```

### Milestone 1：底层沙箱驱动与双轨存储引擎同步
- **范围**：从 `v2` 提纯迁入 Windows 平台安全原语（目录锁、DPAPI、Job Object、Named Pipe）、ACP v1/v2 原始 JSON 保真协议栈至 `auriga-harness-driver`，迁入展示快照库与轮次分页索引至 `auriga-transcript`，建立 `control.db` 生命周期监督底座。
- **判据**：真实管道与子进程树归零测试、ACP v1/v2 协议合同测试及双轨 SQLite 并发/关闭收敛测试全部通过。

### Milestone 2：核心控制面业务与响应式共享通信中枢
- **范围**：在 `auriga-control-plane` 闭环 `trust`（`CapabilityToken` 鉴权与 `controlEpoch`）、`session_hub`（50 容量、队列、执行、审批、纳管）与 `ops`（删除清理、审计、备份恢复）；落地 `auriga-contract` 自动 TS 类型导出、`Command / Watch / CursorStream`（含远程弱网自适应帧合并）及 `auriga` CLI 无头守护与热插拔 HTTPS/WSS 网关。
- **判据**：通过 CLI 与协议探针完成 Codex / Pi 会话闭环、容量回收、删除清理与备份恢复端到端验证。

### Milestone 3：跨端样式底座、原子卡片与同源 Web 伴侣端闭环
- **范围**：在 `clients/` 引入 SolidJS（TypeScript）、`@kobalte/core` 与 `eslint-plugin-solid`，完整实现 `@auriga/contract-client`、`@auriga/ui-theme`、`@auriga/timeline-kit` 及 `@auriga/remote-companion`，编译内嵌至 `auriga-host`。
- **判据**：通过 Playwright `chromium` + `webkit` 双内核布局门禁、WebCrypto JWS 互操作及远程配对、看流、接管、审批完整 E2E 验收。

### Milestone 4：Tauri v2 桌面托盘宿主与多栏工作台闭环
- **范围**：在 `auriga-host` 接入 Tauri v2（系统托盘、关窗 `destroy()` 销毁 `WebView2`、`auriga-blob://` 零拷贝流协议、本机免证书直接启动），交付 `@auriga/desktop-workbench` 多栏控制台与本机 Owner 管控中心（可视化配对指纹批准、Tailscale/TLS 远程热开关、原生文件夹选择、备份向导）。
- **判据**：完成桌面端免证书冷启动、关窗渲染进程归零、远程网关动态热启停以及“桌面端 + 同源移动 Web”双端 `controlEpoch` 接管与真实 Codex / Pi 联合验收。
