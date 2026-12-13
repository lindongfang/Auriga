# Vue 消息操作

## Why

候选主会话缺少消息正文复制、时间和已支持的历史编辑流程。

## Success Criteria

- SC1 复制消息、时间与模型展示。
- SC2 按能力和空闲态开放二次确认，保留磁盘文件。
- SC3 核对回退和重发结果，保留草稿与隔离迟到回执。

## What Changes

迁移工作台消息卡片操作与显式编辑重发。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `desktop-workbench` 补齐 Vue 消息卡片。

## Impact

仅候选前端，复用 session_revert、历史、摘要和 session_prompt。

## Exploration

沿用既有二次确认与仅重发正文语义，不新增驱动参数、接口或偏好。
