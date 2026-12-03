# Plan

## Execution Model

- 执行：主执行者统筹，`coder` 按工作包顺序推进并完成子包自测与文档同步；集成阶段绑定本地功能分支干净 Git `commit SHA`，由不继承开发对话的独立 `tester` 与独立 `reviewer` 并行验收与检视。
- 隔离：编码前门禁与集成交付门禁的 `tester` / `reviewer` 均使用不继承 `coder` 对话的独立子会话；`WP1`~`WP4` 在本地功能分支 `feat/m2-lifecycle-external-backup` 串行推进以避免 `crates/contract`、`crates/control-plane` 与 `crates/host` 跨包写冲突。
- 门禁：收敛为两道独立门禁——① 编码前门禁（`node testing/suites/verify-suite.mjs --change m2-lifecycle-external-backup` 与 `npm run check:spec` 通过后，独立 `reviewer` 双视角一次性合审 6 份产物并在 `## Code Review` 标为 `passed`）；② 集成交付门禁（绑定受测 `commit SHA`，独立 `tester` 实测验收 + 独立 `reviewer` 双视角交付检视与受控两步收敛）。

## Parallel Assessment

- `WP1`（`crates/contract` / `clients/packages/contract-client` / `crates/harness-driver` / `crates/transcript`）定义跨包契约、ACP 方法与水位结构；`WP2`（`crates/control-plane`）消费 `WP1` 契约与端口接口；`WP3`（`crates/host` 核心实现）消费 `WP1` 与 `WP2`；`WP4`（`crates/host/tests/` 端到端集成与 Release 基线）消费 `WP1`~`WP3`。因存在强顺序依赖且共享同一 Rust 工作区锁文件，采用单分支 `WP1 → WP2 → WP3 → WP4 → WP5` 串行推进。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | 扩展 `auriga-contract`（7 类新强类型指令与 `SessionSummary.archived`）、同步 `wire_samples.json` 与 `contract.ts` 并更新 `@auriga/contract-client` 端口测试；扩展 `auriga-harness-driver`（`session/list`、`session/delete` 与 `-32601`）；扩展 `auriga-transcript` `TranscriptWatermark.next_turn_index`（`PROT-013`、`ACP-010`、`TRNS-010`、`SC2`、`SC5`） | none | coder | `crates/contract/`, `clients/packages/contract-client/`, `clients/tests/`, `crates/harness-driver/`, `crates/transcript/` | 新增 7 指令契约、TS 绑定、ACP 列表/删除及快照轮次恢复水位与单测 | `cargo test -p auriga-contract --locked && npm run check:web && cargo test -p auriga-harness-driver --locked && cargo test -p auriga-transcript --locked` |
| WP2 | 扩展 `auriga-control-plane` 端口（`ControlStore` v4 方法、`HarnessPort` 外部会话与删除、`SnapshotWatermark::next_turn_index`、`SnapshotWriteSink::delete_session_hard`）、`domain::ops` 持久分类、`SessionHub` 两阶段防 TOCTOU 空闲定时卸载与透明 `session/resume` 唤醒、外部会话自动登记与 `SessionStreamEvent::Deleted` 联动（`CSTR-007`、`SESS-014`~`SESS-018`、`SC1`~`SC3`） | WP1 | coder | `crates/control-plane/` | 完整控制面空闲卸载、外部会话编排、硬删除与假 Harness 并发测试（含 Red Check） | `cargo test -p auriga-control-plane --locked && cargo test -p auriga-control-plane --doc --locked` |
| WP3 | 落地 `SqliteControlStore` v3→v4 迁移与在线导出；`HostSnapshotWriteAdapter` FIFO 序列化 `delete_session_hard` 并映射 `next_turn_index`；`HostHarnessAdapter` 短连接外部列表/预览/删除；`crates/host/src/backup.rs`、`HeadlessHost` 节点锚点及 `auri backup create/verify/restore` CLI（`CSTR-007`、`DAEM-010`、`DAEM-011`、`SC2`~`SC4`） | WP2 | coder | `crates/host/Cargo.toml`, `crates/host/src/` | 宿主 SQLite v4、一致性单文件备份包、强制终端交互恢复与同机/跨机身份策略（`crates/host/Cargo.toml` 仅增补工作区已准入的 `sha2.workspace = true`，`Cargo.lock` 零新增依赖） | `cargo test -p auriga-host --lib --bins --test workspace_dependency_rules --locked` |
| WP4 | 扩展 `mock_acp_harness.rs` 支持 `session/list`/`session/load`/`session/resume` 计数/`session/delete`；新增 `m2_lifecycle_external_backup.rs` 端到端集成测试（含 `auri backup` 非交互拒启与全链路脱敏断言）及独立 `#[ignore]` Release 内存/卸载基线 `DAEM-012`（`SESS-014`~`SESS-018`、`DAEM-010`~`DAEM-012`、`SC1`~`SC6`） | WP3 | coder | `crates/host/tests/` | 全量 M2-3 端到端集成测试集与独立 Release 每会话内存 ≤ 5 MB 基准测试 | `npm run check && npm run build:rust` 与 `PV7` |
| WP5 | 固定本地功能分支干净集成 `commit SHA`，交独立 `tester` 与独立 `reviewer` 并行验收与双视角检视，闭环全部发现并完成纯文档收尾与原子四步归档（`PROT-013`、`ACP-010`、`TRNS-010`、`CSTR-007`、`SESS-014`~`SESS-018`、`DAEM-010`~`DAEM-012`） | WP1, WP2, WP3, WP4 | tester & reviewer | `openspec/changes/m2-lifecycle-external-backup/plan.md`, `openspec/changes/m2-lifecycle-external-backup/tasks.md` | 绑定 `commit SHA` 的 `Verification Results` 摘要、门禁 `passed` 与原子归档 | `npm run check:spec`、`npm run check`、`npm run build:rust` 与 `PV7` |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 首先冻结新增 7 指令契约、TS 类型同步、ACP 驱动方法与快照水位结构 | `cargo test -p auriga-contract --locked && npm run check:web && cargo test -p auriga-harness-driver --locked && cargo test -p auriga-transcript --locked` |
| 2 | WP2 | 消费 `WP1` 契约扩展控制面端口、`SessionHub` 空闲卸载与硬删除编排 | `cargo test -p auriga-control-plane --locked && cargo test -p auriga-control-plane --doc --locked` |
| 3 | WP3 | 在 `auriga-host` 落地 v4 SQLite 迁移、适配器、`backup.rs` 与 `auri backup` CLI | `cargo test -p auriga-host --lib --bins --test workspace_dependency_rules --locked` |
| 4 | WP4 | 落地 Mock ACP 扩展与全链路端到端集成测试及 `DAEM-012` Release 内存基线 | `npm run check && npm run build:rust` 与 `PV7` |
| 5 | WP5 | 所有代码提交至干净 `commit SHA` 后执行独立门禁验收、双视角审阅与原子归档 | `npm run check:spec && npm run check && npm run build:rust` 与 `PV7` |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `npm run check:spec`（仓库根目录） | OpenSpec 增量结构、四列映射覆盖率、相对链接与 `verify-suite.mjs` 0 错误通过 |
| PV2 | `cargo test -p auriga-contract --locked && npm run check:web && cargo test -p auriga-harness-driver --locked && cargo test -p auriga-transcript --locked`（仓库根目录） | `PROT-013`、`ACP-010`、`TRNS-010`、TS 契约同步与边界检查全部通过 |
| PV3 | `cargo test -p auriga-control-plane --locked && cargo test -p auriga-control-plane --doc --locked`（仓库根目录） | `CSTR-007`（内存实现）、`SESS-014`~`SESS-018`、四层单向门禁及全部 `compile_fail` doctests 通过 |
| PV4 | `cargo test -p auriga-host --lib --bins --test workspace_dependency_rules --locked`（仓库根目录） | `CSTR-007`（SQLite v4）、`DAEM-010`~`DAEM-011` 单测与 7-Crate 依赖方向门禁通过 |
| PV5 | `cargo test -p auriga-host --test m2_lifecycle_external_backup --locked`（仓库根目录） | `SESS-014`~`SESS-018` 与 `DAEM-010`~`DAEM-011` 全链路集成测试（含真实 `auri` CLI 非交互拒启）全部通过 |
| PV6 | `npm run check && npm run build:rust`（仓库根目录） | 全仓 `check:spec`、`check:web`、`rustfmt`、`clippy -D warnings`、工作区全量单测/集成/文档测试及二进制构建通过 |
| PV7 | `cargo build --release -p auriga-host --locked && cargo test --release -p auriga-host --test m2_lifecycle_external_backup -- --ignored m2_3_baseline_ --test-threads=1 --nocapture`（仓库根目录） | `DAEM-012` Release 串行实测：多活跃主会话每会话额外宿主内存均值 ≤ `5 MB` 且缩时自动卸载与无感恢复正常通过 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁（方案与用例靶向审阅） | 独立 reviewer（R1 Tech/Sec `e2cd31c7` + Spec/QA `2b27648b` + R2 冷启动 `cd6a258d`） | `[Lens-Platform]` `[Lens-Contract]` `[Lens-Security]` `[Lens-Governance]` 空闲定时与并发唤醒防 TOCTOU、硬删除 FIFO 排空顺序、v4 SQLite 迁移回滚、备份包长度硬上限与非交互终端确认门禁、外部会话零落库与进程归零、`tests.md` 覆盖与防假阳性 | `verify-suite.mjs --change m2-lifecycle-external-backup` 与 `npm run check:spec` 通过且达成受控两步收敛放行判据 | passed | `R1 -> R2 (clean-pass)`：R1 双视角检出 3 blocker / 8 major / minor 全部修正并经原 R1 核销关闭；冷启动 R2 (`cd6a258d`) 裁定出口 ① `0 findings / clean-pass` 放行编码 |
| 集成交付门禁（绑定集成 Commit SHA） | 独立 reviewer（R1 Tech/Sec `63dd3140` + Spec/QA `f495b3ad` + R2 冷启动 `2b2edbf4`） | `[Lens-Platform]` `[Lens-Contract]` `[Lens-Security]` `[Lens-Governance]` 受测 `commit SHA` 全量 `git diff`、依赖零新增、进程树与句柄清理、Red Check 证据、Release 内存基线实测与 `Verification Results` 真实性 | 全部有效高危问题在新 commit 达成两步收敛闭环 | passed | `R1 (a8540159) -> Fix (86332f25) -> R2 (2b2edbf4 clean-pass)`：R1 检出 0 P0 / 4 P1 / P2 与测试补强全部修复闭环；冷启动 R2 核销通过 |

