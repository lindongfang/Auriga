# Plan

## Execution Model

- 执行：主执行者统筹，`coder` 在独立工作树 `D:/Project/Auriga/.worktrees/b04-git-worktree`（分支 `feat/b04-git-worktree`，独立 `CARGO_TARGET_DIR`）实现并完成子包自测闭环，集成后由不继承开发对话的独立 `tester` 验收、独立 `reviewer` 检视。
- 隔离：`tests.md` 已由独立 `tester` 子会话起草；编码阶段不进入起草 `tests.md` 的同一子会话；交付阶段 `tester` 与 `reviewer` 均不继承 `coder` 开发对话，绑定同一本地分支干净 Git `commit SHA` 并行验收与检视。
- 门禁：只设两道独立门禁——① 编码前（`node testing/suites/verify-suite.mjs --change git-worktree-isolation` 与 `npm run check:spec` 通过后，由独立 `reviewer` 按绑定 `[Lens-*]` 审阅 6 份产物并完成受控收敛）；② 集成交付（本地分支固定单一干净 Git `commit SHA` 后由独立 `tester` 与 `reviewer` 并行验收与靶向收敛检视）。

## Parallel Assessment

- 串行主链：`WP1`（`auriga-platform::worktree` 原语）与 `WP2`（`auriga-control-plane` 窄端口、存储契约与生命周期编排）在逻辑上无直接源码写范围重叠，但 `WP3`（`auriga-host` 存储迁移 v6、`HostWorktreeAdapter` 与全后端 `ExternalReadWarmer` 驱逐）同时依赖 `WP1` 与 `WP2`，`WP4`（三平台 Windows 句柄先排空端到端集成测试）依赖 `WP1`–`WP3` 全部完成。因此按 `WP1 -> WP2 -> WP3 -> WP4` 顺序在单一工作树推进，零合并冲突。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | 实现无 Shell Git Worktree 原语、严格 Ref 白名单全集拦截、受控两级隔离目录校验、`gitdir`/`commondir` 解析、防越界清理、超时进程树强杀与 `ManagedProcessSpec::build_clean_env` 净化（覆盖 `PLAT-022`、`PLAT-023`） | none | coder | `crates/platform/src/lib.rs`、`crates/platform/src/process.rs`、`crates/platform/src/worktree.rs` | `auriga_platform::worktree` 完整实现、环境净化修复与安全/功能单测 | `cargo test -p auriga-platform --locked` |
| WP2 | 扩展控制面窄端口（`WorktreePort`、`ControlStore`、`HarnessPort`）、`SessionHub` 与 `ControlPlaneApp` 实现创建/Fork/失败回滚、`cleanupWorktree` 防误删与先排空后清理编排（覆盖 `SESS-027`、`SESS-028` 控制面语义） | none | coder | `crates/control-plane/src/ports/mod.rs`、`crates/control-plane/src/ports/worktree.rs`、`crates/control-plane/src/ports/control_store.rs`、`crates/control-plane/src/ports/harness.rs`、`crates/control-plane/src/domain/session_hub.rs`、`crates/control-plane/src/app/mod.rs`、`crates/control-plane/src/*.rs` | `WorktreePort`、内存存储与控制面全链路生命周期单测 | `cargo test -p auriga-control-plane --locked` |
| WP3 | 升级 `control.db` v5->v6、实现全后端按工作区路径驱逐 `ExternalReadWarmer`、新建 `HostWorktreeAdapter` 并在 `HeadlessHost` 完成装配（覆盖 `PLAT-024`、`CSTR-010`） | WP1, WP2 | coder | `crates/host/src/lib.rs`、`crates/host/src/worktree_adapter.rs`、`crates/host/src/control_store.rs`、`crates/host/src/runtime.rs`、`crates/host/src/harness_adapter/spi.rs`、`crates/host/src/harness_adapter/mod.rs`、`crates/host/src/harness_adapter/drivers/acp_backend.rs`、`crates/host/src/harness_adapter/drivers/codex_app_server_backend.rs`、`crates/host/src/*.rs`、`crates/host/tests/*.rs` | `v6` 在线迁移、跨后端驱逐与 `HostWorktreeAdapter` 及单元测试 | `cargo test -p auriga-host --lib --locked` |
| WP4 | 编写并运行真实 Git + 真实 `HeadlessHost` 端到端集成测试，验证并发隔离、原生 Fork、防误删及 Windows 进程组与只读热池先排空后删除（覆盖 `PLAT-024`、`SESS-027`、`SESS-028`） | WP1, WP2, WP3 | coder | `crates/host/tests/git_worktree_isolation.rs` | 入库端到端集成验收测试与工作区全量验证 | `cargo test -p auriga-host --test git_worktree_isolation --locked` |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | `auriga-platform` 无工作区依赖，先确立无 Shell `git` 与路径安全边界 | `cargo test -p auriga-platform --locked` |
| 2 | WP2 | `auriga-control-plane` 仅依赖 `auriga-contract`，确立窄端口与编排不变量 | `cargo test -p auriga-control-plane --locked` |
| 3 | WP3 | `auriga-host` 汇聚平台原语、控制面端口、`control.db` v6 与全后端驱逐实现 | `cargo test -p auriga-host --lib --locked` |
| 4 | WP4 | 端到端集成验证与全工作区依赖门禁、格式、Clippy 与全量测试 | `cargo test --workspace --all-targets --all-features --locked` |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `node testing/suites/verify-suite.mjs --change git-worktree-isolation`（工作树根目录） | `git-worktree-isolation` 变更 6 产物结构与 100% 映射校验退出码 `0` |
| PV2 | `cargo test -p auriga-platform --locked`（工作树根目录） | 覆盖 `PLAT-022`、`PLAT-023`：非法分支名全拦截零进程拉起、超时全树强杀、隔离创建与防越界清理通过 |
| PV3 | `cargo test -p auriga-control-plane --locked`（工作树根目录） | 覆盖 `CSTR-010`（内存轨）、`SESS-027`、`SESS-028`（控制面编排、补偿回滚、防误删与分层门禁）全部通过 |
| PV4 | `cargo test -p auriga-host --test workspace_dependency_rules --test git_worktree_isolation --locked` 与 `cargo test -p auriga-host --lib --locked` | 覆盖 `PLAT-024`、`CSTR-010`（SQLite v6）、`SESS-027`、`SESS-028` 端到端与句柄排空通过 |
| PV5 | `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings`、`cargo test --workspace --all-targets --all-features --locked`、`openspec validate --all --strict && openspec validate --archived --strict` 与 `git diff --name-only origin/main -- clients/ crates/contract/` | 全工作区编译/Clippy/全量测试零警告零失败；`clients/*` 与 `crates/contract` 改动文件数严格为 `0` |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁（方案与用例靶向审阅） | 独立 `reviewer`（Role=`Independent Pre-Code Reviewer`） | `[Lens-Platform]` `[Lens-Security]`：无 Shell `git` 执行、严格 Ref 白名单（含前导 `-` 与 `..`）、Windows 主仓库 `cwd` 移除与句柄先排空时序、越界防误删、`control.db` v5->v6 只前进迁移、`WorktreePort` 与既有 `C-01` 兼容、测试防假阳性 | `verify-suite.mjs --change git-worktree-isolation` 与 `check:spec` 通过且 R1/R2 收敛零未决高危问题 | passed | R1 -> R2 (clean-pass)：R1 提出的 `PRE-001`~`PRE-007` 全部核验关闭；R2 冷启动收敛审 0 新增发现；`verify-suite.mjs` 与 `openspec validate --strict` 退出码 0 |
| 集成交付门禁（绑定集成 `commit SHA`） | 独立 `reviewer`（Role=`Independent Delivery Reviewer`） | `[Lens-Platform]` `[Lens-Security]`：集成 `commit SHA` 的 `git diff` 真实实现、受管进程树与 `ExternalReadWarmer` 排空顺序、失败补偿回滚、零 `clients/*` 改动、脱敏 `Debug`、测试断言真伪与 `Verification Results` 证据 | 独立 `tester` 必需用例全通过且 R1/R2 审阅零未决高危问题 | passed | `commit 804c4a9b98bf60f01af894709147c8b7a3ba804b` 经独立 `tester`（`4a8acf42`，Windows 本机 6 项必需用例全部通过）与独立 `reviewer`（`e017204c`，`[Lens-Platform]` + `[Lens-Security]` 全量只读审阅 `0 findings / clean-pass`）双通过 |

