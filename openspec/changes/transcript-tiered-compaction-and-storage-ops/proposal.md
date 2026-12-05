# Proposal

## Why

Auriga 在 Issue #268 第一阶段（`transcript-anti-bloat-foundation`）已落地 `transcript.db` v3 引用计数底座、写入入口防爆截断、下行文本 Zstd 透明外置（`tz-*`）、内联光栅图提取去重（`cm-*`）及空闲期微步物理自愈。但面对高频多代理协同与“仅归档不删除（`ADR-0017`）”的长期积累场景，已归档会话及已完结子代理的大量过程工具调用明细仍全量驻留，且缺乏面向本机命令行与桌面工作台多节点的可观测存储账单、纯提示性软水位预警与一键无损冷态瘦身入口，需通过本阶段二变更彻底闭环 Issue #268（WP1 + WP5）。

## Success Criteria

- **SC1（`transcript.db` v4 无损迁移与 L1 幂等冷态折叠）**：
  - `transcript.db` 结构版本升级至 `user_version = 4`（新增 `transcript_events.compacted_at_ms` 列及索引），支持从全新建库或既有 v1/v2/v3 单事务无损只前进迁移；打开高于支持版本（`> 4`）的库时保持纯只读拒启且零字节改写。
  - 提供冷态过程折叠能力：仅针对“非活跃且不在 `active_dirty_sessions` 中”的目标范围——已归档（`archived = true`）根会话，或已完结（`completed`、`failed`、`cancelled`）且满足截止时间戳条件的子代理会话作用域——中尚未折叠且大于内联阈值或已外置 `tz-*` 的重型过程条目（`ToolCall`、`ReasoningBlock`、`Unknown`），原地改写为轻量首尾预览并插入折叠标识、记录 `compacted_at_ms` 与原始字节统计 `payload_raw_bytes`，解除不再被引用的 `tz-*` 对象并在全局引用归零时同步删除 `blobs` 主表行与磁盘文件及推进有界 `incremental_vacuum`。
  - 严守 `ADR-0017` L0 永久层边界：绝对豁免 `UserPrompt`、`AssistantMessage`、`SubagentDelegation`、`ApprovalCard` 条目、`session_subagents` 侧表元数据、`control.db` `approval_audit` 审计记录，以及全部上行会话附件与提取的 `cm-*` 光栅图像资源；重复执行冷态折叠必须严格幂等（`compacted_at_ms IS NOT NULL` 条目不重复计数、不丢既有 `payload_raw_bytes`）。
- **SC2（可选后台自动冷态折叠与安全并发边界）**：
  - 支持经 `<data_dir>/auriga.toml` `[storage]` 节配置可选后台自动冷态折叠（`auto_compact_enabled` 默认 `false` 关闭；开启时默认参数：`auto_compact_archived_after_days = 30`、`auto_compact_subagent_after_days = 7`、`auto_compact_interval_seconds = 21600`、`auto_compact_max_vacuum_pages = 256`、`cold_compact_min_inline_bytes = 1024`，含下限与溢出防护）。
  - 启用后台自动折叠后，`HeadlessHost` 仅在控制面 `active_sessions == 0` 且写线程 `active_dirty_sessions` 为空时方可执行周期性自动折叠；停机时经 `CancellationToken` 确定性取消并等待退出。
- **SC3（三平台零新依赖存储账单与纯提示性软水位告警）**：
  - 在 `auriga-platform` 使用三平台既有系统原语（Windows `GetDiskFreeSpaceExW`、macOS/Linux `libc::statvfs`）实现卷可用磁盘空间探测，零新增第三方依赖。
  - 只读汇聚节点存储拆解账单：`control.db` 体积、`transcript.db` 主库/WAL 体积与有效数据页 vs Freelist 空闲页拆解、子代理时间线条目逻辑占用及万分比占比、`blobs/` 按用途分类（上行附件、`cm-*` 内联图像、`tz-*` 外置压缩文本、未转正临时附件）占用、本机已知外部 Harness 原生目录（默认 `~/.codex`、`~/.pi` 及对应环境变量覆写目录）有界只读参考占用（防符号链接循环、深度与条目数上限截断保护），以及待折叠候选与已折叠条目统计。
  - 支持纯提示性软水位告警（可在 `auriga.toml` `[storage]` 配置，默认托管总占用 `soft_limit_gib = 10`、可用磁盘空间下限 `low_disk_gib = 5`，设为 `0` 关闭对应告警），仅作信息提示，绝不触发任何自动删除或淘汰。
