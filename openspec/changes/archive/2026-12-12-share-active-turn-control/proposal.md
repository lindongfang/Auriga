# Proposal

## Why

ACP 和 Codex 的活跃回合都要处理静默、待决交互、软取消宽限及子代理发布。重复的等待代码容易在定时和关闭的边界上分叉。

## Success Criteria

用户要求「拉取最新代码后，推进issue 518」。以 [#518](https://github.com/lindongfang/Auriga/issues/518) 为验收依据。

- SC1 用可控时钟验证静默软提示、活动清除、审批和提问暂停与恢复计时。软提示仅存在于运行时。
- SC2 用户取消后的宽限期届满时，独占进程仍按原策略回收。共享守护仅移除超期会话路由，其他会话继续输出，守护 PID 保持一致。
- SC3 验证提交前后取消、终态与超期同时就绪、子代理登记事件与后续事件的发布顺序。回合仅结算一次，提交不重复，恢复重放顺序保持原样。
- SC4 依照 ADR-0029 抽取共用等待和发布构件，ACP 与 Codex 两条实际驱动路径均调用该构件，各驱动继续拥有协议定序与超期处置。

## What Changes

将两条驱动共用的看门狗适配、待决交互监听、软取消宽限计时和发布屏障时机下沉到内核。保留 ACP 的前台排空与 v2 消息关联窗口以及 Codex 的线程路由。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

无。沿用 `acp-driver`、`client-protocol` 和 `session-execution` 的现有行为契约，本次内部重构采用 `skip_specs: true`。

## Impact

涉及 `auriga-host` 两个驱动的 `session.rs`、`harness_adapter/kernel/`、对应的单测和受管进程回归。附件清理和反向请求回执由各自子单负责。

## Exploration

对照 [ADR-0029](../../../../docs/architecture/decisions.md)、[Harness 管控原则](../../../../docs/architecture/backend/harness.md) 与[领域术语表](../../../../docs/architecture/glossary.md)，沿用驱动各自的等待分支和状态所有者。两轨的更新、终态与定时器先后确有不同，无须改变公开规格或新增术语。
