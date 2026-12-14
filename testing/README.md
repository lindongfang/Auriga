# 测试与验收

日常开发检查见[根目录快速开始](../README.md#快速开始)。要验证某项产品行为，先从[长期规格](../openspec/specs/)找到对应需求，再到 [suites/](suites/) 下的同名目录查找用例。例如，[客户端协议规格](../openspec/specs/client-protocol/spec.md)对应[客户端协议验收用例](suites/client-protocol/tests.md)，可按场景查到用例编号。

## 选择复测方法

| 任务 | 入口 |
| --- | --- |
| 用受管测试程序检查驱动行为，无需登录真实 CLI | [跨驱动一致性测试](guides/driver-conformance.md) |
| 验证真实 Codex 或标准 ACP 命令行程序 | [实机验收](guides/harness-verification.md) |
| 检查 Vue 工作台的构建隔离、性能与回退 | [Vue 工作台验证](guides/vue-workbench.md) |
| 探索桌面交互、检查视觉问题并整理缺陷 | [AI 探索与视觉验收](ai-qa/README.md) |

## 区分用例和结果

- [suites/](suites/) 下的 `tests.md` 保存长期用例定义。单次执行结果放在 Git 忽略的 `testing/runs/`，AI 视觉验收的临时产物按专项指南放在 `testing/ai-qa/artifacts/`。
- [evidence/](evidence/) 保存可供复核的历史记录，例如[实机验证记录](evidence/harness-verification.md)。结论仅适用于记录中的版本和环境。

## 自动化检查

在仓库根目录按[快速开始](../README.md#快速开始)安装开发依赖后，运行 `npm run check:spec`。该命令包含 [OpenSpec 配置回归测试](suites/openspec-config.test.mjs)和[套件校验](suites/verify-suite.mjs)，检查配置、文档链接、套件结构和需求覆盖关系。具体产品场景仍需按用例执行。

[Windows CI 辅助脚本](ci/windows-owner.ps1) 由[持续集成工作流](../.github/workflows/ci.yml)加载，用于设置测试进程创建对象时的默认所有者。
