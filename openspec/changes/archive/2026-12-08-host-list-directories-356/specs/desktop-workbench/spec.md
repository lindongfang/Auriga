# Spec Delta: desktop-workbench

## ADDED Requirements

### Requirement: 本机与远程节点统一受控目录浏览弹窗与假预设清理

桌面工作台 MUST 移除 `ops-helpers.ts` 中硬编码的本地假路径默认预设（`DEFAULT_WORKSPACE_PRESETS` 为空数组），并在 `NewSessionModal` 路径输入框旁提供「浏览文件夹」入口，使本机与远程在线节点统一弹出受控 `DirectoryBrowserModal`：支持面包屑导航、返回上级、主目录、盘符/根目录切换、关键字过滤、Git 仓库标识、初始不可达路径自动回退默认目录、请求防竞态及基于全局 LIFO `Escape` 焦点栈的嵌套层叠保护（`Esc` 仅逐层关闭目录浏览弹窗而保留外层表单输入）。

#### Scenario: 假预设清理、目录面包屑纯模型、Mock 权限校验与双内核本机/远程目录浏览交互

- **WHEN** 在 Vitest 单元测试与 Playwright `chromium` / `webkit` 双内核端到端回归中依次验证：① 校验 `DEFAULT_WORKSPACE_PRESETS` 与 `loadWorkspacePresets(null)` 为空数组、`buildDirectoryBreadcrumbs`（Windows / UNC / POSIX）、`filterDirectoryEntries`、`normalizeDirectoryErrorMessage` 及 `mock-transport` 对 `local_owner`/`~` 放行与 `remote_notifier` 拒绝；② 在 `/?multinode=1` 打开 `NewSessionModal` 填写标题后，依次对本机节点与远程在线节点点击「浏览文件夹」打开 `DirectoryBrowserModal`，测试主目录/盘符切换、进入子目录、识别 `Git` 仓库徽章、按 `Esc` 仅关闭目录弹窗而不丢表单，以及点击「选中」/「选择当前目录」回填路径输入框时
- **THEN** 硬编码假预设 MUST 彻底清除且纯模型单测全绿；`DirectoryBrowserModal` 层叠层级 MUST 高于外层 `NewSessionModal` 遮罩以正常响应点击，本机（Windows 盘符与路径）及远程节点（Linux 目录树与节点徽章）均可自由浏览并回填所选路径，按 `Esc` MUST 仅收起目录浏览弹窗而保留 `NewSessionModal` 打开状态及已填标题，且双内核与窄视口下零溢出、零控制台报错
