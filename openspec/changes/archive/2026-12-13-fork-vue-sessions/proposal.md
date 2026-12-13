# Vue 会话派生和受管工作树

## Why

当前候选缺少派生入口和独立工作树选择，归档、删除只能保留目录。

## Success Criteria

- SC1 按实际驱动能力选择原生派生或独立空白会话。
- SC2 新建与派生校验分支、隔离目标并保持零隐式覆写。
- SC3 归档及删除仅在用户主动选择时请求清理受管工作树。

## What Changes

复用会话编辑器、命令中心及原有宿主协议，接入工作树和会话派生。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `desktop-workbench` 明确候选派生和工作树交互。

## Impact

候选工作台，不改变旧生产、宿主、工作树处置权或长期偏好。

## Exploration

依据桌面工作台生命周期和会话执行长期规格，遵守驱动能力和配置来源。
