<p align="left">
  <img src="assets/brand/auriga-icon-obsidian.svg" alt="Auriga Logo" width="72" height="72" />
</p>

# Auriga

**Auriga**（CLI 命令：`auri`）是面向个人的跨平台（**Windows、macOS、Linux**）单节点 Harness 控制面平台，统一接入 Codex、Pi、Google Antigravity（`agy`）及兼容 ACP（Agent Client Protocol）的外部 Harness。系统采用「单一 Rust 原生宿主 + Tauri v2 桌面工作台（Vue 3 + TypeScript）+ 免配证书纯协议远程网关」架构；外部移动端与推送服务通过公开客户端协议接入，本仓库不内置网页伴侣端。

- **统一会话与主子会话树调度**：围绕用户控制的宿主节点串行定序主/子会话与多连接协同，支持空闲卸载与恢复。
- **严格权限审批与可信接入**：覆盖本机 Owner 通道校验、远程设备配对信任账本与可审计权限审批。
- **永久展示快照与一致性备份**：本地分置存储结构化历史展示快照、大载荷附件与 `auri backup` 备份恢复能力。
- **桌面工作台与加密远程接入**：提供五区多节点桌面工作台、Direct TLS 1.3 纯协议远程网关及端到端加密的远程注意摘要。

[项目文档索引](docs/README.md)按任务列出架构依据、专项方案和测试入口。

## 当前状态

