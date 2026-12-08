# Spec Delta: desktop-workbench

## ADDED Requirements

### Requirement: 目录浏览弹窗统一「新建文件夹」交互、前端预校验与嵌套焦点栈保护

桌面工作台 `DirectoryBrowserModal` MUST 为本机与远程在线节点统一提供「新建文件夹」内联创建入口（经 `host_create_directory` 受控协议执行）：支持在当前浏览目录下输入新文件夹名称并按客户端跨平台规则预校验，展开新建输入条时按 `Esc` 优先收起新建输入条而不关闭外层目录弹窗或 `NewSessionModal`；发生非法名称、重名已存在、无写权限或无权限角色错误时展示脱敏中文错误提示；创建成功后自动刷新当前目录列表并提供「进入目录」与「直接选中」快捷操作，选中后将新路径回填至 `NewSessionModal` 用于新建项目会话。

#### Scenario: 新建文件夹纯模型校验、Mock 权限/冲突处理与双内核本机/远程创建交互闭环

- **WHEN** 在 Vitest 单元测试与 Playwright `chromium` / `webkit` 双内核（含 `1280×800` 与 `390×600` 视口）中依次验证：① `validateNewDirectoryName` 对合法名、空白、`.`/`..`、`/`/`\`、控制字符、非法符号、尾随点/空格及 Windows 保留设备名的拦截结果，`normalizeCreateDirectoryErrorMessage` 错误映射，以及 `mock-transport` 对 `local_owner`/`remote_client` 创建、重名冲突、只读目录拒写与 `remote_notifier` 拒绝的行为；② 在 `/?multinode=1` 打开 `NewSessionModal` 并唤起 `DirectoryBrowserModal`，分别在本机节点（`C:/Users/mock/projects`）与远程在线节点（`/home/remote-dev/projects` 及只读目录 `/srv/readonly`）触发「新建文件夹」：校验非法名拦截、按 `Esc` 仅收起新建输入条不关弹窗、在只读目录触发无写权限提示、合法创建后列表更新、重复创建同一名称报错及通过「直接选中」或「进入目录 + 选择当前目录」回填路径并提交创建会话时
- **THEN** 纯模型校验与 Mock 权限/冲突单测 MUST 全部通过；双内核下本机与远程节点均 MUST 正常展开内联创建条、遵守嵌套 `Escape` 焦点栈逐层收起顺序、准确展示脱敏中文错误并在创建成功后刷新目录与回填新建路径完成会话创建，且宽/窄双视口下零横向/垂直溢出、零原生 `<select>`、零 `innerHTML` 与零控制台报错
