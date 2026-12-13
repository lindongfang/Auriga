# Vue 窗口外观与主时间线密度

## Why

外观页未接入，主会话缺少四档过程密度。旧阅读宽度选择需要在当前窗口生效。

## Success Criteria

- SC1 三主题与窗口内同步。
- SC2 三种阅读宽度与窄窗恢复。
- SC3 主子时间线共享四档规则，保留审批和阅读锚点。

## What Changes

接入设置外观页，保持本机窗口级的临时状态，更新主时间线和输入区。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `desktop-workbench` 规定 Vue 窗口外观和密度。

## Impact

候选 UI，不加宿主接口，不读写长期偏好。旧生产不变。

## Exploration

用户暂缓偏好接口，保留旧数据，不声称跨重启恢复。
