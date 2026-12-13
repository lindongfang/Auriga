# 本机与远程节点受控目录创建（`host_create_directory`）与新建文件夹交互

## Why

前序 Issue #356 已为「新建项目会话」落地受控目录浏览协议 `host_list_directories` 与统一弹窗 `DirectoryBrowserModal`，但协议层仍仅支持只读列目录，且 `session_create` 严格校验目标工作区目录必须已存在；当用户需要为全新项目创建目录并直接启动会话时，仍需离开工作台手动提前建目录。为此需要新增本机与远程节点统一受控的 `host_create_directory` 协议及弹窗「新建文件夹」交互，同时严守单层原子创建、跨平台非法名拦截、写权限隔离与全路径脱敏边界。

## Success Criteria

- **用户原始要求与范围（Issue #388，Refs #356）**：
  - 在「新建项目会话」的目录浏览弹窗（`DirectoryBrowserModal`）中新增「新建文件夹」功能，**本机与远程节点统一经受控协议 `host_create_directory` 创建目录**（避免手输路径拼写错误时误建目录）。
  - 请求参数 `{ parentPath: string, name: string }`，仅允许在已存在父目录下创建**单层**子目录（使用非递归 `create_dir`，不做隐式跨层递归创建）；响应结果返回 `{ path, name, parentPath }`；自定义 `Debug` 与日志输出遵循全路径脱敏规范，不泄露宿主机目录名或完整路径。
  - 严格校验 `parentPath` 规范化后为已存在目录；严格拦截空名/纯空白、`.`、`..`、路径分隔符（`/`、`\`）、`\0`/控制字符、跨平台非法字符（`< > : " | ? *`）、尾部点/空格及 Windows 保留设备名（`CON`、`PRN`、`AUX`、`NUL`、`COM1`–`COM9`、`LPT1`–`LPT9` 含扩展名形式），防止路径穿越。
  - 权限边界：仅向持有 `SessionWriteToken` 的 `LocalOwner` 与 `RemoteClient` 开放，拒绝 `RemoteNotifier`、`LocalAdmin` 及未授权/已撤销连接。
  - 创建成功后更新目录列表并支持直接进入或选中该目录用于新建项目会话；目录名非法、重名已存在或宿主机父目录无写权限时，前端向用户展示清晰、脱敏的中文错误提示。
- **可验证成功判据**：
  - `SC1`：`auriga-contract` 新增 `host_create_directory`（闭合指令集更新至 `43` 类），请求/响应 `Debug` 全路径与目录名脱敏，且 `contract.ts` 与 `auriga-protocol.v1.schema.json` 保持零漂移。
  - `SC2`：`auriga-control-plane` 实现 `host_create_directory` 的 `SessionWriteToken` 严格鉴权、`Ephemeral` 幂等及细化脱敏中文错误分类透传（区分父目录无效、名称非法、重名已存在、父目录无写权限、能力不支持与内部不可用）。
  - `SC3`：`auriga-host` 在 `HostWorkspaceFsAdapter` 实现非递归单层目录创建、跨平台名称与父目录安全校验、IO 权限/冲突精确映射与全链路 `tracing` 日志零泄漏，并通过真实 `HeadlessHost` 四角色权限与 `session_create` 联动集成测试。
  - `SC4`：桌面工作台 `DirectoryBrowserModal` 支持本机与远程节点「新建文件夹」内联创建、客户端预校验、嵌套 `Escape` 焦点栈保护、脱敏中文错误提示及创建后「进入目录 / 直接选中」，通过 Vitest 单测与 Playwright `chromium` + `webkit` 双内核 E2E 验收；保留 `desktop_pick_directory` 白名单基线不退化。

## What Changes

