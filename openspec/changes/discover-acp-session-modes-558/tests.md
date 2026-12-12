# Tests

## 共用执行条件与真实边界

在本工作树独立设置 `CARGO_TARGET_DIR`，记录基线与受测提交、平台、版本、命中数及逐项结果。修复前先保存 #529 脱敏对照及旧解析遗漏的复现证据，修复后用相同输入复测。零命中不能通过。原始运行记录仅存 `testing/runs/discover-acp-session-modes-558/`，不输出凭据、私人路径、原生 ID、真实报文或正文。

ACP-090 至 ACP-092 运行 `cargo test --locked -p auriga-harness-driver --lib`，用合成 ACP v1 响应逐项比较。ACP-093、ACP-094 使用真实宿主、受管替身进程和标准输入输出，核对进程实收参数及 JSON。ACP-095 单独使用真实工具。每轮独立临时用户目录、工作区、宿主数据和必要的本机随机端口，成功、异常及取消均关闭连接、核对进程树退出并清理本轮资源。缺少隔离条件、工具或平台记 `not-run`。

## 需求关联

| 当前增量路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| specs/acp-driver/spec.md | 标准 ACP v1 会话模式独立观测 | 模式来源与冲突 | ACP-090、ACP-091、ACP-092、ACP-093、ACP-095 |
| specs/acp-driver/spec.md | 标准 ACP v1 会话模式独立观测 | 连接隔离与设置边界 | ACP-093、ACP-094、ACP-095 |

## Cases

### ACP-090 单一来源的平铺和分组选项

- 用例级别：L5
- 操作步骤：仅给 `modes.availableModes` 两项及 `currentModeId`。另两份响应只给 `configOptions` 中 `category=mode`、`type=select` 的一行，行 ID 使用无关字符串，分别平铺及分两组排列相同的两个候选。令 ID、显示名和组名互不相同，第二项为当前值。
- 预期结果：旧来源按候选 ID，配置来源按选项 `value` 得到相同顺序和第二项当前值。来源标识与响应一致，仅配置来源记录行 ID。组名、行 ID 与显示名均不成为候选标识。配置来源独立可读，未新增权限候选、模型或写能力。

### ACP-091 共存、冲突与稳定去重

- 用例级别：L5
- 操作步骤：先让两来源各报相同四项。再令旧来源为 `[a,b]`、当前 `b`，首个有效配置行跨组依次给 `[c,b,c,d]`，下一有效行仅给 `e`。将首行当前值分别设为 `d`、缺失、非字符串和列表外的 `a`，并交换顶层字段顺序。最后移除全部有效配置行，保留旧来源。
- 操作步骤补充：令两个 c 标签不同、d 无标签。另以旧来源和配置来源分别输入 `[a,A,a]` 和越界当前值。
- 预期结果：相同四项仅出现一次。冲突时始终得到 `[c,b,d]`，取 c 的首个标签，d 显示原值，当前值依次为 `d`、未知、未知、未知。不得合并后续行或旧字段，不拿旧当前值或首项补缺。无有效配置行时才得到 `[a,b]` 和 `b`。大小写对照均保留 `[a,A]`、当前未知。

### ACP-092 缺失、未知及原始扩展保真

- 用例级别：L5
- 操作步骤：分别传入空响应、空列表、错误容器、空选项、缺少有效 value 的行、未知类型、缺失或未知分类及名为 mode 的模型行。再在异常行之后追加有效模式行，另组仅追加旧 `modes`。在各层附加合成未知字段，逐项比较解析前后的原始 `extra` 与既有模型解析结果。
- 操作步骤补充：分别将有效行的 `id` 改为空字符串、数字或仅提供 `configId`，再单独混入无效候选和有效候选。
- 预期结果：孤立无效输入保持未发现，名称及 ID 不触发推断。无效行不阻断后续有效行或旧字段回退，混合候选仅留下有效项。未知扩展原文完整，模型结果不受影响，无崩溃或敏感原文输出。

### ACP-093 握手、新建、换连接恢复与取消

