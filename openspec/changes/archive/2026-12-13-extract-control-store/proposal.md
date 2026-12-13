# Proposal

## Why

[后端迁移计划](../../../../docs/plans/backend-refactor/overview.md)阶段 3 要求独立复用控制存储。当前数据库实现依赖控制面业务端口，离线工具还直接访问 SQL。

## Success Criteria

用户要求「按计划继续推进到阶段 7，待决产品语义另行确认」。本次交付阶段 3。

- SC1 只依赖 auriga-control-store 的独立消费者能打开、读写、关闭并重开隔离库。工作区九包，新库仅允许 protocol 和 platform，双库无互依。
- SC2 保留旧库只前进迁移、版本过高零修改、独占写入、事务失败回滚、签名回调和现有记录语义。
- SC3 守护、管理、离线统计与恢复共享实现。在线快照只含控制库，校验、恢复身份和错误脱敏不变。

## What Changes

新包封装物理控制库与只读查询。宿主保留端口适配、备份封装、恢复装配和进程协调。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

无。沿用 control-store 等现有行为规格。

## Impact

调整 Rust 工作区、宿主、依赖检查、测试和架构现状。不新增依赖种类，不改协议、配置、版本及持久化格式。

## Exploration

依据 ADR-0038、控制存储和备份恢复规格。仅移动实现，暂不扩展查询能力。
