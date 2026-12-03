# Tasks

## 1. 平台对端核验原语与控制面桌面准入（WP1, WP2）

- [x] 1.1 WP1 在 `auriga-platform` 正式实现三平台 `resolve_peer_executable_path`（Windows/Linux/macOS）、`open_readonly_share_delete` 与受外部 `ManagedProcessRegistry` 及取消信号托管的登录环境采集入口，移除 `s1_topology*` 模块与 `s1-topology-probe` 特性；在 `auriga-transcript` 公开两级分片 `blob_file_path` 辅助函数；完成判据：`cargo test -p auriga-platform --locked && cargo test -p auriga-transcript --locked` 全绿通过 `PLAT-010`、`PLAT-011`、`PLAT-014` 与 `PLAT-015` 并同步模块注释。
- [x] 1.2 WP2 在 `auriga-control-plane` 扩展 `LocalPeerEvidence::VerifiedDesktopPeer`、`TrustGate::admit_local` 桌面白名单精确校验、`ApprovalSourceChannel` 来源区分与异步 `doctor_probe` 回调，移除 `S1VerifiedDesktop` 与 `s1-topology-probe` 特性并保持 `InProcessHost` 备选与 `compile_fail` 边界；完成判据：`cargo test -p auriga-control-plane --locked && cargo test -p auriga-control-plane --doc --locked` 全绿通过 `DAEM-013`（异步诊断）/ `DAEM-014` 单测与全部文档防伪造测试。

## 2. 前端工具链、五道样式防线与双内核工程基座（WP4）

- [x] 2.1 WP4 将 `clients/package.json` 的 `typescript` 迁移至兼容 TS 5.x 稳定版本并引入 `solid-js`、`vite`（固定 `build.outDir: "dist/web"` 隔离 `tsc` 产物）、`vite-plugin-solid`、`@kobalte/core`、`@tauri-apps/api`、`eslint-plugin-solid`、`vitest` 与 `@playwright/test`（保持 `@auriga/contract-client` 零 DOM / 零 `@tauri-apps/*` 与 `"lib": ["ES2023"]`），接入 ESLint（含 `solid/reactivity`、`solid/no-destructure`、`solid/prefer-for`、`solid/no-innerhtml`）与 `clients/tests/security-boundaries.test.mjs`；完成判据：`npm run check:web` 静态门禁全绿，负向测试确认拦截反向分层导入与 `innerHTML`。
- [x] 2.2 WP4 落地 `desktop-workbench` 五道跨桌面 WebView 样式防线基础设施（三层语义 `tokens.css`、控件 `appearance: none`、`<html data-platform="tauri-windows | tauri-macos | tauri-linux">` 安全区变量、`.scroll-region` 防溢出）与最小 SolidJS + Kobalte 桌面冒烟壳，并编写 Vitest 单测与 Playwright `chromium` + `webkit` 双内核回归测试；完成判据：`npm run check:web && npm --prefix clients run build` 全绿通过 `DESK-006`（且 `tsc` `dist/main.js` 与 `vite` `dist/web/` 互不覆盖）。

## 3. 供应链 A 方案、冷启动异步预热与 Tauri v2 桌面壳（WP3）