- 用例级别：L5
- 操作步骤：运行 `cargo test --locked -p auriga-host --lib` 和 `cargo test --locked -p auriga-host --test driver_model_permission_switch -- acp_057 acp_058 acp_061 acp_093_session_modes`，确认命中新增集成用例 `acp_093_session_modes`。并发探测同一入口，检查进程实收请求。用同代两会话分别返回仅配置行和冲突双字段，按连接捕获宿主 `acp_negotiated` 事件，核对候选数和当前值是否存在。选用计数或当前值有无可区分的响应，具体值和来源由 ACP-090 至 ACP-092 驱动单测核对。关闭后走 `session/resume` 及不支持该方法时的 `session/load`，分别返回不同当前值和缺失字段。另让一条连接在响应前取消，检查另一会话及后续重连。
- 预期结果：同代探测合并，只握手，不开会话或发提示。新建和恢复均以本次响应为准，即使目录、握手或旧连接有候选，缺失也保持未发现。明确不支持恢复方法只限制该方法，不否定模式可读性。恢复沿用原生 ID，不另建。取消无残留观测，其他会话不受影响。

### ACP-094 权限设置边界和常规回合零覆写

- 用例级别：L5
- 操作步骤：运行 `cargo test --locked -p auriga-host --test driver_model_permission_switch --test standard_acp_interop --test codex_app_server_interop --test harness_governance_d1_d11_e2e -- acp_043 acp_061 sess_058 sess_059 acp_resume_and_load issue_426 d1_plugin d2_d3`，并检查 ACP-093 新旧来源下的真实出站序列。对仅配置行的候选尝试走权限入口，与旧路径已支持、显式选择非当前权限的对照组比较。检查新建、首轮、恢复后续聊及拒绝时的实收参数、请求体与提示。
- 操作步骤补充：让已声明旧模式的替身对显式设置返回方法不存在 `-32601`，核对该连接观测与后续请求。
- 预期结果：只有入口参数及原有显式配置，未暗改环境。普通 `session/new`、`session/prompt`、`thread/start`、`turn/start` 中未改项省略或为 null，恢复和随后回合不回写、不重放历史、不注入提示或缓存参数。仅配置行不进入公开权限候选、已观测权限或待覆写值，不触发 `session/set_mode` 或 `session/set_config_option`。旧路径明确支持的显式变更只发送一次对应 `session/set_mode`，不改其他维度，拒绝不伪报成功。`-32601` 仅标明该方法不支持，读值仍在，不尝试其他写法。

### ACP-095 两种真实工具的独立字段和宿主对照

- 用例级别：L6
- 操作步骤：沿用 [#529 隔离指南](../../../docs/test/codex-dual-track-verification.md)，分别指定 OpenCode 1.19.6 与 agy 1.5.25 原生程序绝对路径，`AURIGA_MATRIX_ARGS` 仅为 `["acp"]`，测试登录和推理开关均为 0，清除模式设置变量，确认无私人配置或系统密钥库访问。每个工具独立运行 `cargo test --locked -p auriga-host --test real_acp_matrix -- --ignored --exact real_acp_new_fields --nocapture`，将用例名换为 `real_acp_matrix` 再跑宿主基线。修复后复测并运行 `cargo test --locked -p auriga-host --test driver_model_permission_switch -- --ignored --exact real_acp_session_modes --nocapture`。对比握手、空会话新建和可用恢复路径，按连接核对 `acp_negotiated` 的候选数和当前值有无，并单独核对原权限输出，不凭计数判定具体值相同。
- 预期结果：每条命令各命中一例。#529 同形输入下，OpenCode 仅配置行的两项及当前值由内部观测读出，旧权限零项不得变成两项。agy 双来源各四项，内部只取一组四项，已有权限路径不变。恢复仅依本次响应判定，禁止为匹配历史而设置模式。无提示、设置或额外探测会话，进程退出。实机形状有变时单列差异，旧探针或替身结果不能代签内部实测，不改 #559 诊断用例。
