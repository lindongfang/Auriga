# 本机与远程节点受控目录浏览（`host_list_directories`）与 `~` 家目录路径展开

## Why

在 Issue #355 拆分的「新建项目会话」体验优化中，原有实现存在三项缺陷：① `NewSessionModal.tsx` 仅支持手动输入路径或选择预设芯片，缺少图形化目录选择入口；② Rust 端 `desktop_pick_directory` 为始终返回 `Ok(None)` 的占位实现，且纯远程或跨平台桌面节点根本无法依赖本地操作系统弹窗挑选远程宿主机目录；③ `ops-helpers.ts` 硬编码了不存在的 `D:/Workspace/Auriga` / `D:/Workspace/Docs` 默认假预设，且 `canonicalize_workspace_path` 尚未展开用户输入习惯性的 `~` / `~/...` 家目录前缀。为此需要建立统一、受控、跨平台且严格脱敏的 `host_list_directories` 协议与桌面目录浏览弹窗。

## Success Criteria

- **用户原始要求与范围（Issue #356，Refs #355）**：
  - 新增受控目录浏览协议 `host_list_directories`（请求 `{ path?: string | null }`，响应 `{ currentPath, parentPath, homePath, roots, entries: [{ name, path, isGitRepo }], truncated }`），省略 `path` 时返回宿主默认起始目录（Windows 用户主目录或可用盘符根、macOS/Linux 用户主目录或 `/`），仅枚举直接子目录与 `.git` 元数据标记，绝不读取任何文件内容。
  - 权限与脱敏边界：仅向持有 `SessionWriteToken` 的 `LocalOwner` 与 `RemoteClient` 开放，拒绝 `RemoteNotifier`、`LocalAdmin` 及已撤销连接；`Debug` 输出、日志与公开错误严格脱敏，零泄漏目录路径或文件内容。
  - 在 `NewSessionModal.tsx` 路径输入框旁增加「浏览文件夹」按钮，**本机与远程节点统一使用受控目录浏览弹窗**（支持面包屑导航、返回上级、盘符/根目录入口、主目录按钮、子目录名称过滤、Git 仓库标识与防竞态加载）。
  - 清理 `ops-helpers.ts` 中硬编码的 `D:/Workspace/Auriga` / `D:/Workspace/Docs` 假路径预设（默认为空数组），并在 `auriga-platform` 的 `canonicalize_workspace_path` 中原生支持本机 `~` / `~/...`（含 Windows `~\...`）展开。
- **可验证成功判据**：
  - `SC1`：`auriga-contract` 扩展 `host_list_directories`（闭合指令集更新至 `42` 类）并保持 TS 契约、JSON Schema 与 `v1` 线格式样本零漂移，全路径与目录名 `Debug` 严格脱敏。
  - `SC2`：`auriga-platform` 支持 `resolve_user_home_dir`、`expand_tilde_path`（接入 `canonicalize_workspace_path`）与 `list_host_root_dirs`，跨 Windows/Unix 编译期与单测边界严谨。
  - `SC3`：`auriga-control-plane` 与 `auriga-host` 实现 `host_list_directories` 的 `SessionWriteToken` 严格鉴权、`Ephemeral` 幂等、零文件内容读取、仅探测 `.git` 元数据、条目/帧体积封顶及全链路日志零泄漏。
  - `SC4`：桌面工作台清理假预设并落地 `DirectoryBrowserModal` 与 `NewSessionModal` 嵌套焦点栈集成，通过 Vitest 单测与 Playwright `chromium` + `webkit` 双内核全量 E2E 验收；保留 `desktop_pick_directory` 既有桌面壳命令登记不破坏最小权限白名单断言。

## What Changes