- [x] 3.1 WP3 收口 Tauri v2 供应链合规 A 方案（优先尝试裁剪最小 Tauri 特性消除 `dirs-sys`，必要时保留 `patches/dirs-sys/` 去除 `option-ext` 并保持原许可声明；更新根 `Cargo.toml`、`Cargo.lock`、`deny.toml`），同步更新根 `package.json` 的 `check:rust` 前置 `build:web`，并在 `crates/host/tests/workspace_dependency_rules.rs` 新增 6 大桌面目标启用 `desktop-shell` 的运行时闭包隔离断言；完成判据：`cargo deny check --locked` 与 `PV4`（`PLAT-012`、`PLAT-016`）全绿，6 目标运行时零 `option-ext` 及零构建期 `MPL-2.0` 包。
- [x] 3.2 WP3 重构 `HeadlessHost`（托管进程与停机回收后台预热线程）与 `HostHarnessAdapter` 优先绑定 `LocalOwnerListener` 并后台异步单次预热 `LoginEnvSnapshot`（按需等待带 3s 有界超时），更新 `crates/host/src/lib.rs` 过期注释、移除 `s1-topology-probe` 与 `--s1-desktop-exe` 探针入口并配置先规范化 `current_exe()` 的生产受托桌面路径白名单解析；完成判据：`DAEM-001`、`DAEM-013` 与 `DAEM-014` 全绿通过（慢速/挂起环境采集不阻塞本机通道握手与 `HostDoctor` 异步收敛）。
- [x] 3.3 WP3 在 `crates/host` 落地可选特性 `desktop-shell`（`build.rs` 条件编译、`tauri.conf.json` `frontendDist` 指向 `dist/web` 与封闭 CSP、`capabilities/main.json` 最小含事件白名单）、`auri-desktop`（含 `--data-dir`/`--log-dir`/`--smoke-exit-after-ready`）与 `auriga_host::desktop` 公共模块、`AttachedOwnerPipe` 自动拉起与退避附着、`auriga-blob`（两级分片+魔数 MIME 判定+三平台 `Origin` 白名单）、经 `TrustGate` 鉴权及 `ControlPlaneApp` 落盘的 `LocalBlobIngressEndpoint`（标签长度 `<= 24`、忽略自报 ID、读超时、五步停机清理）、Tauri IPC 传输桥接、异常失联事件与活跃任务关闭检测钩子，以及 `DESK-001`~`DESK-005` 集成与 Release 基准测试（含 `DESK-003` 防假阳性 `panic!`）；完成判据：`PV5` 与 `PV6` 通过且默认无头 `auri` 零 GUI 依赖。

## 4. S1 清理、三平台 CI 升级与治理文档同步（WP5）

- [x] 4.1 WP5 清理移除 `spikes/s1-tauri-prototype/` 与 `.github/workflows/s1-tauri-probe.yml`，升级 `.github/workflows/ci.yml`（三平台 `--all-features` 前配置 Node + `build:web`、`ubuntu` 安装 WebKitGTK + `xvfb-run` 桌面探针、Playwright 双内核检查）；在 `docs/architecture/decisions.md` 登记 ADR-0019，并同步更新 `docs/dependencies.md`（移除 L40 的 `../spikes/` 相对链接）、`docs/roadmap.md`、`docs/glossary.md`（按需）与 `README.md`（按需）；完成判据：`npm run check && npm run build:rust`（`PV7`）全绿通过，仓库无 S1 实验残留与断链。

## 5. 集成验收与交付检视门禁（WP6）

- [x] 5.1 WP6 锁定本地功能分支干净集成 `commit SHA`（确保 `1.1`~`4.1` 已完成并提交，本项保持未勾选交接），由不继承开发对话的独立 `tester` 与独立 `reviewer` 并行完成 `tests.md` 全量执行/环境边界记录及双视角受控两步收敛检视；完成判据：全部阻断问题闭环、精简实测摘要写入 `plan.md` `## Verification Results`，门禁全绿后在纯文档收尾 commit 勾选本项。

## Workflow follow-up

- 按 `openspec/config.yaml` 归档原子四步在同一本地提交内完成收尾（本节保持普通列表，严禁使用 `- [ ]` 或 `- [x]`）：① 同步增量规范至 `openspec/specs/{desktop-shell,host-platform,host-daemon}/spec.md` → ② 移动变更目录至 `openspec/changes/archive/YYYY-MM-DD-m3-desktop-shell-and-foundation/` 并补齐相对链接层级及文档引用 → ③ 合并新增/修订用例至主归属 `testing/suites/{desktop-shell,host-platform,host-daemon}/tests.md` 并更新四列 `## 需求关联` 表 → ④ 运行 `npm run check:spec` 校验全绿。
