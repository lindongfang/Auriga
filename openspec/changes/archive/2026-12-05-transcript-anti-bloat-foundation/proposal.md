# Proposal

## Why

Auriga 在 `ADR-0017` 移除按时间与总容量自动淘汰后，承诺在本地节点应用数据目录永久保留用户会话历史时间线与媒体附件。为防止高频多代理协同、超大工具输出、重复内联 Base64 图像以及长期“仅归档不删除”导致的 `transcript.db` 与 `.db-wal` 持续膨胀，需在不破坏历史完整性的前提下，先行落地写入防爆、无损分级外置压缩与空闲物理空间自愈底座（Issue #268 第一阶段）。

## Success Criteria

- **SC1（v3 无损迁移与高版本保护）**：`transcript.db` 升级至 `user_version = 3`，支持从全新建库或既有 v1/v2 单事务无损迁移并回填 `session_blob_refs` 持久引用索引；打开高于支持版本的库时保持纯只读拒启且零字节改写。
- **SC2（单条目防爆截断与 L0 保真）**：`ToolCall`、`ReasoningBlock`、`Unknown` 超过配置单条目落盘硬上限（默认 `1 MiB`）时，写入入口按 UTF-8 字符边界安全的 Head+Tail（`40%` 头部 + `60%` 尾部）截断并累计记录 `truncated_bytes`；对主/子对话 `UserPrompt`、`AssistantMessage`、`SubagentDelegation`、`ApprovalCard` 严禁执行有损内容截断。
- **SC3（内联 Base64 媒体提取与 CAS 去重）**：下行内容中合法光栅图像 Data URI（`image/png`、`image/jpeg`、`image/gif`、`image/webp`，经严格 Base64 解码与魔数双重校验且体积不低于最小阈值）自动剥离并按原始二进制 SHA-256 寻址（`cm-<32 hex>`）去重落盘，正文中替换为可读引用占位符并在元数据中登记；主动载荷（如 SVG/HTML/XML）或魔数不符载荷绝不提取。
- **SC4（下行重型文本 Zstd 透明外置与安全读取）**：经内联媒体提取后仍超过行内阈值（默认 `16 KiB`）的下行文本正文，按 SHA-256 寻址（`tz-<32 hex>`）以 Zstd 压缩原子落盘并登记压缩元数据与 `session_blob_refs`，SQLite 行内仅保留不超过 `1024` 字节的 UTF-8 安全首尾预览；只读轮次分页查询透明流式限长解压还原完整正文，遇解压超限、文件缺失或损坏保守降级返回行内预览；跨批更新旧 `tz-*` 及时清理垃圾引用；外部 `auriga-blob` 与 `/blobs` 端点严禁暴露内部 `tz-*` 压缩帧，同时对 `cm-*` 保持原字节 `206 Range` 读取兼容。
- **SC5（CAS 引用计数安全硬删与空闲物理自愈）**：多会话共享同一 CAS `Blob` 时，硬删除单个会话仅移除该会话引用，仅当全局引用归零时方删除 `blobs` 主表行与磁盘文件并触发 `incremental_vacuum`；提供有界微步空闲自愈能力（仅在无活跃脏会话且待刷批次为空时执行有界 `PRAGMA incremental_vacuum` 与 `PRAGMA wal_checkpoint(TRUNCATE)`），并由 `HeadlessHost` 在 `active_sessions == 0` 的冷却周期异步安全触发；写路径严禁对大绑定载荷使用语句缓存。
- **SC6（零新外部协议破坏与三平台合规）**：本变更不破坏 `auriga-contract` 线协议向后兼容、不改动前端界面，且新增 `zstd` 静态编译依赖（关闭 `pkg-config`）满足三平台构建、`workspace_dependency_rules.rs` 依赖方向与 `cargo-deny` 许可证合规。
- **非目标（Non-Goals）**：Issue #268 中的 WP1（L1 已归档/完结子代理历史明细冷态折叠与 `auriga.toml` 自动调度）与 WP5（`auri doctor` 及桌面存储账单、软水位提示与本机/远程一键瘦身入口）留待下一独立变更推进，不在本变更实现。

## What Changes

