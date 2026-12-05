# Plan

## Execution Model

- **分工模型**：
  - `coder`：在编码前门禁通过后按功能分支开展 `WP1` → `WP2` → `WP3` 顺序开发并完成定向单测与文档同步，锁定本地干净集成 `commit SHA` 后在 `WP4`（集成门禁任务）保持 `- [ ]` 并停手交接；
  - `tester`（独立子会话，不继承 `coder` 对话）：已起草 `tests.md`，后续针对受测 `commit SHA` 执行 `TRNS-011`..`TRNS-018` 与 `DAEM-019`..`DAEM-020` 实测并记录证据至被忽略目录 `testing/runs/transcript-anti-bloat-foundation/`（回填摘要至本文件 `## Verification Results`）；
  - `reviewer`（独立子会话，不继承 `coder` 对话）：承担编码前门禁与集成交付门禁靶向收敛检视（`R1` → 必要时唯一一次 `R2` 冷启动收敛审）。
- **基线状态**：当前处于规划与编码前门禁准备阶段（`main` 基线已完成 `M1`–`M4` 归档，无阻塞未提交修改）；本变更按同一代码树串行合入，无需额外物理隔离工作区。
- **门禁约束**：两道独立门禁——① 编码前门禁（`node testing/suites/verify-suite.mjs --change transcript-anti-bloat-foundation` 与 `npm run check:spec` 通过，且独立 `reviewer` 达成收敛判据标 `passed` 后方允许启动编码）；② 集成交付门禁（绑定同一本地分支干净 `commit SHA`，并行执行独立验收与靶向收敛检视）。

## Parallel Assessment

