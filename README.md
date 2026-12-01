# Auriga

**Auriga**（CLI 命令：`auri`）是面向个人使用的单节点 Harness 控制面平台，围绕用户控制的本机节点统一管理会话、执行、单会话写控制权、严格权限审批、结构化历史展示快照、审计与一致性备份。

Harness 是实际运行模型推理与工具调用的程序；ACP（Agent Client Protocol）是 Auriga 与这些程序交互的标准协议，重点支持 Codex 与 Pi。系统采用 **Tauri v2 原生桌面宿主 + 单一响应式共享通信入口 + SolidJS（TypeScript）同核异构双端 + 热插拔同源 Web** 架构：

- **系统总体架构与通信模型**：[Auriga 总体系统架构](docs/architecture/overview.md)
- **前端同核异构与跨端样式防线**：[前端与跨端样式架构](docs/architecture/frontend-and-styling.md)
- **存量能力同步与里程碑排期**：[能力地图与同步路线图](docs/architecture/capability-map.md)

## 当前状态

`main` 分支已完成 **Auriga 新一代模块化工作区骨架与架构规范基线（Stage 0）** 初始化：

- **Rust 工作区（6 Crates）**：已建立 [crates/auriga-contract](crates/auriga-contract/Cargo.toml)、[crates/auriga-harness-driver](crates/auriga-harness-driver/Cargo.toml)、[crates/auriga-transcript](crates/auriga-transcript/Cargo.toml)、[crates/auriga-control-plane](crates/auriga-control-plane/Cargo.toml)、[crates/auriga-remote-gateway](crates/auriga-remote-gateway/Cargo.toml) 与 [crates/auriga-host](crates/auriga-host/Cargo.toml)（含 `auri` CLI 二进制入口），由 Cargo 依赖图保持单向模块依赖。`auriga-remote-gateway` 在 Cargo 依赖层级仅依赖 `auriga-contract`，在编译器层面物理隔离 `auriga-control-plane` 与本机 Owner 权限面（由 `owner_isolation` 门禁测试守护）；`auriga-control-plane` 已落定单一共享通信入口连接授权边界（`ConnectionGrant`）、会话接入统一事件定序器（`SessionEventSequencer`）与 `CapabilityToken` 不可伪造/不可复制 `compile_fail` 文档测试，具体传输与持久化存储流程随 Milestone 1–2 迁入。
- **前端工作区（5 Packages/Apps）**：已建立 [clients/packages/contract-client](clients/packages/contract-client/package.json)、[clients/packages/ui-theme](clients/packages/ui-theme/package.json)（五道跨端 WebView 样式防线与三层语义 Token）、[clients/packages/timeline-kit](clients/packages/timeline-kit/package.json) 以及桌面端 [clients/apps/desktop-workbench](clients/apps/desktop-workbench/package.json) 与轻量同源伴侣端 [clients/apps/remote-companion](clients/apps/remote-companion/package.json) 边界骨架。
- **存量能力同步计划**：上一代单包节点与同源 Web 的完整已验收实现封存于 `v2` 分支；后续将按 [能力地图与同步路线图](docs/architecture/capability-map.md) 的四个里程碑，通过标准 OpenSpec 流程逐步提纯迁入新架构各模块并归档至 `openspec/specs/`。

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
- `npm run check:web`：`clients/` 全工作区 TypeScript Project References 编译检查、单元测试、安全边界源码扫描（原始 HTML 注入、远程端零 Tauri 依赖、工作区依赖方向）与 Rust/TS 契约一致性检查
- `npm run check:rust`：Rust 全工作区 `rustfmt`、`clippy -D warnings`、单元测试与文档测试（含能力令牌与连接授权 `compile_fail` 边界及远程网关依赖隔离检查）
- `npm run build:rust`：编译 `auriga-host` 与 `auri` CLI 二进制

查看当前 `auri` CLI 骨架入口帮助与版本：

```powershell
cargo run -p auriga-host --bin auri -- --help
cargo run -p auriga-host --bin auri -- --version
```

依赖准入原则与底层平台安全边界见 [依赖与安全边界说明](docs/implementation/dependencies.md)。

## 仓库导航

| 位置 | 用途 |
|---|---|
| [Cargo.toml](Cargo.toml) / `crates/` | Rust 工作区：契约真源、ACP 沙箱驱动、独立展示快照库、核心控制面、热插拔远程网关及 `auriga-host`（含 `auri` CLI） |
| [clients/](clients/package.json) | 前端同核异构工作区：跨端通信内核、样式 Token 底座、共享原子卡片库及桌面/同源双应用 |
| [docs/architecture/](docs/architecture/overview.md) | [总体系统架构](docs/architecture/overview.md)、[前端与跨端样式架构](docs/architecture/frontend-and-styling.md) 与 [能力地图](docs/architecture/capability-map.md) |
| [docs/implementation/](docs/implementation/dependencies.md) | 跨端依赖合规、许可证与平台底层安全边界说明 |
| [docs/hard-rules.md](docs/hard-rules.md) | 从踩坑观察池晋升的强制研发与审查硬规则 |
| [docs/pitfalls.md](docs/pitfalls.md) | 研发与验收复盘踩坑观察池（含 `v2` 阶段实战沉淀） |
| [openspec/config.yaml](openspec/config.yaml) | OpenSpec 变更流程、门禁与产物规则（含 `schemas/`、`role/` 与 [领域术语表](openspec/GLOSSARY.md)） |
| [testing/suites/verify-suite.mjs](testing/suites/verify-suite.mjs) | 规范、文档链接、Rust 编译期路径与验收套件结构校验器 |
| [AGENTS.md](AGENTS.md) | 编码 Agent 的工作约束与文档路由 |
| [.github/workflows/ci.yml](.github/workflows/ci.yml) | 持续集成、供应链依赖审计与密钥扫描配置 |

## 许可证

[Apache-2.0](LICENSE)。
