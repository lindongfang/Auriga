# 本机前端恢复桌面偏好

## Why

用户明确指定前端管理界面偏好。旧版在 WebView 的 localStorage 留有三类记录，Vue 当前重开即丢失。

## Success Criteria

- SC1 恢复旧阅读宽度和普通侧栏视图，归档、缩窗与临时设置不覆盖长期值。
- SC2 每节点最多六条近期目录，仅成功创建更新，不串节点、不自动发起宿主操作。
- SC3 保留旧键，合法新版优先，异常降级与未保存提示，不写协议或凭据。

## What Changes

用当前桌面 WebView 前端本地存储替代原拟新增的 Rust 偏好接口。承接存量有效选择，提供最近目录入口。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- desktop-workbench 窗口外观、侧栏隔离与本机偏好恢复。

## Impact

Vue 候选入口、测试、前端状态归属及迁移记录，取代 ADR-0035。无宿主、协议、依赖与权限变动。

## Exploration

沿用旧版 720、780、920 三档，hierarchy 和 priority 两种普通视图。主题、过程密度、工作树预勾选和临时筛选保持窗口内有效。
