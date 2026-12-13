# Vue 普通会话输入与发送

## Why

Vue 候选已能跟随会话，尚不能发起或停止回合。

## Success Criteria

用户原话「继续推进，完成吧」，承接 3.5 消息输入与发送闭环。

- SC1 草稿切换隔离、零预热、单按钮发送排队停止及队满保护。
- SC2 文件引用、附件上传及租约归属，明确拒绝与未知结果区分。
- SC3 双内核宽窄窗输入焦点和真实候选接线回归。

## What Changes

接入普通会话输入区，取代 Vue 范围内旧转向入口。保留旧生产。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `desktop-workbench`：Vue 候选普通会话的输入和发送。

## Impact

桌面客户端及验证资产，不改宿主、协议、权限、存储或依赖。

## Exploration

遵循已确认的输入方向。外部接管、配置选择、审批裁决、生产切换不在本次范围。
