# 收敛协议职责与扩展兼容性

## Why
配对响应调试输出暴露轮询令牌，扩展新增枚举会破坏整帧解码。重复权限映射和附件默认值使各端容易漂移。

## Success Criteria
用户要求“开新会话完成上述优化调整吧”。protocol 负责多端消息定义、编解码、版本兼容与格式校验，不建立连接、不维护连接状态、不做业务裁决。
- SC1 配对响应 Debug 隐去 poll_token，线上往返不变。
- SC2 未知扩展状态可读，未知操作及授权事件无副作用拒绝，样本、TS、Schema 一致。
- SC3 信任域独占权限映射，网关依赖闭包只有协议，握手校验不变。
- SC4 16 MiB 默认单源，存储可调，省略 ttl_seconds 保持 600 秒。
- SC5 按通信领域拆包内模块，保持根导入和线上兼容，不增加包、不推送。

## What Changes
- 补齐扩展兜底、执行校验与旁路脱敏。
- **BREAKING** 移除 Rust 角色推导授权方法，迁移调用者到认证结果。枚举穷举调用方需处理 Unknown。
- 拆分协议、统一默认值及回归验证。

## Capabilities
### New Capabilities
无。
### Modified Capabilities
- `client-protocol` 细化扩展兼容和配对、附件旁路场景。

## Impact
protocol、control-plane、remote-gateway、node、transcript-store 及客户端契约测试，不改数据库或依赖方向。

## Exploration
范围来自本次明确授权。核对术语表、ADR-0001、0007、0038，沿用既有授权和兼容决策。无待决项。
