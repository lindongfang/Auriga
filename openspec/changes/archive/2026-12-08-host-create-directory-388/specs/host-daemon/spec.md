# Spec Delta: host-daemon

## ADDED Requirements

### Requirement: 宿主机受控单层目录创建、跨平台名称校验与安全错误映射

无头守护宿主装配的 `HostWorkspaceFsAdapter` MUST 实现 `host_create_directory` 受控单层目录创建能力：规范化并校验 `parentPath`（支持 `~` 与 `~/...` 展开）为已存在物理目录，严格拦截空名/纯空白、`.`、`..`、路径分隔符（`/`、`\`）、`\0`/控制字符、跨平台非法字符（`< > : " | ? *`）、尾部点或空格、超长名（`> 255` 字节）及 Windows 保留设备名（`CON`、`PRN`、`AUX`、`NUL`、`COM1`–`COM9`、`LPT1`–`LPT9` 含扩展名形式），仅使用非递归单层创建原语创建子目录（绝不做隐式跨层递归创建，绝不拉起外部子进程），并将重名已存在与无写入权限准确映射为脱敏中文错误，同时在全链路 `tracing` 日志与错误文案中保持敏感路径与目录名零泄漏。

#### Scenario: 宿主受控单层目录创建、非法名与重名/只读拦截、四角色鉴权、联动建会话与日志零泄漏

- **WHEN** 在单元测试及装配真实 `HeadlessHost` 的宿主沙箱集成测试中依次执行：① 由 `LocalOwner`（覆盖绝对路径与 `~/<tmp>`）和 `RemoteClient` 调用 `host_create_directory` 创建单层子目录，随后调用 `host_list_directories` 与 `session_create`；② 提交空名/空白、`.`、`..`、`a/b`、`a\b`、`bad\0name`、`bad:ads`、`CON`/`nul.txt`/`COM1`、尾部点或空格、超长名称、已存在同名目录、同名文件占位、不存在父目录、普通文件充当父目录及（非 root Unix 下）只读父目录请求；③ 分别以 `RemoteNotifier` 与 `LocalAdmin` 通道调用 `host_create_directory`；④ 停机并全量扫描轮转 `tracing` 日志目录时
- **THEN** 合法单层创建 MUST 成功返回规范化的 `{ path, name, parentPath }`，新建目录立即可被 `host_list_directories` 枚举并可用于 `session_create` 启动会话；所有非法目录名、非法父目录、重名冲突与只读父目录 MUST 被精确拒绝、不在磁盘产生越界或多层目录且返回对应脱敏中文提示；`RemoteNotifier` 与 `LocalAdmin` MUST 返回 `Unauthorized` 且磁盘零创建目录；停机后轮转日志目录中敏感父路径与新建目录名哨兵出现次数 MUST 严格为 `0`
