# Proposal

## Why

在单个 Git 仓库并发启动或分叉多个编码代理会话时，共享同一工作树目录会导致文件修改互相踩踏；同时在 Windows 平台上，若不先排空活跃会话受管进程组与只读热连接池对目录的工作路径句柄，直接移除 Worktree 会触发 NTFS 句柄锁死报错。基于已归档的 `C-01`（`#299` / PR `#317`）契约底座，现在推进 GitHub Issue `#304`（`B-04`），打通跨平台无 Shell Git Worktree 隔离创建、原生 Fork 挂载与按需安全回收闭环。

## Success Criteria

- `SC1`（100% 无 Shell 与严格 Git Ref 白名单）：所有 `git` 调用经可执行文件绝对路径与参数数组直接执行（固定注入 `GIT_TERMINAL_PROMPT=0`、`GIT_OPTIONAL_LOCKS=0` 与有界超时），严禁经 `sh -c` 或 `cmd.exe /c` 拼接；严格拦截前导 `-`（防 `--upload-pack` 等参数注入）、空白符、`..`、控制字符、`.lock` 后缀、Shell 元字符及非法路径穿越分支名。
- `SC2`（隔离创建与原生 Fork 挂载）：`session_create` 与 `session_fork` 支持基于 `useWorktree`、`baseBranch`、`newBranch` 在受控隔离目录下通过 `git worktree add -b` 准备独立工作树，将会话 `canonical_workspace_path` 绑定至该隔离目录并持久化 `git_branch`、`is_worktree`、`worktree_path`（脱敏相对标识）与 `worktree_cleaned`；同分支或同目录冲突返回可恢复错误，构建或绑定失败时必须自动回滚清理新建工作树。
- `SC3`（防误删保护）：`session_archive` 与 `session_delete_hard` 在 `cleanupWorktree == false`（默认）时绝对禁止移除磁盘 Worktree 目录，且任何情况下绝不删除非受管普通工作区或主仓库根目录。
- `SC4`（Windows 目录句柄先排空铁律）：当 `cleanupWorktree == true` 触发受管 Worktree 清理前，必须先停止并等待整树回收绑定该 `canonical_workspace_path` 的全部活跃 `SessionActor` 受管进程组（Windows Job Object / Unix `-pgid` 归零），同时驱逐所有后端中占用该路径的 `ExternalReadWarmer` 只读热进程，确认句柄释放后再执行 `git worktree remove --force` 与 `git worktree prune`（以主仓库为 `cwd`），实现 Windows 下零句柄锁死错误并同步更新 `worktree_cleaned` 状态。
- `SC5`（物理边界与向后兼容）：核心实现严格限定在 `crates/platform/src/worktree.rs`、`crates/control-plane`（经窄端口委托与 `control.db` 存储契约）与 `crates/host`（`src/worktree_adapter.rs`、`src/control_store.rs`、`src/harness_adapter/`），零 `clients/*` 文件改动、零 `crates/contract` 破坏性改动，且未注入真实 `WorktreePort` 时的默认行为保持对 `C-01` 占位校验的向后兼容。

## What Changes

- 在 `auriga-platform` 新增 `worktree` 模块，提供无 Shell `git` 可执行文件解析与有界超时进程组执行、严格分支名白名单校验、受控隔离目录路径派生与越界校验、Git 仓库探测、Worktree 列举/创建与受管移除原语。
- 在 `auriga-control-plane` 新增 `ports::worktree::WorktreePort`（含默认 `UnsupportedWorktreePort`）及 `HarnessPort::evict_read_warmers_for_workspace` 窄端口，将 `control_store::SessionRecord` 与 `ControlStore` 扩展以承载 `git_branch`、`is_worktree`、`worktree_path`、`worktree_cleaned` 与清理状态更新；在 `SessionHub` 与 `ControlPlaneApp` 实现 `session_create`、`session_fork` 的 Worktree 创建挂载及失败补偿，并在 `session_archive`、`session_delete_hard` 中落实 `cleanupWorktree` 默认保护与先排空进程句柄再删除的有序清理流程；在 `load_session_summaries` 回填完整 Worktree 摘要字段。
- 在 `auriga-host` 将 `control.db` 只前进迁移至 `v6`（`sessions` 表新增 4 个 Worktree 字段），为 `HarnessDriverBackend`、`AcpBackend`、`CodexAppServerBackend` 与 `HostHarnessAdapter` 补齐按物理工作区路径全后端驱逐 `ExternalReadWarmer` 的能力，新建 `HostWorktreeAdapter` 并在 `HeadlessHost` 运行时完成装配与集成验证。

