# 一致性备份、隔离恢复校验与新目标启用实现说明

本文档说明 `deliver-backup-recovery` 在 Rust 节点与 CLI 中落地的一致性备份、清单校验、隔离恢复检查与新目标显式授权启用机制。产品权威规范见 [backup-recovery](../../openspec/changes/deliver-backup-recovery/specs/backup-recovery/spec.md) 与 [总体架构](../architecture/overview.md)。

## 1. 组件边界与排除项

- **平台组件**：包含脱敏节点配置快照（`platform/config-snapshot.json`，不含 TLS 私钥内容）与控制面 SQLite（`platform/node.sqlite3`，`SCHEMA_VERSION = 17`）。
- **原生组件（可选）**：仅在显式提供 `--native-spec` 且通过静止/一致性路径校验时纳入 `native/<scope_id>/`。当前 Codex / Pi 尚未证实在线一致性原生导出接口，因此默认备份仅包含平台组件，`recovery_promise.restores_chat_history_or_model_context` 明确为 `false`。
- **固定排除项**：物理隔离的展示快照库（`transcript-cache.sqlite3*`）、节点私钥（`identity.key`）、锁文件（`.node.lock`）、TLS 私钥内容、运行期内存单会话控制权（`SessionControlState`）、内存待发队列正文及临时上传缓冲，绝不进入备份包。

## 2. 在线/离线一致性快照与两阶段落盘

- **核心模块**：`app/src/backup/`（`model.rs`、`snapshot.rs`、`native.rs`、`verify.rs`、`restore.rs`、`activate.rs`、`error.rs`）。
- **控制面快照**：
  - **在线路径**：`acp-remote --config <toml> backup create` 通过 `LocalIpcAddress` 探测节点运行状态后，经 owner-only Windows Named Pipe `backup.snapshot`（校验 `verify_peer` owner SID 与目的地路径安全性）委托节点内 `Storage::consistent_snapshot_into` 执行 `VACUUM INTO ?`。
  - **离线路径**：节点未运行时通过 `DataDirectory::acquire` 独占锁执行 `VACUUM INTO ?`。
  - 导出完成后立即只读检验 `PRAGMA integrity_check == 'ok'`、`PRAGMA foreign_key_check`、`PRAGMA user_version == 17`、`schema::validate_connection`、`node_meta.node_id` 一致性及无 `transcript_*` 表。
- **两阶段清单**：开始时写入 `completion_state = "incomplete"` 的 `manifest.json`；任何中断或失败均保留非 `"complete"` 状态；全部导出与自检通过后才原子替换为 `completion_state = "complete"`。
- **原生静止与防并发漂移**：`native.rs` 拒绝 `transcript-cache.sqlite3*`、与 `data_dir` 重叠路径、含 `transcript_*` 表的 SQLite 冒充源、未证明静止（`quiescence_attested = false` / `consistency_mode = "unsupported"`）及锁占用目录；复制前后执行双阶段全量指纹扫描（路径、长度、修改时间、SHA-256），任何并发新增、删除或改写均立即标为失败。

## 3. 隔离恢复校验与新目标启用

- **`restore verify --backup <dir> --target-dir <isolated-dir>`**：
  - 强制目标目录为空或新建，禁止与备份目录或参考 `data_dir` 重叠，禁止符号链接/reparse point。
  - 按 `manifest.json` 校验组件：`native.status = "not_included"` 时平台校验通过即可写 `restore-verification.json`（`overall_status = "platform_only_verified"`），不访问真实原生存储；`native.status = "included"` 时若任一声明范围或文件缺失/损坏，保留平台分项结果同时强制 `overall_status = "failed"` 与 `activatable = false`，绝不删改清单降级。
  - **不生成 `identity.key`**：直接对该目录启动节点会被 `identity::initialize` 以 `IdentityError::KeyMissing` 阻塞。
- **`restore activate --target-dir <isolated-dir> --confirm-new-identity`**：
  - 必须显式传入 `--confirm-new-identity` 且 `restore-verification.json` 标记 `activatable = true`、尚无 `identity.key`。
  - 在单 `BEGIN IMMEDIATE` 事务内完成：生成新 `NodeIdentity` 更新 `node_meta`、为 `product_control` 生成全新 `request_epoch` 并重置 `time_floor_ms = 0`、将所有原 `trusted` 客户端置为 `revoked` 并递增 `node_state.revision`、退役旧 `node_request_registrations`（写入 `node_retired_request_identities`）、冻结未终态命令/审批/交付/删除/释放/目录安装/原生派发槽位，通过 `schema::validate_connection` 与 `PRAGMA foreign_key_check` 后提交并原子写入新 `identity.key`（经 Windows DPAPI 保护）。
  - 旧 `node_launch_profiles.protected_payload` 因绑定原 `(node_id, public_key)` 在新节点自然 fail-closed，启用报告提示按需重新发布。

## 4. CLI 命令参考

```powershell
acp-remote --config <toml> backup create --output <backup-dir> [--native-spec <json>] [--json]
acp-remote backup verify --backup <backup-dir> [--json]
acp-remote [--config <toml>] restore verify --backup <backup-dir> --target-dir <isolated-dir> [--json]
acp-remote restore activate --target-dir <isolated-dir> --confirm-new-identity [--json]
```