## Main E2E

```yaml
mode: required
```

端到端验收通过 `crates/host/tests/git_worktree_isolation.rs` 在完全隔离的临时目录（独立 `--data-dir`、`--log-dir`、独立本地 `git init` 仓库及 `<data_dir>/worktrees` 隔离根目录）装配真实 `HeadlessHost`（含真实 `HostWorktreeAdapter`、`SqliteControlStore` v6、`TranscriptStore` 与 `HostHarnessAdapter`）并调用本机真实 `git` 可执行文件执行；模拟子进程采用受管桩绑定工作区 `cwd` 与只读热池占锁句柄，测试结束及异常退出后确保全部受管进程组归零并清理全部临时目录。

## Risks

- Windows 环境下若在 `git worktree remove` 前未先排空同一 `worktree_path` 上的全部 `SessionActor` 子进程及各后端 `ExternalReadWarmer` 热进程，会触发 NTFS 目录句柄占用报错；通过 `shutdown_actors_for_workspace` -> `evict_read_warmers_for_workspace` 严格排序、以主仓库根为 `cwd` 执行移除与 `prune` 及有限短退避重试缓解。
- 隔离工作树 `.worktrees/b04-git-worktree` 未包含预装 `node_modules`，`openspec` CLI 使用全局安装校验、`verify-suite.mjs` 为纯 Node 脚本；`clients/*` 零改动通过 `git diff` 及必要时只读比对或主仓已有工具链确认。

