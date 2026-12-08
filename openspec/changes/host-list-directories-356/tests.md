# Tests

## 共用执行条件与真实边界

1. **执行范围与隔离环境**：
   - Rust 侧（`crates/platform`、`crates/contract`、`crates/control-plane`、`crates/host`）均在各自独立临时目录（隔离 `--data-dir`、`--log-dir`、独立测试根目录与隔离本机 IPC 端点）中运行，严禁读写用户真实配置、默认数据库或原生会话目录；每条用例结束、超时或中止时须按序关闭连接、停止受管宿主并清理临时目录及在 `$HOME` 下创建的临时测试子目录。
   - Windows 环境下运行全量 Rust 检查（`npm run check:rust`）时设置 `$env:CARGO_BUILD_JOBS="2"` 以规避并发链接内存上限；运行桌面 E2E（`npm run check:web`）前确认 `127.0.0.1:4173` 未被其他工作树占用。
2. **真实组件与可控替身边界**：
   - **协议与控制面（`PROT-040`）**：`crates/contract` 校验真实 serde 线格式、`codec` 长度前缀帧及无更新环境变量下的 TS / JSON Schema 零漂移；`crates/control-plane` 装配真实 `ControlPlaneApp`、`TrustGate` 与 `InMemoryControlStore` 搭配可控 `RecordingWorkspaceFsPort` 与 `StubHarnessPort` 校验 `SessionWriteToken` 权限矩阵与 `Ephemeral` 幂等缓存。
   - **宿主守护与平台原语（`DAEM-036`）**：`crates/platform` 直接在真实宿主机环境变量与文件系统执行 `resolve_user_home_dir`、`expand_tilde_path`、`canonicalize_workspace_path` 及 `list_host_root_dirs`；`crates/host`（`workspace_fs_sandbox.rs`）装配真实 `HeadlessHost`、`SqliteControlStore`、`TrustGate`、`HostWorkspaceFsAdapter`、`ProbeHarnessPort` 与轮转日志 `tracing`，通过 `LocalOwner`、`RemoteClient`、`RemoteNotifier` 与 `LocalAdminCli` 原生通道验证端到端目录浏览、`~` 展开与全日志零泄漏。
   - **桌面工作台（`WKBN-043`）**：Vitest（`environment: "node"`）校验 `ops-helpers` 假预设清零、`directory-browser-model` 纯逻辑及 `mock-transport` 权限边界；Playwright `chromium` + `webkit` 双内核在 `/?multinode=1` 受控多节点 Mock 环境下验收本机与远程在线节点的 `DirectoryBrowserModal` 真实 DOM 交互、层叠层级与 LIFO `Escape` 焦点栈。
3. **非目标与日志边界**：
   - 保留 `auri_desktop.rs` 中 `desktop_pick_directory` 白名单占位与 `m3_desktop_shell.rs` 安全基线不回退，不新增第三方 Rust/NPM 依赖、不变更 SQLite Schema；所有原始运行日志统一保存至被 `.gitignore` 忽略的 `testing/runs/host-list-directories-356/`（本文档仅以行内反引号路径提及，不使用 Markdown 超链接）。

## 需求关联

| 当前增量路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| specs/client-protocol/spec.md | 受控宿主机目录浏览强类型指令契约 | `host_list_directories` 往返编解码、路径脱敏、写令牌鉴权及 42 变体跨端零漂移 | PROT-040 |
| specs/host-daemon/spec.md | 宿主机受控只读直接子目录浏览与 `~` 家目录路径展开 | 宿主 `~` 展开、直接子目录与 `.git` 标记枚举、四角色权限边界及日志零泄漏 | DAEM-036 |
| specs/desktop-workbench/spec.md | 本机与远程节点统一受控目录浏览弹窗与假预设清理 | 假预设清理、目录面包屑纯模型、Mock 权限校验与双内核本机/远程目录浏览交互 | WKBN-043 |

## Cases

### PROT-040 `host_list_directories` 往返编解码、路径脱敏、写令牌鉴权及 42 变体跨端零漂移

