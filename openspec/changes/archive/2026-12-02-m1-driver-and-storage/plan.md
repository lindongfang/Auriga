# Plan

## Execution Model

- 执行：主执行者统筹，`coder` 按工作包推进并完成各子包自测与文档同步；集成阶段绑定本地功能分支干净 Git `commit SHA`，由不继承开发对话的独立 `tester` 与独立 `reviewer` 并行验收与检视。
- 隔离：编码前门禁与集成交付门禁的 `tester` / `reviewer` 均使用不继承 `coder` 对话的独立子会话；`WP1` 与 `WP3` 涉及各自独立 Crate，若串行推进共享 `feat/m1-driver-and-storage` 工作区（如并行写入同一代码树则使用独立工作区与 `CARGO_TARGET_DIR`）。
- 门禁：收敛为两道独立门禁——① 编码前门禁（`node testing/suites/verify-suite.mjs --change m1-driver-and-storage` 与 `npm run check:spec` 通过后，独立 `reviewer` 双视角一次性合审 6 份规划产物并达成受控收敛判据，在 `## Code Review` 标为 `passed`）；② 集成交付门禁（绑定受测 `commit SHA`，独立 `tester` 实测验收 + 独立 `reviewer` 双视角交付检视）。

## Parallel Assessment

- `WP1`（`crates/platform` 扩展 `stdin` 管道输入）是 `WP2`（`crates/harness-driver` 基于受管管道驱动 ACP）的直接前置依赖；`WP2` 与 `WP3`（`crates/transcript` 展示快照库）均需修改根 `Cargo.toml` 与 `Cargo.lock`，在单开发工作区下建议按 `WP1 → WP2 → WP3 → WP4 → WP5` 顺序串行推进以避免锁文件冲突。
- `WP4` 需汇集 `WP2`（移除 `auriga-contract` 过渡依赖后的 `workspace_dependency_rules.rs`）、`WP3`（将 `auriga-transcript` 适配为 `SnapshotRecoverySource`）与 `ControlStore` 实现，最后锁定 `Cargo.lock` 并核验 `deny.toml` 与 `docs/dependencies.md`。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | 扩展 `auriga-platform` 的 `ProcessStdio::Piped` 支持受管子进程 `stdin` 双向管道与写端关闭 EOF 投递（`PLAT-006`、`PLAT-007`、`PLAT-013`、`SC1`） | none | coder | `crates/platform/src/process.rs`, `docs/architecture/platform.md` | `SpawnedManagedProcess.stdin: Option<File>`（Windows 句柄白名单 + Unix `FD_CLOEXEC` 隔离）及三平台集成测试与文档同步 | `cargo test -p auriga-platform --locked` |
| WP2 | 移除 `auriga-harness-driver -> auriga-contract` 过渡依赖并落地标准 ACP v1/v2 下行驱动、常驻拉起线程、三线程管道桥接、单行 `4 MiB` 防 OOM、保真透传及确定性 Mock ACP 测试（`ACP-001`~`ACP-006`、`SC1`、`SC2`） | WP1 | coder | `Cargo.toml`, `Cargo.lock`, `crates/harness-driver/`, `crates/host/tests/workspace_dependency_rules.rs`, `docs/dependencies.md` | 零 `auriga-contract` 依赖的 ACP v1/v2 客户端引擎、自调用模拟 ACP 集成测试与收紧后的 7-Crate 依赖图门禁（含同步放行 `auriga-transcript` 依赖 `auriga-platform`） | `cargo test -p auriga-harness-driver --locked` 与 `cargo test -p auriga-host --test workspace_dependency_rules` |
| WP3 | 落地 `auriga-transcript` 物理分置本地 `transcript.db` 与 `blobs/` 存储、专用单写线程时间窗合并、过载零阻塞 `has_write_gap`、会话级 `active_dirty_sessions` 脏表、只读分页及硬删除空间回收（`TRNS-001`~`TRNS-005`、`SC3`） | none | coder | `Cargo.toml`, `Cargo.lock`, `crates/transcript/`, `docs/dependencies.md` | 基于 `rusqlite`（`bundled`）与 `sha2` 的展示快照库与安全 `Blob` 存储及完整单测/集成测试 | `cargo test -p auriga-transcript --locked` |
| WP4 | 扩展 `auriga-control-plane` 的 `ControlStore` 端口与 `InMemoryControlStore`，在 `auriga-host` 落地 `SqliteControlStore`（独占打开、单写线程、在线备份迁移、高版本零触碰拒启）与 `HostSnapshotRecoveryAdapter`，并同步依赖合规（`CSTR-001`~`CSTR-004`、`SC4`、`SC5`） | WP2, WP3 | coder | `Cargo.toml`, `Cargo.lock`, `crates/control-plane/src/ports/control_store.rs`, `crates/control-plane/src/tests.rs`, `crates/host/Cargo.toml`, `crates/host/src/`, `crates/host/tests/`, `deny.toml`, `docs/dependencies.md` | 类型化 `ControlStore` 端口与内存实现、`SqliteControlStore` 独占单写与迁移引擎、`HostSnapshotRecoveryAdapter` 及全仓门禁通过 | `cargo test -p auriga-control-plane -p auriga-host --locked`、`npm run check`、`npm run build:rust` |
| WP5 | 固定本地功能分支干净集成 `commit SHA`，交独立 `tester` 与独立 `reviewer` 并行验收与检视，闭环全部发现并回填摘要收口（`PLAT-006`、`PLAT-007`、`PLAT-013`、`ACP-001`~`006`、`TRNS-001`~`005`、`CSTR-001`~`004`） | WP1, WP2, WP3, WP4 | tester & reviewer | `openspec/changes/m1-driver-and-storage/plan.md`, `openspec/changes/m1-driver-and-storage/tasks.md` | 绑定受测 `commit SHA` 的 `Verification Results` 摘要、问题闭环记录及集成交付门禁 `passed` 结论 | `npm run check`、`npm run build:rust`、`npm run check:spec` 及三平台 CI/本机 `cargo deny check`（按工具可用性） |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 首先在 `auriga-platform` 交付受管进程 `stdin` 管道与 EOF 投递原语 | `cargo test -p auriga-platform --locked` |
| 2 | WP2 | 消费 WP1 的 `stdin` 管道，移除 `auriga-harness-driver -> auriga-contract` 过渡依赖并收紧 7-Crate 门禁，统一锁定 `tokio`/`serde_json(raw_value)` | `cargo test -p auriga-harness-driver --locked` 与 `cargo test -p auriga-host --test workspace_dependency_rules` |
| 3 | WP3 | 引入 `rusqlite(bundled)` 与 `sha2`，落地独立 `auriga-transcript` 快照库与 `Blob` 存储 | `cargo test -p auriga-transcript --locked` |
| 4 | WP4 | 扩展控制面端口与内存实现，复用 `rusqlite`/`tokio` 装配 `SqliteControlStore` 与 `HostSnapshotRecoveryAdapter` 并核验 `deny.toml` | `npm run check`、`npm run build:rust`、`cargo deny check`（若本机已安装） |
| 5 | WP5 | 在所有开发与入库验收测试代码提交至单一干净 `commit SHA` 后，交独立 `tester` 与独立 `reviewer` 门禁 | `npm run check:spec`、`npm run check`、`npm run build:rust` |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `npm run check:spec`（仓库根目录） | OpenSpec 规范、增量格式、四列映射覆盖率、相对链接与计划/任务双向绑定 0 错误通过 |
| PV2 | `cargo test -p auriga-platform --locked`（仓库根目录） | `PLAT-006`、`PLAT-007`、`PLAT-013`（含 `stdin` 管道写入与关闭 EOF 投递）全部通过 |
| PV3 | `cargo test -p auriga-harness-driver --locked`（仓库根目录） | `ACP-001`~`ACP-006`（常驻拉起、v2/v1 协商、单行 `4 MiB` 防 OOM、反向权限透传、大数/扩展保真、脱敏与树回收）全部通过 |
| PV4 | `cargo test -p auriga-transcript --locked`（仓库根目录） | `TRNS-001`~`TRNS-005`（`auto_vacuum=INCREMENTAL`、高版本拒启、批合并粘滞、零阻塞写缺口、脏表隔离、`Blob` 防穿越与硬删除）全部通过 |
| PV5 | `cargo test -p auriga-control-plane -p auriga-host --locked`（仓库根目录） | `CSTR-001`~`CSTR-004`、`workspace_dependency_rules`（零 `auriga-contract` 过渡依赖）与 `compile_fail` 边界测试全部通过 |
| PV6 | `npm run check && npm run build:rust`（仓库根目录） | 全仓 `check:spec`、`check:web`、`rustfmt`、`clippy -D warnings`、工作区全量单测/文档测试与二进制构建全部通过（本机或 CI 同时核验 `cargo deny check`） |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁（方案与用例靶向审阅） | 独立 reviewer（Tech/Sec + Spec/QA 双视角 + R2 冷启动） | `[Lens-Platform]` `[Lens-Contract]` `[Lens-Security]` `[Lens-Governance]` 三平台 `stdin` 句柄/FD 隔离、Linux `PR_SET_PDEATHSIG` 常驻线程、Windows 管道 I/O 桥接、`4 MiB` 防 OOM 与 `RawValue` 保真、SQLite 独占锁与高版本零触碰迁移、工作包隔离及 `tests.md` 覆盖真伪 | `verify-suite.mjs --change m1-driver-and-storage` 与 `npm run check:spec` 通过且达成受控两步收敛放行判据 | passed | R1 双视角(`fdfe0b7c` Tech/Sec 检出 `R1-TS-01`~`07`; `9933832c` Spec/QA 检出 `R1-QA-01`~`06`) → 修订后原 R1 复核关闭 → R2 冷启动(`9dbac99e`, 出口 ① `clean-pass`, 0 findings)，放行进入 WP1~WP4 编码 |
| 集成交付门禁（绑定集成 Commit SHA） | 独立 reviewer（Tech/Sec + Spec/QA 双视角） | `[Lens-Platform]` `[Lens-Contract]` `[Lens-Security]` `[Lens-Governance]` 受测 `commit SHA` 全量 `git diff`、三平台生命周期与句柄清理、防 OOM/防穿越/脱敏断言、SQLite 原子回滚与高版本零触碰、`Verification Results` 真实性 | 全部有效高危问题在新 commit 达成两步收敛闭环 | passed | 绑定受测 SHA `1e856af0ddf612132f82e8daf2122b1d7c6ea8cc`：R1 Tech/Sec(`700f5aa9`) 给出 `clean-pass`（`0 findings`，含 `#[cfg(unix)]` 逐行静态审查）；R1 Spec/QA(`1eebe67e`) 给出 `clean-pass`（`0 blocker`、`0 major`，另记 2 条不阻断门禁的 M1-3 可选演进备注） |

