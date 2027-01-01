# 005 统一插件 SPI、对等内置插件与节点四层底架决策

状态为 Approved（本分支迁移落地）。

## 背景

在完成 4-crate 工程底座建设并准备进入阶段 1 垂直切片前，通过 Arena 多候选架构评审重新审视既有模块划分（[004 架构裁剪与模块边界决策](004-architecture-pruning-and-boundaries.md)），识别出 5 项将在业务编码和阶段 2/3 演进期爆发的结构张力：
1. **类型双重定义税**：禁止 `auriga-harness -> auriga-protocol` 导致骨架期仅 1 个 `DriverId` 就已双写并被迫维护跨 crate 对齐测试；阶段 1 落地 30+ 三环结构体将产生大量镜像 DTO 与胶水转换代码。
2. **内置驱动与外部插件物理不对称**：将 `codex`、`pi` 驱动与宿主引擎同置于 `auriga-harness` 无法在编译期阻断 `pub(crate)` 特权通道，也导致宿主被迫混入 WebSocket 与文件监听等重型异构依赖。
3. **`auriga-node` 缺乏横向底座与纵向业务域分层**：`ApprovalQueue` 绑死在 `session/` 内（且现行 `ApprovalScope` 遗漏阶段 2 `Delegation`），游标状态混在 `store/` 内，缺少反转扩展钩子，阶段 2 群聊与阶段 3 流程编排将倒逼 `session/` 拆骨重构。
4. **控制面事务序与实时流定序未解耦**：需要物理保障“高频 delta 零触碰 SQLite”与“已提交控制事件零倒挂乱序、不被大日志挤出补帧窗”。
5. **前端缺少模块边界与二三期复用锚点**：`navigator.locks` 白名单锁死在 `packages/auriga-client/src/index.ts`，缺少按 `node_id` 隔离的作用域、三环数据驱动渲染计划与双模态 `SessionView`。

## 决策内容

### 1. 后端扩展为 7 个正交 Rust Crate + 1 个桌面壳（单二进制部署不变）

保留 ADR 004“不为单消费者节点内部模块拆 crate”的克制红线，仅在多消费者契约与编译期隔离边界新增 3 个轻量库 crate：

| Crate（路径） | `unsafe` 策略 | 职责与核心边界 | 允许内部依赖 |
| --- | --- | --- | --- |
| `auriga-platform` (`crates/auriga-platform`) | 唯一允许 `unsafe`/OS FFI | Windows OS 原语：受管进程树与脱离启动、路径守卫与规范化 `cwd` 比对、Windows AF_UNIX 108B `ipc` 守卫、文件锁、密钥环 | 无 |
| `auriga-plugin-spi` (`crates/auriga-plugin-spi`) | `#![forbid(unsafe_code)]` | 纯 `std` 统一插件契约单一事实源（零 `tokio`/HTTP/DB）：`PLUGIN_SPI_VERSION`、`DriverId`、三环值类型、`PluginSessionEvent` 双轨枚举、`HarnessPlugin` trait 与严格 LF 切帧器 | 无 |
| `auriga-protocol` (`crates/auriga-protocol`) | `#![forbid(unsafe_code)]` | 前后端控制面 DTO，依赖并重导出 `auriga-plugin-spi` 共享值类型；补齐 `ApprovalScope::Delegation` 与阶段 3 `IntervenableTarget` | `auriga-plugin-spi` |
| `auriga-harness` (`crates/auriga-harness`) | `#![forbid(unsafe_code)]` | 零品牌逻辑通用插件宿主：`PluginHost`、生命周期状态、5 条无差别 `GuardedPlugin` 边界守卫与外部子进程插件准入/环境变量白名单 | `auriga-plugin-spi`、`auriga-platform` |
| `auriga-plugin-codex` (`crates/plugins/auriga-plugin-codex`) | `#![forbid(unsafe_code)]` | 内置官方 `builtin.codex` 插件（`ExternalSharedDaemon`，不入 Job Object，经 `auriga-platform::ipc` 守 108B 上限） | `auriga-plugin-spi`、`auriga-platform` |
| `auriga-plugin-pi` (`crates/plugins/auriga-plugin-pi`) | `#![forbid(unsafe_code)]` | 内置官方 `builtin.pi` 插件（`NodeManagedSharedHost`，私有零依赖 `host/auriga-pi-host.mjs` 自包含收口在本 crate 内，不污染前端 `packages/`） | `auriga-plugin-spi`、`auriga-platform` |
| `auriga-node` (`crates/auriga-node`) | `#![forbid(unsafe_code)]` | 自包含后台节点唯一二进制制品，默认开启 `builtin-codex`/`builtin-pi` features，仅 `bootstrap/plugins.rs` 静态装配内置插件 | `protocol`、`plugin-spi`、`platform`、`harness`、可选内置插件 |
| `auriga-desktop` (`apps/desktop/src-tauri`) | `#![forbid(unsafe_code)]` | Tauri 2 薄桌面壳 | `auriga-protocol`、`auriga-platform` |

