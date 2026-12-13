# Vue 本机智能体驱动管理

## Why

设置中尚未接入驱动来源及配置操作。会话使用现有驱动能力，管理也需要遵循同一宿主裁决。

## Success Criteria

- SC1 仅本机管理者按需加载集成和可用目录。
- SC2 安全添加和编辑，自定义参数与真实权限模式。
- SC3 权限约束的移除与手动重载环境。

## What Changes

Vue 设置页接入原有本机驱动配置接口，保留原生默认与配置来源。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `desktop-workbench` 补充 Vue 驱动管理与接管边界。

## Impact

前端候选及测试，不触碰原生配置、进程启动策略、凭据或旧入口。

## Exploration

用户已确认保留原字段、来源与权限。沿用原本机设置分工。