## Capabilities

### New Capabilities

无

### Modified Capabilities

- `host-platform`: 新增无 Shell Git Worktree 探测、严格 Git Ref 白名单校验、受控隔离路径创建及受限目录清理原语。
- `control-store`: 新增 `control.db` `v5 -> v6` 在线迁移（为 `sessions` 表增加 Worktree 元数据列）与清理状态更新端口，保证内存替身与真实 SQLite 存储一致。
- `session-execution`: 解除 `C-01` 的 Worktree 控制面占位拦截，实现基于 `WorktreePort` 的会话创建/Fork 挂载、失败回滚、防误删保护及清理前受管进程与只读连接池先排空编排。

## Impact

- **受影响 Crate**：`crates/platform`（`src/lib.rs`、`src/worktree.rs`）、`crates/control-plane`（`src/ports/worktree.rs`、`src/ports/mod.rs`、`src/ports/control_store.rs`、`src/ports/harness.rs`、`src/domain/session_hub.rs`、`src/app/mod.rs` 及对应测试）、`crates/host`（`src/lib.rs`、`src/worktree_adapter.rs`、`src/control_store.rs`、`src/runtime.rs`、`src/harness_adapter/`、`tests/git_worktree_isolation.rs`）。
- **零改动边界**：`crates/contract`、`crates/harness-driver`、`crates/transcript`、`crates/remote-gateway` 与 `clients/*` 均零代码改动；`auriga-platform` 保持零工作区依赖且零 `tokio`/`rusqlite`/`tracing` 依赖；`auriga-control-plane` 内部保持 `ingress -> app -> domain -> ports` 单向依赖。
- **跨变更与协作者**：承接已合入 `C-01`（PR `#317`）；为后续前端 `#310`（`F-03`）与 `#312`（`F-04`）提供完整后端 Worktree 生命周期能力；与 `B-03`（`feat/b03-model-permission-switch`）共享 `session_create`/`ControlStore` 演进时保持按各自字段独立，不阻塞本单交付。

## Exploration

- **用户已确认需求**：用户指令要求“现在开始在新分支推进 https://github.com/lindongfang/Auriga/issues/304”。Issue `#304` 明确要求承接 `#299`（`C-01`），仅改 `crates/platform`、`crates/host`、`crates/control-plane`（零 `clients/*` 改动），实现无 Shell Git Worktree 原语、严格 Git Ref 白名单、防误删、Windows 句柄先排空铁律以及创建/Fork/归档/硬删除控制面闭环。
- **基线核查结论**：本地工作区已从 `origin/main`（`0d434d0d`，含 `C-01` 归档与 `contract` 冻结 DTO）切出独立工作树 `.worktrees/b04-git-worktree`（分支 `feat/b04-git-worktree`）。`SessionCreateParams`、`SessionForkParams`、`SessionArchiveParams`、`SessionDeleteHardParams` 与 `SessionSummary` 的字段和线格式已在 `C-01` 冻结；`control.db` 当前最新版本为 `v5`（升级至 `v6` 新增 `sessions` 4 列）。
- **术语与 ADR 核查**：复核 `docs/glossary.md`，现有术语 `SessionActor` 与 `control.db` 职责完全覆盖本变更语义，无需新增术语或新增 ADR（架构完全沿用 `docs/architecture/modules.md` 与 `docs/architecture/platform.md` 既定分层与句柄回收约束）。
