# Vue 关窗守护与本机宿主生命周期

## Why

候选缺少原生关窗警示、显式停机和失联恢复入口。

## Success Criteria

- SC1 由桌面壳拦截活跃关窗，窗口只保留一个确认。
- SC2 失联后显式重连并恢复正确的状态与会话订阅。
- SC3 仅当前本机所有者或管理员二次确认停机。

## What Changes

接入已有主窗口事件、本机握手、运维和状态订阅。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `desktop-workbench` 补充候选关窗与本机生命周期。

## Impact

候选窗口、节点适配器及测试。无新宿主接口、权限或偏好读写。

## Exploration

按已有壳层行为和设置分组保留本机管理流程。
