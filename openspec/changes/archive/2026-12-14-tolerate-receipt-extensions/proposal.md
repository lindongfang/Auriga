# 精简回执前向兼容

## Why

三个线上响应错误拒绝未知扩展字段。数据库回执复用了部分协议枚举，未来改名可能破坏既有编码。

## Success Criteria

- SC1 Rust 接收和生成的 JSON Schema 接受三个响应中的未知字段，必填字段仍受约束，发送时精确输出最小字段。
- SC2 数据库 v1 固定样本可读写且保持既有编码，拒绝未知字段、错版本、错类别及未知枚举。

## What Changes

只纠正线上接收边界，增加发送与存储回归，保留协议和存储版本。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

无。沿用现有 client-protocol 和 control-store 规格。

## Impact

Rust 协议类型、生成契约、数据库回执测试。无依赖、权限或数据库迁移变更。

## Exploration

按 docs/architecture/protocol.md 演进规则忽略未知字段。安全枚举仍按现行规则处理。备份目录和设备摘要转换不在本次范围。
