# Design

## Context

旧包有自己的 crate 根、信任模块编译反例、四层门禁和测试。Node SDK 与 auri 共享私有源码，网关仍仅依赖协议。

## Goals / Non-Goals

按入口、用例、领域和端口分层原位迁入，保持能力签发、会话、存储和所有驱动行为。排除网关合包、双库优化、前端和新权限。

## Decisions

### 模块与接口

将 ingress、app、domain、ports 直接放到 Node 根级，库与二进制复用相同文件，使 pub(in crate::domain::trust) 保持有效。公开 SDK 不暴露四层，集成测试仅经 test-support 显式取得所需类型，不能取得签发函数。保留编译正反例。使用业务层源码门禁替换旧包不得依赖两库的断言，保留存储独立和网关闭包检查。

### 依赖切换

hpke 转生产依赖，限定 domain::trust 公钥校验和 domain::hpke_digest 加密。将解密移到单测和集成测试共享的测试源码。getrandom 沿用原工作区依赖。保留原业务测试，检查实际两入口，补上非 Hello、撤权和审批断言缺口。

### 冻结契约

统一准入、账本角色、唯一根 SessionActor、协议 DTO、数据库 schema 均不变。仅迁移源码，未更改 Harness 启动参数、配置、生命周期、路由或下行 RPC。

## Risks / Trade-offs

合包失去编译单元隔离，保留语法树、实际特性树、构造器和外部消费者反例。宏展开和间接回调仍需检视。测试路径迁移须验证实际命中。

## Migration Plan

一次切换两个入口及回归引用，保留独立网关和双库。回退整体还原本次提交，不需要迁移数据。