- **已交付主干能力**：三平台无头宿主与 `auri` 管理/探针 CLI、Tauri v2 多节点桌面工作台、Direct TLS 1.3 纯协议远程网关、RFC 9180 HPKE 加密远程通知摘要，以及 Draft 2020-12 协议 Schema 与确定性 `auri probe` 联调底座。
- **当前分支**使用 Vue 作为唯一桌面工作台。整合验收与发布验收分开记录，受测版本、已验证范围与未通过项见[整合记录](openspec/changes/archive/2026-12-26-integrate-vue-workbench/plan.md#wp7-同轮终判-016f8341)。
- **产品行为**以[长期规格](openspec/specs/)和适用的[活动变更增量](openspec/changes/)为准。历史交付记录见 [OpenSpec 归档](openspec/changes/archive/)。

## 快速开始

Node.js 版本以 [.nvmrc](.nvmrc) 为准，Rust 工具链以 [rust-toolchain.toml](rust-toolchain.toml) 为准。

在仓库根目录安装开发依赖和前端工作区依赖。

```sh
npm ci
npm ci --prefix clients
```

首次运行 `npm run check:web` 或 `npm run check` 前，安装与客户端依赖匹配的 Playwright 浏览器。Linux 需要同时安装系统依赖时，参照 [CI](.github/workflows/ci.yml) 在 `install` 后加 `--with-deps`。

```sh
npx --prefix clients playwright install chromium webkit
```

准备完成后，可一次运行全仓规范校验、前端检查与 Rust 门禁。

```sh
npm run check
```

开发时按改动范围选用分项检查。只验证后端包时可直接运行 Cargo，例如 `cargo test --locked -p auriga-harness-api --test privacy`。

- `npm run check:spec` 校验 OpenSpec 规格、文档相对路径与测试套件结构。
- `npm run check:web` 检查协议包和 Vue 工作台的类型、工程边界、许可证、单元测试及生产与预览构建隔离，再运行 Chromium 与 WebKit 双内核端到端测试。
- `npm run check:rust` 先构建前端产物，再检查 Rust 工作区格式、Clippy、单元与集成测试、文档测试、架构依赖边界及契约漂移。
- `npm run build:web` 从 [Vue 入口](clients/apps/desktop/vue/index.html)构建桌面壳和安装包使用的 `clients/apps/desktop/dist/web`。用 `npm --prefix clients run dev:preview` 启动本机只读预览，或用 `npm --prefix clients run build:preview` 单独构建 `dist/vue-preview`。详见[运行与验收指南](testing/guides/vue-workbench.md#本地运行)。
- `npm run build:rust` 先构建前端产物，再编译 Rust 全工作区（含 `auri` 和 `auri-desktop`）。
- Windows x64 可在干净提交上运行 `npm run package:windows -- --out D:\npkg-a --offline`，从单独的节点和普通桌面构建当前用户 MSI。另用 `npm run check:package:windows -- --out D:\npkg-a --scratch D:\npkg-read --sha256 <独立留存的摘要>` 读回。输出和复核目录须位于工作树外且尚不存在。详见[组包与隔离验收](testing/guides/windows-node-desktop.md)。构建通过不代表已实装或发布。
- 单独验证桌面前先构建前端及同目录的守护命令和测试替身，执行 `npm run build:web`、`cargo build -p auriga-node --bin auri --locked`、`cargo test -p auriga-node --test mock_acp_harness --test mock_codex_app_server --no-run --locked`，再运行 `cargo test -p auriga-desktop --locked`。嵌入用法见[节点示例](crates/node/examples/embedded.rs)。
- Rust 客户端连接与历史编号配置见[控制通道使用说明](docs/architecture/protocol.md#rust-客户端控制通道)。
- 独立客户端检查运行 `cargo fetch --locked` 后执行 `node testing/ci/client-consumers.mjs`，覆盖无特性、本机、远程、双传输、默认和原生组合。
- 独立扩展接口示例运行 `cargo run -p auriga-extension --example subscriber --locked`。节点内置 `counter`（三类状态）和 `completion-counter`（仅回合完成），默认关闭，仅做进程内计数。授权方式见[只读扩展管理](docs/architecture/protocol.md#只读扩展管理)。

常用 `auri` 管理与隔离联调命令：

```sh
cargo run -p auriga-node --bin auri -- --help
cargo run -p auriga-node --bin auri -- probe
cargo run -p auriga-node --bin auri -- doctor --json
cargo run -p auriga-node --bin auri -- daemon start --data-dir ./tmp-auri/data --log-dir ./tmp-auri/logs
cargo run -p auriga-node --bin auri -- status --data-dir ./tmp-auri/data --json
cargo run -p auriga-node --bin auri -- stop --data-dir ./tmp-auri/data
```

修改 `crates/protocol`（`auriga-protocol`）公开协议类型后，重新生成 TypeScript 契约与公开 JSON Schema 并一并提交：

- Bash / zsh：`AURIGA_UPDATE_TS_BINDINGS=1 AURIGA_UPDATE_JSON_SCHEMA=1 cargo test -p auriga-protocol`
- PowerShell：`$env:AURIGA_UPDATE_TS_BINDINGS="1"; $env:AURIGA_UPDATE_JSON_SCHEMA="1"; cargo test -p auriga-protocol`

实机与专项测试见 [Codex 与标准 ACP 实机验收](testing/guides/harness-verification.md) 与 [AI 探索与视觉验收指南](testing/ai-qa/README.md)；依赖要求见 [依赖准入与许可证边界](docs/architecture/dependencies.md)。

## 仓库导航

| 位置 | 用途 |
|---|---|
| [Cargo.toml](Cargo.toml) | Rust 工作区共 12 个包，含 [crates/](crates/) 下的 11 个后端及共享能力包和[桌面原生包](clients/apps/desktop/src-tauri/)。详见[模块职责与依赖方向](docs/architecture/backend/overview.md#41-模块职责与依赖方向) |
| [clients/](clients/package.json) | 桌面前端工作区包含 `@auriga/contract-client` 协议客户端内核与 `@auriga/desktop-workbench` Vue 工作台，见[前端架构](docs/architecture/frontend/overview.md)与[功能对照表](docs/plans/frontend-refactor/mapping.md) |
| `assets/brand/` | 品牌矢量标志与桌面图标矢量源文件 |
| [docs/](docs/README.md) | 长期架构、阶段性方案、产品原型及各文档维护范围 |
| `openspec/` | OpenSpec 变更流程配置（[config.yaml](openspec/config.yaml)）、模板与长期行为规格（`specs/`） |
| [testing/](testing/README.md) | 长期验收用例、专项测试指南、历史证据与校验工具 |
| [deny.toml](deny.toml) | Rust 供应链安全、许可证白名单与来源门禁配置 |
| [AGENTS.md](AGENTS.md) | 编码 Agent 工作规范、安全红线与权威文档路由 |
| [.github/workflows/ci.yml](.github/workflows/ci.yml) | 跨平台 CI、供应链依赖审计、密钥扫描与提交规范检查 |

## 许可证

[Apache-2.0](LICENSE)。
