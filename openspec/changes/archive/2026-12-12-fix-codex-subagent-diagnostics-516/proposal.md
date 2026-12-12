# 统一 Codex 子代理未知反向请求的诊断归属

## Why

同一个 Codex 子线程的委派、审批和提问使用原始线程 ID，未知请求诊断却套用根会话的持久化编码。按子 ID 分组时，这条只读提示会落到另一条时间线上。

## Success Criteria

用户要求「现在开始推进 issue516」。[主单 #505](https://github.com/lindongfang/Auriga/issues/505) 将此项列为独立修复。[#516](https://github.com/lindongfang/Auriga/issues/516) 限定「只修复 `build_codex_thread_route_config` 内子代理归属映射和针对性回归，不改变根会话原生 ID 的持久化编码。」

- SC1 同一子代理的委派、审批、提问和未知请求诊断使用相同子 ID。根线程仍归根，未登记线程不串入当前会话。
- SC2 覆盖两个子线程交错消息和发布前请求，确保诊断归属正确、只读、脱敏，不产生额外审批或自动允许。
- SC3 根会话的 `codex-thread:` 前缀、跨轨检查和历史恢复保持原样。

## What Changes

- 对已登记子线程，诊断沿用委派的原始子 ID。保留现有根路由、来源检查和非阻塞通知。
- 增加路由单测与受控跨进程回归，区分只读通知与需要用户裁决的交互。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `acp-driver` 明确 Codex 未知反向请求与同一子线程其他事件的归属关系。

## Impact

产品改动限于 `crates/host/src/harness_adapter/drivers/codex/approvals.rs`。保留驱动的请求分派、控制面定序、公开协议、存储和依赖。既有历史记录不重写。审批与提问的回执机制由 #517 单独跟踪。

## Exploration

依据 #516 的三条验收标准及现有路由核对登记与发布的差别。已登记即可归属只读诊断，审批和提问仍须等委派发布。沿用 `docs/glossary.md` 中的单一 SessionActor 和 ADR-0028 至 ADR-0030 的驱动边界，无新增术语、架构决策或待裁决的产品规则。