## Main E2E

```yaml
mode: not-applicable
reason: no-user-surface
basis: M1-2 仅交付底层平台 stdin 管道原语（auriga-platform）、标准 ACP 下行客户端驱动（auriga-harness-driver）与双轨持久化存储及适配器（auriga-transcript、control-store），尚未交付可交互的无头守护进程运行时命令（auri daemon）或桌面界面（将在 M1-3 与 M3 分别执行端到端主链路验收）。
alternative_checks:
  - 在 Windows、macOS、Linux 三平台执行 auriga-platform 受管子进程 stdin 管道通信与关闭 EOF 投递集成测试。
  - 通过仓库内确定性模拟 ACP stdio 子进程桩在三平台实测协议协商、流式更新、反向权限审批透传、4 MiB 单行防 OOM、大数与扩展字段保真以及跨进程树强杀回收。
  - 执行 auriga-transcript 与 SqliteControlStore 真实 SQLite 集成测试（包含时间窗批合并、队满零阻塞写缺口、脏表恢复隔离、独占锁拒并发、在线备份迁移/失败回滚、高版本零触碰拒启及 Blob 路径防穿越与硬删除空间回收）。
  - 执行 workspace_dependency_rules 全工作区依赖方向门禁、npm run check、npm run build:rust 及 cargo deny check 合规验证。
```

