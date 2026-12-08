# Spec Delta: host-daemon

## ADDED Requirements

### Requirement: 宿主机受控只读直接子目录浏览与 `~` 家目录路径展开

宿主平台层 MUST 支持 `~` 与 `~/...`（含 Windows `~\...`）本机用户主目录前缀展开（不展开 `~otheruser`），并将展开能力接入跨平台 `canonicalize_workspace_path`（同时服务目录浏览与 `session_create`），同时提供零弹窗跨平台根目录枚举；无头守护宿主装配的 `HostWorkspaceFsAdapter` MUST 实现 `host_list_directories` 受控直接子目录浏览：缺省路径定位宿主主目录或可用根目录，仅枚举直接子目录并经元数据探测 `.git` 标记（兼容标准仓库目录与 Worktree `.git` 文件），绝不读取任何文件内容、绝不拉起外部子进程，并受条目数、扫描数与 `< 256 KiB` 帧预算封顶且全程日志零泄漏。

#### Scenario: 宿主 `~` 展开、直接子目录与 `.git` 标记枚举、四角色权限边界及日志零泄漏

- **WHEN** 在跨平台路径单元测试及装配真实 `HeadlessHost` 的宿主集成测试中依次执行：① 检验 `expand_tilde_path`、`canonicalize_workspace_path`（对 `~`、`~/...` 与普通/无效路径）及 `list_host_root_dirs`；② 构造包含标准 Git 子目录、Worktree `.git` 文件子目录、普通子目录、隐藏目录及含敏感正文普通文件的测试根目录，分别以 `LocalOwner`、`RemoteClient`、`RemoteNotifier` 与 `LocalAdmin` 调用 `host_list_directories`（覆盖缺省 `path: None`、`~` 路径、普通文件路径、不存在路径与控制字符路径）及 `~` 路径下的 `session_create`；③ 停机并扫描全目录 `tracing` 轮转日志时
- **THEN** 路径规范化与 `session_create` MUST 正确将 `~` / `~/...` 展开为规范物理路径（`~otheruser` 不误展开）；`host_list_directories` 对合法目录 MUST 仅返回非隐藏优先的直接子目录并准确标记标准/Worktree `isGitRepo`，绝不返回普通文件或 `.git` 自身，对不存在、文件目标或含 `\0` 路径 MUST 返回 `InvalidRequest`，对 `RemoteNotifier` 与 `LocalAdmin` MUST 返回 `Unauthorized`；停机后日志目录中敏感目录名与文件内容正文出现次数 MUST 严格为 `0`