- **`WP1` → `WP2` → `WP3` 串行推进**：三者均集中修改 `crates/transcript/src/store.rs`、`crates/transcript/src/schema.rs` 与 `crates/transcript/src/lib.rs`，存在密集写范围重叠；按 `WP1`（依赖与 Schema v3 引用基座）→ `WP2`（WP3 截断与 WP2 外置/媒体去重管道）→ `WP3`（WP4 空闲自愈、`control_store` 防线与宿主后台调度）顺序递进合入，避免并发合并冲突与重复返工。
- **阶段内可并行验证**：`WP2` 落地后，`crates/host/src/blob_read.rs` 的 `tz-*` 隔离与 `crates/transcript` 核心外置测试可同步校验；集成阶段 `tester` 实测与 `reviewer` 交付检视针对同一受测 `commit SHA` 并行执行。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | 准入静态编译 `zstd` 与 `base64`，升级 `transcript.db` 至 v3 并实现 v1/v2 单事务无损迁移、`session_blob_refs` CAS 引用计数及安全硬删除 | none | coder | `Cargo.toml`, `Cargo.lock`, `docs/dependencies.md`, `crates/transcript/Cargo.toml`, `crates/transcript/src/schema.rs`, `crates/transcript/src/store.rs`, `crates/transcript/src/error.rs`, `crates/transcript/src/lib.rs` | `zstd`/`base64` 依赖锁定与合规说明登记、Schema v3 建库与迁移回填、基于 `session_blob_refs` 的多会话共享安全硬删与单测 | `cargo test -p auriga-transcript --locked`、`cargo test -p auriga-host --test workspace_dependency_rules --locked` |
| WP2 | 落地 WP3 单条目 UTF-8 安全 Head+Tail 截断与 WP2 内联光栅图 Base64 去重（`cm-*`）、下行文本 Zstd 透明外置（`tz-*`）、流式限长解压还原及 `blob_read.rs` `tz-*` 外部隔离 | WP1 | coder | `crates/transcript/src/compaction.rs`, `crates/transcript/src/store.rs`, `crates/transcript/src/blob.rs`, `crates/transcript/src/lib.rs`, `crates/host/src/blob_read.rs`, `crates/host/tests/` | `compaction` 截断与媒体提取模块、跨批合并外置与旧 `tz-*` 垃圾清理、只读流式限长解码与降级预览、`read_blob_range_from_dir` `tz-*` 隔离及单测 | `cargo test -p auriga-transcript --locked`、`cargo test -p auriga-host blob_read --locked` |
| WP3 | 落地 WP4 `TranscriptStore::run_idle_maintenance` 有界微步空闲自愈、写路径零 `prepare_cached` 静态守卫，并接入 `HeadlessHost` `active_sessions == 0` 周期调度与停机取消 | WP2 | coder | `crates/transcript/src/store.rs`, `crates/control-plane/src/app/mod.rs`, `crates/host/src/runtime.rs`, `crates/host/src/control_store.rs`, `crates/host/tests/` | `IdleMaintenanceReport` 有界 `incremental_vacuum` 与 `wal_checkpoint(TRUNCATE)`、大绑定防缓存源码测试与 `HeadlessHost` 空闲周期调度集成测试 | `cargo test -p auriga-transcript --locked`、`cargo test -p auriga-host --locked` |
| WP4 | 固定受测本地集成 `commit SHA`，完成独立 `tester` 全套验收与独立 `reviewer` 交付收敛检视，回填摘要并勾选门禁任务 | WP1, WP2, WP3 | tester, reviewer | `openspec/changes/transcript-anti-bloat-foundation/plan.md`, `openspec/changes/transcript-anti-bloat-foundation/tasks.md` | 运行 `TRNS-011`..`TRNS-018`、`DAEM-019`..`DAEM-020` 与全量工程校验并完成 `R1` / `R2` 检视闭环（日志存入反引号目录 `testing/runs/transcript-anti-bloat-foundation/`） | `npm run check:spec`、`npm run check:rust`、`cargo deny check` |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 建立 `zstd` 依赖、v3 Schema 与 `session_blob_refs` 底层契约，无前置依赖 | `cargo test -p auriga-transcript --locked` 与 `workspace_dependency_rules` |
| 2 | WP2 | 在 v3 列与引用表之上接入截断、媒体去重、Zstd 外置及 `blob_read.rs` 隔离，写范围重叠 `store.rs` | `cargo test -p auriga-transcript --locked`、`cargo test -p auriga-host --locked` |
| 3 | WP3 | 依赖外置正文、脏表与活跃状态衔接空闲维护与宿主调度，避免与 WP2 并发改写 `store.rs` | `cargo test -p auriga-transcript --locked`、`cargo test -p auriga-host --locked` |
| 4 | WP4 | 锁定前序全部代码与入库测试的单一干净 `commit SHA` 执行独立验收与交付门禁 | `npm run check`、`cargo deny check`（可用时） |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `node testing/suites/verify-suite.mjs --change transcript-anti-bloat-foundation` & `npm run check:spec`（仓库根目录） | 退出码 `0`：全仓 OpenSpec 结构、`tests.md` 四列 100% 映射、全局 ID 唯一性与 `plan`/`tasks` 双向绑定全部通过 |
| PV2 | `cargo test -p auriga-transcript --locked`（仓库根目录） | 覆盖 `TRNS-011`..`TRNS-018` 与全部既有 `TRNS-001`..`TRNS-010` 回归用例，零失败、零被忽略核心断言 |
| PV3 | `cargo test -p auriga-host --locked` & `cargo test -p auriga-control-plane --locked`（仓库根目录） | 覆盖 `DAEM-019`、`DAEM-020`、`workspace_dependency_rules` 依赖方向门禁及宿主回归测试全绿 |
| PV4 | `npm run check:rust` & `cargo deny check`（仓库根目录） | 全工作区 `--all-targets --all-features --locked` `fmt`/`clippy -D warnings`/`test`/`doc` 全绿，且 `cargo deny check` 验证 `zstd`/`zstd-sys` 静态编译无 GPL 传染许可或安全通告违规 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁（方案、规格、用例与计划） | 独立 `reviewer`（R1；若存在高危再启不继承 R1 的 R2 冷启动收敛审） | `[Lens-Platform]`（三平台 `zstd` 静态编译禁用 `pkg-config` 与 `cargo-deny` BSD-3-Clause 合规）；`[Lens-Contract]`（Schema v3 单事务迁移、UTF-8 边界 Head+Tail 与 L0 免截断、`tz-*`/`cm-*` 语义与 `StoredTimelineItem` 兼容）；`[Lens-Security]`（SVG/主动载荷与假魔数拦截、流式解压炸弹上限、`tz-*` 外部端点隔离、CAS 引用计数防误删、写路径零 `prepare_cached` 与宿主取消安全） | `verify-suite.mjs` 与 `npm run check:spec` 通过，且 R1（或 R1 -> R2）零未闭环 `blocker`/`major` | passed | `R1 -> R2 (patch-closed)`：R1 关闭 `PRE-F1`/`PRE-F2`/`PRE-F3`；R2 冷启动审走出口 ② 提出 `R2-PRE-F1` 经 `design.md` & `tests.md` 修复并由 R2 同会话增量复核关闭，放行编码 |
| 集成交付门禁（受测 `commit SHA` 实装与验收） | 独立 `reviewer`（不继承 `coder` 对话） | `[Lens-Platform]`、`[Lens-Contract]`、`[Lens-Security]`：核查受测 `commit SHA` `git diff`、`zstd` 无 `pkg-config` 与 `docs/dependencies.md` 同步、v1/v2→v3 迁移与防降级、解压上限/假魔数/路径穿越负向测试真实性与防假阳性、并发 `SQLITE_BUSY` 与停机进程/任务清理 | 全部必需验收用例通过且有效高危问题完成两步收敛闭环 | passed | `R1 (clean-pass)`：针对干净集成快照 `930d28c396779632f0e94cd5063462432fd064a4` 完成全量 `[Lens-Platform]`/`[Lens-Contract]`/`[Lens-Security]` 与测试防假阳性检视，结论 `0 findings / passed`（无新增 `blocker`/`major`/`minor`），与独立 `tester` 全部通过结论互证闭环 |

