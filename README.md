# Auriga

**Auriga**（CLI 命令：`auri`）是面向个人使用的跨平台（**Windows、macOS、Linux**）单节点 Harness 控制面平台，围绕用户控制的本机节点统一管理会话、执行、单会话写控制权、严格权限审批、结构化历史展示快照、审计与一致性备份。

Harness 是实际运行模型推理与工具调用的程序；ACP（Agent Client Protocol）是 Auriga 与这些程序交互的标准协议，重点支持 Codex 与 Pi。系统采用 **跨平台单一 Rust 原生宿主 + 单一响应式共享通信入口 + Tauri v2 桌面工作台（SolidJS + TypeScript，支持进程内宿主与本机附着双模式）+ 免配证书热插拔纯协议远程网关** 架构（移动端 App 与推送服务在独立外部项目通过公开客户端协议接入，本仓库不内置网页伴侣端）：

- **系统总体架构与对外协议边界**：[Auriga 总体系统架构](docs/architecture/overview.md)
- **桌面前端两包架构与跨 WebView 样式防线**：[桌面前端与跨平台样式架构](docs/architecture/frontend-and-styling.md)
- **能力映射与三阶段演进路线图**：[能力地图与同步路线图](docs/architecture/capability-map.md)

## 当前状态

`main` 分支已完成 **Stage 0 工作区初始骨架与三平台精简架构规范基线**：

- **Rust 工作区（Stage 0 初始 6 Crates，目标 7 Crates）**：已建立 [crates/contract](crates/contract/Cargo.toml)、[crates/harness-driver](crates/harness-driver/Cargo.toml)、[crates/transcript](crates/transcript/Cargo.toml)、[crates/control-plane](crates/control-plane/Cargo.toml)、[crates/remote-gateway](crates/remote-gateway/Cargo.toml) 与 [crates/host](crates/host/Cargo.toml)（含 `auri` CLI 空入口）。当前仅完成编译期模块依赖方向、`ConnectionGrant` / `SessionEventSequencer` / `CapabilityToken` 类型骨架（含 `compile_fail` 文档测试）与 `remote-gateway` 直接依赖隔离检查；**三平台系统原语层（`crates/platform`）、真实网络/短路径本机传输及双轨 SQLite 存储尚未实现**，随 Milestone 1–2 落地。
- **前端工作区（目标收敛为 2 Packages）**：已建立纯协议传输内核 [clients/packages/contract-client](clients/packages/contract-client/package.json) 与桌面工作台 [clients/apps/desktop-workbench](clients/apps/desktop-workbench/package.json) 初始类型骨架；当前工作区中的 [clients/packages/ui-theme](clients/packages/ui-theme/package.json)、[clients/packages/timeline-kit](clients/packages/timeline-kit/package.json) 与 [clients/apps/remote-companion](clients/apps/remote-companion/package.json) 为架构精简前的 Stage 0 占位包，随 Milestone 3 分别内聚并入 `desktop-workbench` 内部目录及移除。
- **演进排期**：上一代单平台实现封存于 `v2` 分支；后续按 [能力地图与同步路线图](docs/architecture/capability-map.md) 的三个里程碑，通过标准 OpenSpec 流程逐步实现并独立验收归档至 `openspec/specs/`。

## 开始参与

Node.js 版本以 [.nvmrc](.nvmrc) 为准，Rust 工具链以 [rust-toolchain.toml](rust-toolchain.toml) 为准。

安装仓库开发与前端工作区工具依赖：

```sh
npm ci
npm ci --prefix clients
```

执行全仓规范、前端静态类型与测试、Rust 格式/Clippy/单元测试与构建检查：

```sh
npm run check
```

也可按模块单独执行：

- `npm run check:spec`：OpenSpec 规范、文档相对链接与套件结构校验
- `npm run check:web`：`clients/` 全工作区 TypeScript Project References 编译检查、单元测试、安全边界源码扫描与 Rust/TS 契约一致性检查
- `npm run check:rust`：Rust 全工作区 `rustfmt`、`clippy -D warnings`、单元测试与文档测试（含能力令牌与连接授权 `compile_fail` 边界及远程网关依赖隔离检查）
- `npm run build:rust`：编译 `host` 与 `auri` CLI 二进制

查看当前 `auri` CLI 骨架入口帮助与版本：

```sh
cargo run -p host --bin auri -- --help
cargo run -p host --bin auri -- --version
```

依赖准入原则与跨平台底层安全边界见 [依赖与安全边界说明](docs/implementation/dependencies.md)。

## 仓库导航

| 位置 | 用途 |
|---|---|
| [Cargo.toml](Cargo.toml) / `crates/` | Rust 工作区：契约真源、ACP 驱动、独立展示快照库、核心控制面（含共享通信入口）、免配证书远程网关及 `host`（含 `auri` CLI） |
| [clients/](clients/package.json) | 桌面前端工作区：纯协议传输内核与 Tauri 跨平台桌面工作台（含跨 WebView 样式与安全消息组件） |
| [docs/architecture/](docs/architecture/overview.md) | [总体系统架构](docs/architecture/overview.md)、[桌面前端与跨平台样式架构](docs/architecture/frontend-and-styling.md) 与 [能力地图](docs/architecture/capability-map.md) |
| [docs/implementation/](docs/implementation/dependencies.md) | 依赖合规、许可证与三平台底层安全边界说明 |
| [docs/hard-rules.md](docs/hard-rules.md) | 从踩坑观察池晋升的强制研发与审查硬规则 |
| [docs/pitfalls.md](docs/pitfalls.md) | 研发与验收复盘踩坑观察池（含 `v2` 阶段实战沉淀） |
| [openspec/config.yaml](openspec/config.yaml) | OpenSpec 变更流程、门禁与产物规则（含 `schemas/`、`role/` 与 [领域术语表](openspec/GLOSSARY.md)） |
| [testing/suites/verify-suite.mjs](testing/suites/verify-suite.mjs) | 规范、文档链接、Rust 编译期路径与验收套件结构校验器 |
| [AGENTS.md](AGENTS.md) | 编码 Agent 的工作约束与文档路由 |
| [.github/workflows/ci.yml](.github/workflows/ci.yml) | 持续集成、供应链依赖审计与密钥扫描配置 |

## 许可证

[Apache-2.0](LICENSE)。
