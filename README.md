# Auriga

**Auriga**（CLI 命令：`auri`）是面向个人使用的跨平台（**Windows、macOS、Linux**）单节点 Harness 控制面平台，围绕用户控制的宿主节点统一管理会话调度、多端无缝协同、严格权限审批、永久保留的结构化历史展示快照、审计与一致性备份。

Harness 是实际运行模型推理与工具调用的程序；ACP（Agent Client Protocol）是 Auriga 与这些程序交互的标准协议，重点支持 Codex 与 Pi。系统采用 **跨平台单一 Rust 原生宿主 + 单一响应式共享通信入口 + Tauri v2 桌面工作台（SolidJS + TypeScript，优先附着本地独立守护进程，并可作为纯内存流式远程客户端同时连接多个节点）+ 免配证书热插拔纯协议远程网关** 架构（移动端 App 与推送服务在独立外部项目通过公开客户端协议接入，本仓库不内置网页伴侣端）：

- **系统总体架构与专题导航**：[Auriga 总体系统架构](docs/architecture/overview.md)（含 [平台原语](docs/architecture/platform.md)、[客户端协议](docs/architecture/protocol.md)、[威胁模型](docs/architecture/threat-model.md) 与 [运行与质量约定](docs/architecture/operations-and-quality.md)）
- **桌面前端两包架构与跨 WebView 样式防线**：[桌面前端与跨平台样式架构](docs/architecture/frontend-and-styling.md)
- **能力映射与纵向切片路线图**：[能力地图与同步路线图](docs/architecture/capability-map.md)
- **架构决策记录**：[架构决策记录](docs/architecture/decisions.md)

## 当前状态

`main` 分支已完成 **Stage 0 工作区初始骨架与三平台架构规范基线**：

- **Rust 工作区（初始 6 Crates，目标 7 Crates）**：已建立 `auriga-contract`、`auriga-harness-driver`、`auriga-transcript`、`auriga-control-plane`（含 `ingress → domain → ports` 单向目录门禁）、`auriga-remote-gateway` 与 `auriga-host`（含 `auri` 管理与应急 CLI 入口），具备 `cargo metadata` 全工作区单向依赖门禁、`TrustGate` 唯一准入与 `pub(in crate::domain::trust)` 能力令牌及连接授权编译期防伪造边界（`compile_fail` 守护）、`SessionEventSequencer` 定序器与 `IndexedStreamCoalescer` 流合并器，以及 `ts-rs` 契约漂移门禁；`crates/platform`（`auriga-platform`）、真实传输与双轨 SQLite 存储按路线图在后续里程碑落地。
- **前端工作区（精简 2 Packages）**：已建立纯协议内核 `@auriga/contract-client`（[clients/packages/contract-client](clients/packages/contract-client/package.json)，`ES2023` 零 DOM / Tauri 绑定）与桌面工作台 `@auriga/desktop-workbench`（[clients/apps/desktop-workbench](clients/apps/desktop-workbench/package.json)，内部单向分层门禁）类型骨架；SolidJS 视图与 Tauri 窗口集成随 Milestone 3 落地。
- **演进排期**：上一代单平台实现封存于 `v2` 分支；后续按 [能力地图与同步路线图](docs/architecture/capability-map.md) 的纵向切片里程碑（Milestone 1 为三平台无头宿主单会话端到端闭环），经标准 OpenSpec 流程逐步实现并独立验收归档至 `openspec/specs/`。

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
- `npm run check:web`：`clients/` 全工作区 TypeScript Project References 编译检查、单元测试与安全边界源码扫描
- `npm run check:rust`：Rust 全工作区 `rustfmt`、`clippy -D warnings`、单元测试与文档测试（含能力令牌与连接授权 `compile_fail` 边界、基于 `cargo metadata` 的全工作区依赖方向门禁及 Rust/TS 契约漂移门禁）

修改 `crates/contract`（`auriga-contract`）的公开协议类型后，执行 `AURIGA_UPDATE_TS_BINDINGS=1 cargo test -p auriga-contract` 重新生成 TypeScript 契约并一同提交。
- `npm run build:rust`：编译 `auriga-host` 与 `auri` CLI 二进制

查看当前 `auri` CLI 骨架入口帮助与版本：

```sh
cargo run -p auriga-host --bin auri -- --help
cargo run -p auriga-host --bin auri -- --version
```

依赖准入原则与跨平台底层安全边界见 [依赖与安全边界说明](docs/implementation/dependencies.md)。

## 仓库导航

| 位置 | 用途 |
|---|---|
| [Cargo.toml](Cargo.toml) / `crates/` | Rust 工作区：契约真源、ACP 驱动、独立展示快照库、核心控制面（含共享通信入口）、免配证书远程网关及 `host`（含 `auri` 管理与应急 CLI） |
| [clients/](clients/package.json) | 桌面前端工作区：纯协议传输内核与 Tauri 跨平台桌面工作台（含跨 WebView 样式与安全消息组件） |
| [docs/architecture/](docs/architecture/overview.md) | [总体系统架构](docs/architecture/overview.md)、[平台原语](docs/architecture/platform.md)、[客户端协议](docs/architecture/protocol.md)、[威胁模型](docs/architecture/threat-model.md)、[运行与质量约定](docs/architecture/operations-and-quality.md)、[桌面前端架构](docs/architecture/frontend-and-styling.md)、[能力地图](docs/architecture/capability-map.md) 与 [架构决策记录](docs/architecture/decisions.md) |
| [docs/implementation/](docs/implementation/dependencies.md) | 依赖合规、许可证与三平台底层安全边界说明 |
| [docs/hard-rules.md](docs/hard-rules.md) | 从踩坑观察池晋升的强制研发与审查硬规则 |
| [docs/pitfalls.md](docs/pitfalls.md) | 研发与验收复盘踩坑观察池（含 `v2` 阶段实战沉淀） |
| [openspec/config.yaml](openspec/config.yaml) | OpenSpec 变更流程、门禁与产物规则（含 `schemas/`、`role/` 与 [领域术语表](openspec/GLOSSARY.md)） |
| [testing/suites/verify-suite.mjs](testing/suites/verify-suite.mjs) | 规范、文档链接、Rust 编译期路径与验收套件结构校验器 |
| [AGENTS.md](AGENTS.md) | 编码 Agent 的工作约束与文档路由 |
| [.github/workflows/ci.yml](.github/workflows/ci.yml) | 持续集成、供应链依赖审计与密钥扫描配置 |

## 许可证

[Apache-2.0](LICENSE)。
