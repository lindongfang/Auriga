# Auriga

Auriga 是一个统一管理多个 AI Harness 后台节点的任务控制与编排平台。用户可通过桌面端、Web 网页端或手机浏览器/PWA 同时连接多个自包含后台节点，与节点上的 AI Harness 对话、处理远程多步骤审批、组织多 Harness 并行协作，以及定义、启动和监督结构化任务流程。

当前仓库已完成基础工程底座初始化、三阶段产品需求收敛、技术栈与 4-crate 模块架构裁剪及 `interrogate` 对抗性审查闭环（详见 `docs/`），尚未进入业务代码实现阶段。

## 文档导航

- 需求总纲与三阶段规划：[docs/requirements/README.md](docs/requirements/README.md)
- 架构决策记录（ADR）：[docs/decisions/README.md](docs/decisions/README.md)
- 权威架构设计：[docs/architecture/README.md](docs/architecture/README.md)
- 验证与实测探针记录：[docs/verification/README.md](docs/verification/README.md)

## 固定运行时（当前底座）

- Node.js 22.20.x
- npm 10.9.x
- `package-lock.json` lockfile v3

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
npm run secret-scan
npm run deps:check
npm test
npm run build
```

执行全量本地门禁：

```bash
npm run verify
```

## 开发工作流

每个需求或 Issue 使用独立分支或 Git worktree 开发，保持单 PR 单目标，并将需求、设计决策与验证证据记录在 `docs/` 下。

pstack 技能通过 `npx skills install` 还原至本地 `.agents/skills`（该目录由 Git 忽略，版本由 `skills-lock.json` 固定）。具体工程规则与高风险目录约束见 [AGENTS.md](AGENTS.md)。
