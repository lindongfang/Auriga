# Tests

## 共用执行条件与真实边界

- 从本工作树根目录运行，独占本树的 `CARGO_TARGET_DIR`。记录未含 #558 的干净主干基线和受测集成提交，核对每条过滤命令实际命中的用例。仅将脱敏日志存入 `testing/runs/diagnose-agy-mode-restore-559/`。
- 按[实机指南](../../../docs/test/codex-dual-track-verification.md)配置 `AURIGA_MATRIX_ID=agy`、`AURIGA_MATRIX_CMD` 为已核实的绝对入口、`AURIGA_MATRIX_ARGS=["acp"]`，默认 `AURIGA_MATRIX_TEST_LOGIN=0`、`AURIGA_MATRIX_TURNS=0`。每个样本隔离登录、数据、日志与工作区，受管标准输入输出无需监听端口。禁用私人配置、自动登录及授权。系统密钥库无法隔离、缺入口或缺独立凭据的相应项记 `not-run`。
- L5 用受控对端验证诊断器与实际线缆。L6 使用真实 agy，每组分别新建直连 resume、直连 load、宿主自然选路三个样本。宿主走 HostHarnessAdapter 和透明转发夹具，范围止于适配器。每个样本固定隔离目录，关闭旧连接并确认进程退出后重连，仅恢复本次原生 ID。成功、失败、超时、取消均检查关闭管道、收束任务、受管登记清空及已观测进程树退出，再清理本次临时目录。

## 需求关联

| 来源文档 | 章节 | 成功判据 | 用例 |
| --- | --- | --- | --- |
| proposal.md | Success Criteria | SC1 | AGYMR-002、AGYMR-003 |
| proposal.md | Success Criteria | SC2 | AGYMR-001、AGYMR-002、AGYMR-003、AGYMR-004 |
| proposal.md | Success Criteria | SC3 | AGYMR-001、AGYMR-002、AGYMR-003、AGYMR-004 |

## Cases

### AGYMR-001 受控对端识别差异与异常退出

- 用例级别：L5
- 操作步骤：运行 `cargo test -p auriga-host --locked --test agy_mode_restore`。用合成帧覆盖恢复值保持和改变、双字段冲突、缺失或歧义、成功回执无通知、交错的其他会话通知、异常断流和在途取消。复跑 [ACPMAT-003](../archive/2026-12-12-verify-real-acp-matrix-529/tests.md) 的既有线缆回归。
- 预期结果：逐帧转发保持内容与方向顺序，按连接及请求 ID 识别响应，排除其他会话通知。能检出变化和冲突，无通知时不从请求补值。安全候选不明确时零设置。异常和取消有界退出且不泄漏合成敏感标记。受控工具实收 agy 仅带 `acp`，常规建会话、`session/prompt` 和 Codex `turn/start` 未改项省略或为 null，恢复无回写、提示重放或缓存参数注入。

### AGYMR-002 空会话跨进程恢复

- 用例级别：L6
- 操作步骤：运行 `cargo test -p auriga-host --locked --test agy_mode_restore -- --ignored --exact agy_empty --nocapture`。逐样本核对双方协商、新建、唯一显式设置、关闭和重连。仅在确认 plan 为非危险、非当前且字段无冲突时设置。相同版本另用 `AURIGA_MATRIX_MODE=plan` 在上述安全条件下跑 `cargo test -p auriga-host --locked --test real_acp_matrix -- --ignored --exact real_acp_matrix --nocapture`，单列其列举与预览影响。
- 预期结果：每条命令命中一例。核实夹具与工具各自实参，agy 实收仅 `acp`。握手、新建与恢复无隐式设置，整个空组零提示、零提权。直连仅调用已声明的方法，宿主按实收帧区分 resume、load 和回退顺序，只有能力不支持才允许回退。诊断样本无预览、无另建替代、无自动重放。分别核对请求沿用原 ID、对应响应成功、响应是否另含 ID 及是否一致。按 AGYMR-004 对照各阶段，恢复值不同须如实检出，基线的预览不计作恢复。

### AGYMR-003 完成一轮后跨进程恢复

- 用例级别：L6
- 操作步骤：仅在独立测试账号有明确推理授权时按实机指南启用专用登录与回合，运行 `cargo test -p auriga-host --locked --test agy_mode_restore -- --ignored --exact agy_history --nocapture`。沿用 AGYMR-002 的三样本诊断过程，在设置成功后各发送一次无工具合成请求，核对终态再关闭。禁用原矩阵多轮流程。
- 预期结果：命中一例，每样本只见一次 `session/prompt`，未改模式、模型和推理参数均省略或为 null。指定应答和 `end_turn` 同时满足才算有历史，超时、拒绝或泛答单列。核对同样的启动、恢复与清理断言，恢复阶段零提示、零设置。按 AGYMR-004 与空组逐路径比较，缺凭据时三项均记 `not-run`。

### AGYMR-004 逐阶段归因与可复验记录

- 用例级别：L1
- 操作步骤：核对实机指南、运行摘要和基线至受测提交的文件差异。逐平台、版本、入口、路径与回合条件检查新建、设置前后通知、设置回执、关闭前最后观测、恢复通知与响应顺序。对照同次宿主值及无夹具结果，按相同命令整理 #558 复验条件。
- 预期结果：独立列出 `modes.currentModeId` 与 `configOptions` 中 `category=mode` 的 `currentValue`，仅记候选数、与 plan 和初值及彼此相等性等固定分类。缺失、无效、歧义、未执行、拒绝和失败可区分。回执不能证明生效，原始值改变仅说明该次上游返回差异。同次原始值明确而宿主偏离才定位宿主，字段冲突交 #558，证据缺口及夹具影响单列。无持久化推论或历史外推，无原帧、私人路径、凭据、会话 ID 或正文泄漏，无通用解析器、前端或生产行为改动。
