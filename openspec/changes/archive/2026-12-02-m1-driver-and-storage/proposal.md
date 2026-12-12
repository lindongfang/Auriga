# M1-2：ACP 下行驱动与双轨持久化存储

## Why

M1-1 已完成 `auriga-platform` 三平台系统原语底座、`auriga-contract` 统一协议帧层与供应链合规门禁，但仓库尚未落地标准 ACP 下行驱动栈（`auriga-harness-driver` 仍保留对 `auriga-contract` 的 Stage 0 过渡依赖）以及独立物理分置的双轨持久化存储（`transcript.db` 展示快照库与 `control.db` 核心控制面存储）。推进 M1-2 可在不依赖真实桌面界面与无头 CLI 调度循环的前提下，率先在三平台 CI 跑通受管 ACP 进程通信、时间窗批量合并写盘、异常脏表隔离与独占控制库版本迁移，彻底消除工作区最后一项过渡依赖，为 M1-3 无头宿主单会话闭环提供稳固的驱动与存储底座。

## Success Criteria

遵循 M1-1 → M1-2 → M1-3 纵向分步推进策略，本变更交付 Milestone 1 第二阶段（ACP 下行驱动与双轨持久化存储），须满足以下可验证判据：

- **SC1（`auriga-platform` 管道输入扩展与 7-Crate 彻底解耦）**：`auriga-platform` 扩展 `ProcessStdio::Piped` 支持受管进程标准输入（`stdin`）匿名管道写入与父侧关闭投递 EOF（保持零工作区依赖、零 `tokio` 耦合与三平台句柄/FD 隔离）；`auriga-harness-driver` 移除对 `auriga-contract` 的唯一 Stage 0 过渡依赖，改为仅依赖 `auriga-platform`；`crates/host/tests/workspace_dependency_rules.rs` 收紧为完整目标 7-Crate 依赖图（显式断言 `auriga-harness-driver` 传递闭包不含 `auriga-contract`，`auriga-transcript` 仅允许依赖 `auriga-contract` 与 `auriga-platform`，`auriga-control-plane` 与 `auriga-transcript` 互不依赖，且 `auriga-remote-gateway` 传递闭包仍仅含 `auriga-contract`）。
- **SC2（标准 ACP v1/v2 下行驱动落地）**：`auriga-harness-driver` 基于 `auriga-platform` 受管进程组（经独立常驻监督线程拉起以满足 Linux `PR_SET_PDEATHSIG` 线程语义，自动剥离本机通道环境变量线索）实现标准 ACP JSON-RPC 2.0 stdio 客户端引擎，支持 v2 优先回退 v1 协商、单行字节硬上限拦截防 OOM、会话创建/恢复/提示/流式更新/取消、反向权限审批请求原样透传、未知扩展字段与原始大数词法保真、未知或不支持能力显式报错、脱敏错误与确定性整树回收；配仓库内确定性模拟 ACP 子进程在三平台全绿通过。
- **SC3（展示快照库 `auriga-transcript` 与 `Blob` 存储落地）**：基于 `rusqlite`（`bundled`）落地本地 `transcript.db`（开启 `PRAGMA auto_vacuum = INCREMENTAL`、WAL 模式、高版本防降级零抹除保护），通过独立专用单写线程有界队列执行时间窗批量合并落盘（原样消费上游 `TimelineEventStamp`，同锚点 `Append` 拼接与 `Replace` 粘滞覆盖），队列满或落盘异常时零阻塞立即标记 `has_write_gap` 降级；维护会话级 `active_dirty_sessions` 脏表精准隔离异常退出缺口而不误伤冷会话；提供只读快照水位与时间线分页查询，以及 `blobs/` 原子写盘、路径防穿越校验、区间只读、临时租约清理与按会话硬删除增量空间回收。
- **SC4（核心控制面存储 `ControlStore` 单写线程与双轨端口装配）**：扩展 `auriga-control-plane` 的 `ports::control_store::ControlStore` 类型化领域端口与纯内存测试实现（保持控制面零 SQLite 与零进程 I/O 耦合）；`auriga-host` 实现 `SqliteControlStore`（运行期以 `PRAGMA locking_mode = EXCLUSIVE` 独占打开拒绝并发写连接、专用单写线程有界队列序列化提交、基于 `PRAGMA user_version` 的只前进版本迁移——迁移前 SQLite 在线备份与有界轮转、单事务迁移失败回滚保留备份、高版本零修改字节拒启）与 `HostSnapshotRecoveryAdapter`（将 `auriga-transcript` 适配注入 `SnapshotRecoverySource`，读取异常或损坏保守降级为不可用强制换代）。
- **SC5（供应链合规与全仓门禁全绿）**：新增第三方依赖（`tokio`、`tokio-util`、`rusqlite` `bundled`+`backup`、`sha2` 及 `serde_json` `raw_value` 特性）同步登记至 `docs/dependencies.md` 并锁入 `Cargo.lock`；通过 `deny.toml` 供应链许可证/漏洞/来源合规核验及全仓 `npm run check`、`npm run build:rust`。
- **SC6（明确非目标与边界隔离）**：M1-2 **不**在 `auriga-control-plane` 增设 `app/` 用例编排层或运行期 `SessionActor` 异步调度循环，**不**交付 `auri daemon` / `auri doctor` 运行时命令、进程内协议测试客户端或真实 Codex CLI L6 联调（留待 M1-3），**不**实现 `session_subagents` 侧表、多端并发审批裁决与 `auri backup` 备份恢复命令（留待 M2），**不**涉及系统密钥环/TPM/TLS 远程网关与桌面工作台 UI（留待 M3/M4）。

