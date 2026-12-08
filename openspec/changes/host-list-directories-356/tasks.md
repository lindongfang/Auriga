# Tasks

## 1. 受控目录浏览协议、宿主能力与统一桌面弹窗实现

- [x] 1.1 `WP1` 在 `crates/platform/src/paths.rs` 实现 `resolve_user_home_dir`、`expand_tilde_path`、`list_host_root_dirs` 并将 `~` 展开接入 `canonicalize_workspace_path`；完成判据：`cargo test -p auriga-platform paths --locked` 全绿通过。
- [x] 1.2 `WP1` 在 `crates/contract/src/lib.rs` 新增 `host_list_directories` 协议结构与 42 类指令变体（含全路径脱敏 `Debug`），并重新生成 `contract.ts` 与 `auriga-protocol.v1.schema.json`；完成判据：`cargo test -p auriga-contract --locked` 零漂移全绿通过。
- [x] 1.3 `WP1` 在 `crates/control-plane` 实现 `WorkspaceFsPort::list_directories`、`Ephemeral` 幂等与 `SessionWriteToken` 鉴权，在 `crates/host/src/workspace_fs.rs` 实现直接子目录枚举与 `.git` 元数据探测（保留 `desktop_pick_directory` 白名单），并在 `crates/host/tests/workspace_fs_sandbox.rs` 补齐沙箱及四角色权限集成测试；完成判据：`cargo test -p auriga-control-plane --locked` 与 `cargo test -p auriga-host --test workspace_fs_sandbox --locked` 全绿通过。
- [x] 1.4 `WP1` 清理 `ops-helpers.ts` 假路径预设，新增 `directory-browser-model.ts` 与 `DirectoryBrowserModal.tsx` 并接入 `NewSessionModal.tsx`、`DesktopWorkbenchApp.tsx`、`SidebarPreviewApp.tsx`、`mock-transport.ts`、`sidebar.css` 及单测/双内核 E2E，合并最新 `origin/main` 解决冲突并同步 `README.md` 与 `docs/architecture/protocol.md`；完成判据：`npm run check:web` 与 `npm run check:rust` 退出码 `0`。

## 2. 集成验收与交付检视

- [ ] 2.1 `WP2` 锁定本地分支干净集成 `commit SHA`，委派不继承开发对话的独立 `tester` 与独立 `reviewer` 并行完成规划/代码审查与验收测试（`PROT-040`、`DAEM-036`、`WKBN-043`）；完成判据：必需用例全部通过、`Code Review` 两道门禁均标为 `passed` 且精简摘要写入 `plan.md`。

## Workflow follow-up

- 按 `openspec/config.yaml` 归档原子四步在同一纯文档本地提交内完成收尾（严禁裸跑 `openspec archive` CLI，本节保持普通列表）：① 将增量规格合并至 `openspec/specs/client-protocol/spec.md`、`openspec/specs/host-daemon/spec.md` 与 `openspec/specs/desktop-workbench/spec.md`；② 回填 `plan.md`/`tasks.md` 并将 `openspec/changes/host-list-directories-356/` 移至 `openspec/changes/archive/2026-12-08-host-list-directories-356/`（补齐外部相对链接层级）；③ 按单一主归属分别将 `PROT-040`、`DAEM-036`、`WKBN-043` 合入 `testing/suites/client-protocol/tests.md`、`testing/suites/host-daemon/tests.md` 与 `testing/suites/desktop-workbench/tests.md`，同步更新 `Stable IDs`、`Source definitions` 与四列 `## 需求关联` 表；④ 运行 `npm run check:spec` 与 `git diff --check` 确保全绿。