## Main E2E

```yaml
mode: required
```

- **真实入口**：经 `InProcessProtocolClient`（`LocalOwner`）与 `LocalOwnerStream`（`LocalAdmin`）驱动真实 `HeadlessHost`（装配真实 `SqliteControlStore` v4、`TranscriptStore` 与 `HostHarnessAdapter`）拉起跨进程模拟 ACP 子进程验证空闲卸载/唤醒、外部会话浏览/恢复及级联硬删除；通过真实 `auri` 二进制（`backup create | verify | restore`）完成在线/离线备份与非交互拒恢复，并结合 `restore_backup_with_terminal` 验证交互确认与同机/跨机恢复分支；`DAEM-012` 在 Release 模式下串行采集 `sample_process_metrics` 验证每活跃主会话额外宿主内存 ≤ `5 MB`。
- **数据隔离与清理验证**：全部自动化测试使用独立临时 `--data-dir`、`--log-dir`、隔离临时工作区与独立 `node_key.anchor`，绝不触碰用户默认数据目录或 `~/.codex` / `~/.pi`；用例结束时核验受管进程 PID 归零、SQLite 写线程退出与临时目录清理。

## Risks

- **空闲定时器与并发 `Prompt` 竞争**：通过 `actor_instance_id` 唯一身份比对 + `TryIdleShutdown` 串行邮箱二次核验 + `SessionHub` 通道关闭重试消除竞争，并在控制面单测中以并发测试直接验证。
- **硬删除与异步展示快照队列竞态**：`HostSnapshotWriteAdapter` 将 `DeleteSessionHard` 并入同一 FIFO 写入队列并等待先发帧全部落盘后再删库清文件，防止删除后出现残留回写。
- **备份恢复后原 `control.db` 伴生 WAL 干扰**：离线恢复替换 `control.db` 前明确先在临时库完成 `checkpoint` 并清除目标目录既有 `control.db-wal` / `control.db-shm`，确保恢复后首次只读校验与启动读取干净一致。
- **Release 内存基准易受并发测试进程内存抖动干扰**：`DAEM-012` 标记为 `#[ignore]` 并固定 `--release` 下 `--test-threads=1` 串行采样多活跃会话 RSS 增量均值。

