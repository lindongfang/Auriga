# Tasks

## 1. 平台输入管道与工作区解耦

- [x] 1.1 WP1 扩展 `auriga-platform` 的 `ProcessStdio::Piped` 支持受管子进程 `stdin` 匿名管道创建、Windows 句柄白名单与 Unix `FD_CLOEXEC` 隔离，实现 `SpawnedManagedProcess.stdin: Option<File>`；完成判据：`cargo test -p auriga-platform --locked` 全绿通过（覆盖 `PLAT-006`、`PLAT-007`、`PLAT-013`，含写入回显与关闭写端立即投递 EOF），并同步更新 `docs/architecture/platform.md`（若涉及平台接口说明）。

## 2. 标准 ACP v1/v2 下行驱动

- [x] 2.1 WP2 移除 `crates/harness-driver/Cargo.toml` 对 `auriga-contract` 的过渡依赖并收紧 `crates/host/tests/workspace_dependency_rules.rs`（同步更新 `auriga-harness-driver -> auriga-platform` 与 `auriga-transcript -> auriga-contract, auriga-platform`，并断言 `auriga-harness-driver` 传递闭包零 `auriga-contract`）；完成判据：`cargo test -p auriga-host --test workspace_dependency_rules` 通过且根 `Cargo.toml` / `Cargo.lock` 启用 `tokio`、`tokio-util` 与 `serde_json` `raw_value` 特性。
- [x] 2.2 WP2 在 `auriga-harness-driver` 实现常驻进程拉起监督线程 `auriga-proc-spawner`、三线程同步管道桥接、单行 `4 MiB` 硬上限防 OOM 读取、ACP v2/v1 初始化协商、会话调度（`new`/`resume`/`load`/`prompt`/`cancel`）、反向 `session/request_permission` 透传、`Box<RawValue>` 扩展与大数词法保真、脱敏错误与确定性进程树回收；完成判据：基于自调用确定性模拟 ACP 子进程桩的集成测试全绿（覆盖 `ACP-001`~`ACP-006`），并同步登记新增依赖至 `docs/dependencies.md`。

## 3. 本地展示快照库与安全大载荷存储

- [x] 3.1 WP3 在 `crates/transcript` 基于 `rusqlite`（`bundled`）与 `sha2` 实现 `transcript.db` 初始化（`auto_vacuum = INCREMENTAL`、WAL、版本检查防降级）、专用单写线程有界队列时间窗批量合并落盘（`Append` 拼接与 `Replace` 粘滞保持）、过载/写失败零阻塞 `has_write_gap` 标记及会话级 `active_dirty_sessions` 脏表与只读分页查询；完成判据：`cargo test -p auriga-transcript --locked` 覆盖 `TRNS-001`~`TRNS-004` 全部通过，并保持零 `auriga-control-plane` 与零 `tokio` 依赖。
- [x] 3.2 WP3 在 `crates/transcript` 实现 `blobs/` 安全存储（严格校验 `blob_id` 防路径穿越、写临时文件 `sync_all` + 原子重命名、`sha256` 校验和、按偏移范围读取、过期临时租约与孤儿 `.tmp-*` 清理，以及按会话事务硬删除触发 `PRAGMA incremental_vacuum`）；完成判据：`cargo test -p auriga-transcript --locked` 覆盖 `TRNS-005` 通过并同步更新 `docs/dependencies.md`。

## 4. 控制面存储端口与宿主双轨装配

- [x] 4.1 WP4 扩展 `crates/control-plane/src/ports/control_store.rs` 定义工作区与主会话类型化持久化方法、`ControlStoreError` 与纯内存参考实现 `InMemoryControlStore`（保持零 SQLite 依赖）；完成判据：`cargo test -p auriga-control-plane --locked` 覆盖控制面端口与内存语义测试全绿。
- [x] 4.2 WP4 在 `crates/host` 实现 `SqliteControlStore`（首查 `PRAGMA user_version` 高版本零字节触碰拒启、独占模式 `busy_timeout = 0` + `locking_mode = EXCLUSIVE` + `WAL` + `FULL` + `BEGIN EXCLUSIVE; COMMIT;`、专用单写线程有界队列、启用 `rusqlite` `bundled` + `backup` 特性执行迁移前在线备份与有界轮转、单事务只前进迁移及失败回滚、有序 `shutdown()` 释放锁）与 `HostSnapshotRecoveryAdapter`（桥接 `TranscriptStore` 至 `SnapshotRecoverySource` 且读取异常保守降级），并核验 `deny.toml` 与更新 `docs/dependencies.md`；完成判据：`cargo test -p auriga-control-plane -p auriga-host --locked` 覆盖 `CSTR-001`~`CSTR-004`、`npm run check` 与 `npm run build:rust` 全绿（若本机已安装 `cargo-deny` 则同步执行 `cargo deny check`）。

## 5. 集成验收与交付检视

- [ ] 5.1 WP5 在所有开发任务（`1.1`~`4.2`）与入库验收测试提交至单一本地功能分支干净 `commit SHA` 后停手交接，由不继承开发对话的独立 `tester` 与独立 `reviewer` 并行完成全量验收与双视角交付检视，并将结论与摘要回填至 `plan.md`；完成判据：`tests.md` 必需用例通过、全部有效高危问题闭环，且 `npm run check`、`npm run build:rust` 与 `npm run check:spec` 全绿。

## Workflow follow-up

- 按 `openspec/config.yaml` 归档原子四步在同一本地提交内完成收尾（严禁出现任务复选框）：① 合并 `specs/` 增量至 `openspec/specs/`（更新 `host-platform` 并新建 `acp-driver`、`session-transcript`、`control-store`） → ② 将变更目录移至 `openspec/changes/archive/YYYY-MM-DD-m1-driver-and-storage/` 并修正相对链接层级 → ③ 合并用例至 `testing/suites/` 各主归属套件并更新四列 `## 需求关联` 表 → ④ 运行 `npm run check:spec` 校验全绿。
