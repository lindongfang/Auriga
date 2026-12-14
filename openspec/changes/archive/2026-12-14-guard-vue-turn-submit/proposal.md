# 消除 Vue 会话输入误派发

## Why

切换前验收发现 V-CUT-01 附加修饰键误停和 V-CUT-02 摘要与显示代际不一致期间仍可派发。

## Success Criteria

- SC1 仅无附加修饰键的 Ctrl+C 在运行中空稿无选区时可停止，重复键不派发。
- SC2 摘要与显示代际不一致时不得发送、排队或停止。异步读取文件列表跨代或切走后不提交，保留草稿，恢复后需重新确认。

## What Changes

修正键盘匹配和操作层有效性检查，补充回归。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

无。遵循 desktop-workbench 已有普通输入、跟随和过期隔离要求。采用 skip_specs: true。

## Impact

仅涉及 Vue 输入、窗口装配和测试。无协议和宿主调整。

## Exploration

用户授权完成 Vue 切换验收。修正两项误派发，不调整产品交互规则。