## Main E2E

```yaml
mode: required
```

- **真实入口与边界**：本变更不新增或改动前端界面与外部线协议帧，端到端验收聚焦无头守护宿主 `HeadlessHost` 装配真实 `SqliteControlStore`、`TranscriptStore`（含真实 `zstd` 与 `rusqlite`）、确定性模拟 ACP stdio 子进程与共享 `Blob` 下行读取（含远程网关 `/api/access/v1/blobs/<blob_id>` 端点）完成 `DAEM-019` 与 `DAEM-020`；全部运行期数据与日志隔离于临时 `--data-dir` 与 `--log-dir`，停机时强制校验 `CancellationToken` 退出、`host.lock` 释放及受管进程树 PID 归零并清除临时目录。

## Risks

- **`zstd-sys` 三平台 C 工具链编译与 `cargo-deny` 许可判定风险** → 根 `Cargo.toml` 显式关闭 `default-features` 与 `pkg-config`，并在 `WP1` 阶段即跑通本地 `cargo build` 与 `cargo deny check`（验证 `BSD-3-Clause` 识别）。
- **流式高频更新产生大量中间外置 `tz-*` 文件残留** → 同锚点跨批更新更换 `payload_blob_id` 时同事务校验旧 `tz-*` 在本会话与全局引用是否归零，立即删除无引用行与磁盘文件。
- **跨批 `Append` 先外置后继续追加的数据丢失或乱码风险** → 当旧过程条目存在 `payload_blob_id` 时（无论是否已触发截断）先限长流式解压旧正文与增量拼接后再评估截断（异常则降级回退行内预览），且 Head+Tail 截断严格对齐 `floor_char_boundary` / `ceil_char_boundary`。
- **空闲检查点与只读分页查询并发遇 `SQLITE_BUSY`** → 专用写线程在 `active_dirty_sessions` 与批队列均为空时才尝试 `wal_checkpoint(TRUNCATE)`，遇只读锁返回 `wal_busy = true` 优雅退避，不报错也不阻塞只读查询。