## Handoff

- 编码工作区：`D:/Project/Auriga/.worktrees/b04-git-worktree`（分支 `feat/b04-git-worktree`，基线 `0d434d0d`）。
- 读写边界：仅修改 `crates/platform`、`crates/control-plane`、`crates/host` 与 `openspec/changes/git-worktree-isolation/`；严禁改动 `clients/*`、`crates/contract` 及其他工作树。
- 交接后停手：完成 `WP1`–`WP4` 并提交干净受测集成 `commit SHA` 时，`tasks.md` 保持 `2.1` 为 `- [ ]`，交由独立 `tester` 与 `reviewer` 并行执行集成交付门禁。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| `PRE-001` | R1 pre-code reviewer | blocker | pre-code | `ExternalReadWarmer`/`CodexReadWarmer` 先释锁再关闭导致 `evict_read_warmers_for_workspace` 竞态返回及 `delete_native_session` 池化语义描述偏差 | pre-code-fix | closed | R1 核验关闭 |
| `PRE-002` | R1 pre-code reviewer | blocker | pre-code | `design.md` 遗漏 `session_archive`/`session_delete_hard` 在 `cleanup_worktree == true` 且 `!worktree_port.is_enabled()` 时的前置 `C-01` 兼容拦截 | pre-code-fix | closed | R1 核验关闭 |
| `PRE-003` | R1 pre-code reviewer | blocker | pre-code | `session_archive(cleanup_worktree: true)` 清理期无互斥并发恢复保护，且未防范普通 `fork_session` 共享兄弟会话拆毁在用目录 | pre-code-fix | closed | R1 核验关闭 |
| `PRE-004` | R1 pre-code reviewer | major | pre-code | `ManagedProcessSpec::build_clean_env` 未过滤 `base_env`/`env_overrides` 中的 `=` 键且 Windows 下大小写 `Path`/`PATH` 双键冲突 | pre-code-fix | closed | R1 核验关闭 |
| `PRE-005` | R1 pre-code reviewer | major | pre-code | `<wt>/.git` 需经 `commondir` 解析、`ensure_path_within_managed_root` 需锁定两级受管目录、参数加 `--` 及明确空分支名拒收与残缺目录兜底 | pre-code-fix | closed | R1 核验关闭 |
| `PRE-006` | R1 pre-code reviewer | major | pre-code | 读线程超 `1 MiB` 须持续读空至 EOF 且兜底强杀残留孙进程；`SessionRecord` 与 `CSTR-010` 脱敏 `Debug` 需对齐 | pre-code-fix | closed | R1 核验关闭 |
| `PRE-007` | R1 pre-code reviewer | minor | pre-code | `PLAT-023` 短暂占锁重试须断言重试计数 `>= 1`、`evict` 清理空 `ReadWarmerKey` 及 `control_store.rs` 旧 `v5` 测试同步 | pre-code-fix | closed | R1 核验关闭 |

