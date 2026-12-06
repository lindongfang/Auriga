# Design

## Context

`C-01`（PR `#317`）已在 `auriga-contract`、`@auriga/contract-client` 与 `auriga-protocol.v1.schema.json` 中冻结了 Worktree 相关全部跨端协议字段（`SessionCreateParams`/`SessionForkParams` 的 `use_worktree`/`base_branch`/`new_branch`、`SessionArchiveParams`/`SessionDeleteHardParams` 的 `cleanup_worktree`、以及 `SessionSummary` 的 `git_branch`/`is_worktree`/`worktree_path`/`worktree_cleaned`），并在 `auriga-control-plane` 预置了返回 `CapabilityUnsupported` 的入口保护桩。

当前仓库的工作区依赖门禁（`crates/host/tests/workspace_dependency_rules.rs`）要求：
- `auriga-platform` 零工作区依赖，零 `tokio`/`rusqlite`/`tracing` 传递依赖；
- `auriga-control-plane` 仅依赖 `auriga-contract`，内部保持 `ingress -> app -> domain -> ports` 四层单向依赖；
- 除 `auriga-platform` 外不得直接引入操作系统 FFI 依赖；
- `auriga-host` 负责装配 `ControlStore`（当前 `control.db` schema 为 `v5`）、`HostHarnessAdapter` 与 `HeadlessHost`。

## Goals / Non-Goals

**Goals:**
- 在 `crates/platform/src/worktree.rs` 实现 100% 无 Shell Git Worktree 原语，包含严格 Ref 白名单、有界超时进程树强杀兜底、受控隔离目录映射与防越界清理校验。
- 在 `crates/control-plane` 经 `ports::worktree::WorktreePort` 与 `HarnessPort::evict_read_warmers_for_workspace` 窄端口接入 Worktree 创建、原生 Fork 挂载、失败回滚及 `cleanup_worktree` 防误删与句柄先排空清理编排。
- 在 `crates/host` 升级 `control.db` 至 `v6`（持久化 `sessions` 的 4 个 Worktree 字段），实现 `HostWorktreeAdapter` 并在所有驱动后端支持按工作区路径一次性驱逐 `ExternalReadWarmer` 热进程。
- 在三平台（重点针对 Windows 进程 `cwd` 句柄锁死）通过端到端集成测试验证并发隔离、防误删与先排空后清理的确定性。

**Non-Goals:**
- 零 `clients/*` 文件改动与零 `crates/contract` 线协议改动（`#310` / `#312` 属于前端协同分支）。
- 不在本变更解除 `SessionCreateParams.model`/`permission_mode`、`session_rename`、`session_config_update`、`host_concurrency_update` 或 `pairing_request_decide.granted_role` 的占位保护（分属 `B-01`、`B-02`、`B-03`、`B-08`）。
- 不尝试在 Worktree 移除时自动强制删除 Git 本地分支或强行推送远端（仅移除受管工作树目录并执行 `git worktree prune`，避免误删用户未合并提交）。

## Decisions

### 1. 无 Shell Git Worktree 原语与严格 Ref 白名单（`crates/platform/src/worktree.rs`）