## Handoff

- **编码前交接约束**：编码实施须在独立的 `coder` 对话上下文中进行（不得沿用起草 `tests.md` 的 `tester` 会话）；启动前须确认 `## Code Review` 编码前门禁行 `Status` 为 `passed`。
- **集成交付交接结论（`WP4` 门禁闭环）**：
  - 受测分支与干净集成 `commit SHA`：`feat/transcript-anti-bloat-foundation` @ `930d28c396779632f0e94cd5063462432fd064a4`；
  - 变更范围：`Cargo.toml`、`Cargo.lock`、`docs/dependencies.md`、`crates/transcript/`（`Cargo.toml`、`schema.rs`、`blob.rs`、`compaction.rs`、`store.rs`、`lib.rs` 及 `tests/`）、`crates/control-plane/src/app/mod.rs`、`crates/host/`（`blob_read.rs`、`runtime.rs` 及 `tests/transcript_anti_bloat_host.rs`）；
  - 独立验收与检视结果：不继承开发对话的独立 `tester` 与独立 R1 `reviewer` 均基于 `930d28c396779632f0e94cd5063462432fd064a4` 并行完成 `PV1`–`PV4`、`TRNS-011`..`TRNS-018`、`DAEM-019`..`DAEM-020` 实测及三大 `[Lens-*]` 交付检视，均获通过；本纯文档收尾提交零产品/测试代码与构建配置改动，直接沿用原受测集成 `commit SHA` 结论（无跨复发三次需晋升 `docs/governance/hard-rules.md` 的 `docs/governance/pitfalls.md` 条目）。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| PRE-F1 | R1 pre-code reviewer (`[Lens-Contract]`) | major | planning-snapshot | `design.md` 仅在“尚未截断”时还原旧 `tz-*`，而默认与测试配置下已截断条目同时走 `tz-*` 外置，跨批 `Append` 会将 `old_text` 退化为 1024B 预览并丢失 40% 锁定头部；且未定义读取旧 `tz-*` 失败降级及配置调小时的尾部边界兜底 | planning-r1-fix | closed | R1 增量复核确认 `design.md` 与 `tests.md` (`TRNS-013`) 修复闭环且无副作用 |
| PRE-F2 | R1 pre-code reviewer (`[Lens-Security]`) | major | planning-snapshot | `stage_ephemeral_blob` 未拒绝 `tz-` / `cm-` 内部保留前缀，客户端可预占投毒并在租约过期后导致 CAS 对象被删；内部去重跳过写盘未校验 `is_ephemeral == 0` 与元数据一致 | planning-r1-fix | closed | R1 增量复核确认 `design.md`、`specs/session-transcript/spec.md` 与 `tests.md` (`TRNS-014`) 修复闭环且无副作用 |
| PRE-F3 | R1 pre-code reviewer (`[Lens-Contract]`) | minor | planning-snapshot | `design.md` 误写 `HostRuntimeConfig`（实为 `HeadlessHostConfig`），`StoredTimelineItem` 扩展方式不够明确，迁移回填需过滤空串 `root_session_id` 并区分 `skip_reason` | planning-r1-fix | closed | R1 增量复核确认 `design.md` 修复关闭 |
| R2-PRE-F1 | R2 cold-start reviewer (`[Lens-Contract]` / `[Lens-Security]`) | major | planning-r1-fix | `design.md` 仅以 `max_decompress_bytes` 限制全部条目，导致超出该值但合法的 L0 免截断长正文（如配置 `max_item_persist_bytes = max_decompress_bytes = 4096` 写入 `8192 B` `AssistantMessage`）在读回时回退为 `1024 B` 预览且跨批 `Append` 静默销毁先前已落盘的 L0 正文 | planning-r2-fix | closed | R2 同会话增量复核确认 `design.md` 有效上限边界与 `tests.md` (`TRNS-013`/`TRNS-016`) 修复闭环且无新涟漪 |

