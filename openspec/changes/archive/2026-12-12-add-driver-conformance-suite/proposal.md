# 跨驱动一致性测试套件

## Why

现有 ACP、Codex 和传输层各自验证了大量行为。新增驱动还缺少一个能复用同一套判据、揭露能力虚报并给出三平台执行结果的准入入口。

## Success Criteria

用户原始要求「现在开始推进issue 528」。按 [#528](https://github.com/lindongfang/Auriga/issues/528) 盘点 `testing/suites/{acp-driver,session-execution}` 与 `crates/host/tests`，复用已有受管进程夹具。按能力声明选择正例和不支持分支，保留方言专属用例。

- SC1 ACP 和 Codex 都接入同一组公共断言，新增驱动只需提供适配夹具与能力预期。构造一条故意虚报能力的负例，证明测试能发现偏差。
- SC2 覆盖固定选路、握手能力收缩、原生恢复或明确不支持、零私加参数、常规回合零覆写、审批原文及取消、隔离、退出回收。复用已有专项用例，无重复编号。
- SC3 在三平台 CI 中运行受控夹具，输出适用能力、实际结果和未执行原因。真实 Harness 验收独立记录，模拟通过不代签实机。
- SC4 检查 `workspace_dependency_rules` 与 `harness_governance_rules`，记录接入新增驱动需要改动的公共模块。

## What Changes

- 增加宿主集成测试，以实际受管子进程接收的参数、协议请求、应答与退出为证据。
- 提供可重复运行的命令、三平台结果输出和下一个驱动的接入说明。保留已有专项与实机入口。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

无。纯测试和工程验证变更采用 `skip_specs: true`，沿用 [acp-driver](../../../specs/acp-driver/spec.md) 和 [session-execution](../../../specs/session-execution/spec.md) 长期契约。

## Impact

限定在宿主测试、CI 与测试说明。无产品代码、依赖、协议、存储或权限变化。真实工具矩阵由 #529 跟踪，本次不引入新插件或调用用户的真实 CLI。

## Exploration

[#505](https://github.com/lindongfang/Auriga/issues/505) 将本单列为可独立推进的驱动验收。基于当前两个受管夹具和 [Harness 管控原则](../../../../docs/architecture/backend/harness.md) 选择从宿主适配器观察真实下行交互。复核 [术语表](../../../../docs/architecture/glossary.md)，沿用既有术语和架构决策，无新增产品决策。
