# Vue 节点连接管理

## Why

设置尚不能管理保存在当前桌面的远程节点。

## Success Criteria

- SC1 校验配对码、核对地址和公钥指纹。
- SC2 按桌面宿主配对结果跟进待审、批准及失败。
- SC3 管理连接、移除确认及恢复探活。

## What Changes

接入桌面原有远程节点池接口，按当前窗口管理配对和节点连接。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `desktop-workbench` 增加候选连接管理场景。

## Impact

不变更协议、设备私钥、信任和真实配置。仅在模拟桥验收。

## Exploration

保留现有角色与数据权威。节点连接属于当前桌面，区别于网关和设备管理。
