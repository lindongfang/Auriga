# Tasks

## 1. 一致性备份、隔离恢复校验、显式启用与 CLI/E2E 交付

- [ ] 1.1 WP1 实现核心备份引擎（`app/src/backup/{mod.rs,error.rs,model.rs,snapshot.rs,native.rs,verify.rs}`、`app/src/storage.rs::consistent_snapshot_into`、`app/src/session_storage/schema.rs` 校验复用）：落地两阶段 `manifest.json` 原子落盘、`VACUUM INTO` 一致性快照、显式排除 `transcript-cache.sqlite3`/`identity.key`/TLS 私钥/内存控制态、清单摘要校验及原生静止守卫与双阶段防并发漂移校验；完成判据：先跑 Red Check 再通过 `BKR-002`–`BKR-004` Rust 单元与集成测试，且 `cargo clippy --manifest-path app/Cargo.toml --all-targets --locked -- -D warnings` 零警告。
- [ ] 1.2 WP2 实现隔离恢复校验与新目标显式启用引擎（`app/src/backup/{restore.rs,activate.rs}`、`app/src/identity.rs`）：落地 `restore verify` 隔离目标守卫、SR-005 清单原生声明整体判定、不访问真实原生存储与不生成密钥，以及 `restore activate --confirm-new-identity` 单事务 Schema 17 全表收敛（新密钥、新 `request_epoch`、`time_floor_ms=0`、旧端 `revoked`、旧请求/审批/未终态冻结落墓碑与 `schema::validate`）；完成判据：先跑 Red Check 再通过 `BKR-005`–`BKR-008` Rust 单测与原节点正常重启对照测试。
- [ ] 1.3 WP3 实现 owner-only Named Pipe `backup_snapshot` IPC 通道（`app/src/ipc.rs`、`app/src/node/lifecycle.rs`）、`acp-remote` CLI 子命令（`backup create`、`backup verify`、`restore verify`、`restore activate`）及实现文档 `docs/implementation/backup-recovery.md`；完成判据：在线 IPC 与离线 CLI 备份/恢复测试通过且同步更新实现文档。
- [ ] 1.4 WP4 交付基于真实构建 `acp-remote.exe` 的独立进程 E2E 验收测试（`app/tests/backup_recovery_e2e_acceptance.rs`，含 Windows Job Object `ActiveProcesses == 0` 与零私钥/快照二进制扫描）并运行全仓检查；完成判据：`BKR-001`、`BKR-009`、`npm run check`、`npm run build:rust` 与 `git diff --check` 全绿并锁定干净受测 `<tested-sha>`。

## 2. 集成验收与交付检视

- [ ] 2.1 WP5 基于固定干净受测 `<tested-sha>` 并行执行独立 `tester` 正式验收与独立 `reviewer` 交付检视（如有阻断问题则修补新 commit 并由原提出者复核关闭）；完成判据：`BKR-001`–`BKR-009` 必需项全部通过、双门禁签署 `passed` 且精简摘要与反引号证据路径回填 `plan.md`。

## Workflow follow-up

- 归档在同一本地提交内按原子顺序执行：① 将增量规格 `openspec/changes/deliver-backup-recovery/specs/backup-recovery/spec.md` 合并生成长期规格 `openspec/specs/backup-recovery/spec.md` → ② 移动变更目录至 `openspec/changes/archive/2026-12-01-deliver-backup-recovery/` 并补齐内部指向变更外相对链接的 `../` 层级，同步更新 `README.md`、`docs/architecture/capability-map.md`、`docs/architecture/overview.md` 与 `openspec/changes/archive/2026-11-20-deliver-session-transcript-cache/proposal.md` 引用 → ③ 建立长期套件 `testing/suites/backup-recovery/tests.md`（合并 `### BKR-*` 正文、按日期升序追加 `Source definitions` 并以四列 `## 需求关联` 表 100% 覆盖长期规格全部场景） → ④ 运行 `npm run check:spec` 与 `git diff --check` 校验通过后在当前本地分支提交。
