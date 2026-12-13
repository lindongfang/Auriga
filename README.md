<p align="left">
  <img src="assets/brand/auriga-icon-obsidian.svg" alt="Auriga Logo" width="72" height="72" />
</p>

# Auriga

**Auriga**（CLI 命令：`auri`）是面向个人的跨平台（**Windows、macOS、Linux**）单节点 Harness 控制面平台，统一接入 Codex、Pi、Google Antigravity（`agy`）及兼容 ACP（Agent Client Protocol）的外部 Harness。系统采用「单一 Rust 原生宿主 + Tauri v2 桌面工作台（SolidJS + TypeScript）+ 免配证书纯协议远程网关」架构；外部移动端与推送服务通过公开客户端协议接入，本仓库不内置网页伴侣端。

- **统一会话与主子会话树调度**：围绕用户控制的宿主节点串行定序主/子会话与多连接协同，支持空闲卸载与恢复。
- **严格权限审批与可信接入**：覆盖本机 Owner 通道校验、远程设备配对信任账本与可审计权限审批。
- **永久展示快照与一致性备份**：本地分置存储结构化历史展示快照、大载荷附件与 `auri backup` 备份恢复能力。
- **桌面工作台与加密远程接入**：提供三栏多节点桌面工作台、Direct TLS 1.3 纯协议远程网关及端到端加密的远程注意摘要。

[项目文档索引](docs/README.md)按任务列出架构依据、专项方案和测试入口。

## 当前状态

- **已交付主干能力**：三平台无头宿主与 `auri` 管理/探针 CLI、Tauri v2 多节点桌面工作台、Direct TLS 1.3 纯协议远程网关、RFC 9180 HPKE 加密远程通知摘要，以及 Draft 2020-12 协议 Schema 与确定性 `auri probe` 联调底座。
- **当前验证范围**：Windows 本地已完成 Rust 全工作区门禁、`cargo-deny` 依赖合规与 Playwright（`chromium` + `webkit`）双内核交互回归；macOS / Linux 真机硬件与需外部凭据的实机模型探针按环境条件执行。
- **权威进展与规格**：历史交付记录见 [OpenSpec 归档](openspec/changes/archive/)，已落地产品行为以 `openspec/specs/` 各长期规格为准。

## 快速开始

Node.js 版本以 [.nvmrc](.nvmrc) 为准，Rust 工具链以 [rust-toolchain.toml](rust-toolchain.toml) 为准。

安装仓库开发与前端工作区依赖：

```sh
npm ci
npm ci --prefix clients
```

运行全仓规范校验、前端检查与 Rust 门禁：

```sh
npm run check
```

常用分项脚本：

- `npm run check:spec`：OpenSpec 规格、文档相对链接与测试套件结构校验
- `npm run check:web`：双入口类型检查、单元测试、安全扫描、双顺序构建与 Chromium、WebKit 回归
- `npm --prefix clients run dev:vue`：打开 [Vue 五区工作台预览](clients/apps/desktop-workbench/vue.html)。按 Ctrl/⌘+K 搜索，左下角切换主题。发送和确认只更新当前页示例，刷新后重置
- `npm --prefix clients run build:vue`：构建到桌面包的 `dist/vue-preview/`，不改变 Tauri 加载的 SolidJS 生产目录
- `npm run check:rust`：Rust 工作区格式、Clippy、单元测试、架构依赖边界与契约漂移检查
- `npm run build:web`：构建 `clients/` 前端产物
- `npm run build:rust`：先构建前端产物，再编译 Rust 全工作区（含 `auri` 和 `auri-desktop`）
- 单独验证桌面前先构建前端及同目录的守护命令和测试替身，执行 `npm run build:web`、`cargo build -p auriga-node --bin auri --locked`、`cargo test -p auriga-node --test mock_acp_harness --test mock_codex_app_server --no-run --locked`，再运行 `cargo test -p auriga-desktop --locked`。嵌入用法见[节点示例](crates/node/examples/embedded.rs)。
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
| [Cargo.toml](Cargo.toml) / `crates/` | 14-Crate Rust 后端工作区（契约、三平台原语、客户端、工作空间、驱动接口、驱动运行库、ACP 驱动、控制存储、展示快照、控制面、远程网关、只读扩展、`auriga-node` / `auri` 和 `auriga-desktop` / `auri-desktop`） |
| [clients/](clients/package.json) | 2-Package 桌面前端工作区（`@auriga/contract-client` 协议客户端内核与 `@auriga/desktop-workbench` 工作台，当前使用 SolidJS，见 [Vue 重构方案](docs/plans/frontend-refactor/overview.md)与[迁移对照表](docs/plans/frontend-refactor/mapping.md)） |
| `assets/brand/` | 品牌矢量标志与桌面图标矢量源文件 |
| [docs/](docs/README.md) | 长期架构、阶段性方案、产品原型及各文档维护范围 |
| `openspec/` | OpenSpec 变更流程配置（[config.yaml](openspec/config.yaml)）、模板与长期行为规格（`specs/`） |
| [testing/](testing/README.md) | 长期验收用例、专项测试指南、历史证据与校验工具 |
| [deny.toml](deny.toml) | Rust 供应链安全、许可证白名单与来源门禁配置 |
| [AGENTS.md](AGENTS.md) | 编码 Agent 工作规范、安全红线与权威文档路由 |
| [.github/workflows/ci.yml](.github/workflows/ci.yml) | 跨平台 CI、供应链依赖审计、密钥扫描与提交规范检查 |

## 许可证

[Apache-2.0](LICENSE)。
