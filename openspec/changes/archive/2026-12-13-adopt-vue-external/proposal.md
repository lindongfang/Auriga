# Vue 外部原生会话

## Why

当前候选仅能读写已登记会话。迁移已有外部浏览和接管能力，按用户确认的差异处理仅有附件的草稿。

## Success Criteria

- SC1 目录级单驱动枚举、分页和降级。
- SC2 临时只读预览、安全呈现和退出清理。
- SC3 显式登记及带正文接管，恢复常规会话。

## What Changes

候选侧栏按目录组织，增加外部会话浏览入口与独立预览。使用现有宿主动作。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `desktop-workbench` 明确 Vue 外部预览及接管行为。

## Impact

前端候选与验证材料，保持旧生产入口、协议和权限范围。

## Exploration

用户明确要求外部会话附件必须由用户补充正文，普通会话附件照旧。
