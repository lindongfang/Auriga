# Design

## Context

前序 `2026-12-08-host-list-directories-356` 已落地受控目录浏览协议 `host_list_directories` 与 `DirectoryBrowserModal`。但当前用户在新建项目会话时无法在工作台内创建新空目录，而 `session_create` 严格校验工作区目录必须已存在（需求背景与成功判据见 [proposal.md](proposal.md)）。本次沿用 `WorkspaceFsPort` 窄端口、`SessionWriteToken` 权限路由与全路径脱敏约束，端到端补齐 `host_create_directory` 能力。

## Goals / Non-Goals

**Goals:**
- 新增受控指令 `host_create_directory`，与 `host_list_directories` 共用 `SessionWriteToken` 鉴权、`Ephemeral` 幂等与 `WorkspaceFsPort` 窄端口边界。
- 在宿主 `HostWorkspaceFsAdapter` 实施非递归单层目录创建与严格的跨平台名称/父目录安全校验，消除路径穿越、多级隐式创建、Windows 保留设备名及日志路径泄漏风险。
- 在桌面端 `DirectoryBrowserModal` 提供统一的本机与远程「新建文件夹」内联创建流程、嵌套 `Escape` 保护、脱敏中文错误提示及创建后直接进入或选中能力。

**Non-Goals:**
- 不支持一次创建多级嵌套目录（禁止 `create_dir_all`，仅允许在已存在父目录下创建单层子目录）。
- 不新增文件夹重命名、移动或删除等其它文件系统写操作，不引入 `tauri-plugin-fs` / `tauri-plugin-dialog`。
- 不将目录创建历史写入 SQLite `control.db` 或 `transcript.db`。

## Decisions

### 1. 协议契约与 43 类闭合命令集（`crates/contract/src/lib.rs`）

- 新增请求结构体 `HostCreateDirectoryParams`（`#[serde(rename_all = "camelCase")]`）：
  ```rust
  pub struct HostCreateDirectoryParams {
      pub parent_path: String,
      pub name: String,
  }
  ```
  自定义 `fmt::Debug` 将 `parent_path` 与 `name` 均掩码为 `"[REDACTED]"`。
- 新增响应结构体 `HostCreateDirectoryResult`（`#[serde(rename_all = "camelCase")]`）：
  ```rust
  pub struct HostCreateDirectoryResult {
      pub path: String,
      pub name: String,
      pub parent_path: String,
  }
  ```
  自定义 `fmt::Debug` 仅输出 `has_path`、`has_name`、`has_parent_path` 三个布尔值。
- 在 `CommandPayload` 与 `CommandResponse` 分别新增 `HostCreateDirectory` 变体（指令集由 `42` 扩至 `43`），同步注册 `ts_rs` 导出并重新生成 `contract.ts` 与 `auriga-protocol.v1.schema.json`。

### 2. 控制面端口、权鉴、幂等与细化脱敏错误（`crates/control-plane`）

- **复用 `WorkspaceFsPort`（`ports/workspace.rs`）**：新增 `HostDirectoryCreateRequest { pub parent_path: String, pub name: String }`（手写脱敏 `Debug`）、细化错误枚举 `HostCreateDirectoryError` 与 `WorkspaceFsPort::create_directory(&self, req: &HostDirectoryCreateRequest) -> Result<HostCreateDirectoryResult, HostCreateDirectoryError>`；`NoopWorkspaceFsPort` 默认返回 `Err(HostCreateDirectoryError::CapabilityUnsupported)`。
- **不扩展 `ContractErrorCategory` 枚举，改用 `HostCreateDirectoryError` 映射脱敏公开错误**：沿用 `session_create_detailed` 既有架构，保持闭合 `ContractErrorCategory` 枚举兼容，通过 `HostCreateDirectoryError::{category, public_message}` 映射：
  - `InvalidParentPath` → `(InvalidRequest, "宿主机父目录不存在、不是有效目录或无法访问")`
  - `InvalidDirectoryName` → `(InvalidRequest, "文件夹名称不合法：请勿包含空白、. / ..、路径分隔符、控制字符、特殊非法字符、尾部点或空格及系统保留名称")`
  - `AlreadyExists` → `(InvalidRequest, "当前目录下已存在同名文件或文件夹")`
  - `PermissionDenied` → `(InvalidRequest, "宿主机父目录无写入权限，无法创建文件夹")`
  - `CapabilityUnsupported` → `(CapabilityUnsupported, "当前宿主节点暂不支持受控创建目录协议")`
  - `Unavailable` → `(InternalUnavailable, "创建宿主机目录失败，请检查磁盘状态后重试")`
- **权限与幂等（`domain/ops.rs` & `app/mod.rs`）**：
  - `command_durability` 将 `CommandPayload::HostCreateDirectory(_)` 归类为 `CommandDurability::Ephemeral`（避免与 `control.db` 写锁耦合，内存 LRU 防止重复点击发出同一 `requestId` 时报冲突或重建报错）。
  - `dispatch_authorized_command` 路由至 `dispatch_session_write_command`，校验 `SessionWriteToken`（仅放行 `LocalOwner` 与有效 `RemoteClient`；无写令牌返 `"当前连接范围无宿主机目录创建权限"`），通过 `spawn_blocking` 调用 `workspace_fs.create_directory`，并通过 `err_outcome(err.category(), err.public_message())` 透传细化脱敏文案。

