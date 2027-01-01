# Auriga

Auriga 是一个统一管理多个 AI Harness 后台节点的任务控制与编排平台。用户可通过桌面端、Web 网页端或手机浏览器/PWA 同时连接多个自包含后台节点，与节点上的 AI Harness 对话、处理远程多步骤审批、组织多 Harness 并行协作，以及定义、启动和监督结构化任务流程。

当前仓库已完成三阶段产品需求收敛、技术栈与 4-crate 模块架构定版、两轮 `interrogate` 对抗性审查闭环以及 Rust/npm Monorepo 工程底座与自动化门禁建设，准备进入阶段 1（V0.1）垂直切片实现。

## 仓库目录结构

- `crates/auriga-protocol`：前后端唯一共享协议契约（`#![forbid(unsafe_code)]`）
- `crates/auriga-platform`：Windows OS 原语与路径守卫隔离层（唯一允许 OS FFI / `unsafe`）
- `crates/auriga-harness`：开放 `DriverId` 注册表与 Harness 运行时适配层（`#![forbid(unsafe_code)]`）
- `crates/auriga-node`：自包含后台节点（含 `gateway/`、`session/`、`store/`、`workspace/`，`#![forbid(unsafe_code)]`）
- `packages/auriga-client`：多节点纯 TS 客户端 SDK 骨架
- `packages/auriga-ui`：跨端共享工作台 UI 骨架（零 Tauri 依赖）
- `apps/web`：纯净 Web/PWA 产物入口（带 SW `/api/` 放行护栏，零 Tauri 依赖）
- `apps/desktop`：Tauri 2 桌面壳前端与 `src-tauri/` Rust 骨架（无 SW）
- `docs/`：需求、ADR、权威架构与验证记录

## 文档导航

- 需求总纲与三阶段规划：[docs/requirements/README.md](docs/requirements/README.md)
- 架构决策记录（ADR）：[docs/decisions/README.md](docs/decisions/README.md)
- 权威架构设计：[docs/architecture/README.md](docs/architecture/README.md)
- 验证与实测探针记录：[docs/verification/README.md](docs/verification/README.md)

## 固定运行时

- Node.js `22.20.x` + npm `10.9.x` + `package-lock.json`（lockfile v3）
- Rust `1.101.x`（`x86_64-pc-windows-msvc`，edition 2024）+ `Cargo.lock`
- 首版后台节点与 CI 运行环境：Windows

## 环境初始化

```bash
npx skills install
npm ci
```

## 标准门禁检查

```bash
npm run format
npm run lint
npm run typecheck
npm run arch:check
npm run secret-scan
npm run deps:check
npm test
npm run build
```

执行全量本地门禁（与 CI 完全同源）：

```bash
npm run verify
```

## 开发工作流

每个需求或 Issue 使用独立分支或 Git worktree 开发，保持单 PR 单目标，并将需求、设计决策与验证证据记录在 `docs/` 下。

pstack 技能通过 `npx skills install` 还原至本地 `.agents/skills`（该目录由 Git 忽略，版本由 `skills-lock.json` 固定）。具体工程规则、高风险目录与架构红线见 [AGENTS.md](AGENTS.md)。
