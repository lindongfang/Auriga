# Vue 工作台设置补齐

## Why

候选通用与通知页仍显示迁移提示，缺少旧会话策略、原型面板快捷键和版本信息。

## Success Criteria

- SC1 新建工作树偏好按节点在本窗口生效。
- SC2 仅列出可用快捷键，提供会话侧栏与协作区切换。
- SC3 通知、电源、用量如实显示能力，关于页支持复制安全版本摘要。

## What Changes

补齐四组十二页现有设置内容，同步核对旧端差距。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `desktop-workbench` 工作台设置与面板快捷键。

## Impact

仅前端。无需新接口，不持久化，不改变授权。

## Exploration

用户允许按窗口和节点显式选择工作树预勾选，初始关闭。系统通知及防休眠缺桌面桥，不能虚报支持。
