# Tests

## 共用执行条件与真实边界

- 从仓库根目录按[实机指南](../../../../docs/test/codex-dual-track-verification.md)逐个样本运行。每次隔离登录环境、数据、日志、工作区与工具状态，走受管标准输入输出，无固定端口。不读写用户配置、不复制私人认证、不自动登录或批准工具调用。成功、失败、超时和取消后均关闭句柄及适配器，检查受管登记清空、已观测进程树退出，再清理本次临时目录。
- L6 使用真实 ACP 程序和宿主驱动端口，不覆盖桌面或完整控制面。L5 使用[长期套件](../../../../testing/suites/acp-driver/tests.md)的真实宿主和受控对端。逐项核对实际命中及断言，缺隔离环境、平台、入口或独立凭据记 `not-run`。脱敏运行记录仅存 `testing/runs/verify-real-acp-matrix-529/`。

## 需求关联

| 来源文档 | 章节 | 成功判据 | 用例 |
| --- | --- | --- | --- |
| proposal.md | Success Criteria | SC1 | ACPMAT-001、ACPMAT-002、ACPMAT-003 |
| proposal.md | Success Criteria | SC2 | ACPMAT-001、ACPMAT-003、ACPMAT-004 |
| proposal.md | Success Criteria | SC3 | ACPMAT-004 |

## Cases

### ACPMAT-001 不同工具的声明式接入、握手与建会话

- 用例级别：L6
- 操作步骤：选择至少两种不同的 ACP 工具，至少一种以独立自定义 ID 接入，优先覆盖仅建连后报告权限模式或缺恢复的版本。按指南配置可执行文件绝对路径和参数数组，运行 `cargo test -p auriga-host --locked --test real_acp_matrix -- --ignored --exact real_acp_matrix --nocapture`。核对配置结果、独立短连接握手及关闭，再检查宿主实际新建会话返回的能力与观测值。复核模式差异时保持入口不变，仅将 `--exact` 后的用例名改为 `real_acp_new_fields`，在另一临时工作区直连新建空会话。
- 预期结果：每次命中一例，来源和可移除性符合配置，内置项不被自定义项覆盖，轨道为 `standard_acp`。短连接给出协商版本及能力摘要。建会话获得非空原生 ID，按本次连接核对图片、模式候选与当前值、列举、预览（load）、恢复（resume 或 load），不借用目录缓存。独立复核不发提示，仅将 `session/new` 的 `modes`、`configOptions` 字段是否存在及 `category=mode` 候选数、当前值有无与宿主解析结果对照，不代替宿主接入证据。未启用模型时无提示下行。相同工具换 ID 只算一种，普通 Pi RPC 不计为 ACP。

### ACPMAT-002 首轮、取消、可选能力与同一会话恢复

- 用例级别：L6
- 操作步骤：沿用上例每个样本，仅在有独立授权并显式启用时发送无工具合成首轮，另起一轮在途取消。图片能力开启时用有效合成 PNG 验证，权限模式仅在明确选定安全候选时尝试设置。关闭旧句柄后按本次工作区列举并匹配原生 ID，仅预览、恢复本次 ID，获授权时续聊。无模型授权时仍测可执行的非推理操作。
- 预期结果：首轮和续聊分别拼接助手增量，最后一个非空行须匹配该轮指定应答并收到 `end_turn`。允许前置启动说明，仅有说明或泛答不算通过。取消需收到对应回合取消终态，抢先完成、超时或杀进程均不算。图片按图中可核对的内容判定，链接或泛答不算识图。模式发现与实际设置响应分别记录。列举命中、预览有历史、恢复同一 ID 分开判定，空结果只证明请求返回。不支持的声明和实测 `CapabilityUnsupported` 分列，其他错误按阶段保留，不切轨或重发提示。

### ACPMAT-003 受控对端实收参数、恢复零覆写及异常回归

- 用例级别：L5
- 操作步骤：运行 `cargo test -p auriga-host --locked --test mock_acp_harness --test mock_codex_app_server --test harness_governance_d1_d11_e2e --test agy_acp_guardrails --test driver_model_permission_switch --test codex_app_server_interop --test standard_acp_interop -- d1_plugin d2_d3 acp_031 acp_057 acp_058 acp_061 issue_426 acp_resume_and_load acp_015 acp_016_017`。核对 ACP-085 的启动参数和实际 JSON，以及仅新建时返回模式、无恢复、图片拒绝、取消和致命错误场景。
- 预期结果：agy 仅传 `acp`，Codex 仅传 `app-server --stdio`，自定义入口参数原样透传，无额外调优或环境注入。并发目录探测同代合并，仅握手。常规 `session/new`、`thread/start`、`session/prompt`、`turn/start` 未改项省略或为 null，`resume` 和 `load` 后不回写观测值、不重放历史或注入缓存参数。仅建连后出现的模式可见，显式切换只写指定维度。无恢复能力时拒绝且不另建，禁用图片时对应请求不下行。取消仅影响目标，失败连接不污染恢复后的回合。

### ACPMAT-004 按版本复核证据、缺口与脱敏

- 用例级别：L1
- 操作步骤：对照运行摘要、实机指南和受测提交差异，逐工具检查平台、版本、公开入口形式、协商结果、各阶段结论与未执行原因。检查失败输出及入库内容，复核新增文件和依赖范围。
- 预期结果：实机和受控结果分列，未取得相应真实样本时保留缺口。未执行、已验证不支持、失败和通过可独立辨认，进程退出码或握手成功不能代签其他阶段。按观测依据区分配置可解、需通用兼容修正和需评估原生驱动的差距，证据不足时注明。无厂商专项实现或生产变更，无凭据、私人路径、会话 ID、对话正文或原始报文泄漏。
