# Vue 审批与提问

## Why

Vue 候选已能提交消息，待介入卡片仍只读，用户无法继续需要裁决的回合。

## Success Criteria

用户原话「继续推进吧」，承接 3.6 普通会话审批和提问。

- SC1 原样呈现审批选项，按标识选择或明确取消。
- SC2 结构化多题回答、跳过、终态回看及本机网页授权。
- SC3 防重复与过期操作，权限隔离、脱敏及双内核验证。

## What Changes

扩展 Vue 主时间线待决交互，保留只读诊断和旧生产入口。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `desktop-workbench`：Vue 宿主候选允许用户显式裁决。

## Impact

桌面包、验收资产和迁移说明。无协议、权限、驱动、依赖、存储变化。

## Exploration

沿用既有结构化协议，授权由宿主判定，前端不代选或自动打开链接。完整子代理浏览和过程密度另列。
