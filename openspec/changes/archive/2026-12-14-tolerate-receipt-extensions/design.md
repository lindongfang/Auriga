# 分离接收容错与存储解码

## Context

SessionCreatedResult、SessionMutationAck、DeviceApprovedResult 同时用于收发，未知字段拒绝规则传播到 JSON Schema。

## Goals / Non-Goals

接收未来的可选字段并保持最小输出。数据库回执保留独立白名单，不复制全套线上枚举，不引入旧摘要格式分支。

## Decisions

移除上述三类线上对象的额外字段拒绝属性，保留必填类型及已知字段校验。不捕获或转发多余属性。直接对反序列化后的完整对象做精确 JSON 比对。对存储层用字面量历史样本固定代际、角色、错误分类、配对状态、提问状态、扩展种类，以独立 Receipt::decode 和重编码验证。遇到编码变化须明确迁移或使用稳定映射。

## Risks / Trade-offs

样本只能保护覆盖的历史值，不能保护新增枚举。接收容错仅限线上未知属性，不能放宽数据库或现行安全检查。

## Migration Plan

协议与回执版本均保持 1，无数据迁移。