### 2. 前端严格保持 4 个纯净 npm Workspaces

前端保持 `packages/auriga-client`、`packages/auriga-ui`、`apps/web`、`apps/desktop` 四个纯净工作区，绝不向前端 `packages/` 混入后端 Pi 插件宿主脚本：
- `packages/auriga-client` 拆分为 `protocol/`、`auth/refresh-lock.ts`（唯一受控 `navigator.locks` 白名单）、`transport/`、`nodes/`（`NodeScope` 按 `node_id` 物理隔离）；
- `packages/auriga-ui` 拆分为 `host/`、`query/`、`shell/`（`WorkbenchRegistry`）、`harness-renderer/`（零品牌硬编码三环渲染引擎）与阶段 1 四大真实域 `features/{nodes,sessions,approvals,workspace}/`（`SessionView` 支持 `standalone | embedded` 双模态，阶段 1 严禁建二三期空壳）；
- `crates/plugins/auriga-plugin-pi/host/auriga-pi-host.mjs` 保持零第三方 npm 依赖并直接纳入根级 `tsconfig.scripts.json`、`lint`、`format`、`secret-scan` 与 `PLUGIN_SPI_VERSION` 同步机检，兼顾插件物理平权与全量门禁覆盖。

### 3. `auriga-node` 重组为四层正交底架

- `bootstrap/`：唯一组合根（`bootstrap/plugins.rs` 是全节点唯一允许导入内置插件 crate 的文件）与启动恢复编排器 `RecoveryCoordinator`；
- `kernel/`：三阶段共享的 6 大横向原语——`store/`（唯一允许 `rusqlite`、`WriteTx` Unit-of-Work、`RecoveryContributor`）、`events/`（`EventHub` 单调复合游标、控制面提交后同步入环、控制/瞬时独立淘汰水位双分区缓冲与 `ResumeControlOnly` 连续补帧）、`workspace/`（路径守卫、`GIT_SAFE_HOOKS_ARGS`、`WorktreeLifecycleState` 含 `PendingCleanup`）、`runtime/`（`PluginRuntimeFacade` + 观察者计数）、`session/`（`SessionControlMode`、`BusyDispatchPolicy`、`SessionOwnerHook`）、`approval/`（独立 4-Scope 幂等审批引擎、终态不可覆写复活、阶段 3 绑定 `lease_epoch`/`turn_id` 的独占纠偏防撞锁与非静默超时/硬超时默认拒绝）；
- `domains/`：纵向业务域，阶段 1 仅建 `direct/`，严禁提前建 `collaboration/` 或 `workflow/` 空壳；
- `gateway/`：唯一允许 HTTP/WebSocket 框架的网络边界。

### 4. 自动化门禁同步强化

升级 `scripts/arch-check.mjs` 与配套单测，强制机检 8 成员依赖图、`auriga-node` 四层单向依赖与单写入者存储、内置插件零特权走私、TS AST 前端零品牌硬编码、`switch_session` 与 `system_prompt` 静态禁令、阶段 1 零二三期空壳防线、以及 `PROTOCOL_VERSION` / `PLUGIN_SPI_VERSION` 双版本同步。

## 风险与回滚方式

- **风险**：Workspace 从 5 成员增至 8 成员增加了初期迁移同步面；`auriga-plugin-spi` 作为底层契约需严格保持零 `tokio`、零控制面概念污染。
- **缓解与回滚**：通过 `scripts/arch-check.mjs` 在 CI 刚性锁定依赖边界与版本同步；本变更在独立分支一次迁移并通过 `npm run verify` 全绿，必要时可整分支回退至原 4-crate 基线。