## Risks

- **Windows 匿名管道非重叠 I/O 与线程生命周期泄漏**：采用 3 个受控轻量化同步线程桥接标准 `File` 与 Tokio 有界通道，关闭连接时显式先关闭写通道触发 `stdin` drop 投递 EOF，再限时等待与强杀进程组，最后完整 `join` 全部 3 个 I/O 线程。
- **Linux `PR_SET_PDEATHSIG` 误杀长生命周期 Harness**：严格由进程级唯一常驻线程 `auriga-proc-spawner` 执行 `spawn_captured`，严禁在可回收 `tokio::task::spawn_blocking` 线程池拉起。
- **`control.db` 高版本检查误改文件头**：必须在执行任何 `WAL` 或写 PRAGMA 之前，先以 `SQLITE_OPEN_READ_ONLY` 检查 `PRAGMA user_version`，版本超前即刻关闭返回，保证字节级 SHA-256 不变。
- **`deny.toml` 启用 `multiple-versions = "deny"` 遇第三方传递依赖多版本冲突**：新增 `tokio`/`rusqlite`/`sha2` 时优先对齐共享大版本并精简 Cargo features；若上游生态存在无法统一的传递小包版本且符合宽松许可证红线，经核实后登记最小必要 `skip` 并同步说明，绝不放宽 `licenses` 或 `advisories`。
- **本地主机为 Windows 11 带来的 Unix / `cargo-deny` 实测限制**：Windows 11 本地可实测全部存储与模拟进程路径；Unix 分支与 `cargo deny check`（若本机未安装）须如实记 `not-run` 并交远端三平台 CI 流水线核验，严禁凭推断代签。