- 用例级别：L1/L2/L3/L5
- 操作步骤：在仓库根目录执行协议契约、控制面鉴权与前端类型回归（原始日志存入 `testing/runs/host-list-directories-356/`）：① **线格式往返与脱敏 `Debug`**：运行 `cargo test -p auriga-contract --all-targets --all-features --locked`，校验省略 `path`（`{}`）、携带 `~/...` 与完整路径的 `HostListDirectoriesParams` 以及含 `currentPath`、`parentPath`、`homePath`、`roots`、`entries`（含 `isGitRepo`）与 `truncated` 的 `HostListDirectoriesResult` 的 JSON 与 `codec` 长度前缀帧往返序列化；检查含哨兵字符串（`secret_workspace_SENTINEL`、`secret_user_SENTINEL`、`secret_repo_SENTINEL`）的 `HostListDirectoriesParams`、`HostDirectoryEntryWire` 与 `HostListDirectoriesResult` 的 `Debug` 输出；② **闭合 42 变体与 TS / JSON Schema 零漂移**：在**不设置** `AURIGA_UPDATE_TS_BINDINGS` 与 `AURIGA_UPDATE_JSON_SCHEMA` 的校验模式下核对 `ts_bindings` 与 `json_schema` 导出逐字一致性，确认闭合 `CommandPayload` 与 `CommandResponse` 变体数均为 `42` 且 `v1` 样本回归通过，同时在 `npm run check:web` 中确认 `@auriga/contract-client` 与 `clients/tests/contract-types.test.ts` 严格编译通过；③ **控制面 `SessionWriteToken` 鉴权与 `Ephemeral` 幂等**：运行 `cargo test -p auriga-control-plane host_list_directories_enforces_session_write_scope_and_ephemeral_idempotency --locked`，在装配 `RecordingWorkspaceFsPort` 的 `ControlPlaneApp` 上验证 `command_durability` 为 `Ephemeral`，分别以 `LocalOwner`、`RemoteClient`、`LocalAdmin`、`RemoteNotifier` 及撤销后设备调用 `host_list_directories`，并测试同键同参缓存命中与同键异参冲突。
- 预期结果：① 所有 `host_list_directories` 请求与响应按 `snake_case` `action: "host_list_directories"` 与 `camelCase` 属性键无损往返，`Debug` 文本严格掩码路径与目录名哨兵（请求输出 `"[REDACTED]"`、响应仅输出 `entries_len` 等计数且零包含原始路径）；② `contract.ts` 与 `auriga-protocol.v1.schema.json`（含 `42` 类闭合指令）与 Rust 真源逐字一致零漂移，`npm run check:web` 类型检查全绿；③ `LocalOwner` 与有效 `RemoteClient` 放行并转发至 `WorkspaceFsPort::list_directories`（记录调用次数恰好为 `2`），`LocalAdmin`、`RemoteNotifier` 及撤销设备一律返回 `ContractErrorCategory::Unauthorized` 且零调用底层端口；同键同参命中 `Ephemeral` LRU 缓存不重复下发，同键异参返回 `ContractErrorCategory::InvalidRequest`。

### DAEM-036 宿主 `~` 展开、直接子目录与 `.git` 标记枚举、四角色权限边界及日志零泄漏

- 用例级别：L1/L3/L4/L5（Windows/macOS/Linux）
- 操作步骤：在独立隔离临时目录执行平台路径单测、宿主沙箱集成测试与工作区依赖门禁（原始日志存入 `testing/runs/host-list-directories-356/`）：① **跨平台 `~` 展开与根目录枚举**：运行 `cargo test -p auriga-platform paths --locked`，检验 `resolve_user_home_dir`、`expand_tilde_path`（覆盖 `~`、`~/`、`~/projects/auriga`、`~\projects\auriga`、`~///projects//auriga`，以及不展开 `~otheruser/projects` 和普通相对路径）、`canonicalize_workspace_path` 对 `~` 及 `$HOME` 临时测试子目录的展开（测试结束立即删除该临时目录）与 `list_host_root_dirs` 返回非空有效根目录；② **真实宿主端到端只读目录枚举、`~` 创建会话、四角色权鉴与预算保护**：运行 `cargo test -p auriga-host --test workspace_fs_sandbox host_list_directories_supports_local_remote_tilde_and_blocks_notifier_and_file_reads --locked` 及全量 `workspace_fs_sandbox`、`m3_desktop_shell`、`workspace_dependency_rules` 测试：在真实 `HeadlessHost` 下构造包含标准 `.git/` 子目录（`repo-alpha`）、Git Worktree `.git` 文件子目录（`repo-wt`）、普通子目录（`plain-folder`）、隐藏目录（`.hidden-folder`）与含高辨识度秘文 `AURIGA_356_SECRET_FILE_BODY_MUST_NEVER_BE_READ` 的普通文件 `secret_notes.txt` 的隔离目录 `AURIGA_356_SECRET_ROOT`，依次以 `LocalOwner`（测试缺省 `path: None`、目标测试目录、`~/<tmp>` 目录浏览及 `~/<tmp>` 下 `session_create`、不存在路径/普通文件/`\0` 控制字符路径）、`RemoteClient`、`RemoteNotifier` 与 `LocalAdminCli` IPC 连接发起请求；③ **停机与日志全量扫描**：调用 `host.shutdown().await` 关闭宿主与日志守卫，全量扫描 `log_dir` 下所有轮转日志文件；并在仓库根目录执行 `$env:CARGO_BUILD_JOBS="2"; npm run check:rust` 确认三平台编译边界、桌面壳白名单（保留 `desktop_pick_directory`）与全工作区零退化。
- 预期结果：① `auriga-platform` 准确展开 `~` / `~/...` / `~\...`（不展开 `~otheruser`）且 `list_host_root_dirs` 返回有效可用盘符或 `/`；② `host_list_directories` 缺省请求返回非空 `currentPath` 与 `roots`；合法目录仅返回直接子目录且排序为非隐藏优先（`["plain-folder", "repo-alpha", "repo-wt", ".hidden-folder"]`），`repo-alpha` 与 `repo-wt` 的 `isGitRepo` 均为 `true` 而 `plain-folder` 与 `.hidden-folder` 为 `false`，绝不返回 `.git` 自身或普通文件，零读取文件内容、零外部子进程；`~/<tmp>` 下 `host_list_directories` 与 `session_create` 均映射为同一规范物理路径；不存在路径、普通文件与含 `\0` 路径均返回 `InvalidRequest`；`RemoteClient` 放行，而 `RemoteNotifier` 与 `LocalAdminCli` 一律返回 `Unauthorized`；③ 停机后轮转日志目录中 `AURIGA_356_SECRET_ROOT`、`AURIGA_356_SECRET_FILE_BODY_MUST_NEVER_BE_READ` 与 `secret_notes.txt` 出现次数严格为 `0`；`workspace_fs_sandbox`、`m3_desktop_shell`、`workspace_dependency_rules` 与 `npm run check:rust` 全绿通过。

