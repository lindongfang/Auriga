# 协议边界

## Context
协议现有 serde 兜底惯例适用于扩展。当前角色映射重复了信任域已签发的权限，附件默认值散落多个包。

## Goals / Non-Goals
落实 SC1–SC5。不改版本、日志级别、配对码有效期、认证来源、数据库或 Harness。

## Decisions
- 手写响应 Debug 仅输出安全元数据，保留 serde。扩展使用 serde(other) 单元 Unknown，重编码规范化为 unknown，TS 和 Schema 描述规范输出。状态保留位置，不回写未知项。
- 本机授权与协商前置保持；校验未知值先于变更和成功重放，存储代码与投递转换也必须可失败，避免哨兵映射到真实事件。
- TrustGate 从登记角色签发 ConnectionGrant，网关只取认证角色，移除 AdmittedRemotePeer::granted_scope，实际权限读取 Welcome，校验角色和 clientKind 一致性，不构造令牌，不引入控制面依赖。
- sideband 提供字节常量，其余包别名引用。入口大小检查与存储实例配置分离，本机旁路反序列化和桌面头缺省值共用秒数常量，远程 HTTP 仍由节点管理租约，节点沿用 1..3600 秒钳制。
- 私有通信模块由根重导出，测试与契约生成独立，保持样本路径和类型名称，不用 include! 拼接。

## Risks / Trade-offs
Unknown 不恢复未来原始枚举拼写，与已有契约一致。检查跨模块私有访问和生成文件漂移，编译失败测试守护签发范围。

## Migration Plan
同一分支迁移所有调用方和生成物，回退时整体回退，无数据迁移。

## Open Questions
无。
