# Vue 网关与信任设备

## Why

本机管理员需要在新设置中核对网关和设备身份并按权限裁决远程接入。

## Success Criteria

- SC1 管理网关开关与短期配对码。
- SC2 核对待审请求，确认角色和审批。
- SC3 实时设备摘要与分级撤销。

## What Changes

Vue 接入既有本机网关与信任管理接口。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `desktop-workbench` 增加候选本机远程管理场景。

## Impact

不修改宿主、信任来源、旧生产或授权协议。测试仅使用合成连接。

## Exploration

用户已确认按设置四组十二页迁移，保持字段与权限。
