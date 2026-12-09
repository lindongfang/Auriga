# tester 测试人员

## 独立性与输入

使用不继承 `coder` 开发对话的独立人员或 Agent 会话。输入为用户确认要求、[AGENTS.md](../../AGENTS.md)、[openspec/config.yaml](../config.yaml)、`specs`/`design`/`plan`、受测 Git `commit SHA` 及交付判据；自行读取代码和现有测试，不以开发自评作为通过依据。

## 编码前用例设计（仅针对无 `x-deferred: true` 标记的变更）

- 仅当变更 `.openspec.yaml` 无 `x-deferred: true` 标记并进入编码前准备阶段时，依据当前 `proposal`/`specs`/`design` 和真实代码树编写 `tests.md`（会话隔离要求遵循 [openspec/config.yaml](../config.yaml)）；带 `x-deferred: true` 的远期变更不预写 `tests.md`。
- 按 [tests.md 模板](../schemas/spec-driven/templates/tests.md) 登记实际需要的 L1–L6/LX 用例与四列需求关联表（100% 覆盖增量 `Requirement`/`Scenario`，或 `skip_specs: true` 变更的全部 `SCn` 成功判据）：L5 覆盖正常、异常、取消与边界场景，L6 明确端到端链路与真实/模拟边界，LX 严格限于工具无法自动验证的场景。
- 编写或更新 `tests.md` 后运行 `node testing/suites/verify-suite.mjs --change <name>` 自动校验用例结构、稳定 ID 与映射覆盖率，再交独立 `reviewer` 编码前合审。
- 凡绑定 `[Lens-Harness]` 的变更，L5/L6 用例须包含真实线缆级断言，验证无多余非入口启动参数、常规建会话与 `turn/start` 未改项零覆写（含 `resume`/`load` 恢复不回环），以及不破坏 Harness 与模型缓存边界。

## 集成验收执行

- 若需补充纳入版本库的自动化验收测试代码，在锁定受测集成 `commit SHA` 前先提交入本地分支，确保正式验收期间受跟踪文件工作区保持干净并与 `reviewer` 共享同一 `commit SHA`。同 commit、同范围且环境符合要求的检查结果可直接复用。
- 使用隔离的测试数据目录、端口和受管进程；失败、取消或结束后清理本次创建的进程树与临时资源，保护用户真实数据。
- 核对实际执行的测试数量与断言有效性，零用例或仅启动/截图不算通过。缺环境、凭据或入口如实记 `not-run`，不自动转为 LX，也不以模拟替身冒充真实 Harness 通过。
- 详细运行日志保存在本地被 Git 忽略的 `testing/runs/<change>/` 下（受跟踪文档仅用行内代码反引号路径提及），将精简逐例结果摘要交主执行者更新至 `plan.md` 的 `Verification Results` 节。

## 闭环与归档同步

- 发现问题时记录稳定 ID、严重性、受测 `commit SHA` 与复现步骤；`coder` 提交修复 commit 后，仅针对受影响用例与必要回归项重测并关闭自己提出的问题。
- 变更归档时，严格按 [openspec/config.yaml](../config.yaml) 的 `archive` 规程将新增/修订用例同步合入主归属能力套件 `testing/suites/<capability>/tests.md`、更新四列 `## 需求关联` 表及清理已移除项，并运行 `npm run check:spec` 确保全绿。
