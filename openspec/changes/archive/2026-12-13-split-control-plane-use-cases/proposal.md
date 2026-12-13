# Proposal

## Why

[阶段 5](../../../../docs/plans/backend-refactor/overview.md) 要求控制面按用例拆分。当前应用入口和会话执行体各自集中处理多个领域操作，难以独立核对生命周期和串行边界。

## Success Criteria

用户要求按计划继续推进到阶段 7。

- SC1 应用按工作空间、会话、授权与运维等用例划分，保留统一 ingress 与信任签发边界。
- SC2 分离会话监督、输入队列、交互和回放。单棵树唯一执行体保持原有定序。同根并发恢复、审批先到唯一生效、取消、回放和卸载顺序不变。
- SC3 依赖方向与公共接口不变，控制面和工作区回归通过。

## What Changes

只移动内部实现和文档定位，保留现有端口、调用顺序及访问限制。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

无。沿用会话执行、客户端协议、设备信任等长期规格。

## Impact

仅 control-plane 模块、结构验收和后端架构说明。

## Exploration

遵循 ADR-0038。现有监督子模块继续负责原实例生命周期。无产品语义待决。
