# Vue 会话配置

## Why

候选入口无法指定真实驱动列出的模型，遇到默认模型不可用时用户无法主动选择。

## Success Criteria

- SC1 新建仅提交非默认显式值。
- SC2 运行配置按单字段提交并隔离过期响应。
- SC3 推理强度仅作用于当前会话的普通发送。

## What Changes

补齐 Vue 新建和输入区的能力选择及警示，不自动切换模型。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `desktop-workbench` 增加 Vue 候选配置场景。

## Impact

Vue 桌面候选、回归和迁移对照。沿用现有合同，不改变宿主和旧入口。

## Exploration

用户同意推进模型和运行配置。按既有规格以宿主声明和显式选择为准。模型可见性不能保证服务可用，真实账号问题单列。