1. **零 Shell 执行器与环境净化**：
   - 新增 `resolve_git_executable(base_env)`：依次检索 `base_env`（Windows 下按 ASCII 大小写不敏感匹配 `PATH`/`Path`）或当前进程 `PATH` 中的 `git.exe`（Windows）/ `git`（Unix）常规文件，获取绝对路径。
   - **修复 `ManagedProcessSpec::build_clean_env`**：对 `base_env` 与 `env_overrides` 统一强制过滤 `!k.is_empty() && !k.contains('=') && !k.contains('\0') && !v.contains('\0')`（杜绝 Windows `=C:` / `=ExitCode` 内部隐式键透传触发 `build_windows_env_block` 失败）；在 `#[cfg(windows)]` 下插入 `base_env` / `env_overrides` 时先移除 `merged` 中 ASCII 大小写相等的既有键（如覆盖父进程 `"Path"` 为注入 `"PATH"`），彻底解决大小写双键歧义。
   - `git` 执行器默认设置 `inherit_parent_env = true`（确保 Windows 保留 `SystemRoot`/`TEMP` 等系统变量），若提供 `base_env`（如 `LoginEnvSnapshot` 或测试隔离 `PATH`）则精确覆盖同名键，并在 `env_overrides` 固定写入 `GIT_TERMINAL_PROMPT=0`、`GIT_OPTIONAL_LOCKS=0`、`LC_ALL=C`。
   - **管道排空与防挂起线程回收**：两个独立读线程各自仅缓存在内存中的前 `1 MiB` 字节（超出部分标记截断并**继续读空抛弃直到 `EOF`**，绝不让写满管道阻塞子进程）；主线程带 `timeout`（默认 `30s`）轮询等待主子进程退出，超时立即调用 `ManagedProcessGroup::terminate_and_wait` 强杀整树；即使主进程正常退出，若读线程在极短宽限（如 `200 ms`）内仍未到达 `EOF`（表明衍生孙进程仍握持管道写端），兜底执行 `ManagedProcessGroup::terminate_and_wait` 强杀残余孙进程关闭写端后安全 `join` 读线程。
2. **严格 Git Ref 白名单（`validate_git_branch_name` / `validate_new_branch_name`）**：
   - 长度 `1..=255`；拒绝以 `-` 开头（防 `--upload-pack` 等 Git 参数注入）；拒绝任何空白字符或 ASCII 控制字符；
   - 仅允许白名单字符 `[A-Za-z0-9._/-]`，天然拦截 `; & | $ ( ) < > ' " ` \ ! % # ~ ^ : ? * [ ] { } @` 等全部 Shell 与 Git 通配符；
   - 拒绝 `/` 或 `.` 开头/结尾、拒绝 `..`、`//`、`/.`、`./`，拒绝任意分段为空、`.` 开头或 `.lock` 结尾；`validate_new_branch_name` 额外拒绝字面值 `HEAD`。
3. **受控隔离路径生成与严格两级防越界校验**：
   - 隔离根目录默认置于宿主应用数据目录 `<data_dir>/worktrees`；
   - 基于规范化主仓库根路径计算 16 位十六进制 FNV-1a 哈希 `<repo_hash>`，基于目标分支名计算安全前缀（仅保留 `[A-Za-z0-9_-]`，最多 40 字符）+ 8 位分支哈希 `<slug>-<branch_hash>`，拼装为 `<managed_root>/<repo_hash>/<slug>-<branch_hash>`（脱敏展示标识：`worktrees/<repo_hash>/<slug>-<branch_hash>`）；
   - `ensure_path_within_managed_root` 要求 `managed_root` 已存在并完成物理规范化（不支持对尚不存在根目录放行删除）；对 `target` 做存在或祖先回溯规范化（并拒绝 `..` 词法段及指向 `managed_root` 外部的符号链接/连接点），**强制要求 `target != managed_root` 且在删除入口校验相对 `managed_root` 精确包含恰好两级普通目录段 `<repo_hash>/<wt_dir>`**（既绝不放行 `managed_root` 自身，也绝不放行 `<repo_hash>` 聚合父目录）；所有 `git worktree add`/`remove` 路径参数前显式传入 `--` 分隔符。