## Verification Results

- 受测版本：`feat/transcript-anti-bloat-foundation` @ `930d28c396779632f0e94cd5063462432fd064a4`
- 执行者与环境：独立 `tester` 子会话（不继承开发对话）；`Microsoft Windows NT 10.0.26300.0`、`rustc 1.98.1`、`cargo 1.98.1`、`node v22.20.0`、`cargo-deny.exe`、`CARGO_TARGET_DIR=D:\Project\Auriga\.target-wt`；原始日志 ``testing/runs/transcript-anti-bloat-foundation/wp4-tester-930d28c3.log``
- 验证命令及退出码：
  - `node testing/suites/verify-suite.mjs --change transcript-anti-bloat-foundation`（`PV1`）：退出码 `0`（`implementation-ready`, `10 cases`）
  - `npm run check:spec`（`PV1`）：退出码 `0`（`14` 活跃 + `13` 归档变更、`12` 个持久套件 `155 cases, 116/116 scenarios mapped` 全部通过）
  - `cargo test -p auriga-transcript --locked`（`PV2`）：退出码 `0`（`24 passed, 0 failed, 0 ignored`：单元 `5` + `anti_bloat_foundation` `8` + `transcript_integration` `11`）
  - `cargo test -p auriga-host --locked` & `cargo test -p auriga-control-plane --locked`（`PV3`）：退出码 `0`（`auriga-host` `82 passed, 0 failed, 7 ignored` 含 `transcript_anti_bloat_host` `3` 与 `workspace_dependency_rules` `8`；`auriga-control-plane` `60 passed` 含 `13` compile-fail）
  - `npm run check:rust`（`PV4`）：退出码 `0`（`build:web`、`fmt --check`、`clippy --workspace --all-targets --all-features --locked -- -D warnings`、`test --workspace --all-targets --all-features --locked`、`test --workspace --doc --locked` 全绿）
  - `cargo deny check`（`PV4`）：退出码 `0`（`advisories ok, bans ok, licenses ok, sources ok`，验证 `zstd`/`zstd-sys` `BSD-3-Clause` 许可与供应链合规）
  - `cargo tree -p auriga-transcript -f "{p} [{f}]" --locked`（`PV4`）：退出码 `0`（确认 `zstd v0.14.5 []` → `zstd-safe v8.4.0 [alloc,std]` → `zstd-sys v2.2.0+zstd.1.6.0 [std]`，零开启 `pkg-config` / `zstdmt`）

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| TRNS-011 | 独立 `tester` | `930d28c396779632f0e94cd5063462432fd064a4` | pass | `trns_011_v3_fresh_v1_v2_migration_and_newer_schema_protection` 通过：覆盖全新 v3、v1/v2 单事务无损迁移回填及 v4/v99 只读拒启且 SHA-256 零变动、无 `-wal`/`-shm` 生成 |
| TRNS-012 | 独立 `tester` | `930d28c396779632f0e94cd5063462432fd064a4` | pass | `trns_012_atomic_blob_traversal_shared_cas_refcount_and_hard_delete` 通过：覆盖 `put_blob`/`read_blob_range`、7 种路径穿越拒绝、过期临时与 `.tmp-*` 清理、多会话共享 CAS 删甲留乙再删乙归零硬删 |
| TRNS-013 | 独立 `tester` | `930d28c396779632f0e94cd5063462432fd064a4` | pass | `trns_013_config_bounds_sliding_head_tail_truncation_and_l0_preservation` 通过：覆盖 7 种非法配置拒启、UTF-8 多字节+Emoji 40%+60% 单批/跨批滑动截断、旧 `tz-*` 丢失降级、L0 免截断保真与纯行内边界 |
| TRNS-014 | 独立 `tester` | `930d28c396779632f0e94cd5063462432fd064a4` | pass | `trns_014_inline_raster_dedup_reject_active_payloads_and_reserved_prefixes` 通过：覆盖 PNG/JPEG/GIF/WebP 提取去重（`cm-*`）、SVG/HTML/XML/假魔数拒绝及 `stage_ephemeral_blob`/临时写入拒绝 `cm-`/`tz-` 保留前缀 |
| TRNS-015 | 独立 `tester` | `930d28c396779632f0e94cd5063462432fd064a4` | pass | `trns_015_zstd_offload_compact_preview_transparent_read_and_obsolete_cleanup` 通过：覆盖 `tz-*` Zstd 外置、`<= 1024 B` 预览、分页透明还原、跨批更新清理无引用旧 `tz-*` 且保留跨会话共享对象 |
| TRNS-016 | 独立 `tester` | `930d28c396779632f0e94cd5063462432fd064a4` | pass | `trns_016_bounded_decompress_bomb_protection_and_degraded_preview` 通过：覆盖同页 128 KiB Zstd 炸弹、缺失/损坏/非法 UTF-8 降级预览且不 OOM、不阻断同页其余正常记录还原 |
| TRNS-017 | 独立 `tester` | `930d28c396779632f0e94cd5063462432fd064a4` | pass | `trns_017_idle_maintenance_skips_dirty_vacuums_bounded_truncates_wal_and_handles_busy` 通过：覆盖 `pending_batch`/`active_dirty_sessions` 跳过、有界微步回收、`wal_checkpoint(TRUNCATE)` 与并发只读锁 `wal_busy` 退避及恢复 |
| TRNS-018 | 独立 `tester` | `930d28c396779632f0e94cd5063462432fd064a4` | pass | `trns_018_no_prepare_cached_static_guard_zstd_features_and_large_bindings`、`trns_018_control_store_large_bindings_regression`、`workspace_dependency_rules` 与 `cargo deny check` 通过：零 `prepare_cached`、静态 `zstd` 及 70 KB 连续 36 轮写入全绿 |
| DAEM-019 | 独立 `tester` | `930d28c396779632f0e94cd5063462432fd064a4` | pass | `daem_019_headless_host_idle_maintenance_skips_active_runs_idle_and_cancels_on_shutdown` 通过：真实 `HeadlessHost` + mock ACP 活跃跳过、卸载归零后自动回收与停机锁释放/PID 归零 |
| DAEM-020 | 独立 `tester` | `930d28c396779632f0e94cd5063462432fd064a4` | pass | `daem_020_blob_endpoint_allows_cm_range_and_isolates_internal_tz` 通过：直调共享读取器与 TLS 1.3 `/api/access/v1/blobs/*` 验证 `cm-*` `200`/`206`/`416`、`tz-*` `404` 隔离及 `..%2F` `400` |

- 未执行项与已知限制：`PV1`–`PV4` 及 10 条核心验收用例均已实际执行并通过（无 `not-run` 必需项）；本次实测运行于 Windows 10/11（`x86_64-pc-windows-msvc`）单平台，macOS/Linux 编译与运行期验证由三平台 CI 覆盖（依赖方向门禁 `workspace_dependency_rules` 与静态 `zstd` 特性已于本地核实）；既有无关 `#[ignore]` 用例（真实外部探针、物理 TPM 与 Release 基线）按仓规保持跳过。
- 问题关闭依据：`PRE-F1`、`PRE-F2`、`PRE-F3` 与 `R2-PRE-F1` 均于编码前门禁闭环；集成交付门禁独立 `tester` 与 R1 `reviewer` 均无新增缺陷。