## Handoff

- **功能分支**：`feat/m2-lifecycle-external-backup`（基线自 `main`）。
- **权威输入**：`AGENTS.md`、`openspec/config.yaml`、`docs/architecture/{overview,modules,platform,protocol,security,operations,decisions}.md`、`docs/dependencies.md`、`openspec/changes/m2-lifecycle-external-backup/{proposal,design,tests,plan,tasks}.md` 及 `specs/`。
- **交接要求**：编码前门禁在 `## Code Review` 标 `passed` 后启动 `WP1`~`WP4`；`coder` 勾选 `1.x`~`4.x` 并提交干净集成 `commit SHA`（保持 `5.1` 为 `- [ ]`）后，移交独立 `tester` 与独立 `reviewer` 并行验收和检视。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| R1-SQA-01 / B1 | R1 Spec/QA (`2b27648b`) & Tech/Sec (`e2cd31c7`) | blocker | pre-code | `DAEM-010` 误将 `LocalOwner` 作为 `HostBackupCreate` 越权拒绝目标，与 `TrustGate::admin_token()` 及协议模型冲突 | pre-code（修订 `tests.md` `DAEM-010` 改为 `RemoteClient`/`RemoteNotifier` 越权拒绝，`LocalAdmin`/`LocalOwner` 放行） | closed | 原 R1 Spec/QA(`2b27648b`) 与 Tech/Sec(`e2cd31c7`) 核销关闭 |
| R1-SQA-02 / B3 | R1 Spec/QA (`2b27648b`) & Tech/Sec (`e2cd31c7`) | blocker | pre-code | `design.md` `next_turn_index` SQL 误用不存在表名 `timeline_items` 与 `subagent_session_id IS NULL` 谓词 | pre-code（修正为 `transcript_events` 与 `subagent_session_id = ''`，同步修正硬删除清理表名） | closed | 原 R1 Spec/QA(`2b27648b`) 与 Tech/Sec(`e2cd31c7`) 核销关闭 |
| R1-TS-B2 | R1 Tech/Sec (`e2cd31c7`) | blocker | pre-code | `WP3` 写范围遗漏 `crates/host/Cargo.toml`，`sha2` 仅在 dev-dependencies 导致库/CLI 编译失败 | pre-code（补充 `crates/host/Cargo.toml` 至 `WP3` 写范围且仅复用 `sha2.workspace = true`） | closed | 原 R1 Tech/Sec(`e2cd31c7`) 核销关闭 |
| R1-SQA-03 / M2 | R1 Spec/QA (`2b27648b`) & Tech/Sec (`e2cd31c7`) | major | pre-code | 缺少跨 Crate 工作区物理路径规范化回调注入设计，`SESS-017` 路径变体去重失败 | pre-code（在 `design.md` §2 定义 `workspace_canonicalizer` 回调，由宿主注入 `canonicalize_workspace_path`） | closed | 原 R1 Spec/QA(`2b27648b`) 与 Tech/Sec(`e2cd31c7`) 核销关闭 |
| R1-TS-M4 | R1 Tech/Sec (`e2cd31c7`) | major | pre-code | `preview_external_session` 先等待 `session/load` 返回再消费 `update_rx` 在 `> 256` 条通知时确定性死锁 | pre-code（修订 `design.md` §2 强制在 `session_load` 期间通过 `select!` 并发排空 `update_rx`） | closed | 原 R1 Tech/Sec(`e2cd31c7`) 核销关闭 |
| R1-TS-M3 / R1-SQA-05 | R1 Spec/QA (`2b27648b`) & Tech/Sec (`e2cd31c7`) | major | pre-code | 空闲卸载与硬删除存在 `tx.is_closed()` 复命中、0ms 定时器忙等、删除窗口复活幽灵 Actor、`HeadlessHostConfig` 透传缺失与旧订阅关闭流衔接不清 | pre-code（完善 `design.md` §3/§4 状态机守卫、`HeadlessHostConfig.idle_reclaim_override` 及 `tests.md` `SESS-015` 订阅衔接） | closed | 原 R1 Spec/QA(`2b27648b`) 与 Tech/Sec(`e2cd31c7`) 核销关闭 |
| R1-SQA-06 | R1 Spec/QA (`2b27648b`) | major | pre-code | `ExternalSessionPrompt` 首次登记遇非法 `Blob` 或 `text: None` 携附件存在持久化污染风险 | pre-code（在 `design.md` §1 冻结前置校验与新建孤儿记录原子回滚） | closed | 原 R1 Spec/QA(`2b27648b`) 核销关闭 |
| R1-TS-M5 | R1 Tech/Sec (`e2cd31c7`) | major | pre-code | `HostBackupCreate` / `backup_online_to_path` 产出裸库或封包语义及防自覆写未定案 | pre-code（在 `design.md` §5 增设 `HostBackupPort`，统一写出 `AURIGABK\x00\x01` 完整封包与路径碰撞拦截） | closed | 原 R1 Tech/Sec(`e2cd31c7`) 核销关闭 |
| R1-SQA-04 | R1 Spec/QA (`2b27648b`) | major | pre-code | `SESS-018` `PRAGMA freelist_count` 删前删后均为 0 无法实证增量空间回收 | pre-code（修订 `tests.md` `SESS-018` 改为删前造页并对比 `page_count_after < page_count_before` 且 `freelist_count == 0`） | closed | 原 R1 Spec/QA(`2b27648b`) 核销关闭 |
| R1-SQA-07 | R1 Spec/QA (`2b27648b`) | major | pre-code | `DAEM-010` 高版本样本未重算 Manifest 摘要导致 SHA-256 提前拦截的假阳性 | pre-code（修订 `tests.md` `DAEM-010` 明确重算合法 Manifest 与 SHA-256 命中高版本拒启分支） | closed | 原 R1 Spec/QA(`2b27648b`) 核销关闭 |
| R1-TS-M1 | R1 Tech/Sec (`e2cd31c7`) | major | pre-code | `DAEM-011` 跨机恢复仅测无 `paired_devices` 表的 `bak_v3` 存在清表假阳性 | pre-code（修订 `tests.md` `DAEM-011` 补充含设备记录的 `bak_v4` 跨机清表实测） | closed | 原 R1 Tech/Sec(`e2cd31c7`) 核销关闭 |
| R1-SQA-08~13 / m1~m3 | R1 Spec/QA & Tech/Sec | minor | pre-code | 补充 `HeadlessHost` 权威 `node_id` 装配、离线空库拦截、硬删除丢弃 `coalescer`、任务落点说明及 `tests.md` 笔误与阶段消歧 | pre-code（已全部吸收进 `design.md`、`tasks.md` 与 `tests.md`） | closed | 原 R1 Spec/QA(`2b27648b`) 与 Tech/Sec(`e2cd31c7`) 核销关闭 |
| R1-INT-P1-1 | R1 Tech/Sec(`63dd3140`) | major (`P1`) | `a8540159` | `session_hub.rs` 提前 `mark_session_active` 且冷启失败回滚未同步清理 `transcript.db` 与磁盘 Blob，存在残留脏数据 | `86332f25`（延后 `mark_session_active` 至 `ensure_harness_ready` 后，回滚持 `deleting_sessions` 守卫同步 `snapshot_sink.delete_session_hard`） | closed | 冷启动 R2(`2b2edbf4`) 复审闭环 |
| R1-INT-P1-2 | R1 Tech/Sec(`63dd3140`) | major (`P1`) | `a8540159` | `harness_adapter.rs` `resume_session` 回退 `session/load` 未并发消费 `update_rx`，超过 256 条历史通知会触发通道反压死锁 | `86332f25`（`tokio::select!` 并发消费 `update_rx` 并排空尾帧） | closed | 冷启动 R2(`2b2edbf4`) 与 `SESS-015` 270 条通知用例核销 |
| R1-INT-P1-3 | R1 Tech/Sec(`63dd3140`) | major (`P1`) | `a8540159` | `session_hub.rs` `live_summaries` 未校验 `actor_instance_id`，旧实例退出或异常路径可能误删并发重建的新实例摘要 | `86332f25`（按 `actor_instance_id` 精确隔离校验） | closed | 冷启动 R2(`2b2edbf4`) 复审闭环 |
| R1-INT-P1-4 | R1 Tech/Sec(`63dd3140`) | major (`P1`) | `a8540159` | `HostSnapshotRecoveryAdapter` 未接入队列排空等待屏障，冷启恢复快照前可能读取尚未落盘的展示层尾帧 | `86332f25`（新增 `SyncBarrier` / `wait_queue_synced` 并注入恢复适配器） | closed | 冷启动 R2(`2b2edbf4`) 复审闭环 |
| R1-INT-P2-1 | R1 Tech/Sec & Spec/QA | minor (`P2`) | `a8540159` | `backup.rs` 校验与恢复事务、路径遍历边界及 `control_store.rs` `v4` 注释待完善；`ACP-010`/`CSTR-007`/`SESS-015~018`/`DAEM-010~011` 边界断言需补强 | `86332f25`（补齐 `product_version`/`control_db_bytes`/`user_version`、`blobs/` 路径组件校验、先解包回显摘要再确认、`tmp_install` 刷盘后原子移库，并补全 8 项边界断言） | closed | 冷启动 R2 Reviewer(`2b2edbf4`) 与 Tester(`46163aed`) 核销通过 |