## What Changes

- **扩展平台子进程输入管道（`host-platform` 修改）**：在 `crates/platform/src/process.rs` 扩展 `ProcessStdio::Piped` 支持受管子进程 `stdin` 匿名管道（`SpawnedManagedProcess` 新增 `stdin: Option<File>`），Windows 严守仅读端可继承且纳入 `PROC_THREAD_ATTRIBUTE_HANDLE_LIST` 白名单、父侧独占不可继承写端，Unix 保持 `FD_CLOEXEC` 隔离；父侧显式关闭写端后子进程立即收到 EOF。
- **落地标准 ACP 下行驱动（`acp-driver` 新增，BREAKING 内部过渡依赖移除）**：`auriga-harness-driver` 移除对 `auriga-contract` 的过渡依赖，收紧 `workspace_dependency_rules.rs`；实现常驻监督线程拉起与专用轻量 I/O 线程桥接的 ACP v1/v2 客户端运行时，覆盖版本协商、单行硬上限防 OOM、会话调度、反向权限请求透传、JSON 未知字段与大数词法保真、不支持能力显式报错、stderr 脱敏截断与确定性回收。
- **落地展示快照库与 `Blob` 存储（`session-transcript` 新增）**：`auriga-transcript` 基于 `rusqlite`（`bundled`）与 `sha2` 实现 `transcript.db` 初始化（`auto_vacuum = INCREMENTAL` + WAL）、单写线程有界时间窗批量合并落盘、过载零阻塞 `has_write_gap` 降级、会话级 `active_dirty_sessions` 脏表、只读恢复水位与时间线查询、原子 `Blob` 存储与硬删除空间回收。
- **落地控制面持久化端口与双轨适配器（`control-store` 新增）**：`auriga-control-plane` 扩展 `ControlStore` 类型化工作区与会话主记录端口及 `InMemoryControlStore` 内存实现；`auriga-host` 落地 `SqliteControlStore`（运行期独占打开、专用单写线程、在线备份只前进迁移与高版本零触碰拒启）与 `HostSnapshotRecoveryAdapter`。
- **同步工程门禁与依赖文档**：更新 `Cargo.toml`、`Cargo.lock`、`crates/host/tests/workspace_dependency_rules.rs` 与 `docs/dependencies.md`，确保符合 `deny.toml` 供应链红线。

## Capabilities