## Verification Results

- 受测版本：`feat/b04-git-worktree`（`804c4a9b98bf60f01af894709147c8b7a3ba804b`，基线 `origin/main` `0d434d0d`）
- 执行者与环境：独立 `tester`（`4a8acf42`）在 `D:\Project\Auriga\.worktrees\b04-git-worktree`（Windows 11，独立 target 目录 `D:\Project\Auriga\.worktrees\.target-b04`，本机真实 `git` 可执行文件）执行；全工作区基线门禁于交付前完成并在锁定提交复跑全部 6 项用例与依赖规则校验
- 验证命令及退出码：
  - `cargo test -p auriga-platform worktree --locked` -> 退出码 `0`（`6 passed; 0 failed; 0 ignored; 32 filtered out`，全量 `auriga-platform` 补充回归 `37 passed; 0 failed; 1 ignored`，忽略项为 TPM 2.0 硬件探针，日志 `testing/runs/git-worktree-isolation/plat-022-023.log`、`testing/runs/git-worktree-isolation/plat-all.log`）
  - `cargo test -p auriga-host --test workspace_dependency_rules --locked` -> 退出码 `0`（`8 passed; 0 failed; 0 ignored`，日志 `testing/runs/git-worktree-isolation/workspace-rules.log`）
  - `cargo test -p auriga-control-plane control_plane_internal_directories_enforce_one_way_layering --locked` -> 退出码 `0`（`1 passed; 0 failed; 0 ignored`，日志 `testing/runs/git-worktree-isolation/plat-024-layering.log`）
  - `cargo test -p auriga-host warmer --locked` -> 退出码 `0`（库单测 `3 passed`，`m2_lifecycle_external_backup` `1 passed`，日志 `testing/runs/git-worktree-isolation/plat-024-warmer.log`）
  - `cargo test -p auriga-control-plane worktree --locked` 与 `cargo test -p auriga-control-plane --locked` -> 退出码 `0`（`67 passed; 0 failed` + `14 doctests passed`，日志 `testing/runs/git-worktree-isolation/cstr-010-memory.log`、`testing/runs/git-worktree-isolation/sess-025-026-control.log`）
  - `cargo test -p auriga-host control_store --locked` 与 `cargo test -p auriga-host --test storage_integration --locked` -> 退出码 `0`（`4 passed` + `1 passed` + `6 passed`，日志 `testing/runs/git-worktree-isolation/cstr-010-sqlite.log`、`testing/runs/git-worktree-isolation/cstr-storage-integration.log`）
  - `cargo test -p auriga-host --test git_worktree_isolation --locked` -> 退出码 `0`（`2 passed; 0 failed; 0 ignored`，日志 `testing/runs/git-worktree-isolation/plat-024-sess-025-026-host-e2e.log`）
  - `git diff --name-only origin/main -- clients/ crates/contract/` -> 退出码 `0`（输出为空，日志 `testing/runs/git-worktree-isolation/contract-clients-diff.log`）
  - 全工作区基线验证（受测快照等同代码）：`cargo fmt --all --check`、`cargo clippy --workspace --all-targets --all-features --locked -- -D warnings`、`cargo test --workspace --all-targets --all-features --locked`、`cargo test --workspace --doc --locked` 全部退出码 `0`

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| `PLAT-022` | Independent `tester` (`4a8acf42`) | `804c4a9b` | passed | `crates/platform/src/worktree.rs`：42 个非法分支名 0 进程启动、`build_clean_env` 净化与大小写覆盖、2 MiB 管道读空与超时/孙进程强杀均通过（`plat-022-023.log`、`plat-all.log`）；仅 Windows 本机实测，Unix 分支待 CI 矩阵验证 |
| `PLAT-023` | Independent `tester` (`4a8acf42`) | `804c4a9b` | passed | 真实 `git` 仓库探测、受控两级目录创建、同分支/基准分支报错、5 类越界防误删、半残缺目录兜底及 `share_mode(0)` 320 ms 占锁重试计数递增均通过（`plat-022-023.log`）；仅 Windows 本机实测 |
| `PLAT-024` | Independent `tester` (`4a8acf42`) | `804c4a9b` | passed | 依赖与分层门禁全绿、`clients/*` 与 `crates/contract` 零改动；`ExternalReadWarmer`/`CodexReadWarmer` 槽锁与在途关闭等待单测通过，真实受管 `codex`+`mock` 双后端 PID 清零与目录移除通过（`workspace-rules.log`、`plat-024-layering.log`、`plat-024-warmer.log`、`plat-024-sess-025-026-host-e2e.log`、`contract-clients-diff.log`） |
| `CSTR-010` | Independent `tester` (`4a8acf42`) | `804c4a9b` | passed | `control.db` `v5 -> v6` 在线备份升级、失败回滚保 `v5`、`v7`/`v99` 零字节 SHA-256 拒启、双轨一致与跨重启持久化及脱敏 `Debug` 校验全部通过（`cstr-010-memory.log`、`cstr-010-sqlite.log`、`cstr-storage-integration.log`） |
| `SESS-027` | Independent `tester` (`4a8acf42`) | `804c4a9b` | passed | `UnsupportedWorktreePort` 默认兼容拦截、空/未开标志分支拒收、`fork_thread` 失败回滚、真实 `git` + `HeadlessHost` + `mock_codex_app_server` 创建/自动命名/原生 Fork/冲突与重启持久通过（`sess-025-026-control.log`、`plat-024-sess-025-026-host-e2e.log`）；使用可控测试桩替代外部 CLI |
| `SESS-028` | Independent `tester` (`4a8acf42`) | `804c4a9b` | passed | `cleanupWorktree: false` 保留、非 Worktree/共享兄弟会话禁删、清理窗口并发阻断、`remove_worktree` 失败中止与全链路排空顺序及 Windows 双后端占锁彻底清除均通过（`sess-025-026-control.log`、`plat-024-sess-025-026-host-e2e.log`）；仅 Windows 本机实测且使用可控测试桩 |

- 未执行项与已知限制：macOS 与 Linux 三平台特定系统路径（如 `-pgid` 进程树强杀、Unix `kill(pid, 0)` 存活检查与 POSIX 符号链接防御）未在本机 Windows 环境运行，需由三平台 CI 矩阵完成覆盖；集成测试调用本机真实 `git` 可执行文件，驱动侧采用仓库内可控 `mock_codex_app_server` 与 `mock_acp_harness` 测试桩。
- 问题关闭依据：`PRE-001`~`PRE-007` 已于编码前门禁 R1->R2 核验关闭；集成交付审阅（`e017204c`，`[Lens-Platform]` + `[Lens-Security]`）结论为 `0 findings / clean-pass`，无新增未决问题。
