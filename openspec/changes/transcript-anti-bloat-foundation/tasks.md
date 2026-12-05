# Tasks

## 1. WP1 依赖准入、Schema v3 迁移与 CAS 引用计数安全硬删

- [x] 1.1 WP1 在根 `Cargo.toml`、`Cargo.lock` 与 `crates/transcript/Cargo.toml` 准入静态编译 `zstd`（关闭默认特性及 `pkg-config`）与 `base64`，并同步登记 `docs/dependencies.md` 边界说明；完成判据：`cargo test -p auriga-host --test workspace_dependency_rules --locked` 与 `cargo deny check`（本机可用时）验证通过且不破坏无头零 GUI 与 `auriga-transcript` 依赖方向。
- [x] 1.2 WP1 在 `crates/transcript/src/schema.rs` 将 `CURRENT_TRANSCRIPT_SCHEMA_VERSION` 升至 `3`，实现全新 v3 建库、`v1 -> v3` / `v2 -> v3` 单事务无损迁移、`session_blob_refs` 回填及高版本（`> 3`）纯只读零字节拒启保护，并编写对应单元测试；完成判据：`TRNS-011` 对应测试全部通过，v1/v2 历史无丢失且高版本库 SHA-256 零变动、无 `-wal`/`-shm` 生成。
- [x] 1.3 WP1 升级 `crates/transcript/src/store.rs` `claim_for_session`、`put_blob` 与 `delete_session_hard` 为基于 `session_blob_refs` 的多会话共享引用计数安全硬删除，并补充单元测试；完成判据：`TRNS-012` 对应测试通过，多会话共享 CAS 对象删甲不伤乙、引用归零后精确删表行与物理文件并触发增量回收。

## 2. WP2 防爆截断、内联媒体去重、Zstd 外置与下行安全隔离

- [x] 2.1 WP2 新增 `crates/transcript/src/compaction.rs` 并在 `TranscriptStoreConfig` 实施最小下限校验，落地 `ToolCall`/`ReasoningBlock`/`Unknown` 的 UTF-8 安全 Head+Tail（40%+60%）单批与跨批滑动截断及 L0 核心对话免截断保护，并编写对应单元测试；完成判据：`TRNS-013` 对应测试全部通过，截断前后字界合法、`truncated_bytes` 精确累计且 `UserPrompt`/`AssistantMessage` 零截断。
- [x] 2.2 WP2 实现下行安全光栅图（PNG/JPEG/GIF/WebP）Base64 提取、魔数二次核验与 `cm-<32 hex>` 原字节 CAS 去重落盘及主动载荷（SVG/HTML/XML）/假魔数拒绝逻辑，并编写对应单元测试；完成判据：`TRNS-014` 对应测试全部通过，同图跨会话物理文件仅存一份且负向载荷零提取。
- [x] 2.3 WP2 实现超阈值下行文本 `tz-<32 hex>` Zstd 透明外置（含 `<= 1024 B` 行内紧凑预览、跨批更新旧 `tz-*` 垃圾清理）、只读分页流式限长解码防解压炸弹与异常降级预览，以及 `crates/host/src/blob_read.rs` `tz-*` 隔离拒绝与 `cm-*` 206 Range 放行，同步更新对应文档注释与测试；完成判据：`TRNS-015`、`TRNS-016`、`DAEM-020` 对应单测/集成测试全部通过。

## 3. WP3 空闲微步自愈、大绑定防线与宿主后台调度

- [x] 3.1 WP3 在 `crates/transcript/src/store.rs` 实现 `TranscriptStore::run_idle_maintenance` 有界微步空闲自愈（活跃脏表/待刷跳过、有界 `PRAGMA incremental_vacuum`、`PRAGMA wal_checkpoint(TRUNCATE)` 与 `SQLITE_BUSY` 优雅退避），并补充 `crates/transcript/src/` 与 `crates/host/src/control_store.rs` 零 `prepare_cached` 静态源码守卫及 `> 64 KiB` 连续大绑定回归测试；完成判据：`TRNS-017` 与 `TRNS-018` 全部通过。
- [x] 3.2 WP3 在 `crates/control-plane` 与 `crates/host/src/runtime.rs` 为 `HeadlessHost` 接入 `active_sessions == 0` 冷却周期空闲自愈调度（受 `CancellationToken` 监管、五步停机确定性退出），并新增/更新宿主端到端集成测试及实现说明；完成判据：`DAEM-019` 及全量 `cargo test -p auriga-transcript --locked`、`cargo test -p auriga-host --locked` 全部通过。

## 4. WP4 集成验收与独立交付检视

- [ ] 4.1 WP4 在开发任务（`1.x`–`3.x`）全部勾选并提交干净本地功能分支集成 `commit SHA` 后，交接不继承开发对话的独立 `tester` 与独立 `reviewer` 并行完成 `TRNS-011`..`TRNS-018` / `DAEM-019`..`DAEM-020` 与 `PV1`–`PV4` 验收及 `R1`/`R2` 交付收敛检视；完成判据：全部必需测试与工程门禁通过、有效高危问题闭环、精简摘要写入 `plan.md` `## Verification Results` 且 `## Code Review` 集成交付门禁标为 `passed`。

## Workflow follow-up

- 待 `WP4` 集成交付门禁通过并完成纯文档收尾后，按 `openspec/config.yaml` 归档原子四步在同一本地提交内收尾（本节严禁出现 checkbox）：① 同步 `specs/session-transcript/spec.md` 与 `specs/host-daemon/spec.md` 至 `openspec/specs/` 长期规格 → ② 将变更目录移至 `openspec/changes/archive/YYYY-MM-DD-transcript-anti-bloat-foundation/` 并修正相对链接层级 → ③ 将 `TRNS-011`..`TRNS-018` 并入 `testing/suites/session-transcript/tests.md`、`DAEM-019`..`DAEM-020` 并入 `testing/suites/host-daemon/tests.md` 并更新各自 `Stable IDs`、`Source definitions` 与四列 `## 需求关联` 表 → ④ 运行 `npm run check:spec` 确认全绿。
