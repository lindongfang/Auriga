# 标准 ACP 会话模式的来源与边界

## Context

[ACP v1 配置选项](https://agentclientprotocol.com/protocol/v1/session-config-options) 建议优先使用配置选项，分类只提示用途，同类可多行。对照[旧模式](https://agentclientprotocol.com/protocol/v1/session-modes)和[v2 预览](https://agentclientprotocol.com/protocol/v2/session-config-options)，v1 配置行标识为 `id`，v2 示例为 `configId`。#529 两样本实际均为 v1，不能套用到其他版本。

修复前 Windows 基线 `34671b4c8b24383504e404dffba9f200f09dc4d8`，两项原有 ignored 用例各工具各命中一次、退出 0。原始探针只查新建，宿主列为旧权限视角，斜线后表示有无当前值。

| 工具 | 握手 | 新建 modes 解析 | 新建配置行 | 宿主新建 | 同 ID 恢复 |
| --- | --- | --- | --- | --- | --- |
| OpenCode 1.19.6 | 0/无 | 字段缺失，0 | 2/有 | 0/无 | 0/无 |
| agy 1.5.25 | 0/无 | 4 | 4/有 | 4/有 | 4/有 |

空白临时目录，未启用登录、模式修改及推理。两者均观察到进程从 1 到 0。计数相同不能证明值相同，未验证恢复原始选项及写能力。按 [矩阵说明](../../../../testing/guides/harness-verification.md) 指定经核对版本的程序绝对路径，参数 `["acp"]`，分别用 `matrix-acp`、`agy`，TEST_LOGIN 和 TURNS 均为 0，MODE 未设置。使用本工作树 target，运行 `cargo test -p auriga-host --locked --test real_acp_matrix -- --ignored --exact real_acp_new_fields --nocapture`，再把用例名换成 `real_acp_matrix`。#559 可在原始主干沿用这两条，勿将旧计数改作新观测。

## Goals / Non-Goals

仅依协议字段读出建立时的会话模式快照，OpenCode 与 agy 只作互操作样本。厂商专属配置、别名和行为由后续专用驱动负责，保留旧权限链路。不新增对外选择、动态配置同步或 v2 行解析，不改变模型、审批或恢复策略。

## Decisions

1. 另设 v1 只读解析器，在 `protocol.rs` 借用响应 extra，不修改 RawValue。`AcpDiscoveredSessionConfig.modes` 经 backend 映射至 `permission_modes`，复用它装配置候选会改变授权相关输入。因此旧解析和缓存保持原义。新快照含来源、行标识、有序候选及可选当前值。
2. 按数组顺序取首个 `category=mode`、`type=select`、非空字符串 id 且有有效候选的行。平铺或分组按线序展开，非空字符串 value 按原值精确去重，首项标签优先，缺标签显示原值。忽略畸形项、未知类型及其他分类，不猜 id。`currentValue` 仅精确命中候选时记录，缺失或越界不影响候选。无可用行才读同一响应 `modes.availableModes` 和 `currentModeId`，按 id 同样去重校验。避免拼接两个独立选择器。回退属于本地兼容策略。
3. `backend.rs` 在 start 和 resume（含 load）取得响应后、合并旧能力前构造快照，经 `wrap_opened_session` 交给本次会话的内部持有者，随句柄释放。具体句柄提供私有只读访问器，在转成 `Arc<dyn HarnessSessionHandle>` 前通过访问器仅取候选数与当前值是否存在，附于已有 acp_negotiated 调试事件。宿主测试在同一具体句柄构造路径上核对值与来源，实机按连接捕获上述两个脱敏字段，并以合成冲突用例补足计数无法证明的选源。不得输出 ID、标签、原文，或将候选塞入 initial_session_options。不给握手、全局目录或持久化覆写供值。无有效信息为未发现，非空为已观测。写能力独立，未证实保持未知，明确 `-32601` 只表示本连接该方法不支持，不抹掉读值或改试其他方法。
4. 现有显式权限选择仍走已支持的旧链路。v1 配置设置使用行 id 与候选 value，成功应按响应完整配置刷新，不能凭请求推定成功。通用观测范围不新增选择入口，不发送该请求，也不从选项名推导危险性或授权。若要对外展示或切换，须先确认独立契约并重审。

## Risks / Trade-offs

内部观测不解决客户端可见性，旧权限计数继续为零并不证明解析失败。需新增宿主独立读数。原始未知扩展仅留在协议对象，不打印内容。跨版本回归按原路径检查。

## 出站启动参数与线缆 JSON 对照表

按 [Harness 原则](../../../../docs/architecture/backend/harness.md) 检查实际进程参数与下行帧。

| 阶段 | 参数或 JSON | 观测与覆写 |
| --- | --- | --- |
| 启动与握手 | 样本 `["acp"]`，`initialize` | 无附加参数、无建会话 |
| 新建与恢复 | `session/new`、`session/resume` 或 `session/load` | 不注入模式、模型或配置选择，不追发设置 |
| 常规回合 | `session/prompt` | 未改项省略，零设置帧 |
| 显式旧模式 | `session/set_mode` 参数 `{"sessionId":"s","modeId":"a"}` | 只允许原有明确支持的显式请求 |
| 配置模式 | `session/set_config_option` 参数形如 `{"sessionId":"s","configId":"workflow","value":"a"}` | 仅协议对照，本范围发送次数为零 |
