# Vue 最近目录按连接隔离

## Why

并入主线 ADR-0040 后，Vue 候选按节点落盘远程目录不符合数据归属。用户确认远端仅在当前连接有效，旧记录不读不删。

## Success Criteria

- SC1 本机继续恢复和保存本机路径，宽度和普通侧栏偏好不变。
- SC2 远程最近目录只存在于获准连接的内存中，失效后不可恢复，旧记录不读取、不主动删除。

## What Changes

限制 Vue 目录恢复与成功创建回执的作用域。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- desktop-workbench 修订 Vue 前端本机偏好恢复。

## Impact

仅 Vue 入口、对应测试和迁移依据。无宿主、协议、驱动或依赖更改。

## Exploration

采用用户确认的主线约束。旧 SolidJS 入口按正式切换计划清退，不以其行为作为 Vue 依据。
