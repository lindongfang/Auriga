# Vue 工具调用卡

## Why

候选仅折叠工具文本，缺少名称、输出摘要与旁路分段查看。

## Success Criteria

- SC1 主子时间线共用受控工具摘要，按需展开原文。
- SC2 显式分段读取，保护节点与会话归属。

## What Changes

接入受控工具卡和已有桌面旁路。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `desktop-workbench` 工具输出查看。

## Impact

仅前端，不扩展宿主授权或接口。

## Exploration

遵循旧 ToolCallCard 的单段和页内上限、主子时间线与桌面旁路规则。
