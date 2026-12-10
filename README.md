<p align="left">
  <img src="assets/brand/auriga-icon-obsidian.svg" alt="Auriga Logo" width="72" height="72" />
</p>

# Auriga

**Auriga**（CLI 命令：`auri`）是面向个人的跨平台（**Windows、macOS、Linux**）单节点 Harness 控制面平台，统一接入 Codex、Pi、Google Antigravity（`agy`）及兼容 ACP（Agent Client Protocol）的外部 Harness。系统采用「单一 Rust 原生宿主 + Tauri v2 桌面工作台（SolidJS + TypeScript）+ 免配证书纯协议远程网关」架构；外部移动端与推送服务通过公开客户端协议接入，本仓库不内置网页伴侣端。

- **统一会话与主子会话树调度**：围绕用户控制的宿主节点串行定序主/子会话与多连接协同，支持空闲卸载与恢复。
- **严格权限审批与可信接入**：覆盖本机 Owner 通道校验、远程设备配对信任账本与可审计权限审批。
- **永久展示快照与一致性备份**：本地分置存储结构化历史展示快照、大载荷附件与 `auri backup` 备份恢复能力。
- **桌面工作台与加密远程接入**：提供三栏多节点桌面工作台、Direct TLS 1.3 纯协议远程网关及端到端加密的远程注意摘要。

架构设计见 [总体系统架构](docs/architecture/overview.md)，演进里程碑与基线见 [演进路线图](docs/roadmap.md)。

## 当前状态

- **已交付主干能力**：三平台无头宿主与 `auri` 管理/探针 CLI、Tauri v2 多节点桌面工作台、Direct TLS 1.3 纯协议远程网关、RFC 9180 HPKE 加密远程通知摘要，以及 Draft 2020-12 协议 Schema 与确定性 `auri probe` 联调底座。
- **当前验证范围**：Windows 本地已完成 Rust 全工作区门禁、`cargo-deny` 依赖合规与 Playwright（`chromium` + `webkit`）双内核交互回归；macOS / Linux 真机硬件与需外部凭据的实机模型探针按环境条件执行。
- **权威进展与规格**：各里程碑交付明细与实测性能基线见 [演进路线图](docs/roadmap.md)，已落地产品行为以 `openspec/specs/` 各长期规格为准。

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
- `npm run check:web`：`clients/` 前端类型检查、单元测试、安全扫描与构建
- `npm run check:rust`：Rust 工作区格式、Clippy、单元测试、架构依赖边界与契约漂移检查
- `npm run build:web`：构建 `clients/` 前端产物
- `npm run build:rust`：先构建前端产物，再编译 Rust 全工作区（含 `auriga-host` 与 `auri`）

常用 `auri` 管理与隔离联调命令：

```sh
cargo run -p auriga-host --bin auri -- --help
cargo run -p auriga-host --bin auri -- probe
cargo run -p auriga-host --bin auri -- doctor --json
cargo run -p auriga-host --bin auri -- daemon start --data-dir ./tmp-auri/data --log-dir ./tmp-auri/logs
cargo run -p auriga-host --bin auri -- status --data-dir ./tmp-auri/data --json
cargo run -p auriga-host --bin auri -- stop --data-dir ./tmp-auri/data
```

修改 `crates/contract`（`auriga-contract`）公开协议类型后，重新生成 TypeScript 契约与公开 JSON Schema 并一并提交：

- Bash / zsh：`AURIGA_UPDATE_TS_BINDINGS=1 AURIGA_UPDATE_JSON_SCHEMA=1 cargo test -p auriga-contract`
- PowerShell：`$env:AURIGA_UPDATE_TS_BINDINGS="1"; $env:AURIGA_UPDATE_JSON_SCHEMA="1"; cargo test -p auriga-contract`

实机与专项测试见 [真实 Codex 双轨验收](docs/test/codex-dual-track-verification.md) 与 [AI 探索与视觉验收指南](docs/test/ai-ui-qa-guide.md)；技术选型与依赖合规边界见 [技术选型与依赖合规](docs/dependencies.md)。

## 仓库导航

| 位置 | 用途 |
|---|---|
| [Cargo.toml](Cargo.toml) / `crates/` | 7-Crate Rust 后端工作区（契约、三平台原语、ACP 驱动、展示快照、控制面、远程网关与 `auriga-host` / `auri`） |
| [clients/](clients/package.json) | 2-Package 桌面前端工作区（`@auriga/contract-client` 协议客户端内核与 `@auriga/desktop-workbench` SolidJS 工作台） |
| `assets/brand/` | 品牌矢量标志与桌面图标矢量源文件 |
| `docs/architecture/` | 架构权威文档：[总体架构](docs/architecture/overview.md)、[后端模块](docs/architecture/modules.md)、[Harness 管控](docs/architecture/harness.md)、[前端架构](docs/architecture/frontend.md)、[平台与生命周期](docs/architecture/platform.md)、[客户端协议](docs/architecture/protocol.md)、[安全模型](docs/architecture/security.md)、[运行基线](docs/architecture/operations.md) 与 [ADR 决策](docs/architecture/decisions.md) |
| `docs/test/` | 专项验收手册（真实 Codex 双轨实机验收、桌面工作台 AI 探索与视觉验收） |
| `docs/governance/` | 研发复盘与审查治理（[强制硬规则](docs/governance/hard-rules.md)、[踩坑观察池](docs/governance/pitfalls.md)） |
| [docs/roadmap.md](docs/roadmap.md) | 演进路线图、当前工程基线与性能实测汇总 |
| [docs/dependencies.md](docs/dependencies.md) | 技术选型、第三方依赖准入原则与许可证边界 |
| [docs/glossary.md](docs/glossary.md) | 全仓统一领域术语表 |
| [docs/upstream-tracking.md](docs/upstream-tracking.md) | Harness 上游 PR、验证范围与待跟进事项 |
| `openspec/` | OpenSpec 变更流程配置（[config.yaml](openspec/config.yaml)）、模板与长期行为规格（`specs/`） |
| `testing/` | 规范/链接/套件结构校验器（[verify-suite.mjs](testing/suites/verify-suite.mjs)）、CI 脚本与长期验收套件 |
| [deny.toml](deny.toml) | Rust 供应链安全、许可证白名单与来源门禁配置 |
| [AGENTS.md](AGENTS.md) | 编码 Agent 工作规范、安全红线与权威文档路由 |
| [.github/workflows/ci.yml](.github/workflows/ci.yml) | 跨平台 CI、供应链依赖审计、密钥扫描与提交规范检查 |

## 许可证

[Apache-2.0](LICENSE)。