## Verification Results

- 受测版本：集成 `commit SHA` `86332f25886ff293ef70ec6ae24c04d6bcda92a6`（`feat/m2-lifecycle-external-backup`）
- 执行者与环境：独立冷启动 `Tester R2` (`46163aed-d1c5-4ec1-aea1-8ed3411e0ae4`) 与 `Reviewer R2` (`2b2edbf4-0b38-4cc8-8d78-4e540709ef90`)，Windows 11 / PowerShell 5.1 / Rust + Node 工作区
- 验证命令及退出码：
  - `npm run check`（含 `check:spec`、`check:web`、`cargo fmt --check`、`cargo clippy --workspace --all-targets --locked -- -D warnings`、`cargo test --workspace --all-targets --locked`、`cargo test --workspace --doc --locked`）：exit `0`（Spec: 9 passed + 5 archived passed，8 长期套件 77 用例 59/59 scenarios，1 活跃变更 12 用例；Web: 8/8；Rust 全量通过）
  - `npm run build:rust`：exit `0`
  - `cargo test -p auriga-host --test workspace_dependency_rules --locked`：exit `0`（6/6）
  - `cargo test -p auriga-host --test m2_lifecycle_external_backup --locked`：exit `0`（7 passed，1 ignored 基准用例转入 Release 串行执行）
  - `cargo build --release -p auriga-host --locked` + `cargo test --release -p auriga-host --test mock_acp_harness --no-run --locked` + `cargo test --release -p auriga-host --test m2_lifecycle_external_backup -- --ignored m2_3_baseline_ --test-threads=1 --nocapture`：exit `0`（1 passed；实测 `base_median_bytes = 8634368`, `active_median_bytes = 11976704`, `per_session_delta_bytes = 668467` ≈ `0.64 MiB <= 5242880`, `idle_reclaim_5_sessions_ms = 296`，报告落盘于 `testing/runs/m2-lifecycle-external-backup/daem-012-release-baseline.json`）

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| `PROT-013` | `Tester R2` (`46163aed`) | `86332f25` | passed | `auriga-contract` 序列化与 `check:web` 强类型端口及 v1 兼容验证全绿 |
| `ACP-021`（原 `ACP-010`） | `Tester R2` (`46163aed`) | `86332f25` | passed | `auriga-harness-driver` 覆盖 `session/list`、`session/delete`、`x_item_tag` 扩展保真与 `-32601` 透传（合入 `main` #250 后由 `ACP-010` 顺延重编号为 `ACP-021`） |
| `TRNS-010` | `Tester R2` (`46163aed`) | `86332f25` | passed | `auriga-transcript` 覆盖干净排空重启后准确返回 `next_turn_index` 防轮次覆盖 |
| `CSTR-007` | `Tester R2` (`46163aed`) | `86332f25` | passed | `auriga-control-plane` / `auriga-host` 覆盖 `v3 -> v4` 迁移与回滚、`v99` 零改写、`command_idempotency` 保留及 `NotFound` |
| `SESS-014` | `Tester R2` (`46163aed`) | `86332f25` | passed | `m2_lifecycle_external_backup` 验证 300ms 缩时空闲静默卸载、`idle_reclaim_seconds = 0` 禁用与子进程零存活 |
| `SESS-015` | `Tester R2` (`46163aed`) | `86332f25` | passed | `m2_lifecycle_external_backup` 验证并发 `tokio::join!` 防 TOCTOU 唯一唤醒、`SessionCancel` 续期及 270 通知回退 `session/load` |
| `SESS-016` | `Tester R2` (`46163aed`) | `86332f25` | passed | `m2_lifecycle_external_backup` 验证外部原生会话停机双库零写入浏览 |
| `SESS-017` | `Tester R2` (`46163aed`) | `86332f25` | passed | `m2_lifecycle_external_backup` 验证冷启失败回滚清理脏标/磁盘 Blob 与跨重启幂等重放 |
| `SESS-018` | `Tester R2` (`46163aed`) | `86332f25` | passed | `m2_lifecycle_external_backup` 验证越权拒绝、排空后 `SubscriptionClosed(SessionDeleted)`、`incremental_vacuum` 降页、保留 `approval_audit` 与子表归零 |
| `DAEM-010` | `Tester R2` (`46163aed`) | `86332f25` | passed | `m2_lifecycle_external_backup` 验证在线一致备份、`blobs-backup.aurigabk`、白盒无 `transcript_events` 与 `verify` 摘要核对 |
| `DAEM-011` | `Tester R2` (`46163aed`) | `86332f25` | passed | `m2_lifecycle_external_backup` 验证 `Stdio::null()` 非交互拒绝、陈旧 `-wal`/`-shm` 清理、摘要回显后确认、`WelcomeFrame.nodeId` 重置与跨机恢复 |
| `DAEM-012` | `Tester R2` (`46163aed`) | `86332f25` | passed | Release 串行基准：`per_session_delta_bytes = 668467 B`（`0.64 MiB <= 5 MiB`），5 会话卸载耗时 `296 ms` |

