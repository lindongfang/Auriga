# Vue 节点会话侧栏

## Why

候选工作台目前仅按完整路径分组，缺少目录折叠、置顶和状态筛选。

## Success Criteria

- SC1 目录消歧、折叠和置顶。
- SC2 按状态筛选和优先级导航，当前会话保持稳定。
- SC3 树、状态与归档切换，窗口临时选择与权限隔离。

## What Changes

在现有按节点进入的会话工作台补齐侧栏导航与过滤，保留现有会话、目录和命令入口。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `desktop-workbench` 补充 Vue 侧栏候选交互。

## Impact

仅候选窗口，无新增宿主接口、驱动探测和浏览器偏好存储。

## Exploration

用户决定暂缓偏好接口，按窗口内临时状态实施。多节点摘要入口维持现状。