4. **Windows `git worktree remove` 主仓库 `cwd` 解析与残缺兜底**：
   - `remove_git_worktree` 优先检查 `<wt>/.git`：若为文件且含 `gitdir: <p>`（相对 `<wt>` 解析为绝对路径），读取 `<gitdir>/commondir`（默认为 `../..`）定位到主仓库 `.git` 目录并取其父目录，经 `canonicalize_workspace_path` 确认得到 `main_repo_root`（绝不对 `.git/worktrees/<name>` 元数据目录直接运行 `git rev-parse --show-toplevel`）；仅当 `<wt>/.git` 为目录或缺失但仓库仍可读时才回退 `probe_git_repo(worktree_path)`。
   - 同时核验 `canonical(wt) != canonical(main_repo_root)` 后，以 **`main_repo_root`** 作为 `cwd` 执行 `git worktree remove --force -- <canonical_wt_path>` 与 `git worktree prune`；若目标受管两级目录已是缺少 `.git` 的半残缺目录，则在严格通过两级受管路径校验后直接安全移除残缺目录并放行返回（不留下无法删除的孤儿）；
   - **Windows 半失败解绑兜底实测机制**：Windows 下首次 `git worktree remove --force` 若恰好遭遇短暂独占句柄（如 `share_mode(0)`），Git 会在退出前先删除 `<wt>/.git` 与元数据注册随后再因无法删除被锁文件返回非 `0`；紧接着直接重试 `git worktree remove` 会立即报 `fatal: '...' is not a working tree`。因此重试分支若观测到 `!canon_wt.join(".git").exists()` 或目标已不再存在于 `git worktree list` 且仍严格通过两级受管隔离边界校验，即刻转入 `remove_dir_with_retries(&canon_wt)` 并执行 `git worktree prune`；全流程提供有界短重试（最多 6 次 × 100ms，总计最多 7 次尝试）并以 `worktree_remove_retry_count()` 暴露原子计数供测试校验，绝不吞掉持续占用或权限错误。

### 2. 控制面窄端口、`control.db` v6 迁移与向后兼容契约

1. **`WorktreePort`（`crates/control-plane/src/ports/worktree.rs`）与 `HarnessPort` 全后端驱逐**：
   - `WorktreePort` 定义 `is_enabled() -> bool`、`probe_git_branch(workspace_path)`、`prepare_worktree(WorktreeCreateRequest)` 与 `remove_worktree(canonical_worktree_path)`；`WorktreeCreateRequest` 与 `WorktreePrepared` 均实现自定义脱敏 `Debug` 隐藏物理路径。
   - `AppConfig` 新增 `pub worktree_port: Arc<dyn WorktreePort>`，默认构造 `AppConfig::new` 注入 `UnsupportedWorktreePort`（`is_enabled() == false`），确保未注入宿主实现时既有 `C-01` 占位测试仍返回 `CapabilityUnsupported`。
   - `HarnessPort` 新增默认空操作方法 `evict_read_warmers_for_workspace(&self, canonical_workspace_path: &str)`。`HostHarnessAdapter` 必须依次遍历 `acp_backend`、`codex_backend` 与 `native_backends` 表中**全部**已注册后端执行驱逐。
   - **修复只读热池在途关闭竞态**：在 `ExternalReadWarmer`（`acp_backend.rs`）与 `CodexReadWarmer`（`codex_app_server_backend.rs`）中维护按规范化工作区索引的在途异步关闭追踪集（覆盖 `BorrowedReadConn::drop` / `BorrowedCodexReadConn::drop` 后台 `spawn` 的关闭任务及 TTL reaper 到期关闭窗口——`run_read_warmer_reaper` / `run_codex_read_warmer_reaper` 均须在向追踪集登记关闭任务或持关闭锁期间完成进程关闭）；`evict_for_workspace` 除了取出仍在槽内的热连接并同步关闭、同时清理空 `ReadWarmerKey` 槽位外，**必须 `await` 对应工作区上全部已登记的在途关闭任务彻底退出**后再返回，消除先释锁再关闭导致的 Windows 竞态。
2. **`control.db` `v5 -> v6` 迁移与 `ControlStore` 扩展**：
   - `CURRENT_CONTROL_SCHEMA_VERSION` 升至 `6`；`MIGRATION_V5_TO_V6_SQL` 在单事务内为 `sessions` 表增加 `git_branch TEXT`、`is_worktree INTEGER NOT NULL DEFAULT 0`、`worktree_path TEXT`、`worktree_cleaned INTEGER NOT NULL DEFAULT 0`。
   - `SessionRecord` 同步增加对应 4 个字段并实现自定义脱敏 `Debug`（隐匿 `title` 与 `worktree_path` 原文），`ControlStore` 新增 `mark_session_worktree_cleaned(session_id, cleaned, updated_at_ms)`，在 `InMemoryControlStore` 与 `SqliteControlStore` 保持严格一致语义。