### WKBN-043 假预设清理、目录面包屑纯模型、Mock 权限校验与双内核本机/远程目录浏览交互

- 用例级别：L2/L3/L5（Windows 本地双内核 + 三平台 CI）
- 操作步骤：确认端口 `4173` 空闲后执行 `npm run check:web`（包含 `check:static`、Vitest 单元测试、`vite build` 与 Playwright `chromium` / `webkit` 双内核全量 E2E，原始日志存入 `testing/runs/host-list-directories-356/`）：① **假预设清零与纯模型 / Mock 权限单测**：运行 `clients/tests/unit/workbench-ops-inspector.test.ts`，核验 `DEFAULT_WORKSPACE_PRESETS` 与 `loadWorkspacePresets(null)` 为空数组（无 `D:/Workspace/Auriga` 等硬编码假预设）；验证 `buildDirectoryBreadcrumbs` 对空串、Windows 反斜杠/正斜杠路径、UNC 路径（`\\server\share\repos`）与 POSIX 路径（`/home/alice/work`）的解析，`filterDirectoryEntries` 关键字过滤与 `normalizeDirectoryErrorMessage` 错误映射；验证 `mock-transport` 对 `local_owner` 缺省与 `~/` 目录浏览放行以及对 `remote_notifier` 拒绝返回 `unauthorized`；② **双内核嵌套弹窗交互与本机/远程节点统一浏览**：在 Playwright `chromium` 与 `webkit` 下访问 `/?multinode=1` 工作台，点击新建会话打开 `modal-new-session` 并填写标题 `"I01 Worktree Test"`；点击 `new-session-browse-dir-btn` 弹出 `modal-directory-browser`，依次测试本机节点主目录按钮（`dir-browser-home-btn` 回到 `C:/Users/mock`）、进入子目录验证 `Git` 仓库徽章（`dir-browser-git-badge-0`），按 `Esc` 键验证仅关闭目录弹窗而外层 `modal-new-session` 与标题输入完好保留；再次打开目录弹窗切换盘符 `D:/` 并选中 `D:/Workspace/Auriga` 回填；随后切换至远程在线节点 `remote-gpu-1`，点击「浏览文件夹」核验节点徽章 `"GPU 算力节点"`、主目录 `/home/remote-dev`、进入目录识别 `Git` 徽章并点击「选择当前目录」（`dir-browser-confirm`）回填 `/home/remote-dev/projects/Auriga-Remote`；③ **静态门禁、样式层级与零溢出检查**：核验 `eslint-plugin-solid`、零 `innerHTML`、零原生 `<select>`、窄视口及多栏下无水平/垂直溢出且零 `console.error` / `pageerror`。
- 预期结果：① `DEFAULT_WORKSPACE_PRESETS` 与默认 `loadWorkspacePresets(null)` 严格为 `[]`；面包屑解析、过滤、错误映射与 `mock-transport` 权限单测全部通过；② `chromium` 与 `webkit` 双内核下 `DirectoryBrowserModal` 位于外层 `NewSessionModal` 遮罩之上正常响应全部点击（不被外层遮罩拦截），本机多盘符浏览与远程 Linux 目录浏览及路径回填均准确生效，按 `Esc` 严格仅收起内层 `modal-directory-browser` 而外层表单保持打开且标题未丢失；③ `npm run check:web` 全部静态检查、Vitest 单测、构建与双内核 E2E 回归全绿退出码为 `0`，零溢出、零控制台报错。