- **契约层（`crates/contract`）**：在 [lib.rs](../../../../crates/protocol/src/lib.rs) 新增 `HostCreateDirectoryParams`、`HostCreateDirectoryResult` 及 `CommandPayload`/`CommandResponse::HostCreateDirectory`（指令数 `42 -> 43`），重新生成 [contract.ts](../../../../clients/packages/contract-client/src/generated/contract.ts) 与 [auriga-protocol.v1.schema.json](../../../../schemas/protocol/v1/auriga-protocol.v1.schema.json)。
- **控制面（`crates/control-plane`）**：扩展 [workspace.rs](../../../../crates/control-plane/src/ports/workspace.rs)（`HostDirectoryCreateRequest`、`HostCreateDirectoryError` 与 `WorkspaceFsPort::create_directory`）、[ops.rs](../../../../crates/control-plane/src/domain/ops.rs)（`Ephemeral` 幂等）与 [app/mod.rs](../../../../crates/control-plane/src/app/mod.rs)（`dispatch_session_write_command` 仅放行 `LocalOwner`/`RemoteClient` 并透传细化脱敏中文错误）。
- **宿主层（`crates/host`）**：在 [workspace_fs.rs](../../../../crates/node/src/workspace_fs.rs) 实现 `HostWorkspaceFsAdapter::create_directory`（`canonicalize_workspace_path` 校验父目录、`validate_single_directory_name` 跨平台单层名校验、非递归 `fs::create_dir` 与 IO 错误映射），并在 [workspace_fs_sandbox.rs](../../../../crates/node/tests/workspace_fs_sandbox.rs) 补充真实 `HeadlessHost` 沙箱与四角色权限集成回归。
- **前端工作台（`clients/`）**：更新 [directory-browser-model.ts](https://github.com/lindongfang/Auriga/blob/5f538b0de84d9c9bcd1fedf59f259b7a45778c38/clients/apps/desktop-workbench/src/workbench/modals/directory-browser-model.ts)、[DirectoryBrowserModal.tsx](https://github.com/lindongfang/Auriga/blob/5f538b0de84d9c9bcd1fedf59f259b7a45778c38/clients/apps/desktop-workbench/src/workbench/modals/DirectoryBrowserModal.tsx)、[NewSessionModal.tsx](https://github.com/lindongfang/Auriga/blob/5f538b0de84d9c9bcd1fedf59f259b7a45778c38/clients/apps/desktop-workbench/src/workbench/modals/NewSessionModal.tsx)、[DesktopWorkbenchApp.tsx](https://github.com/lindongfang/Auriga/blob/5f538b0de84d9c9bcd1fedf59f259b7a45778c38/clients/apps/desktop-workbench/src/workbench/DesktopWorkbenchApp.tsx)、[SidebarPreviewApp.tsx](https://github.com/lindongfang/Auriga/blob/5f538b0de84d9c9bcd1fedf59f259b7a45778c38/clients/apps/desktop-workbench/src/workbench/sidebar/SidebarPreviewApp.tsx)、[mock-transport.ts](https://github.com/lindongfang/Auriga/blob/5f538b0de84d9c9bcd1fedf59f259b7a45778c38/clients/apps/desktop-workbench/src/workbench/mock-transport.ts) 与 [sidebar.css](https://github.com/lindongfang/Auriga/blob/5f538b0de84d9c9bcd1fedf59f259b7a45778c38/clients/apps/desktop-workbench/src/styles/sidebar.css)，并补充 [contract-types.test.ts](../../../../clients/tests/contract-types.test.ts)、[workbench-ops-inspector.test.ts](https://github.com/lindongfang/Auriga/blob/5f538b0de84d9c9bcd1fedf59f259b7a45778c38/clients/tests/unit/workbench-ops-inspector.test.ts) 与 [desktop-workbench.spec.ts](https://github.com/lindongfang/Auriga/blob/5f538b0de84d9c9bcd1fedf59f259b7a45778c38/clients/tests/e2e/desktop-workbench.spec.ts) 验证；同步更新 [README.md](../../../../README.md) 与 [protocol.md](../../../../docs/architecture/protocol.md)。

## Capabilities

### New Capabilities
- 无

### Modified Capabilities
- `client-protocol`: 新增受控目录创建强类型指令 `host_create_directory`（请求/响应脱敏 `Debug`、闭合 `43` 类指令变体、控制面 `SessionWriteToken` 鉴权、`Ephemeral` 幂等及细化脱敏错误透传，TS 与 JSON Schema 零漂移）。
- `host-daemon`: 新增宿主机受控单层目录创建能力（父目录规范化与 `~` 展开校验、跨平台单层名称拦截、非递归 `create_dir`、重名/权限错误映射与日志零泄漏）。
- `desktop-workbench`: 在 `DirectoryBrowserModal` 统一提供本机与远程节点「新建文件夹」内联创建入口、前端预校验、嵌套 `Escape` 焦点栈保护、脱敏错误展示及创建后刷新列表并支持直接进入或选中目录。

## Impact

- 跨层改动覆盖 `crates/contract`、`crates/control-plane`、`crates/host`、`clients/packages/contract-client`、`clients/apps/desktop-workbench` 与对应测试/文档；无 SQLite `control.db` / `transcript.db` Schema 变更，无新增第三方 Rust/NPM 依赖，无桌面壳安全白名单放宽。
- 严格保留 `desktop_pick_directory` 桌面壳命令白名单占位，不影响 `desktop-shell` 能力规格与 `m3_desktop_shell.rs` 安全基线。

## Exploration

- **需求确认依据**：Issue #388 正文明确了协议名 `host_create_directory`、请求 `{ parentPath, name }` 与响应 `{ path, name, parentPath }` 结构、单层 `create_dir` 语义、跨平台名称/路径穿越拦截、仅向 `local_owner`/`remote_client` 开放、脱敏中文错误提示及在 `DirectoryBrowserModal` 内支持创建后直接进入或选中。
- **能力边界核查**：Issue #388 参考区同时提及 `openspec/specs/desktop-shell/spec.md`，但经核查 `desktop-shell` 规格仅约束 Tauri v2 桌面壳分离构建、CSP、最小 capabilities 白名单、`auriga-blob` 协议与远程多节点重连，并不涉及 `DirectoryBrowserModal` 或宿主机目录创建指令；本变更不改动桌面壳命令或 CSP，故仅修改 `client-protocol`、`host-daemon` 与 `desktop-workbench` 三项既有规格。
- **错误模型与幂等取舍**：沿用闭合 `ContractErrorCategory` 枚举（不新增破坏既有客户端穷举兼容的错误枚举变体），在控制面采用与 `session_create_detailed` 一致的 `HostCreateDirectoryError` + `err_outcome` 机制透传静态脱敏中文错误信息；在 `command_durability` 中与 `HostListDirectories`、`HostBackupCreate`、`HarnessConfigUpdate` 保持一致归类为 `Ephemeral`，避免宿主机目录浏览/创建争用 `control.db` 单写锁。
