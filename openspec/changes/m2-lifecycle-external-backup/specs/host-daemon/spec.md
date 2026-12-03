# Spec Delta

## ADDED Requirements

### Requirement: `auri backup` 一致性备份校验与终端强交互隔离恢复

`auri` 命令行工具 MUST 提供 `backup create`、`backup verify` 与 `backup restore` 管理子命令：创建备份时仅打包 `control.db` 并明确排除 `transcript.db` 与 `blobs/`，在无头宿主在线时经本机 `LocalAdmin` 通道触发专用写线程在线热备，离线时持有目录独占锁导出；校验命令 MUST 验证封包格式、SHA-256 摘要与 SQLite 完整性；恢复命令 MUST 拒绝无头宿主运行期间覆盖、**强制要求交互式终端真人输入精确确认词**（非交互终端一律拒绝且严禁提供跳过确认的 CLI 参数），并在隔离临时区校验与按需迁移后按本机节点密钥锚点区分“同机保留节点身份与既配对设备”及“跨机或原密钥缺失时重置全新 `nodeId` 并清空旧 `paired_devices`”。

#### Scenario: 在线/离线一致性备份创建、完整性校验、非交互拒恢复及同机与跨机恢复语义

- **WHEN** 分别在无头宿主在线与离线状态下执行 `auri backup create`、使用 `auri backup verify` 校验完整包与篡改包、在非交互管道终端调用 `auri backup restore`、以及在“同机原密钥锚点存在”与“跨机或丢失锚点”两种隔离环境中通过交互确认输入执行恢复时
- **THEN** 在线与离线备份均 MUST 生成不含 `transcript.db`/`blobs/` 的自包含一致封包；篡改包校验 MUST 明确失败；非交互终端恢复 MUST 立即拒绝且原数据库零字节改写；同机恢复 MUST 保留原 `nodeId` 与 `paired_devices` 记录；跨机或丢锚点恢复 MUST 生成全新 `nodeId`、更新锚点并彻底清空旧 `paired_devices` 记录