- **SC4（协议纯加法演进与 `ADR-0006` 局部权限放宽边界）**：
  - 在 `auriga-contract` 按 `ADR-0007` 纯加法新增 `storage_stats` 与 `storage_compact_cold` 强类型指令及响应、`StorageSoftWarningKind`（含 `#[serde(other)] Unknown` 安全兜底）与历史条目可选折叠元数据字段，同步生成 `contract.ts` 并保持旧版 v1 线上样本零破坏兼容。
  - 允许 `LocalOwner`、`LocalAdmin` 与经 `ADR-0006` 局部放宽的 `RemoteClient` 调用 `storage_stats` 与 `storage_compact_cold`，继续严格拒绝 `RemoteNotifier`；对 `RemoteClient` 返回的存储账单必须脱敏隐匿宿主机本地绝对路径（`displayPath = None`），且绝不放宽远程网关配置、设备配对审批、设备撤销、一致性备份或停机等任何本机专属管理指令。
- **SC5（`auri` CLI 诊断与维护指令入口）**：
  - 扩展 `auri doctor`（含 `--json`）在线/离线输出存储账单与软水位提示，离线纯只读探测（缺失 `transcript.db` 时按 0 统计，绝不创建或改写数据库与日志侧车文件）。
  - 新增 `auri storage stats [--json]` 与 `auri storage compact [--archived-days N] [--subagent-days N] [--json]` 维护子命令：宿主在线时优先走本机 Owner IPC（`LocalAdmin`）；宿主离线时持数据目录独占锁 `host.lock` 在本地安全执行并释放锁。
- **SC6（桌面工作台本机与远程存储账单及一键瘦身）**：
  - 在桌面工作台同时为本机宿主运维视图（`HostOpsPanel`）及已配对可交互的远程节点（`grantedScope === "remote_client"`）提供结构化存储拆解账单、纯提示性软水位横幅/徽标与带二次确认弹窗（`ConfirmDialog`）的一键“瘦身已归档会话与完结子代理过程（保留全部主对话）”操作按钮与结果反馈；远程节点严禁挂载任何本机专属运维卡片（远程网关、配对签发/审批、设备管理、备份、停机）。
  - 全部新增组件遵循 `styles -> components -> workbench` 单向分层、零 `innerHTML`、零原生 `<select>`，并通过 Chromium 与 WebKit 双内核防溢出与零 `console.error`/`pageerror` 校验。
- **非目标（Non-Goals）**：
  - 不变更 `control.db` Schema 版本号（维持 `v4`），不新增任何按时间或体积自动删除/裁剪主对话、用户附件或 `cm-*` 光栅图像的功能。
  - 不在桌面端 WebView 提供在线编辑 `auriga.toml` 配置文件的表单。
  - 不扩展 `auri backup` 打包范围（仍仅打包 `control.db`，排除 `transcript.db` 与 `blobs/`）。

## What Changes

- **平台原语层（`auriga-platform`）**：
  - 在 `crates/platform/src/fs.rs` 新增三平台无新增依赖的 `available_disk_space_bytes` 接口并导出至 `auriga-platform`。
- **展示快照存储层（`auriga-transcript`）**：
  - 将 `transcript.db` Schema 升至 `v4`，新增 `transcript_events.compacted_at_ms` 列及索引，支持 v1/v2/v3 单事务无损迁移与 `> 4` 零字节只读拒启。
  - 新增 L1 冷态折叠算法、写入线程 `compact_cold_history` 批量事务折叠与 `tz-*` 引用清理/增量真空能力，以及只读存储账单统计接口 `query_storage_stats`。
  - 在 `StoredTimelineItem` 增补 `compacted_at_ms` 与 `payload_raw_bytes`，已折叠条目直接返回紧凑预览。
- **共享协议层（`auriga-contract` & `@auriga/contract-client`）**：
  - 新增 `StorageStats`、`StorageCompactCold` 指令与强类型结果结构、`StorageSoftWarningKind`（含 `Unknown` 兜底）及 `TimelineHistoryItem` 可选折叠元信息字段，同步更新 `contract.ts` 与前端传输/多节点类型映射。
- **控制面与权限门禁（`auriga-control-plane`）**：
  - 在 `ports::snapshot` 新增存储运维端口（`StorageMaintenancePort` 或扩展 `SnapshotReadSource` / `AppConfig` 可选端口，保持默认空降级实现），按 `read_token`/`admin_token` 放行 `storage_stats`、按 `write_token`/`admin_token` 放行 `storage_compact_cold`，统一拒绝 `RemoteNotifier`。
  - 对 `RemoteClient` 执行存储账单本地绝对路径脱敏后置守卫。
- **宿主运行时与命令行（`auriga-host` & `auri`）**：
  - 新增 `<data_dir>/auriga.toml` `[storage]` 解析与边界钳制；新增有界防符号链接循环的外部 Harness 原生目录只读统计与软水位计算；在 `HeadlessHost` 后台循环接入可选自动冷态折叠（仅 `active_sessions == 0` 触发）。
  - 扩展 `auri doctor` 并新增 `auri storage stats` 与 `auri storage compact` 子命令（在线走 Owner IPC、离线持 `host.lock` 安全操作）。
