# 验证不同能力组合的真实 ACP 工具能否仅通过配置接入

## Why

[总单 #505](https://github.com/lindongfang/Auriga/issues/505) 需要判断通用 ACP 在哪些环节已足够。现有 Pi 和 agy 探针覆盖不同，单看描述符或握手无法回答自定义入口能否完成真实会话。

## Success Criteria

用户要求「现在开始推进issue 529」。[原单 #529](https://github.com/lindongfang/Auriga/issues/529) 的边界与验收标准如下。

> 沿用 `docs/test/codex-dual-track-verification.md` 和 `testing/suites/acp-driver`，选择至少两种可获得的真实 ACP 工具，包含一个自定义集成。按版本记录入口、协商和实际结果，不加入厂商专用实现。
>
> 不修改用户真实配置，不把真实认证资料、对话正文或私人路径写入仓库。

- SC1 覆盖声明式配置、握手、建会话、首轮、取消、关闭和恢复。核对图片、权限模式、列举及预览等可选能力与实际行为一致。
- SC2 尽量选取仅建连后才发现模式或缺少恢复的样本。没有真实对应样本时明确记录覆盖缺口，模拟证据单列。
- SC3 缺二进制、平台或凭据时记 `not-run`，不伪报通过。保留脱敏证据，列出可配置解决、需通用兼容修正或值得原生驱动的差距。

## What Changes

- 为宿主增加手动启用的通用实机验收入口，复用现有 ACP 驱动与受管进程。
- 校正实机指南，按版本、阶段和证据来源记录实测与缺口，引用既有长期套件。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

无。只补测试工具与验收记录，采用 `skip_specs: true`。

## Impact

改动限于宿主集成测试、实机手册和本变更。无生产依赖、协议、存储、权限或选路变化。结果可供 #512、#513、#530 评估，不代替其决策。

## Exploration

核对了 [术语表](../../../../docs/architecture/glossary.md)、[Harness 管控原则](../../../../docs/architecture/backend/harness.md) 与 [ACP 套件](../../../../testing/suites/acp-driver/tests.md)。沿用现有术语与架构。样本随隔离环境可用性选择，优先 agy 和独立的声明式 ACP 工具。普通 Pi CLI 的 RPC 模式不能充当 Pi ACP 适配器。无新增架构决策或待确认的产品行为。
