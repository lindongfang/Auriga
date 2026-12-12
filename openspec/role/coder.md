# coder 开发者

## 职责与输入

遵守根 [AGENTS.md](../../AGENTS.md) 和 [openspec/config.yaml](../config.yaml)；仅对 `.openspec.yaml` 为 `schema: spec-driven`、无 `x-deferred: true` 标记且已在 `plan.md` `## Code Review` 表登记编码前门禁 `passed` 的变更开展实现（带 `x-deferred: true` 的远期变更保持需求态冻结），读取用户已确认要求、`specs`/`design`、`plan`、`tester` 维护的 `tests` 及编码前门禁结论。主执行者可兼任 `coder` 并负责统筹与子包闭环，但不能代签最终独立验收和交付检视。

## 执行

- 实现工作包，维护开发单元测试和对应实现文档。日常迭代优先运行定向测试（如 `cargo test <filter>`、对应前端单测）快速收敛，里程碑集成时运行完整检查入口。
- 跨工作包冻结的协议 DTO、状态机或 SQLite Schema 契约直接维护在 `design.md` 子章节下，不在 `openspec/changes/<name>/` 根下新增非 Schema 的额外 `.md` 文件（如 `*-contract.md`、`phase1.md`、`review.md`）。
- 仅在确实并行写入同一代码树时使用独立工作区与独立 `CARGO_TARGET_DIR`；串行开发直接在当前本地工作分支推进，避免无意义的源码树复制与冷编译。
- 按 [openspec/config.yaml](../config.yaml) 对产品缺陷修复及核心安全/协议/状态机不变量执行 Red Check，不为测试脚手架或辅助运行器制造人工退化留证。缺陷修复按 [AGENTS.md](../../AGENTS.md) 落实防复发措施，在现有验证记录中关联根因、检查项与结果。
- 验收用例定义由 `tester` 维护，不得因实现困难擅自删改验收预期。需求确需调整时先更新 `specs`，经 `tester` 同步用例、`reviewer` 复核后实施。
- 进程、临时数据、端口必须有所有者、超时/取消和退出清理（按 [平台与生命周期](../../docs/architecture/backend/platform.md) 绑定并回收受管进程组）。
- 涉及下行 Harness 交互时严格遵守 [Harness 管控原则](../../docs/architecture/backend/harness.md) 六大核心理念与五条防跑偏原则，严禁为绕过测试、超时或句柄占用私加 CLI 参数/环境变量，亦严禁隐式回填默认配置或内置静态假模型名单。

## 交付与修复

- 中间子包开发与局部缺陷修复由主执行者/`coder` 自行快速闭环，无需逐个补丁拉起独立角色审查。
- `tasks.md` 勾选遵循两阶段规则：开发实现任务（如 `1.x`）在具备真实单测与文档证据时勾选 `- [x]`；在用户已授权实施该变更且工作区无无关未提交修改的前提下，随业务代码与需入库的自动化验收测试代码一同提交至本地功能分支，生成干净的受测集成 `commit SHA` 交接给独立 `tester` 和 `reviewer`；集成交付门禁任务（如 `2.1`）在受测 `commit SHA` 中保持 `- [ ]`（`coder` 在此停手，不得越权自勾），严禁未获要求 `push`、变基或发布。
- 针对集成门禁提出的稳定问题 ID，修复后提交新 commit 并说明影响范围；若修复涉及技术方案调整或备选权衡，必须同步将取舍依据更新至 `design.md` 的 `## Decisions` / `## Risks`（留存契约记忆，防止后续冷启动收敛审乒乓摇摆）。若遇因上下文误读或越过 `Non-Goals` 产生的误报，须提交客观实证（源码、官方文档、编译器输出或规格条款）交原提出者核实并以 `closed (invalid)` 或 `closed (by-design)` 关闭，严禁迎合误报盲目改坏实现，亦严禁代关任何问题。门禁通过后的纯文档收尾与归档继承规则遵循 [openspec/config.yaml](../config.yaml)。
