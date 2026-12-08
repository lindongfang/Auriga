# Tasks

## 1. 受控目录创建协议、宿主单层创建与前端弹窗实现

- [x] 1.1 WP1 在 `crates/contract/src/lib.rs` 新增 `HostCreateDirectoryParams`、`HostCreateDirectoryResult` 及 `CommandPayload`/`CommandResponse::HostCreateDirectory`（指令数 `42 -> 43`，含全路径/目录名脱敏 `Debug`），注册 `ts_rs` 绑定并重新生成 `clients/packages/contract-client/src/generated/contract.ts` 与 `schemas/protocol/v1/auriga-protocol.v1.schema.json`，同步更新 `clients/tests/contract-types.test.ts` 正负向类型断言；完成判据：清除更新环境变量后运行 `cargo test -p auriga-contract --all-targets --all-features --locked` 零漂移全绿通过。
- [x] 1.2 WP1 在 `crates/control-plane/src/ports/workspace.rs` 新增 `HostDirectoryCreateRequest`、`HostCreateDirectoryError` 与 `WorkspaceFsPort::create_directory`，在 `crates/control-plane/src/domain/ops.rs` 将 `HostCreateDirectory` 归类为 `Ephemeral` 幂等，在 `crates/control-plane/src/app/mod.rs` 路由至 `dispatch_session_write_command` 仅放行 `SessionWriteToken` 并透传细化脱敏中文错误，在 `crates/control-plane/src/tests.rs` 补齐四角色鉴权、`Ephemeral` 幂等、`Debug` 脱敏与细化错误单元测试；完成判据：`cargo test -p auriga-control-plane --locked` 全绿通过。
- [x] 1.3 WP1 在 `crates/host/src/workspace_fs.rs` 实现 `HostWorkspaceFsAdapter::create_directory`（`canonicalize_workspace_path` 校验含 `~` 展开的父目录、`validate_single_directory_name` 跨平台非法名拦截、非递归 `fs::create_dir` 与 IO 错误映射及内部边界单测），并在 `crates/host/tests/workspace_fs_sandbox.rs` 补齐真实 `HeadlessHost` 沙箱集成测试（含联动 `host_list_directories` / `session_create`、四角色权限、非法名/重名/只读拦截与轮转日志零泄漏扫描）；完成判据：`cargo test -p auriga-host --test workspace_fs_sandbox --locked` 全绿通过。
- [x] 1.4 WP1 在 `clients/` 实现 `validateNewDirectoryName`、`normalizeCreateDirectoryErrorMessage` 与 `DirectoryBrowserModal.tsx` 内联「新建文件夹」交互（含嵌套 `Escape` 焦点栈、防连点、成功刷新与「进入目录 / 直接选中」），透传 `NewSessionModal.tsx`、`DesktopWorkbenchApp.tsx` 与 `SidebarPreviewApp.tsx`，升级 `mock-transport.ts` 为实例隔离可变虚拟目录树，补充 `sidebar.css` 样式、Vitest 单测与 Playwright 双内核 E2E 回归，并同步更新 `docs/architecture/protocol.md` 与 `README.md`；完成判据：`npm run check:spec`、`npm run check:web` 与 `$env:CARGO_BUILD_JOBS="2"; npm run check:rust` 退出码均为 `0`。

## 2. 集成验收与交付检视

- [x] 2.1 WP2 锁定本地分支干净集成 `commit SHA`，委派不继承开发对话的独立 `tester` 与独立 `reviewer` 并行完成验收测试（`PROT-041`、`DAEM-037`、`WKBN-045`）与交付代码检视；完成判据：必需用例全部通过、`Code Review` 两道门禁均标为 `passed` 且精简摘要写入 `plan.md`。

## Workflow follow-up

- 按 `openspec/config.yaml` 归档原子四步在同一纯文档本地提交内完成收尾（严禁裸跑 `openspec archive` CLI，本节保持普通列表）：① 将增量规格合并至 `openspec/specs/client-protocol/spec.md`、`openspec/specs/host-daemon/spec.md` 与 `openspec/specs/desktop-workbench/spec.md`；② 回填 `plan.md`/`tasks.md` 并将 `openspec/changes/host-create-directory-388/` 移至 `openspec/changes/archive/2026-12-08-host-create-directory-388/`（补齐外部相对链接层级并同步更新 `README.md` 与 `docs/` 引用）；③ 按单一主归属分别将 `PROT-041`、`DAEM-037`、`WKBN-045` 合入 `testing/suites/client-protocol/tests.md`、`testing/suites/host-daemon/tests.md` 与 `testing/suites/desktop-workbench/tests.md`，同步更新 `Stable IDs`、`Source definitions` 与四列 `## 需求关联` 表；④ 运行 `npm run check:spec` 与 `git diff --check` 确保全绿。