## Handoff

- **功能分支**：`feat/m1-driver-and-storage`（基线自 `main`）。
- **权威输入**：`AGENTS.md`、`openspec/config.yaml`、`docs/architecture/{modules,platform,protocol,security,operations}.md`、`docs/dependencies.md`、`openspec/changes/m1-driver-and-storage/{proposal,design,tests,plan,tasks}.md` 及 `specs/`。
- **交接要求**：`coder` 完成 `WP1`~`WP4` 并勾选对应开发任务后，提交干净的受测集成 `commit SHA`（保持 `5.1 WP5` 为 `- [ ]`），不附带未提交或 `.gitignore` 忽略产物；随即将该 `commit SHA` 交接给不继承开发对话的独立 `tester` 与独立 `reviewer` 并行执行集成交付门禁。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| R1-TS-01 | 独立 R1 Tech/Sec（`fdfe0b7c`） | blocker | pre-code | `rusqlite` 仅声明 `"bundled"` 未启用 `"backup"` feature，会导致 `rusqlite::backup::Backup` 确定性编译失败 | pre-code（修订 `proposal.md` / `design.md` / `tasks.md`） | closed | 原 R1(`fdfe0b7c`) 增量核验关闭 |
| R1-TS-02 | 独立 R1 Tech/Sec（`fdfe0b7c`） | major | pre-code | ACP 载荷同时含 `Box<RawValue>` 与 `#[serde(flatten)]` 在运行期会确定性反序列化失败 | pre-code（修订 `design.md` 禁用 `flatten` 并改用 `Visitor::visit_map` / `SerializeMap`） | closed | 原 R1(`fdfe0b7c`) 增量核验关闭 |
| R1-TS-03 | 独立 R1 Tech/Sec（`fdfe0b7c`） | major | pre-code | `AcpConnection::shutdown` 管道 I/O 线程在持有多余 `Sender` 克隆或满队列 `blocking_send` 时存在 `join()` 死锁与阻塞 worker 风险 | pre-code（修订 `design.md` 显式关闭唤醒与先杀进程断读再 `join`） | closed | 原 R1(`fdfe0b7c`) 增量核验关闭 |
| R1-TS-04 | 独立 R1 Tech/Sec（`fdfe0b7c`） | major | pre-code | `transcript.db` 跨批次 `Append` 遇库内已有 `Replace` 行按原表述会覆写丢字 | pre-code（修订 `design.md` §3.3 跨批 `Append` 顺序拼接并保持 `Replace` 粘滞） | closed | 原 R1(`fdfe0b7c`) 增量核验关闭 |
| R1-TS-05 | 独立 R1 Tech/Sec（`fdfe0b7c`） | major | pre-code | `control.db` `PRAGMA busy_timeout = 0` 晚于 `WAL` 设定，且仅读或空操作建表无法在 WAL 下激活 `EXCLUSIVE` 锁 | pre-code（修订 `design.md` §4.2 先设 `busy_timeout = 0` 并用 `BEGIN EXCLUSIVE; COMMIT;` 激活独占锁） | closed | 原 R1(`fdfe0b7c`) 增量核验关闭 |
| R1-TS-06 | 独立 R1 Tech/Sec（`fdfe0b7c`） | minor | pre-code | `workspace_dependency_rules.rs` 遗漏同步更新 `auriga-transcript -> auriga-platform` 白名单 | pre-code（修订 `design.md` / `plan.md` / `tasks.md`） | closed | 原 R1(`fdfe0b7c`) 增量核验关闭 |
| R1-TS-07 | 独立 R1 Tech/Sec（`fdfe0b7c`） | minor | pre-code | 需细化 `transcript.db` 高版本只读先查、`has_write_gap` 同一代际不可逆落盘及孤儿 `.tmp-*` 清理互斥 | pre-code（修订 `design.md` §3.2-3.3） | closed | 原 R1(`fdfe0b7c`) 增量核验关闭 |
| R1-QA-01 | 独立 R1 Spec/QA（`9933832c`） | major | pre-code | `workspace_dependency_rules.rs` 未要求同步将 `auriga-transcript` 更新为允许依赖 `auriga-platform`，导致 WP3 阻塞 | pre-code（修订 `design.md` / `plan.md` / `tasks.md`） | closed | 原 R1(`9933832c`) 增量核验关闭 |
| R1-QA-02 | 独立 R1 Spec/QA（`9933832c`） | major | pre-code | `plan.md` `WP4` `Write Scope` 遗漏 `crates/host/tests/` | pre-code（修订 `plan.md` `WP4` 写范围） | closed | 原 R1(`9933832c`) 增量核验关闭 |
| R1-QA-03 | 独立 R1 Spec/QA（`9933832c`） | major | pre-code | `tests.md` 缺失 `session/resume` 与 `session/load` 正向恢复路径断言 | pre-code（修订 `tests.md` `ACP-004`） | closed | 原 R1(`9933832c`) 增量核验关闭 |
| R1-QA-04 | 独立 R1 Spec/QA（`9933832c`） | major | pre-code | `TRNS-002`（批内/跨批合并与多页样本）及 `TRNS-005`（`incremental_vacuum` 多页释放验证）存在假阳性缺陷 | pre-code（修订 `tests.md` `TRNS-002` 与 `TRNS-005`） | closed | 原 R1(`9933832c`) 增量核验关闭 |
| R1-QA-05 | 独立 R1 Spec/QA（`9933832c`） | major | pre-code | `TRNS-003` 后台写失败同步返回值逻辑矛盾且 Windows 文件只读法不可靠 | pre-code（修订 `tests.md` `TRNS-003` 区分两条路径并改用受控故障注入） | closed | 原 R1(`9933832c`) 增量核验关闭 |
| R1-QA-06 | 独立 R1 Spec/QA（`9933832c`） | minor | pre-code | 补充 `ACP-002`/`ACP-003`/`TRNS-004`/`CSTR-002`/`CSTR-004` 边界精度与负向断言 | pre-code（修订 `tests.md` 对应 5 条用例） | closed | 原 R1(`9933832c`) 增量核验关闭 |
| INT-QA-OBS | 独立 R1 Spec/QA（`1eebe67e`） | minor | `1e856af` | M1-3 演进参考建议：① 补充超 256 字节 `stderr_summary` 断连及显式 `meta.sha256_hex` 比对；② 按需暴露 `InitializeResult.agent_capabilities` 只读访问器（不阻断当前 `clean-pass` 交付） | 不改受测代码（记入 M1-3 演进参考） | closed (by-design) | R1 Tech/Sec(`700f5aa9`) 同期 `0 findings` `clean-pass` |

