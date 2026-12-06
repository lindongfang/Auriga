# Tasks: 三栏工作台根入口总装配、旧面板清退、探针新剧本与全栈联调收口（I-01）

## 1. 开发与全栈联调工作包

- [x] 1.1 WP1 保持 SolidJS 技术栈不变并参照 `docs/prototypes/auriga_agent.html` 重写精简 `clients/apps/desktop-workbench/src/workbench/DesktopWorkbenchApp.tsx`（默认 `obsidian` 主题、精简顶栏、`topBanner` 熔断/断连/只读横幅、`WorkbenchShell` + `createWorkbenchStore` 串联 `F-03..F-07` 全组件与 `StartupModeDialog`/`CloseGuard`/`RawInspectorDrawer`/`RemoteNotifier` 守护，`loadBlobText` UTF-8 分片解码），按需补齐 `mock-transport.ts` 扩展触发桩；完成判据：全栈装配编译无错且 `npm --prefix clients run check:static && npm --prefix clients run test:unit && npm --prefix clients run build` 通过。
- [x] 1.2 WP1 物理删除旧版 `ExternalSessionsPanel.tsx`、`HostOpsPanel.tsx`、`NodeStoragePanel.tsx` 与 `RemotePairingModal.tsx` 并清理源码及 `clients/apps/desktop-workbench/src/styles/tokens.css` 遗留废弃选择器（保留 `ExternalPreviewList`、`WorkbenchShellPreview` 徽标等公共样式与 `src/app.tsx` 全部 7 个独立预览/冒烟路由）；完成判据：全仓源码与 `dist/` 零残留死引用、零 `backdrop-filter: blur()`、`check:static` 零违规，且 7 个既有独立预览 Playwright 套件在 `chromium` + `webkit` 双内核零退化通过。
- [x] 1.3 WP2 扩展 `crates/host/src/probe_harness.rs` 与 `crates/host/src/bin/auri.rs`（`HarnessCapabilities` 与 `set_session_config`、`PROBE_TRIGGER_PLAN_CHECKLIST`、`PROBE_TRIGGER_ELICITATION`、自动隔离示例工作区 `<=128 KiB` 与 `>128 KiB` 文件及 8 项 `scenarios`），更新 `crates/host/tests/m5_probe_and_cross_client_e2e.rs` 并新增 `crates/host/tests/i01_workbench_full_stack_e2e.rs` 覆盖 `AttachedOwnerPipe` + 多节点模拟网关八大闭环；完成判据：`cargo test -p auriga-host --lib probe_harness`、`m5_probe_and_cross_client_e2e` 与 `i01_workbench_full_stack_e2e` 全部通过且停机进程/锁/临时目录归零。
- [x] 1.4 WP3 全面升级迁移 `clients/tests/e2e/desktop-workbench.spec.ts` 至正式根入口 `/`（`chromium` + `webkit` 双内核、`1280×800` 与 `390×600` 双视口覆盖全部模块交互与桌面守护），同步更新 `docs/architecture/frontend.md` 与 `README.md`，并执行全量工程检查 `npm run check` 与 `cargo deny check --locked`（如已安装）；完成判据：`npm run check`（含 `check:spec`、`check:web`、`check:rust`）全绿，本地功能分支生成干净的受测集成 `commit SHA`。

## 2. 集成验收与交付检视

- [x] 2.1 WP1 WP2 WP3 锁定本地分支 `feat/i01-workbench-integration` 受测集成 `commit SHA`，由不继承开发对话的独立 `tester`（对照 `tests.md` `WKBN-038`、`WKBN-039`、`DAEM-028`、`DAEM-033` 执行并保存原始日志至 `testing/runs/workbench-integration-i01/`）与独立 `reviewer`（按绑定 `[Lens-*]` 执行两步收敛审阅）并行完成集成交付门禁；完成判据：全部适用用例通过或按规范如实记 `not-run`、全部有效高危问题闭环且 `plan.md` `Verification Results` 与 `Code Review` 收敛结论更新完毕。

## Workflow follow-up

- 按 `openspec/config.yaml` 归档原子四步在同一本地提交内完成收尾（本节保持普通列表，严禁使用 `- [ ]` 或 `- [x]`）：① 将增量 `specs/desktop-workbench/spec.md` 与 `specs/host-daemon/spec.md` 同步合并至对应长期规格 `openspec/specs/<capability>/spec.md` → ② 将变更目录移动至 `openspec/changes/archive/2026-12-06-workbench-integration-i01/` 并修正变更内指向外部的相对链接层级 → ③ 将新增/修订用例 `WKBN-038`、`WKBN-039` 与 `DAEM-028`、`DAEM-033` 合并至 `testing/suites/desktop-workbench/tests.md` 和 `testing/suites/host-daemon/tests.md`，同步更新 `Source definitions`、`Stable IDs`、四列 `## 需求关联` 表及由 `WKBN-038`/`WKBN-039` 接替的原旧工作台 Playwright E2E 映射 → ④ 运行 `npm run check:spec` 校验全绿并核对 `git diff <tested-sha>..HEAD` 零产品/测试代码改动。
