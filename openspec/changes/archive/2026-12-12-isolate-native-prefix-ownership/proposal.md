# Proposal

## Why

接入第二个原生驱动前，需要确保待认领的会话前缀不会成为共享层的永久厂商特判。现有源码检查也没有明确区分原生方言和使用通用 ACP 引擎的描述符。

## Success Criteria

用户要求「拉取最新代码后，推进issue 507」。按 [#507](https://github.com/lindongfang/Auriga/issues/507) 的验收条件执行。

- SC1 模拟预留前缀被注册，注册前仍拦截错轨，注册后只允许目标插件，裸 ID、嵌套前缀与 `acp:` 回归通过。
- SC2 模拟声明式 ACP 描述符与原生插件并存，CI 不误报公共 ACP 代码，仍能捕获共享层硬编码和驱动横向引用。
- SC3 不通过新增全局豁免、删除隔离断言或假注册未实现的插件来通过检查。

保留 #494 最长前缀裁决与 #506 对仍处于保留状态的精确冲突拒绝。排除实际接入 Pi RPC、Claude 原生驱动、历史会话迁移与配置权限变更。

## What Changes

- 将待认领清单与内置插件装配放在一起。共享隔离逻辑只依据保留状态与目录快照判断归属。
- 仅对原生方言生成专属目录检查规则，增加混合目录、认领前后及越界反例。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

无。沿用 `acp-driver` 的目录唯一归属和错轨拒绝契约。本次内部重构和测试门禁增强采用 `skip_specs: true`。

## Impact

涉及 `crates/host/src/harness_adapter/spi.rs`、装配入口 `drivers/mod.rs` 的待认领清单及 `crates/host/tests/harness_governance_rules.rs`。不修改生产插件集合、线上协议、依赖、存储与启动参数。

## Exploration

[#505](https://github.com/lindongfang/Auriga/issues/505) 将第二个驱动试点另列。核对 #506 注册检查、[长期规格](../../../specs/acp-driver/spec.md)、[术语表](../../../../docs/architecture/glossary.md) 和 [ADR-0029](../../../../docs/architecture/decisions.md)，采用静态装配时迁出预留项的实现，避免未来接入时修改共享层。没有新增术语、架构决策或待用户裁决的产品变化。