- **展示快照存储层（`auriga-transcript`）**：
  - 将 `transcript.db` 结构版本升至 `v3`，新增 `session_blob_refs` 多对多引用关联表，扩展 `blobs`（`compression`、`raw_byte_len`、`storage_kind`）与 `transcript_events`（`payload_blob_id`、`payload_raw_bytes`、`truncated_bytes`、`extracted_blobs_json`）列及索引，并兼容从 v1/v2 单事务无损迁移与回填。
  - 在批合并落盘入口新增 WP3 单条目硬上限 Head+Tail 滑动截断状态机（区分过程条目截断与 L0 核心条目免截断）。
  - 在批合并落盘入口新增 WP2 内联光栅图 Base64 提取去重（`cm-*`）与超阈值下行重型文本 Zstd 透明外置（`tz-*`）及跨批旧 `tz-*` 清理，在只读分页查询路径新增流式限长解压透明还原与降级保护。
  - 升级 `claim_for_session` 与 `delete_session_hard` 为基于 `session_blob_refs` 引用计数的 CAS 安全硬删除。
  - 新增 `TranscriptStore::run_idle_maintenance` 有界微步空闲维护接口，并固化全写入路径不使用大参数语句缓存的静态防线。
- **宿主运行时与下行读适配（`auriga-host`）**：
  - 在 `blob_read::read_blob_range_from_dir` 拦截内部 `tz-*` 前缀，防止压缩 Storage 帧经外部 `auriga-blob` / `/blobs` 旁路泄露。
  - 在 `HeadlessHost` 后台受管维护循环接入周期性空闲存储自愈检查，严格守卫仅在 `active_sessions == 0` 时调用，停机按 `CancellationToken` 确定性退出。

## Capabilities

### New Capabilities

无

### Modified Capabilities

- `session-transcript`: 升级快照库结构至 v3 无损迁移与防降级保护，增加基于引用计数的 CAS 硬删除、单条目落盘硬上限 Head+Tail 截断、下行重型文本 Zstd 透明压缩外置、内联光栅图 Base64 提取去重及空闲微步物理自愈与大绑定防线需求。
- `host-daemon`: 增加无头宿主空闲期周期性快照存储微步自愈行为与可停机取消边界。

## Impact

- **受影响 Crate 与文件**：
  - 根 [Cargo.toml](../../../../Cargo.toml)、[Cargo.lock](../../../../Cargo.lock) 及 [docs/dependencies.md](../../../../docs/architecture/dependencies.md)（登记 `zstd` 静态编译及无 `pkg-config` 约束）。
  - `crates/transcript`（`Cargo.toml`、`src/schema.rs`、`src/blob.rs`、`src/store.rs`、`src/error.rs`、`src/lib.rs`）。
  - `crates/host`（`src/blob_read.rs`、`src/runtime.rs` 及相关测试）。
- **协议与前端影响**：本变更不修改 `auriga-contract` 线上 JSON 帧格式及 `clients/` 前端代码，完全兼容现有客户端与工作区单向依赖规则。
- **跨变更承接**：本变更为 Issue #268 拆分的第 1 个前置变更；归档后由后续第 2 个变更承接 WP1（L1 冷态折叠）与 WP5（存储账单与本机/远程一键瘦身入口）。

## Exploration

- **用户已明确确认的决策**：
  1. **变更粒度拆分**：将 Issue #268 拆分为 2 个递进 OpenSpec 变更——本次先实施变更 1（`WP3` + `WP2` + `WP4` 防膨胀写入与物理自愈底座），归档后再推进变更 2（`WP1` + `WP5` 分级冷态折叠、存储账单与一键瘦身入口）。
  2. **WP2 压缩选型**：确认引入 `zstd`（官方 C 源码静态编译，关闭默认特性与 `pkg-config`，验证 `cargo-deny` 放行 `MIT` / `BSD-3-Clause`），仅用于下行重型文本/JSON/日志外置载荷透明压缩；内联解码光栅图像保持原字节落盘，兼容 `206 Range` 读取与魔数嗅探。
  3. **后续变更预留对齐**：用户已确认变更 2 中 WP1 采用“显式一键瘦身 + 可选后台自动冷态折叠（默认关闭，可经 `auriga.toml` 开启并配超期天数）”，WP5 允许 `RemoteClient` 查看账单并触发一键瘦身；该部分不在本变更范围，将在变更 2 规划时同步于 `docs/architecture/decisions.md` 登记对 `ADR-0006` 的局部放宽条款。
- **领域术语复核（[docs/glossary.md](../../../../docs/architecture/glossary.md)）**：复核“展示快照库（`transcript.db`）”等既有术语定义，本次方案严格维持其宿主本地驻留、与 `control.db` 物理分置及零进程开销只读检索语义，无术语冲突，无需修订 `docs/glossary.md`。
- **ADR 复核（[docs/architecture/decisions.md](../../../../docs/architecture/decisions.md)）**：承接 `ADR-0014` 与 `ADR-0017` 关于“正式版前数据结构演进与正式版后只前进迁移、永久保留用户对话历史、取消自动淘汰”之既有决策，不推翻已有架构边界，无需新增 ADR。
