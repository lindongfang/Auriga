# 收录工作台画布和评审工具

## Why

本地评审的工作台画布依赖特定的原型基准和生成脚本。只交付工具无法复现已评审的版本。

## Success Criteria

用户要求「`html-canvas` 相关的 开pr合入、规划文档也开pr合入，其他你看看有必要合入吗」。本次仅负责其中的画布原型和配套工具。

- SC1 从干净目录按指南生成六组共 27 个页面，与用户现有评审帧逐文件一致。
- SC2 本地评审入口可读出全部页面，保留来源与许可证，排除个人评审状态、运行文件和大体积派生副本。

## What Changes

同步原型基准、生成器、补丁和对照页模块、仓库内的 HTML Canvas 技能以及复现说明。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

无。

## Impact

仅涉及 .agents/skills/html-canvas、docs/prototypes 和文档导航，沿用 Node 22，不引入产品运行依赖。 不改变产品实现、接口、数据或发布要求。

## Exploration

收到用户明确的分开交付要求。复核文档索引、术语与架构决策，沿用现行规格。未批准任何新的产品行为。
