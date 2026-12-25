# 验证同一节点的驱动与业务扩展独立运行

## Why

[总计划](../../../docs/plans/backend-refactor/overview.md#插件接入验证)要求在同一节点验证双重注册。现有 [ROEXT-002](../../../testing/suites/read-only-extensions/tests.md#roext-002-同一提供者的两种身份) 的登记校验、[驱动注册](../../../crates/node/tests/driver_model_permission_switch/receipts.rs)及[只读投递](../../../crates/node/tests/read_only_extensions.rs)各自可运行，仍缺同一提供者两种登记顺序下的原生回合和撤权对照。控制库已有命令回执转换测试，需补充持久化、异参与历史恢复的实际证据。

## Success Criteria

> 第 7 批：插件接入及独立授权验证。
> 不提前实现完整插件生态。
> 不顺带进行 Vue 3 前端迁移。
>
> 第 7 批：驱动与业务扩展独立注册、授权及生命周期验证。
>
> 不提前实现九类插件的完整产品功能。
> 不开放未经确认的第三方代码动态加载能力。

- SC1 在同一节点以相同提供者分别登记工厂和可信订阅者，交换顺序重测。各自拒绝冲突与不兼容声明，原对象不被替换。通过真实节点入口发起回合，默认无授权和仅启用均零投递，只有本机所有者显式授权指定类别才交付。
- SC2 活跃回合中触发接收超时、撤权、停用和桌面连接退出，核实回合终态及其他能力未受影响。撤权清积压，迟到确认不污染新授权。关闭驱动后由其他驱动产生事件，原订阅权限、已持久确认和重启后的去重保持有效。
- SC3 按[控制库验收](../../../docs/plans/backend-refactor/overview.md#存储边界验收)复核回执分类、真实入库、等待取消、故障回滚和旧库恢复。授权、修订与回执同事务，重放旧键不逆转已撤权限。隔离不同节点、客户端与会话，拒绝异参，保留脱敏边界。
- SC4 按现有接口或替身复核四种接入方式。覆盖驱动能力、业务扩展、独立客户端和工作台显式提交，列清仍需产品变更的部分。订阅不赋予读取正文、写文件、执行任务、控制驱动或外发数据的权限。生产装配、缓存、出站输入与 12 包依赖关系不变。

## What Changes

- 仅在 `test-support` 下补齐现有装配入口和同节点测试。复用可信接收者、受检驱动、已授权的控制台命令、模拟 ACP 和现有故障注入。生产范围不增加新提供者。
- 复用[控制库回执](../../../crates/control-store/src/receipt.rs)和宿主转换，按[既有验收记录](../archive/2026-12-13-control-store-receipts/tests.md)核实遗漏并补可复跑对照。只复核其他模块直接关联的边界。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

无。核对[扩展契约](../../specs/read-only-extensions/spec.md)、[控制库](../../specs/control-store/spec.md)和[独立驱动](../../specs/acp-driver/spec.md#L473)的现有约束，使用 `skip_specs: true`。

## Impact

涉及 Node 测试装配、独立驱动夹具、扩展投递和控制库回归。保留客户端协议、授权裁决、存储权威和驱动接入方式。不扩张生产插件入口，不增加第三方依赖或新业务能力。

## Exploration

遵循[术语](../../../docs/architecture/glossary.md)及 [ADR-0045](../../../docs/architecture/decisions.md#adr-0045-插件接入与模块职责)。用户已授权在计划范围内推进。当前基线的 `roext_002_validation` 未启动包含相同提供者两种身份的同一节点。`cstr_011_all_receipts_round_trip_without_a_wire_envelope` 已覆盖转换，仍需核实 SQLite 实际写入。账号、付费推理、外发、生产动态安装和冻结变更均未授权。
