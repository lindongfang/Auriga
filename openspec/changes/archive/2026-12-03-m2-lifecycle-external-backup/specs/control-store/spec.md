# Spec Delta

## ADDED Requirements

### Requirement: 控制面数据库 v4 在线迁移、会话治理、节点身份与在线备份端口

核心控制面数据库（`control.db`）MUST 通过在线备份与单事务只前进迁移从结构版本 `v3` 升级至 `v4`，新增持久化节点身份表（`node_identity`）、可信设备账本表（`paired_devices`）与 `(workspace_id, harness_id, native_session_id)` 部分唯一索引；控制面存储端口与纯内存参考实现 MUST 提供语义完全一致的会话归档标记切换、会话硬删除（保留不含正文的 `approval_audit` 最小审计）、按工作区和原生会话标识检索、节点身份初始化与跨机重生成/清空配对表，以及安全导出一致在线备份文件接口。

#### Scenario: v3 控制面库升级 v4 及归档硬删除、原生检索、身份重置与在线备份端口一致性

- **WHEN** 将已有 `v3` 数据与审计记录的控制面数据库升级至 `v4`，并分别在纯内存参考实现与真实 SQLite 控制面存储上执行会话归档切换、按原生标识检索、硬删除会话后核对审计保留、节点身份初始化与跨机旋转清空配对设备，以及调用在线一致性备份导出至目标路径时
- **THEN** 原有 `v3` 数据 MUST 无损保留且版本推进至 `4`；内存实现与真实 SQLite 存储对归档筛选、原生会话唯一检索、硬删除清理 `sessions` 但保留 `approval_audit`、跨机旋转重设 `node_id` 并清空 `paired_devices` 的行为 MUST 完全一致；在线备份导出的数据库副本 MUST 通过 SQLite 完整性校验且仅包含控制面数据