## Verification Results

- **受测 Commit SHA**：`1e856af0ddf612132f82e8daf2122b1d7c6ea8cc`
- **独立验收测试工程师**：`e600a9fc-427f-4142-9f8a-618bdb1fe636`（Windows 11 `x86_64-pc-windows-msvc`，验收全程 `git status --short` 为空；全部原始实测日志留档于被 `.gitignore` 忽略的 `testing/runs/m1-driver-and-storage/`）。
- **综合结论**：Windows 11 本地全部可执行构建、门禁、单测与真实子进程/SQLite 集成用例通过（`passed`）；`#[cfg(unix)]` 原生分支（Unix `-pgid` 强杀、`FD_CLOEXEC` 管道、Linux `PR_SET_PDEATHSIG` 真机行为）与 `cargo deny check`（本机未安装）如实记 **`not-run`**，待 Linux/macOS CI Runner 补齐实测。

### 命令实测汇总

| Check | Command | Exit | Summary | Status | Log |
| --- | --- | --- | --- | --- | --- |
| PV1 | `npm run check:spec` | 0 | 3 项规格/变更 + 1 归档 + 2 耐久套件（19 cases，18/18 增量场景映射） | `passed` | `testing/runs/m1-driver-and-storage/check-spec.log` |
| PV2 | `cargo test -p auriga-platform --locked` | 0 | 19 unit tests passed，0 doc-tests；Unix 分支在 Win11 未编译运行 | `passed (Win11)` / `not-run (Unix)` | `testing/runs/m1-driver-and-storage/plat-tests.log` |
| PV3 | `cargo test -p auriga-harness-driver --locked` | 0 | 1 unit + 6 integration（`ACP-001`~`ACP-006`）passed，0 doc-tests | `passed (Win11)` / `not-run (Linux PDEATHSIG)` | `testing/runs/m1-driver-and-storage/acp-tests.log` |
| PV4 | `cargo test -p auriga-transcript --locked` | 0 | 1 unit + 5 integration（`TRNS-001`~`TRNS-005`）passed，0 doc-tests | `passed` | `testing/runs/m1-driver-and-storage/trns-tests.log` |
| PV5 | `cargo test -p auriga-control-plane -p auriga-host --locked` | 0 | `control-plane` 13 + `host` 3 + `auri` 3 + `storage_integration` 4（`CSTR-001`~`CSTR-004`）+ `workspace_dependency_rules` 6 + 1 doc + 13 `compile_fail` passed | `passed` | `testing/runs/m1-driver-and-storage/cstr-host-tests.log` |
| PV6-check | `npm run check` | 0 | `check:spec` + `check:web`（`tsc` + 8/8 测试）+ `check:rust`（`fmt` + `clippy -D warnings` + 工作区 78 测试 + 14 doc-tests）全通过 | `passed` | `testing/runs/m1-driver-and-storage/npm-check.log` |
| PV6-build | `npm run build:rust` | 0 | `build:web` + `cargo build --workspace --locked` 通过 | `passed` | `testing/runs/m1-driver-and-storage/npm-build.log` |
| Supply-chain | `cargo deny --version` & `Cargo.lock` diff | 101 | 本机未安装 `cargo-deny`；对比 `main` 新增/更新 29 包，无新增跨版本重复包（仅 `main` 既有 `syn: [2.0.119, 3.0.10]`） | `not-run` (`cargo deny check`) | `testing/runs/m1-driver-and-storage/supply-chain.log` |