### 3. 控制面创建、原生 Fork、失败补偿与句柄先排空编排

1. **`session_create` 与 `session_fork`**：
   - 保持 `C-01` 占位拦截：`session_create` 若携带 `model` 或 `permission_mode` 仍返回 `CapabilityUnsupported`。
   - **空字符串 vs 缺省区分**：若传入 `base_branch: Some("")` 或 `new_branch: Some("")`（或仅含空白），一律视为显式传入非法分支名，触发校验返回 `ContractErrorCategory::InvalidRequest`，绝不静默回退为 `None`。
   - 若请求启用 Worktree（`use_worktree == Some(true)` 或任一 `base_branch`/`new_branch` 为 `Some`）：
     - 先判断 `!worktree_port.is_enabled()` → 立即返回 `ContractErrorCategory::CapabilityUnsupported`（兼容 `C-01`）；
     - 若 `use_worktree != Some(true)` 却传入 `base_branch`/`new_branch` → 返回 `ContractErrorCategory::InvalidRequest`。
   - 未开启 Worktree 时：`session_create` 在 `worktree_port.is_enabled()` 时可选探测一次当前分支填充 `git_branch`；`session_fork` 沿用源会话工作区（且共享同一个 `workspace_id`）。
   - 启用 Worktree（`use_worktree == Some(true)`）时：
     - 若 `new_branch` 为 `None`，自动生成确定性安全分支名 `auriga/wt-<boot_hex>-<seq>`（保证满足 Ref 白名单）；
     - 先调用 `worktree_port.prepare_worktree(...)` 在隔离目录建立 Worktree 并返回规范化路径；
     - `session_create` 将 `WorkspaceRecord.canonical_path` 绑定至 `prepared.canonical_worktree_path`，写入带 `git_branch`/`is_worktree=true`/`worktree_path=Some(display)`/`worktree_cleaned=false` 的 `SessionRecord`；
     - `session_fork` 以 `prepared.canonical_worktree_path` 构造 `HarnessLaunchSpec` 调用 `harness_port.fork_thread(...)` 后登记新工作区与派生 `SessionRecord`；
     - **原子性失败补偿**：若 `prepare_worktree` 成功之后的 `fork_thread`、落库或 `ensure_actor_for_record` 任一步骤失败，立即异步调用 `worktree_port.remove_worktree(&prepared.canonical_worktree_path).await` 回收新建工作树后再返回原错误，杜绝孤儿 Worktree。
