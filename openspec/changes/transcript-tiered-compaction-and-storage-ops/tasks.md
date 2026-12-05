# Tasks

## 1. 架构决策修订与平台/快照底座（WP0 & WP1）

- [x] 1.1 WP0 在 `docs/architecture/decisions.md` 为 `ADR-0006` 增补局部修订条款，明确仅放宽 `RemoteClient` 读取本地路径脱敏后的存储账单与触发无损冷态过程瘦身，其余本机运维边界保持禁止；完成判据：`npm run check:spec` 通过且语义与 `proposal.md`/`design.md` 一致
- [x] 1.2 WP1 在 `crates/platform/src/fs.rs` 实现并导出三平台零新依赖的 `available_disk_space_bytes`（含未建子目录回溯与非法路径报错）；完成判据：`cargo test -p auriga-platform --locked` 与 `PLAT-021` 对应单测全部通过且 `crates/platform/Cargo.toml` 零新增外部依赖
- [x] 1.3 WP1 在 `crates/transcript/src/schema.rs` 将 `CURRENT_TRANSCRIPT_SCHEMA_VERSION` 升至 `4`，落地全新建库与 v1/v2/v3 → v4 单事务无损迁移（新增 `compacted_at_ms` 列及索引）及 `user_version > 4` 纯只读零字节拒启；完成判据：`cargo test -p auriga-transcript --locked` 覆盖 `TRNS-019` 全绿通过
- [x] 1.4 WP1 在 `crates/transcript/src/{compaction.rs,store.rs,lib.rs}` 实现 L1 幂等冷态过程折叠（`compact_cold_history`，豁免 L0 与 `cm-*`/附件、跳过活跃脏会话与运行中子代理、清理全局归零 `tz-*` 并推进 `incremental_vacuum`）及只读页级存储账单查询（`query_storage_stats_readonly` / `storage_stats`），并在 `StoredTimelineItem` 与读取路径支持 `compacted_at_ms` 与 `payload_raw_bytes`；完成判据：`cargo test -p auriga-transcript --locked` 覆盖 `TRNS-020`、`TRNS-021` 及零新增 `prepare_cached` 静态守卫全绿通过

## 2. 跨语言协议契约与控制面准入脱敏（WP2）

- [x] 2.1 WP2 在 `crates/contract/src/lib.rs` 纯加法新增 `storage_stats`、`storage_compact_cold` 指令与结果结构、`StorageSoftWarningKind`（含 `Unknown` 兜底）及 `TimelineHistoryItem` 可选折叠元信息字段，同步更新 `clients/packages/contract-client/src/generated/contract.ts` 与前端传输/多节点类型映射及 `clients/tests/contract-types.test.ts` 正反双向类型断言；完成判据：`cargo test -p auriga-contract --locked`、`ts_bindings` 零漂移校验与 `npm --prefix clients run check:static` 全绿通过（满足 `PROT-018`）
- [x] 2.2 WP2 在 `crates/control-plane/src/{ports/snapshot.rs,domain/ops.rs,app/mod.rs}` 新增 `StorageMaintenancePort`、标定两指令为 `CommandDurability::Ephemeral`、实现按 `ConnectionGrant` 放行 `LocalOwner`/`LocalAdmin`/`RemoteClient` 并拒绝 `RemoteNotifier`，且对 `RemoteClient` 强制脱敏隐匿 `native_harness_dirs[*].display_path`；完成判据：`cargo test -p auriga-control-plane --locked` 覆盖四角色权限矩阵、路径脱敏与原有管理指令未放宽断言全绿通过

## 3. 宿主配置、后台自动折叠与 `auri` 诊断维护命令（WP3）

- [x] 3.1 WP3 新增 `crates/host/src/storage_ops.rs` 并适配 `snapshot_adapter.rs`，实现 `<data_dir>/auriga.toml` `[storage]` 解析与边界钳制、已知外部 Harness 原生目录防符号链接循环有界只读扫描、纯提示软水位判定与完整节点账单汇聚；完成判据：`cargo test -p auriga-host --locked` 覆盖配置钳制、防符号链接循环、截断标记与账单汇聚全绿通过
- [x] 3.2 WP3 在 `crates/host/src/runtime.rs` 接入可选后台自动冷态折叠调度（`auto_compact_enabled` 默认 `false`，开启后仅在 `active_sessions == 0` 且无活跃脏会话时触发超期折叠并在停机时随 `CancellationToken` 确定性取消退出）；完成判据：`cargo test -p auriga-host --locked` 覆盖 `DAEM-022` 全部场景全绿通过
- [x] 3.3 WP3 在 `crates/host/src/bin/auri.rs` 扩展 `auri doctor`（在线/离线只读输出存储账单与软水位且缺失快照库时不建库），并新增 `auri storage stats` 与 `auri storage compact` 子命令（在线走 Owner IPC、离线抢占 `host.lock` 安全操作并拒绝锁冲突）；完成判据：`cargo test -p auriga-host --all-features --locked` 覆盖 `DAEM-021`、`DAEM-023` 与 `workspace_dependency_rules` 全绿通过

## 4. 桌面工作台多节点存储账单与一键瘦身界面（WP4）

- [x] 4.1 WP4 新增 `clients/apps/desktop-workbench/src/workbench/{storage-helpers.ts,NodeStoragePanel.tsx}` 与对应样式，并在 `HostOpsPanel.tsx` 与 `DesktopWorkbenchApp.tsx` 挂载本机与 `remote_client` 节点的存储拆解账单、纯提示软水位徽标及带 `ConfirmDialog` 的一键冷态瘦身交互（保持 `remote_client` 零暴露本机运维按钮、`remote_notifier` 不可见存储视图、零 `innerHTML` 与零原生 `<select>`）；完成判据：`npm run check:web`（含 `storage-helpers` 单元测试、边界扫描与 Playwright Chromium + WebKit 双内核 `WKBN-014` 用例）全绿通过

## 5. 集成交付门禁（WP5）

- [ ] 5.1 WP5 固定本地功能分支干净的集成 `commit SHA`，交由不继承开发对话的独立 `tester` 执行全部 `tests.md` 必需验收项与全工程检查，并与双视角独立 `reviewer` 针对同一 `commit SHA` 并行完成交付检视与问题收敛闭环；完成判据：`Plan` `## Code Review` 两道门禁均标 `passed`、全部有效高危闭环、`Verification Results` 摘要真实回填且 `npm run check:spec` 全绿通过

## Workflow follow-up

- 待 `5.1` 集成交付门禁通过后，按 `openspec/config.yaml` 归档原子四步在同一本地收尾提交内完成归档：① 将 5 份增量 `specs/<capability>/spec.md` 同步合入对应 `openspec/specs/<capability>/spec.md`；② 将变更目录移至 `openspec/changes/archive/YYYY-MM-DD-transcript-tiered-compaction-and-storage-ops/` 并补齐相对链接层级；③ 将 `TRNS-019..021`、`PLAT-021`、`PROT-018`、`DAEM-021..023`、`WKBN-014` 同步合入各自 `testing/suites/<capability>/tests.md` 与四列 `## 需求关联` 表并登记 `Source definitions`；④ 运行 `npm run check:spec` 校验全绿并准备 PR 合并以关闭 Issue #268。
