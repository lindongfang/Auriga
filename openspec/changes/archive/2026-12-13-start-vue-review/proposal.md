# Vue 原生代码审查

## Why

工作台可阅读文件差异，仍缺少由驱动执行的结构化内联代码审查。

## Success Criteria

- SC1 审查入口遵守当前会话能力、权限与互斥状态。
- SC2 四类目标严格校验并按原协议提交。
- SC3 确认后跟随原会话，异常不误重发或清空草稿。

## What Changes

通过协作区文件页和命令中心唤起目标选择表单，复用驱动能力与当前会话流。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `desktop-workbench` 补充 Vue 原生审查接线。

## Impact

沿用 session_review 与现有权限，不修改宿主或旧生产。

## Exploration

长期规格原生内联代码审查与驱动管控。