### 逐例验收状态（18/18 映射用例）

- **`PLAT-006`**：`passed`（真实受管子进程剥离 `AURIGA_LOCAL_IPC_*`/`AURIGA_OWNER_CHANNEL`、原样传递 Shell 元字符参数、托管 PID 精确识别）。
- **`PLAT-007`**：`passed (Win11)` / `not-run (Unix)`（Windows Job Object 确定性回收主/孙进程并核验 OS 进程表死亡；Unix `-pgid` 与 `unix_wait_timeout_keeps_pgid_until_grandchildren_exit` 待 Linux/macOS CI）。
- **`PLAT-013`**：`passed (Win11)` / `not-run (Unix)`（Win11 校验 `HANDLE_FLAG_INHERIT == 0`、双向回显与 `drop(stdin)` 立即投递 EOF 退出码 0；Unix `FD_CLOEXEC` 分支待 Linux/macOS CI）。
- **`ACP-001`**：`passed (Win11)` / `not-run (Linux PR_SET_PDEATHSIG)`（临时线程退出后子进程存活并可继续 `session/new`、环境变量剥离、挂起带孙进程整树强杀与 OS 进程表无孤儿；Linux 内核 `PR_SET_PDEATHSIG` 待 Linux CI）。
- **`ACP-002`**：`passed`（`v2_full` -> `V2`、`v1_fallback` 校验带 `protocolVersion: 2` 后回退 `V1`、`unsupported_version` 返回 `ProtocolIncompatible`）。
- **`ACP-003`**：`passed`（`< 4 MiB` 合法换行大报文解析成功，`8 MiB` 无换行流立即截断并返回 `LineTooLarge { limit: 4 MiB }`、连接关闭且 PID 回收）。
- **`ACP-004`**：`passed`（`initialize` / `session/new` / `session/prompt` / `session/update` 顺序交付 / 反向 `session/request_permission` 透传并回写 `allow_once` / `session/resume` / `session/load` / 续轮 `prompt` / `session/cancel`）。
- **`ACP-005`**：`passed`（`-32601` 精确映射 `CapabilityUnsupported`、崩溃返回 `TransportClosed`、`hang_request` 超时返回 `Timeout`）。
- **`ACP-006`**：`passed`（`x_vendor_meta` 与 `900719925474099312345` 词法保真、错误摘要脱敏无控制字符及提示词秘文、`workspace_dependency_rules` 全通过；`cargo deny check` 子项 `not-run`）。
- **`TRNS-001`**：`passed`（`auto_vacuum=2`、`journal_mode=wal`、`user_version=1`，高版本 `99` 拒启且 SHA-256 零改写、历史数据完整）。
- **`TRNS-002`**：`passed`（窗口批合并、跨批 `Append`、`Replace` 粘滞、`generation_2` 隔离、`ForwardFromFirst` / `BackwardFromLatest` `limit=2` 双向翻页）。
- **`TRNS-003`**：`passed`（`queue_capacity=2` 阻塞下 64 条突发 <200ms 非阻塞返回 `DroppedWithWriteGap`、故障注入写缺口持久化与正常对照会话隔离）。
- **`TRNS-004`**：`passed`（子进程异常退出后仅未排空会话 A 为 `is_dirty=true`、冷会话 B 保持 `is_dirty=false` 与 `last_event_seq=5`；损坏库返回 `CorruptDatabase`）。
- **`TRNS-005`**：`passed`（`put_blob` / `read_blob_range`、过期临时 Blob 与 `.tmp-orphan` 清理、7 类路径穿越/非法 `blob_id` 拒绝、`delete_session_hard` 后 `freelist_count=0` 且 `pages_after < pages_before`、保留会话 Y 完好）。
- **`CSTR-001`**：`passed`（同进程独立连接及独立子进程并发写均被 `SQLITE_BUSY`/`LOCKED` 拒斥，`shutdown()` 后重开数据完整）。
- **`CSTR-002`**：`passed`（`v1->v7` 迁移与 `max_backups=5` 轮转、独立只读打开备份验真、失败迁移回滚 `user_version=1` 且 `test_v2_partial` 清除、备份保留）。
- **`CSTR-003`**：`passed`（高版本 `99` 返回 `IncompatibleNewerSchema`，SHA-256 零字节变动且无 `-wal`/`-shm`/`backups/` 残留）。
- **`CSTR-004`**：`passed`（`InMemoryControlStore` 与 `SqliteControlStore` 18 项操作轨迹完全一致；`HostSnapshotRecoveryAdapter` 健康/写缺口/损坏降级为 `unavailable()` 全部精确）。

- 合并后在 `main` 提交 `e403976c` 补验通过 `PLAT-007`、`PLAT-013` 的 Linux/macOS 分支。两个平台的 `ACP-001_lifecycle_spawner_and_tree_reap` 均通过，Linux 用例覆盖发起拉起的临时线程退出后仍可新建会话，以及挂起主/孙进程回收。`ACP-006` 关联的 `cargo deny check` 也已通过。[主线 CI](https://github.com/lindongfang/Auriga/actions/runs/47046058736)
