# Spec Delta

## ADDED Requirements

### Requirement: 控制面数据库 v6 在线迁移与会话 Worktree 元数据端口

核心控制面数据库（`control.db`）MUST 通过在线备份与单事务只前进迁移从结构版本 `v5` 升级至 `v6`，为 `sessions` 表新增持久化的 `git_branch`、`is_worktree`、`worktree_path` 与 `worktree_cleaned` 元数据列（旧会话默认 `is_worktree = 0`、`worktree_cleaned = 0`）；控制面存储端口及其纯内存参考实现 MUST 在会话创建、列表查询、原生会话检索及清理状态更新（`mark_session_worktree_cleaned`）上保持完全一致语义，且高版本数据库继续执行零字节触碰拒启。

#### Scenario: v5 控制面库升级 v6、高版本拒启与双轨 Worktree 元数据一致性

- **WHEN** 将含既有 `v5` 会话记录的 `control.db` 升级至 `v6`（含故障注入原子回滚与更高版本数据库只读打开校验），并分别在纯内存参考实现与真实 SQLite 控制面存储上执行带 Worktree 元数据会话的写入、查询及 `mark_session_worktree_cleaned` 状态更新时
- **THEN** 原有 `v5` 会话数据 MUST 无损保留并回填默认值且版本推进至 `6`，高版本库 MUST 零字节修改拒启；内存实现与真实 SQLite 存储对 `git_branch`、`is_worktree`、`worktree_path` 与 `worktree_cleaned` 的持久保真与状态切换 MUST 完全一致