- 归档时在 `86332f25` 通过 M2-3 的 12 条用例。合并后在 `main` 提交 `e403976c`，三平台常规 CI 通过，覆盖外部会话、硬删除与备份恢复。Windows Release `DAEM-012` 复测通过，每活跃主会话额外 `666828` 字节（约 `0.64 MiB`），5 个会话缩时卸载耗时 `278 ms`，并验证原代际唤醒。Windows 证据见 `testing/runs/m1-m2-main-e403976c/daem-012-windows.log`。[主线 CI](https://github.com/lindongfang/Auriga/actions/runs/47046058736)
- PR 提交 `5e5d806a` 的 Linux/macOS Release `DAEM-012` 均通过。每活跃主会话额外分别为 `346521` / `720896` 字节，5 个会话缩时卸载耗时分别为 `278` / `262 ms`。[补验 CI](https://github.com/lindongfang/Auriga/actions/runs/47051532462)
- 问题关闭依据：R1 技术/安全与规格/QA 检出项（4 项 `P1` 及 `P2`/测试补强）均已在 `86332f25` 修复完成，并由冷启动独立 `Reviewer R2` (`2b2edbf4`) 与 `Tester R2` (`46163aed`) 在干净工作区全量验证后核销关闭（`0` 剩余 `P0/P1/P2`）。
