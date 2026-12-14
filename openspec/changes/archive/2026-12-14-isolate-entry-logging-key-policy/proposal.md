# Proposal

## Why

Client 暴露进程级日志初始化及读取应用密钥配置的接口。桌面依赖这些接口，节点另有近似相同的文件轮转实现。独立客户端容易无意中改变宿主配置或订阅器。

## Success Criteria

> 继续推进第 2c 步，收敛日志初始化和密钥策略职责，按计划完成编码和验证，推进到集成交付门禁，不推送。

- SC1 Node、Desktop 自行管理日志生命周期，轮转、保留、过滤和脱敏保持一致。Client 六种构建不提供初始化接口。
- SC2 两个入口自行取得密钥策略，保持 Linux 显式降级优先级、默认拒绝、保护等级和身份隔离。
- SC3 附件大小、分段读取、共享删除和主动内容降级符合原契约。桌面继续只读。

## What Changes

- **BREAKING** 移除 auriga-client 的 logging 与 keyvault 模块，保留 native 特性组合及已有签名能力。应用自行安装日志订阅器并传入签名能力。
- 平台复用按参数轮转文件的原语，配置来源和全局订阅器只在应用侧。对照两端附件规则。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `host-platform` 补充应用入口与 SDK 的职责隔离。

## Impact

涉及 Client、Desktop、Node、Platform、附件协议常量与验证资产。无新增包、配置格式、网络帧或数据迁移。既有独立验收分别保留。

## Exploration

用户授权实施[第 2c 步](../../../../docs/plans/backend-refactor/overview.md)。按[术语表](../../../../docs/architecture/glossary.md)复核，沿用既有模块边界。平台不读取应用配置，不接管进程日志，Node 和 Desktop 无生产反向依赖。
