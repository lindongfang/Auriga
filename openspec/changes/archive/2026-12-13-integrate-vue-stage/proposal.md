# Vue 节点工作台和协作区

## Why

预览五区仍使用合成数据。真实候选管理会话时缺少协作入口，任务和文件差异无法按结构查看。

## Success Criteria

- SC1 真实会话接入五区，主题、搜索、拖拽和窄窗返回可用。
- SC2 当前会话的任务、差异和子代理可查看并隔离。
- SC3 显式查看条目 JSON，安全展示并还焦。

## What Changes

只读协作面板、检查上下文菜单，复用现有布局与投影。保留管理入口和已有回退。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `desktop-workbench` 增加候选布局和检查场景。

## Impact

桌面 Vue 候选、回归和迁移对照，无宿主协议改动。

## Exploration

用户确认协作区承载审阅、任务和原始载荷，Esc 逐层返回。当前合同的历史与增量只提供投影及可选原始字段，明确标识范围。
