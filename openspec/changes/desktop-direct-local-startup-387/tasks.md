# Tasks

## 1. Rust 桌面壳移除启动模式与纯远程分支（WP1）

- [x] 1.1 WP1 简化 `crates/host/src/desktop/client_config.rs`：删除 `DesktopStartupMode`、`PersistedStartupMode`、`CliStartupModeOverride`、`resolve_initial_startup_mode`、`prepare_desktop_client_dirs` 与 `DesktopClientConfig.startup_mode`；完成判据：保持 `serde` 静默忽略旧版 `startupMode` 字段并保留 `remoteNodes`，补充兼容性单元测试通过
- [x] 1.2 WP1 简化 `crates/host/src/desktop/attached_pipe.rs`、`remote_pool.rs`、`blob_protocol.rs` 与 `bin/auri_desktop.rs`：删除 `OptionalLocalClientSlot`、`persist_startup_mode`、`--mode` 参数解析、`desktop_select_startup_mode`、`desktop_enable_local_host` 与 `DesktopBootstrapState.mode`，令 `RemoteNodePool` 与 `handle_multinode_blob_request` 接收 `Option` 本机槽位且 `auri-desktop` 冷启动恒定直启本机宿主并初始化桌面设备密钥；完成判据：无头 `auri` 保持零 GUI 依赖，`auri-desktop` 正常编译与冒烟启动返回 `0`，`--mode` 返回退出码 `2`
- [x] 1.3 WP1 四处同步最小命令白名单并更新 Rust 集成测试：同步更新 `crates/host/build.rs`、`crates/host/capabilities/main.json`、`crates/host/src/desktop/security.rs`（`validate_capabilities_json` 显式拒绝旧权限回流）及 `crates/host/tests/m3_desktop_shell.rs`、`m4_desktop_multinode_and_remote_mode.rs`、`i01_workbench_full_stack_e2e.rs`；完成判据：`cargo test -p auriga-host --features desktop-shell --locked` 与 `npm run check:rust` 全绿通过

## 2. 桌面前端工作台清理与架构文档同步（WP2）

- [x] 2.1 WP2 物理删除 `clients/apps/desktop-workbench/src/workbench/StartupModeDialog.tsx` 与 `tokens.css` 废弃样式，并清理 `platform-port.ts`、`workbench-store.ts`、`composer-model.ts`、`settings-helpers.ts` 中的 `startupMode` / `selectStartupMode` / `enableLocalHost` 引用；完成判据：源码零死引用，`resolveEffectiveSettingsScope` 与 `resolveTopDisconnectBannerState` 单元测试通过
- [x] 2.2 WP2 清理 `DesktopWorkbenchApp.tsx`、`WorkbenchShell.tsx`、`layout/index.ts`、`EnvironmentsTab.tsx`（含 `env-empty-state` 空态文案与头注释）、`SettingsModal.tsx`、所有 `*Preview.tsx` 与 `mock-transport.ts` 中的引导弹窗、`remote-only-empty-view` 与 `?mode=` 分支，并更新 `clients/tests/` 单元与双内核 E2E 用例；完成判据：`npm --prefix clients run check`（`check:static`、`test:unit` 与 Playwright `chromium` + `webkit` 全 8 套件）及 `npm run check:web` 全绿
- [x] 2.3 WP2 同步登记 `ADR-0027`（取代 `ADR-0010` 并修订 `ADR-0022` 第 1 条）及更新 `docs/architecture/`、`docs/roadmap.md`、`docs/test/ai-ui-qa-guide.md`、`testing/ai-qa/scenarios/workbench-exploratory.md` 与 `README.md`；完成判据：文档无残留首次启动模式引导/纯远程描述且 `npm run check` 全绿

## 3. 集成验收与交付门禁（WP3）

- [ ] 3.1 WP3 锁定当前分支干净的集成 `commit SHA`，交独立 `tester` 与独立 `reviewer` 并行完成集成验收与两步收敛交付检视；完成判据：`tests.md` 全部必需用例通过、阻断问题闭环且 `## Verification Results` 与门禁状态回填 `plan.md`

## Workflow follow-up

- 按 `openspec/config.yaml` 归档原子四步在同一本地提交内完成收尾（严禁出现任务复选框）：① 同步增量规范至 `openspec/specs/desktop-shell/spec.md` 与 `openspec/specs/desktop-workbench/spec.md`（并同步更新长期规格 `## Purpose` 描述） → ② 移动变更目录至 `openspec/changes/archive/YYYY-MM-DD-desktop-direct-local-startup-387/` 并修正相对链接层级与外部引用 → ③ 将 `DESK-004`/`DESK-010`/`DESK-012`/`DESK-014` 与 `WKBN-011`/`WKBN-020`/`WKBN-032`/`WKBN-038`/`WKBN-039`/`WKBN-041` 合并至对应长期测试套件并更新 `## 需求关联` 表 → ④ 运行 `npm run check:spec` 与适用检查确保全绿。
