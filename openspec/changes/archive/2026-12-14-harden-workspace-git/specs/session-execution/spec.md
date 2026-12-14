# 工作树归属保护

## ADDED Requirements

### Requirement: 受管工作树清理须具备可复核的归属证据

受管清理和创建失败补偿 MUST 在控制面批准范围内核实物理路径与归属，仅凭目录布局、路径字符串或缺失的 Git 元数据 MUST NOT 删除现存目录。

#### Scenario: 首次清理归属不足
- **WHEN** 受管布局下已有目录但 Git 指针缺失、伪造、登记不匹配或归属查询失败
- **THEN** 系统 MUST 保留目录和内容，返回脱敏失败，不得标记清理完成或执行影响其他工作树的清理

#### Scenario: 已验证移除途中发生解绑或路径替换
- **WHEN** 已核实登记的工作树移除时遇到短暂占用并丢失元数据，或重试前目标被替换
- **THEN** 系统 MUST 仅对同次操作可证明仍为原对象且已解绑的残留执行有界清理，替换、无法核实或预算耗尽时停止并报告失败，其他工作树保持完整

## MODIFIED Requirements

### Requirement: Git Worktree 隔离创建、原生 Fork 挂载与按需先排空回收

控制面 MUST 通过窄端口支持在 `session_create` 与 `session_fork` 中按需创建绑定隔离的 Git Worktree（持久化元数据并脱敏路径，非法/空分支名与冲突报错，下游失败时发起受归属核验约束的补偿）；`session_archive` 与 `session_delete_hard` 在 `cleanup_worktree == false` 或存在同工作区兄弟会话时 MUST 保留磁盘目录；仅当 `cleanup_worktree == true` 清理受管 Worktree 前 MUST 先加锁阻断并发重建与外部接管，等待全部绑定该路径的 `SessionActor` 受管进程组（含触发 `thread/unsubscribe` 解锁及临时目录清理）彻底退出后再对已验证目标执行移除与 `prune --dry-run` 只读检查，确认目标解绑且不得清理旁树登记。

#### Scenario: 并发双 Worktree 隔离创建、原生 Fork 挂载、冲突报错与失败补偿回滚

- **WHEN** 在同一 Git 仓库并发创建两个独立 Worktree 会话及一次启用 Worktree 的 `session_fork`，随后尝试以已被占用的分支名或空分支名创建 Worktree，并分别在归属证据完整、丢失和清理受阻时模拟驱动 `fork_thread` 失败
- **THEN** 两个并发会话与派生会话 MUST 各自绑定独立隔离目录并写入互不干扰的文件（主仓库工作区保持干净），`SessionSummary` 准确回填且跨重启保留 `gitBranch`、`isWorktree`、`worktreePath`（`Debug` 脱敏）与 `worktreeCleaned`；冲突分支与显式空分支名创建 MUST 返回 `InvalidRequest`；`fork_thread` 失败 MUST 自动发起补偿，证据充分且可移除时清理本次创建目录不留孤儿残留，缺证时保留目录，缺证或回收失败均须报告脱敏失败

#### Scenario: `cleanupWorktree: false` 防误删保护与 `cleanupWorktree: true` 句柄先排空清理

- **WHEN** 存在一个运行中或待卸载的受管 Worktree 会话时，先分别执行 `session_archive(cleanupWorktree: false)`、存在共享兄弟会话下的 `cleanupWorktree: true` 清理及针对非受管普通会话的 `session_delete_hard(cleanupWorktree: true)`，随后在无共享兄弟会话且活跃进程占锁窗口内执行 `session_archive(archived: true, cleanupWorktree: true)` 与 `session_delete_hard(cleanupWorktree: true)` 时
- **THEN** `cleanupWorktree: false`、共享兄弟会话场景与非受管工作区场景 MUST 完整保留磁盘目录（共享兄弟会话触发清理返回 `InvalidRequest`）；`cleanupWorktree: true` 清理受管 Worktree 前 MUST 先在工作区清理互斥守卫保护下将绑定该目录的活跃 `SessionActor` 受管进程组与在途停用卸载任务彻底排空归零，确认归属后移除磁盘 Worktree 目录并清理 Git 元数据，仅确认移除与解绑完成后将 `worktreeCleaned` 更新为 `true`（归档场景）或完成全链路硬删除清理（硬删除场景）。未完成绑定若目录消失且无法核实解绑，MUST 保留绑定并报错，已标记完成的重复清理保持幂等