- **平台层（`crates/platform`）**：在 [paths.rs](../../../../crates/platform/src/paths.rs) 新增 `resolve_user_home_dir`、`expand_tilde_path` 与 `list_host_root_dirs`，并将 `expand_tilde_path` 接入 `canonicalize_workspace_path`（仅展开 `~` 与 `~/...` / `~\...`，不展开 `~otheruser`）。
- **契约层（`crates/contract`）**：在 [lib.rs](../../../../crates/protocol/src/lib.rs) 新增 `HostListDirectoriesParams`、`HostDirectoryEntryWire` 与 `HostListDirectoriesResult` 及 `CommandPayload`/`CommandResponse::HostListDirectories`（指令数 `41 -> 42`），重新生成 [contract.ts](../../../../clients/packages/contract-client/src/generated/contract.ts) 与 [auriga-protocol.v1.schema.json](../../../../schemas/protocol/v1/auriga-protocol.v1.schema.json)。
- **控制面（`crates/control-plane`）**：扩展 [workspace.rs](../../../../crates/control-plane/src/ports/workspace.rs)（`HostDirectoriesListRequest` 与 `WorkspaceFsPort::list_directories`）、[ops.rs](../../../../crates/control-plane/src/domain/ops.rs)（`Ephemeral` 幂等）与 [app/mod.rs](../../../../crates/control-plane/src/app/mod.rs)（`dispatch_session_write_command` 仅放行 `LocalOwner`/`RemoteClient`）。
- **宿主层（`crates/host`）**：在 [workspace_fs.rs](../../../../crates/node/src/workspace_fs.rs) 实现 `HostWorkspaceFsAdapter::list_directories`（直接子目录、`symlink_metadata(child/.git)`、500 条/10,000 扫描项/`180 KiB` 帧上限、零文件内容读取），并在 [workspace_fs_sandbox.rs](../../../../crates/node/tests/workspace_fs_sandbox.rs) 补充集成验收；保留 [auri_desktop.rs](../../../../crates/desktop/src/bin/auri_desktop.rs) 中 `desktop_pick_directory` 白名单签名。
- **前端工作台（`clients/`）**：清理 [ops-helpers.ts](https://github.com/lindongfang/Auriga/blob/5f538b0de84d9c9bcd1fedf59f259b7a45778c38/clients/apps/desktop-workbench/src/workbench/ops-helpers.ts) 假预设；新增 [directory-browser-model.ts](https://github.com/lindongfang/Auriga/blob/5f538b0de84d9c9bcd1fedf59f259b7a45778c38/clients/apps/desktop-workbench/src/workbench/modals/directory-browser-model.ts) 与 [DirectoryBrowserModal.tsx](https://github.com/lindongfang/Auriga/blob/5f538b0de84d9c9bcd1fedf59f259b7a45778c38/clients/apps/desktop-workbench/src/workbench/modals/DirectoryBrowserModal.tsx)；在 [NewSessionModal.tsx](https://github.com/lindongfang/Auriga/blob/5f538b0de84d9c9bcd1fedf59f259b7a45778c38/clients/apps/desktop-workbench/src/workbench/modals/NewSessionModal.tsx)、[DesktopWorkbenchApp.tsx](https://github.com/lindongfang/Auriga/blob/5f538b0de84d9c9bcd1fedf59f259b7a45778c38/clients/apps/desktop-workbench/src/workbench/DesktopWorkbenchApp.tsx)、[SidebarPreviewApp.tsx](https://github.com/lindongfang/Auriga/blob/5f538b0de84d9c9bcd1fedf59f259b7a45778c38/clients/apps/desktop-workbench/src/workbench/sidebar/SidebarPreviewApp.tsx)、[mock-transport.ts](https://github.com/lindongfang/Auriga/blob/5f538b0de84d9c9bcd1fedf59f259b7a45778c38/clients/apps/desktop-workbench/src/workbench/mock-transport.ts) 与 [sidebar.css](https://github.com/lindongfang/Auriga/blob/5f538b0de84d9c9bcd1fedf59f259b7a45778c38/clients/apps/desktop-workbench/src/styles/sidebar.css) 完成接入与测试覆盖；同步更新 [README.md](../../../../README.md) 与 [protocol.md](../../../../docs/architecture/protocol.md)。

## Capabilities

### New Capabilities
- 无

### Modified Capabilities
- `client-protocol`: 新增受控目录浏览强类型指令 `host_list_directories`（请求/响应脱敏 `Debug`、闭合 42 类指令变体、TS 与 JSON Schema 零漂移）。
- `host-daemon`: 新增宿主机受控只读直接子目录枚举、`~` 家目录展开、`SessionWriteToken` 权限隔离、`.git` 元数据标记与控制帧预算封顶。
- `desktop-workbench`: 清理硬编码假预设，为本机与远程节点提供统一受控目录浏览弹窗 `DirectoryBrowserModal` 及与 `NewSessionModal` 的嵌套 LIFO `Escape` 焦点栈集成。

## Impact

- 跨层改动覆盖 `crates/platform`、`crates/contract`、`crates/control-plane`、`crates/host`、`clients/packages/contract-client`、`clients/apps/desktop-workbench` 与对应测试/文档；无 SQLite `control.db` / `transcript.db` Schema 变更，无新增第三方 Rust/NPM 依赖，无安全白名单放宽。
- 严格保留 `desktop_pick_directory` 桌面壳命令占位签名，避免破坏 [m3_desktop_shell.rs](../../../../crates/desktop/tests/m3_desktop_shell.rs) 的最小权限校验。

## Exploration

- **需求确认依据**：Issue #356 正文及关联父 Issue #355 明确了协议名称、字段语义、权限角色限制、UI 统一方案、清理假预设与 `~` 展开需求，且用户明确授权先合并 `origin/main` 解决冲突后执行完整归档并推送 PR。
- **架构与命名确认**：`host_list_directories` 与既有 `workspace_files_list` / `workspace_read_file` 共用 `WorkspaceFsPort` 窄端口边界（遵循 [后端架构](../../../../docs/architecture/backend/overview.md) 与 [workspace_dependency_rules.rs](../../../../crates/node/tests/workspace_dependency_rules.rs) 单向依赖约束），但按 Issue 权限要求在控制面经 `SessionWriteToken` 路由以拒绝 `LocalAdmin` 与 `RemoteNotifier`。