### 3. 宿主安全校验与单层原子创建（`crates/host/src/workspace_fs.rs`）

- **父目录校验**：先拒绝空串/纯空白及含 `\0` 或 `char::is_control` 的 `parent_path`，再调用 `auriga_platform::paths::canonicalize_workspace_path`（原生支持 `~` / `~/...` / `~\...` 展开及 Windows `\\?\` 剥离与盘符大写化），确认规范化路径 `is_dir()`，否则返回 `InvalidParentPath`。
- **单层目录名校验 `validate_single_directory_name(name: &str)`**：
  - 拒绝空串、纯空白（`name.trim().is_empty()`）、UTF-8 字节长度 `> 255`；
  - 拒绝 `"."`、`".."`、末尾为空格或 `.`（`name.ends_with(' ') || name.ends_with('.')`）；
  - 拒绝 `\0`、`char::is_control`、`'/'`、`'\\'` 与 Windows 非法字符 `'<' | '>' | ':' | '"' | '|' | '?' | '*'`；
  - 跨平台拒绝 Windows 保留设备名（提取第一个 `.` 之前的基名 `stem`，忽略 ASCII 大小写比对 `CON`、`PRN`、`AUX`、`NUL`、`COM1`..=`COM9`、`LPT1`..=`LPT9`）；
  - 通过 `Path::new(name).components()` 确认恰好仅包含 1 个 `Component::Normal(_)` 分量。
- **非递归单层创建与错误映射**：
  - 调用 `fs::create_dir(&candidate)`（严禁 `create_dir_all`），将 `io::ErrorKind` 映射为对应 `HostCreateDirectoryError`（`AlreadyExists`、`PermissionDenied`/`ReadOnlyFilesystem`、`NotFound`/`NotADirectory`、`InvalidInput`、其他→`Unavailable`）；
  - 创建后调用 `canonicalize_workspace_path(&candidate)`（回退 `candidate`）并复核其 `parent()` 与规范父目录一致，返回 `{ path, name, parent_path }`，全程零 `tracing` 路径或目录名输出。

### 4. 前端内联新建交互、嵌套 `Escape` 栈与可变 Mock 树（`clients/`）

- **模型校验与错误归一化（`directory-browser-model.ts`）**：
  - `validateNewDirectoryName(rawName)` 与后端规则保持一致，提前拦截常见非法输入（即使绕过前端校验也会由后端强拦截）。
  - `normalizeCreateDirectoryErrorMessage(err)` 优先透传服务端脱敏 `publicMessage`，并对 `unauthorized` / `capability_unsupported` 提供清晰中文提示。
- **`DirectoryBrowserModal.tsx` 交互与嵌套 `Escape` 焦点栈**：
  - 在工具栏新增「新建文件夹」按钮（使用既有 `<Icon name="folder-plus" />`），展开内联输入条 `.aw-dir-browser-create-bar`。
  - 通过条件启用子状态 `useEscapeHandler({ id: "modal-directory-browser-create", tier: "modal_substate", ... })`，确保输入条展开时首按 `Esc` 优先收起新建输入条而不关闭 `DirectoryBrowserModal` 或外层 `NewSessionModal`（需验证 LIFO 栈中 `modal_substate` 高于 `modal` 层级时的正确退栈顺序）。
  - 创建成功后：收起输入条、清空过滤文本、自动调用 `loadPath(currentPath)` 刷新列表，并在列表上方展示成功条（含「进入目录」与「直接选中」按钮）；若后续切换目录或弹窗关闭，清除新建状态与成功提示。
- **可变 Mock 虚拟目录树（`mock-transport.ts`）**：
  - 将原先每次调用临时构建的只读对象字面量升级为每个 mock transport 实例持有的可变 `Map<string, MockDirectoryNode>`（带 `readOnly?: boolean` 标记，预置本机 `D:/ReadOnly` 与远程 `/srv/readonly`），使前端新建目录后 `host_list_directories` 与 `session_create` 均可立即感知新目录，并完整覆盖重名冲突与只读拒写测试场景。

## Risks / Trade-offs

- **[风险] 连续点击或创建期间切换目录导致并发状态错乱** → 提交创建请求期间锁定新建按钮与提交按钮，并以捕获的 `parentPath` 校验响应返回时当前浏览目录与弹窗状态仍有效，避免过期状态污染当前视图。
- **[权衡] 跨平台统一拦截 Windows 非法字符与保留设备名** → 即便宿主机当前是 macOS/Linux，也统一按严格子集拦截 `< > : " | ? *` 与 `CON`/`NUL` 等，确保跨节点同步与未来仓库共享无兼容隐患。
- **[风险] `mock-transport` 中 `session_create` 若未感知动态新建目录会导致新建后无法启动会话** → 检查并确认 `mock-transport` 中 `session_create` 是否校验目录存在；如校验，同步共享同一可变虚拟目录树状态。