### New Capabilities
- `acp-driver`: 标准 ACP（v1/v2）下行客户端驱动边界，包含基于平台受管进程组的无 Shell 拉起与回收、协议版本协商、有界 JSON-RPC 换行帧读取防 OOM、会话生命周期调度与反向权限审批透传、原始扩展字段与大数词法保真以及脱敏诊断。
- `session-transcript`: 物理分置的本地展示快照库（`transcript.db`）与 `blobs/` 大载荷存储边界，包含永久历史保留与版本防降级、专用单写线程时间窗批量合并落盘、过载零阻塞写入缺口降级、会话级活跃脏表与恢复水位读取、安全校验与按会话硬删除空间回收。
- `control-store`: 核心控制面数据库（`control.db`）运行期独占存储与双轨端口装配边界，包含独占打开与单写线程序列化提交、基于 `user_version` 的在线备份只前进迁移与高版本零触碰拒启、工作区与会话记录类型化端口（含内存测试替身）及快照恢复端口降级适配。

### Modified Capabilities
- `host-platform`: 扩展既有“受管子进程组无 Shell 拉起与确定性回收”需求，增加受管子进程标准输入（`stdin`）匿名管道创建、句柄白名单隔离以及父侧关闭写端向子进程投递 EOF 的能力。

## Impact

- **受影响代码与文档**：`Cargo.toml`、`Cargo.lock`、`crates/platform/src/process.rs`、`crates/harness-driver/`、`crates/transcript/`、`crates/control-plane/src/ports/control_store.rs`、`crates/control-plane/src/tests.rs`、`crates/host/`（`Cargo.toml`、`src/`、`tests/workspace_dependency_rules.rs`）、`docs/dependencies.md`。
- **工作区依赖方向与新增依赖**：`auriga-harness-driver` 解除对 `auriga-contract` 的过渡依赖并改依 `auriga-platform`、`tokio`、`tokio-util`、`serde`、`serde_json`（`raw_value`）；`auriga-transcript` 依赖 `auriga-contract`、`auriga-platform`、`rusqlite`（`bundled`）、`serde`、`serde_json`、`sha2`；`auriga-host` 依赖 `rusqlite`（`bundled`）、`tokio`（与既有工作区 crate）。`auriga-control-plane` 与 `auriga-remote-gateway` 仍保持零 SQLite 与零系统调用依赖；`auriga-platform` 与 `auriga-contract` 保持零 `tokio`/`rusqlite`/`tracing` 传递依赖。
- **跨变更前置关系**：本变更（M1-2）承接 M1-1（`2026-12-02-m1-platform-and-contract`）已交付的平台原语与定序戳契约，完成后为 M1-3（`auriga-control-plane::app` / `SessionActor` / `auri daemon` / `auri doctor` / 协议测试客户端与真实 Codex L6 联调）提供现成的下行 ACP 驱动与双轨持久化实现。

## Exploration

- **用户明确确认的推进指令**：用户于 `2026-12-02` 明确确认 M1-1 已实现并合入，指示启动推进 **M1-2**（对应原已对齐的 M1-1 → M1-2 → M1-3 分步路线）。
- **既有架构决策依据**：本变更严格承接已采纳的 `ADR-0002`（纵向切片与 M1-2 范围）、`ADR-0003`（不透明代际，无预写租约）、`ADR-0005`（清除通道环境变量线索与 `control.db` 运行期独占打开）、`ADR-0012`（`tokio` 异步运行时、双库各占专用单写线程有界通道、不阻塞运行时）、`ADR-0013`（`HarnessPort` / `ControlStore` / `SnapshotRecoverySource` 依赖反转）、`ADR-0014`（只前进 `user_version` 迁移、迁移前在线备份、高版本拒启）、`ADR-0015`（错误与诊断脱敏）、`ADR-0017`（本地应用数据目录双库分置、永久保留展示快照、`auto_vacuum = INCREMENTAL`、1:1 受管进程组装配）及 `ADR-0018`（工作区 `auriga-*` 命名空间与单向目录分层）；无需新增或修订 ADR。
- **术语表复核**：已核对 [docs/glossary.md](../../../../docs/architecture/glossary.md)（`SessionActor`、`TimelineEventStamp`、`transcript.db` 等术语边界与本变更完全一致，无需新增或修改术语条目）。
- **阻断性未知消除情况**：已检查 `crates/platform/src/process.rs` 与 `crates/control-plane/src/ports/` 实际源码，确认 `ProcessStdio::Piped` 目前显式拒绝 `stdin`，且 `workspace_dependency_rules.rs` 为移除 `auriga-harness-driver -> auriga-contract` 预留了明确注释；上述两项已完整纳入 M1-2 范围，无残余阻断性未知。