2. **`session_archive` 与 `session_delete_hard` 清理与句柄先排空顺序**：
   - **入口 `C-01` 前置守卫（最高优先级）**：在检查参数、拿删会话锁或查库之前，必须优先执行：
     `if params.cleanup_worktree && !self.worktree_port.is_enabled() { return Err(ContractErrorCategory::CapabilityUnsupported); }`，保证未注入真实 `WorktreePort` 时对任意输入（含普通会话与不存在 ID）与既有 `C-01` 回归测试 100% 兼容。
   - **`cleanup_worktree == false`**：绝不调用 `remove_worktree`，完整保留磁盘目录。
   - **`cleanup_worktree == true` 且目标记录 `is_worktree == false` 或 `worktree_cleaned == true`**：绝不误删用户普通目录；归档或硬删除按常规推进。
   - **同工作区共享兄弟会话保护（防普通 Fork 拆毁在用目录）**：当 `cleanup_worktree == true && is_worktree && !worktree_cleaned` 时，在清理前查库统计同 `workspace_id` 下除当前 `session_id` 外是否还有其他会话记录；若存在其他关联会话（例如从该 Worktree 普通 Fork 出来的兄弟会话仍在共享同一隔离目录），拒绝清理磁盘目录并返回 `ContractErrorCategory::InvalidRequest`（确保普通非清理归档/硬删除仍可用，绝不误停兄弟会话或销毁其在用目录）。
   - **工作区清理并发互斥守卫**：在 `SessionHub` 维护 `cleaning_workspaces` 互斥集合，在 `session_archive(archived: true, cleanup_worktree: true)` 与 `session_delete_hard(cleanup_worktree: true)` 准备排空前持守卫锁定 `canonical_ws`（在 `Drop` 时自动释放），在清理窗口内同步阻断 `get_or_recover_actor` / `create_session` / `fork_session` 与外部只读预热（`external_sessions_list` / `external_session_preview` / `external_session_prompt`）对同一 `canonical_ws` 再次拉起或预热进程。
   - **排空与删除严格时序**（`cleanup_worktree == true && is_worktree && !worktree_cleaned`）：
     - 归档场景（要求 `archived == true`，`archived == false` 返回 `InvalidRequest`）：
       1. 获取 `WorkspaceCleaningGuard(canonical_ws)`；
       2. `session_hub.shutdown_actors_for_workspace(&canonical_ws).await`（等待全部绑定该 `canonical_ws` 的活跃 `SessionActor` 退出且受管进程组归零）；
       3. `harness_port.evict_read_warmers_for_workspace(&canonical_ws).await`（驱逐并等待全后端占该路径的 `ExternalReadWarmer` 热进程及其在途关闭任务彻底退出）；
       4. `worktree_port.remove_worktree(&canonical_ws).await?`；
       5. 落库 `mark_session_worktree_cleaned(&sid, true, now_ms)` 与 `set_session_archived(&sid, true, now_ms)`。
     - 硬删除场景：
       1. `begin_deleting_session(&sid)` + 获取 `WorkspaceCleaningGuard(canonical_ws)`；
       2. `delete_active_session(&sid).await` 停用目标会话并关闭订阅；
       3. 若存在 `native_session_id`，**先**在 `canonical_ws` 目录尚存时尽力调用 `delete_native_session`（注意：`CodexAppServerBackend::delete_native_session` 会借用并在返回时将热连接归还 `CodexReadWarmer`，因此必须置于下一步驱逐之前）；
       4. `session_hub.shutdown_actors_for_workspace(&canonical_ws).await` 确认无同路径残留活跃 `SessionActor` 受管进程组；
       5. `harness_port.evict_read_warmers_for_workspace(&canonical_ws).await` 驱逐并等待全后端只读热进程（含 `delete_native_session` 刚归还的池化连接与任何在途关闭任务）彻底退出；
       6. `worktree_port.remove_worktree(&canonical_ws).await?`（若移除失败，提前报错中止，暂不删除数据库与快照以便用户解除外部占用后重试）；
       7. 删除 `transcript` 快照与 `control.db` 会话记录并广播更新。

## Risks / Trade-offs

- [并发开发分支（如 `B-03`）可能后续也会触及 `control.db` 或 `SessionCreateParams`] → 本变更仅使用 `v6` 迁移新增 `sessions` 的 4 个 Worktree 字段，且保持 `SessionRecord` 字段命名与 `C-01` 冻结 DTO 完全一致，合入 `main` 后其他分支仅需顺延版本号。
- [Windows 上 `git.exe` 自身内部可能短暂持文件锁或外部防病毒软件异步扫描新建/待删目录] → 已将 `git worktree remove --force` 的 `cwd` 锁定为主仓库根目录、前置排空全部控制面/只读池受管进程，并加入有界短退避重试，同时绝不静默吞掉持续锁死错误。
- [未配置系统 `git` 的受限精简环境] → `probe_git_branch` 优雅返回 `None` 不阻断非 Worktree 会话；启用 Worktree 时通过 `ContractErrorCategory::InternalUnavailable` 明确报错而非隐式回退到共享主目录。

## Migration Plan

- `control.db` 采用既有 `SqliteControlStore` 在线备份 + 单事务 `v5 -> v6` 只前进迁移：旧版会话自动回填 `git_branch = NULL`、`is_worktree = 0`、`worktree_path = NULL`、`worktree_cleaned = 0`，不触发历史数据重算或外部 Git 探测；回滚仅需从迁移前自动保留的 `.bak` 恢复且高版本库被旧二进制零字节拒绝打开。
