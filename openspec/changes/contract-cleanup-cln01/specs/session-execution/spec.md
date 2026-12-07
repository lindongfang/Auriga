## MODIFIED Requirements

### Requirement: Git Worktree 隔离创建、原生 Fork 挂载与按需先排空回收

控制面 MUST 通过窄端口支持在 `session_create` 与 `session_fork` 中按需创建绑定隔离的 Git Worktree（持久化元数据并脱敏路径，非法/空分支名与冲突报错，下游失败时补偿回滚）；`session_archive` 与 `session_delete_hard` 在 `cleanup_worktree == false` 或存在同工作区兄弟会话时 MUST 保留磁盘目录；仅当 `cleanup_worktree == true` 清理受管 Worktree 前 MUST 先加锁阻断并发重建与外部接管，等待全部绑定该路径的 `SessionActor` 受管进程组（含触发 `thread/unsubscribe` 解锁及临时目录清理）彻底退出后再移除并 `prune`。

#### Scenario: 并发双 Worktree 隔离创建、原生 Fork 挂载、冲突报错与失败补偿回滚

- **WHEN** 在同一 Git 仓库并发创建两个独立 Worktree 会话及一次启用 Worktree 的 `session_fork`，随后尝试以已被占用的分支名或空分支名创建 Worktree，并模拟驱动 `fork_thread` 失败时
- **THEN** 两个并发会话与派生会话 MUST 各自绑定独立隔离目录并写入互不干扰的文件（主仓库工作区保持干净），`SessionSummary` 准确回填且跨重启保留 `gitBranch`、`isWorktree`、`worktreePath`（`Debug` 脱敏）与 `worktreeCleaned`；冲突分支与显式空分支名创建 MUST 返回 `InvalidRequest`；`fork_thread` 失败 MUST 自动补偿清理刚创建的 Worktree 目录不留孤儿残留

#### Scenario: `cleanupWorktree: false` 防误删保护与 `cleanupWorktree: true` 句柄先排空清理

- **WHEN** 存在一个运行中或待卸载的受管 Worktree 会话时，先分别执行 `session_archive(cleanupWorktree: false)`、存在共享兄弟会话下的 `cleanupWorktree: true` 清理及针对非受管普通会话的 `session_delete_hard(cleanupWorktree: true)`，随后在无共享兄弟会话且活跃进程占锁窗口内执行 `session_archive(archived: true, cleanupWorktree: true)` 与 `session_delete_hard(cleanupWorktree: true)` 时
- **THEN** `cleanupWorktree: false`、共享兄弟会话场景与非受管工作区场景 MUST 完整保留磁盘目录（共享兄弟会话触发清理返回 `InvalidRequest`）；`cleanupWorktree: true` 清理受管 Worktree 前 MUST 先在工作区清理互斥守卫保护下将绑定该目录的活跃 `SessionActor` 受管进程组与在途停用卸载任务彻底排空归零，再无错误移除磁盘 Worktree 目录并清理 Git 元数据，同步将 `worktreeCleaned` 更新为 `true`（归档场景）或完成全链路硬删除清理（硬删除场景）

## REMOVED Requirements

### Requirement: 会话非阻塞后台预热、写令牌鉴权与空预热短空闲回收

**Reason**: 已从共享协议契约物理下线 `CommandPayload::SessionPrewarm`，同步清退控制面 `prewarm_session`、`ActorWarmupPhase::PrewarmOnly`、`WarmSessionEntry`、`TryEvictIdleHarness`、`evict_one_idle_warm_session` 与空预热 `180s` 短 TTL 策略，避免无意义子进程冷启开销。
**Migration**: 所有活跃会话统一遵循控制面标准空闲静默卸载策略（默认 `600` 秒，无运行中 `Run`、待决审批、待决提问与排队输入时触发回收）；冷会话在首轮 `session_prompt` 或 `session_config_update` 触发底层建连时自动完成初始化与配置同步。
