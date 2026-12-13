# ACP 外部授权拦截提示归属

## Why

可复用的协议库不应决定面向用户的中文拦截文案。两处消费方都位于同一运行时适配器。

## Success Criteria

> 按原计划合并 #572，第二点另开 PR 修复

- SC1 协议层保留结构化错误和十个稳定原因码，移除 safe_summary 及其中文提示。
- SC2 运行时适配器对主、子会话保持原提示、路由和脱敏。权限、协议、平台安全检查与依赖不变。

## What Changes

- **BREAKING** 移除内部 Rust 库 ExternalAuthUrlError::safe_summary，仓内调用同步迁移；独立使用者可按错误枚举或 reason_code 自行展示。
- 覆盖全部原因映射并复核既有授权集成。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

无。仅调整 Rust 内部分工。

## Impact

harness-protocol、harness-runtime、后端架构说明与测试。无客户端线缆变化。

## Exploration

#572 已合入 3150544e。用户指定另开 PR，其他两点按原决策保留。沿用术语表与 ADR-0038 的协议和运行时边界。
