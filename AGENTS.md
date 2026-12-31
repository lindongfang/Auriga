# AGENTS.md

## 项目边界

- 只在仓库根目录 `D:\Project\Auriga` 内工作。
- 禁止直接修改或推送 `main`。
- 每个任务使用独立分支或 Git worktree。
- 一个 PR 只处理一个需求或 Issue。
- 当前仓库没有业务需求，初始化阶段只维护工程底座和验证能力。

## 固定运行时

- Node.js 22.20.x
- npm 10.9.x
- `package-lock.json` 使用 lockfile v3
- 以 `package.json` 的 `engines` 字段为准

## 标准命令

| 检查项 | 命令 |
|---|---|
| 格式化检查 | `npm run format` |
| Lint | `npm run lint` |
| 类型检查 | `npm run typecheck` |
| 密钥扫描 | `npm run secret-scan` |
| 依赖和 lockfile 检查 | `npm run deps:check` |
| 单元测试 | `npm test` |
| 集成测试或端到端测试 | 当前没有业务服务，暂不适用 |
| 构建 | `npm run build` |
| 全量门禁 | `npm run verify` |

本地命令和 CI 共享 `package.json` 中的脚本定义。没有执行的检查必须在 `docs/verification/` 记录为未执行及其风险。

## 必须遵循的工作流

1. 先判断任务等级 L1、L2 或 L3。
2. L1 可以使用 Issue 或 PR 描述替代独立需求文件，并跳过 ADR 和 G2。
3. L2、L3 必须读取 `docs/requirements/` 下的需求文件和 `docs/decisions/` 下的设计记录。
4. 确认任务只有一个目标结果，并且已有适用的验收表。
5. 在独立分支或 worktree 中工作。
6. 把命令、输出、跳过的检查和原因记录到 `docs/verification/`。
7. L2、L3 合并前执行独立的只读审查。L1 至少完成 PR 检查清单。

## 高风险目录

- `.github/workflows/` CI、发布和部署配置
- `src/auth/` 认证和授权代码
- `src/secrets/` 凭据和沙箱边界代码
- `src/commands/` 命令执行和外部进程启动代码
- `src/payment/` 支付和计费代码
- `migrations/` 数据库删除或迁移代码

高风险目录的改动必须在编码前获得人工批准，并在合并前复核最终 Diff。初始化创建的 CI 文件属于用户已授权的项目底座范围，后续 CI 修改仍按该规则执行。

## 禁止事项

- 禁止删除、弱化、跳过或忽略测试来让检查变绿。
- 禁止把 stub、placeholder 或局部验证通过汇报为完成。
- 未经人工批准禁止扩大 CI、权限边界或部署配置的改动范围。
- 未经明确批准和回滚方案，禁止执行破坏性数据操作。
- 禁止强制推送或直接合并到 `main`。

## pstack 技能触发

- 需求含糊时使用 `in-your-own-words`，再使用 `sharpen`。
- 需要理解已有子系统时使用 `how`。
- 需要追溯历史设计时使用 `why`。
- 跨模块改动时使用 `architect`。
- 长任务或无人值守任务使用 `show-me-your-work`。
- Agent 重复犯错时使用 `correct`。
- 无法重复验证应用行为时使用 `create-verification-skill`。
- 连续失败 2 到 3 轮或上下文过长时使用 `recall`，然后重新使用 `how` 或 `architect`。
- 完成实现后使用 `interrogate` 和按需使用 `blast-radius`。
- 任务结束时使用 `reflect`。

## 当前初始化状态

- pstack 技能由 `skills-lock.json` 固定，当前环境已安装到 `.agents/skills/`。如果目录不存在，先运行 `npx skills install`。
- `docs/verification/pstack-probe.md` 记录阶段 0 探针结果。
- 第一个业务需求开始前，先补充需求文件和设计记录，再按 pstack 流程推进。

