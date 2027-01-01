# 架构裁剪与模块边界复核验证记录

日期为 2027-01-01。
结论：`PARTIAL`（本机工具链实测、三阶段需求与 ADR/架构文档一致性对齐、冗余文档清理及工程门禁全部 `PASS`；Rust workspace 编译、Tauri 构建、Win32 Job Object 强杀、Pi Extension 拦截及手机真机连网验证待进入编码实施阶段执行）。

## 任务等级

本任务按 L3 处理。基于已确认的三阶段产品需求与 `interrogate` 实测反馈完成技术栈裁剪、4-crate 后端模块边界确立、三环开放插件模型与共享低内存双驱动、零正文复制数据所有权红线、HTTPS JSON 命令 + WebSocket (`cursor` + 一次性 `ws-ticket`) 双凭证记住连接方案与 1 套共享前端源码 2 份构建产物结构，并精简清理 7 篇高度重复的旧架构草稿。

## 本机工具链实测基线

- 操作系统：`Microsoft Windows NT 10.0.26300.0`
- Rust 工具链：`rustc 1.101.0`、`cargo 1.101.0`（已安装 target：`x86_64-pc-windows-msvc`）
- Windows C/C++ 构建环境：Visual Studio 2022 Build Tools（`C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools`）
- Windows WebView2 Runtime：`Microsoft Edge WebView2 Runtime 159.0.4402.78`
- 前端工具链：`Node.js 22.20.x`、`npm 10.9.x`（`pnpm`/`yarn`/`bun`/`cargo-tauri` 未安装，优先使用原生 `npm workspaces`）
- 配套运行时：`Git 2.56.0.windows.2`、`Tailscale 1.104.5`、`codex-cli 0.180.0`、`pi 1.12.0`

## 已执行检查与证据

| 检查项 | 结果 | 关键证据 |
| --- | --- | --- |
| 冗余架构草稿清理 | PASS | 清理 7 篇高度重叠草稿（`auriga-backend.md`、`auriga-crate-boundaries.md`、`auriga-frontend-backend.md`、`auriga-frontend-modules.md`、`auriga-local-first.md`、`auriga-module-boundaries.md`、`auriga-topology.md`），收敛为 3 篇正交权威架构文档 |
| ADR 更新与新增 | PASS | 修订 `001-auriga-technology-selection.md`、`003-node-owned-orchestration.md`、`docs/decisions/README.md`，新增 `004-architecture-pruning-and-boundaries.md` |
| 权威架构文档收敛 | PASS | 修订 `auriga-architecture.md`、`auriga-workflow-orchestration.md`、`docs/architecture/README.md`，新增 `auriga-harness-runtime.md` |
| 需求与架构双向对齐 | PASS | 同步更新 `000-auriga-product-roadmap.md` 与 `002-direct-session-and-remote-approval.md`（补齐双凭证记住连接、零正文复制原生回源无感切换、开放 `DriverId` 与双层能力模型） |
| 后端 4-Crate 边界一致性 | PASS | 确立 `auriga-protocol`、`auriga-platform`（唯一允许 `unsafe`/OS FFI，本期 Windows 条件编译，后续扩展 Linux/macOS）、`auriga-harness`（内置双驱动 + 后续外部插件桥接）、`auriga-node`（`gateway/` 为内部唯一对外入口，阶段 2/3 增量挂载 `collaboration/`、`workflow/`） |
| 前端 1 源码 2 产物与 3 种部署形态 | PASS | `packages/auriga-client` + `packages/auriga-ui` 共享业务源码，`apps/web`（纯净 PWA 产物，零 Tauri 依赖）与 `apps/desktop`（Tauri 2 产物，无 SW）分别构建，支持前后端一体部署、后端无头自部署（`--no-web`）与桌面端打包 |
| 文档格式与全仓库本地链接校验 | PASS | 检查 `docs/` 下全部 30 个 Markdown 文件、62 条本地相对链接：无行尾空白、末尾含换行符、0 断链 |
| 工程全量门禁 (`npm run verify`) | PASS | `format`、`lint`、`typecheck`、`secret-scan`、`deps:check`、`test`、`build` 全部通过 |

## 未执行的检查与风险

| 未执行检查 | 原因 | 风险与缓解 |
| --- | --- | --- |
| Rust 4-crate Workspace 编译与 `#![forbid(unsafe_code)]` 检查 | 尚未搭建 `Cargo.toml` 与 Rust 源码骨架 | 建立阶段 1 工程骨架时首步纳入统一 `verify` 门禁 |
| Win32 Job Object 子进程树强杀测试 | 尚未实现 `auriga-platform::process` | 阶段 1 垂直切片必测项：节点取消与崩溃退出无孤儿进程残留 |
| `builtin.codex` 共享 daemon / `builtin.pi` 共享 SDK host 与前缀缓存一致性测试 | 尚未实现 `auriga-harness` 双驱动与 `auriga-pi-host` | 阶段 1 垂直切片必测项：验证单会话中断不连坐、`auriga-pi-host` 与原生 Pi CLI 前缀 SHA-256 一致、不信任工作区强制全局 `sessionDir` |
| HTTPS JSON + WebSocket (`ws-ticket` / `auth.renew`)、受控 CORS、双凭证并发宽限期与局域网降级实测 | 尚未实现 `auriga-node::gateway` 与 `auriga-client` | 阶段 1 垂直切片必测项：覆盖桌面 Tauri + 手机 iOS/Android 浏览器在 Tailscale HTTPS 与局域网 HTTP 下的多节点连接、多标签页续期与 SW 绕行 `/api/` 实测 |
| 零正文复制 + 原生终端 CLI ↔ Auriga 无感切换测试 | 尚未实现 `read_native_history` 回源投影 | 阶段 1 垂直切片必测项：验证终端续聊后手机端回源拉齐且 `node.db` 不存正文 |
| 独立对抗审查（`interrogate`） | 已完成 3 路对抗审查与全部 16 条实测发现（F1–F16）闭环修订，详见 `docs/verification/interrogate-2027-01-01.md` | 合并分支前仍可按需补充独立代码/PR 复核 |

## 命令记录

```text
rustc --version / cargo --version / rustup target list --installed / vswhere / WebView2 Registry check
Remove-Item (7 redundant architecture draft files)
npm run verify
Node.js docs markdown format & local link checker
```
