# 测试与验收

日常开发检查见[根目录快速开始](../README.md#快速开始)。要验证某项产品行为，先从[长期规格](../openspec/specs/)找到对应需求，再到 [suites/](suites/) 下的同名目录查找用例。例如，[客户端协议规格](../openspec/specs/client-protocol/spec.md)对应[客户端协议验收用例](suites/client-protocol/tests.md)，可按场景查到用例编号。

## 选择复测方法

| 任务 | 入口 |
| --- | --- |
| 多次验收共用外部输入或遇到网络故障 | [复用条件与验收记录](../docs/architecture/operations.md#4-验收中的外部数据复用)、[供应链数据要求](../docs/architecture/dependencies.md#供应链检查的数据要求) |
| 用受管测试程序检查驱动行为，无需登录真实 CLI | [跨驱动一致性测试](guides/driver-conformance.md) |
| 验证真实 Codex 或标准 ACP 命令行程序 | [实机验收](guides/harness-verification.md) |
| 检查 Vue 工作台的构建隔离、性能、首次使用与同版重开 | [Vue 工作台验证](guides/vue-workbench.md)、[整合与发布证据](guides/vue-workbench.md#整合与发布证据)、[发布验收](../docs/plans/product-release-acceptance/overview.md) |
| 探索桌面交互、检查视觉问题并整理缺陷 | [AI 探索与视觉验收](ai-qa/README.md) |

## 区分用例和结果

- [suites/](suites/) 下的 `tests.md` 保存长期用例定义。单次执行结果放在 Git 忽略的 `testing/runs/`，AI 视觉验收的临时产物按专项指南放在 `testing/ai-qa/artifacts/`。
- [evidence/](evidence/) 保存可供复核的历史记录，例如[实机验证记录](evidence/harness-verification.md)。结论仅适用于记录中的版本和环境。

## 自动化检查

对单个文件或打包快照，可用 [verify-input](ci/verify-input.mjs) 核对独立取得的 SHA-256。固定版本显式传 `fixed`，动态数据传原始核实时间（UTC，含毫秒）和计划规定的有效小时数。下面的时间仅作格式示例。

```text
node testing/ci/verify-input.mjs <文件> <可信摘要> fixed
node testing/ci/verify-input.mjs <文件> <可信摘要> 2026-01-01T00:00:00.000Z 24
```

工具只核对文件内容和给定时效。来源、核实时间和版本须有可信记录，不能用当前时间代填。解包后还须确认受测工具实际读取对应副本。Git 数据库或多源索引按各自格式验证完整性和覆盖，单个压缩包校验成功不能代替验收。

在仓库根目录按[快速开始](../README.md#快速开始)安装开发依赖后，运行 `npm run check:spec`。该命令包含 [OpenSpec 配置回归测试](suites/openspec-config.test.mjs)和[套件校验](suites/verify-suite.mjs)，检查配置、文档链接、套件结构和需求覆盖关系。具体产品场景仍需按用例执行。

[Windows CI 辅助脚本](ci/windows-owner.ps1) 由[持续集成工作流](../.github/workflows/ci.yml)加载，用于设置测试进程创建对象时的默认所有者。