- **桌面工作台（`@auriga/desktop-workbench`）**：
  - 新增共享存储账单与瘦身组件 `NodeStoragePanel.tsx` 与纯辅助模块 `storage-helpers.ts`，分别挂载于本机 `HostOpsPanel` 及可操作远程节点专属存储/详情区域，并在侧栏/顶栏展示纯提示性软水位徽标。
- **架构文档（实施期 WP0 同步）**：
  - 在 `docs/architecture/decisions.md` 为 `ADR-0006` 增补局部放宽修订条文（记录本变更对远程客户端开放存储账单与无损冷态瘦身的授权与脱敏约束）。

## Capabilities

### New Capabilities

无

### Modified Capabilities

- `session-transcript`: 升级 `transcript.db` 至 v4 单事务无损迁移，新增 L1 冷态过程条目无损折叠（严格豁免 L0 与图像/附件、幂等重跑及关联 `tz-*` 清理）与只读存储账单拆解统计需求。
- `host-platform`: 新增三平台数据目录所在卷可用磁盘空间只读探测原语。
- `client-protocol`: 新增 `storage_stats`、`storage_compact_cold` 强类型指令、软水位枚举前向兜底、历史条目折叠元信息与 TypeScript 契约同步需求。
- `host-daemon`: 扩展 `auri doctor` 离线/在线存储账单输出，新增 `<data_dir>/auriga.toml` `[storage]` 可选后台自动冷态折叠、控制面跨权限脱敏裁决、外部原生目录有界只读探测与 `auri storage` 维护命令需求。
- `desktop-workbench`: 新增本机与远程节点权限裁剪的存储拆解账单展示、纯提示性软水位告警及二次确认一键冷态瘦身交互需求。

## Impact

- **受影响 Crate 与目录**：
  - `crates/platform`（`src/fs.rs`、`src/lib.rs`）
  - `crates/transcript`（`src/schema.rs`、`src/compaction.rs`、`src/store.rs`、`src/lib.rs`）
  - `crates/contract`（`src/lib.rs`、v1 协议兼容样本与 `ts-rs` 导出）
  - `crates/control-plane`（`src/ports/snapshot.rs`、`src/domain/ops.rs`、`src/app/mod.rs`、`src/lib.rs`）
  - `crates/host`（`src/storage_ops.rs`（新增）、`src/snapshot_adapter.rs`、`src/runtime.rs`、`src/bin/auri.rs`、`src/lib.rs`）
  - `clients/packages/contract-client`（`src/generated/contract.ts`、`src/index.ts`、`src/multinode.ts`、`src/transport.ts`）
  - `clients/apps/desktop-workbench`（`src/workbench/NodeStoragePanel.tsx`（新增）、`src/workbench/storage-helpers.ts`（新增）、`src/workbench/HostOpsPanel.tsx`、`src/workbench/DesktopWorkbenchApp.tsx`、`src/workbench/workbench-store.ts`、`src/styles/`）
  - `docs/architecture/decisions.md`（实施期 WP0 同步登记 `ADR-0006` 局部修订）
- **依赖与供应链影响**：零新增 Rust 或前端第三方依赖；全部沿用既有 `windows-sys`（已启用 `Win32_Storage_FileSystem`）、`libc` 与 `@kobalte/core` 基线。
- **跨变更承接**：本变更为 Issue #268 阶段二收官变更，完成归档并合并后可关闭 Issue #268。

## Exploration

- **用户已确认的关键决策**（源自 Issue #268 阶段一归档变更已确认结论）：
  1. **阶段拆分闭环**：阶段一（`transcript-anti-bloat-foundation`）已完成 WP2/WP3/WP4；本阶段二聚焦 WP1（分级冷态折叠）与 WP5（`auri doctor` 与桌面工作台存储账单、软水位提示与一键瘦身）。
  2. **WP1 冷态折叠策略**：采用“显式一键瘦身（桌面 / `auri storage compact`） + 可选后台自动冷态折叠（`<data_dir>/auriga.toml` `[storage]` 默认关闭，可开启并配置归档/完结子代理超期天数与扫描间隔）”。
  3. **WP5 远程节点边界与 `ADR-0006` 局部放宽**：允许 `RemoteClient` 查看目标远程节点脱敏后的存储账单并触发无损冷态瘦身，严禁暴露本机绝对路径及任何本机专属管理操作；将在本变更实施期 WP0 同步修订 `docs/architecture/decisions.md` 的 `ADR-0006` 登记此局部放宽。
- **术语表与 ADR 复核**：
  - 已核对 `docs/glossary.md`，“展示快照库（`transcript.db`）”、“远程客户端”等术语定义无冲突，无需新增或修改术语。
  - 已核对 `docs/architecture/decisions.md`：`ADR-0014`（正式版后只前进迁移）与 `ADR-0017`（永久保留主对话、禁止自动淘汰、远程零落库）完全承接；`ADR-0006` 需于 WP0 补充本次远程账单与无损瘦身权限的局部修订记录。
