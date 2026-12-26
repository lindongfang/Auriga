# Tests

## 共用执行条件与真实边界

- HDBG-001 至 HDBG-010 全部必验，主归属为 `acp-driver`。本批按[提案](proposal.md)核对四项成功判据，复用[驱动套件](../../../testing/suites/acp-driver/tests.md)中 ACP-006、ACP-019、ACP-077 和 HAPI-012 的相关断言，保留原编号和范围。按[设计对照表](design.md#出站启动参数与线缆-json-对照表)核对进程实收数据。
- 基线为 `08422674e58501ac63599b0e24ec42cbba7a865f`。`testing/runs/backend-baseline/results.txt` 只提供已有测试的对照。开发者先在生产代码未改时加入回归，分别复现运行库、ACP 和 Codex 的泄漏，另行跑通字节、进程和请求对照，补齐握手及辅助调用基线。保留失败用例名、类别和计数。修复后使用同一输入、构建特性和预期重跑。独立验收以同一干净受测提交为准，核实基线与受测版测试差异。
- 仅用合成数据。给每个敏感字段放入不同的可检索标记，覆盖大小写规范化、转义、前后空白、多字节文本及超过 `2^53` 的整数。先检查样本确实进入对应字段。对每个受测类型本身、实际父对象和 `Option`、`Result` 或集合嵌套分别用 `{:?}` 和 `{:#?}` 格式化。按允许的类别、开关、长度和数量正向断言，再检查所有标记均不可见。用相同结构与长度、不同内容的样本排查只遮蔽部分值的情况。公开原文访问器单独核对。
- 含标记的数据和失败输出只在隔离测试中比较。断言失败只报告用例、字段类别和计数，禁止打印左右值、整个对象、原始错误、实收报文、环境或敏感路径。检查失败和成功两次的标准输出、标准错误及测试生成的诊断，禁止将标记写进日志或快照。受管夹具的临时收发记录只含合成输入，用后清理。仅在 `testing/runs/redact-harness-debug-output/` 留存脱敏证据。
- 在仓库根目录按 [README](../../../README.md#快速开始) 准备工具链。下列 `redact` 过滤须命中新增回归，逐个核对测试名及执行数。受管用例按[一致性指南](../../../testing/guides/driver-conformance.md)构建本工作树的两个测试程序和宿主，使用同一独占构建目录。按用例隔离工作区、数据目录、登录环境快照和进程登记，必要时使用动态本机端口。成功、失败、取消及超时后都要关闭句柄、排空后台任务，核对本次进程在系统及受管登记中均归零，再清理本次临时目录。
- HDBG-006 至 HDBG-008 共用 `cargo test --locked -p auriga-node --test mock_acp_harness --test mock_codex_app_server --test driver_conformance -- --test-threads=2 --nocapture`。真实链路覆盖宿主适配器、运行库、协议编解码、平台进程管理和标准输入输出。仅驱动对端为受管测试程序。核对原有七项及新增实收断言，夹具待机、零匹配和跳过均不计通过。按连接检查未过滤的完整消息序列，包括握手、通知、辅助请求和无方法名的回复。动态编号按同次实测绑定验证，禁止删掉整个字段再比较。
- Windows、macOS、Linux 分别记录受测提交、系统、工具链、命令、特性、实际执行数、退出码和逐例证据。缺少环境或证据记 `not-run`，失败记 `failed`，必验项部分覆盖不得通过。按[缓存判据](../../../docs/architecture/backend/harness.md#插件的缓存影响判定)对照原生输入和进程行为。真实厂商验证沿用[独立专项](../../../docs/plans/backend-refactor/overview.md#专项验证)，本批禁止调用真实账号或付费模型，实机结果单列 `not-run`，不推断模型缓存命中率。

## 需求关联

| 来源文档 | 章节 | 成功判据 | 用例 |
| --- | --- | --- | --- |
| proposal.md | Success Criteria | SC1 | HDBG-001、HDBG-006 |
| proposal.md | Success Criteria | SC2 | HDBG-002、HDBG-003、HDBG-004、HDBG-005、HDBG-009 |
| proposal.md | Success Criteria | SC3 | HDBG-001、HDBG-002、HDBG-003、HDBG-004、HDBG-005、HDBG-006、HDBG-007、HDBG-008 |
| proposal.md | Success Criteria | SC4 | HDBG-006、HDBG-007、HDBG-008、HDBG-009、HDBG-010 |

## Cases

### HDBG-001 启动命令、注册表与嵌套输出

- 用例级别：L1
- 操作步骤：运行 `cargo test --locked -p auriga-harness-runtime --lib redact`。用 `HarnessCommandSpec` 分别构造空配置、独立程序和带展示路径的配置。区分程序路径、展示路径、固定前缀、多段参数、环境键和值。向 `HarnessRegistryConfig` 登记两项并按同一键替换一项，单独格式化命令及注册表并检查嵌套输出。格式化前后分别对照 `get`、`keys`、`effective_args` 与 `display_program_path`。
- 预期结果：只出现固定类别、准确的前缀数、参数数、环境项数、展示路径存在性或登记数。空值和多项可区分，任何注册键、路径和参数片段均不可见。原有注册、替换和展示回退语义保持，固定前缀在前，空参数、空格及非 ASCII 参数逐项原样保留。

### HDBG-002 ACP 请求、更新和原生审批

- 用例级别：L1/L3
- 操作步骤：运行 `cargo test --locked -p auriga-harness-protocol --lib redact`。覆盖初始化和配置发现、会话创建与恢复、`SessionPromptParams`、`AcpUpdateEvent`、`AcpPermissionParams`、审批请求及选择和取消结果。分别提供 v1 工具调用、v2 标题与主体、选项原文、工具输入输出、工作目录、模型与模式、会话标识、未知扩展键与嵌套值。用固定的独立期望字节对照格式化前后实际序列化结果，再执行 `cargo test --locked -p auriga-harness-protocol --test acp_driver_integration -- ACP-006`。
- 预期结果：两种格式均只含安全摘要，内层值单独打印时同样脱敏。宏生成类型显示实际扩展数量，空扩展不丢类型。原始内容块的顺序、文本空白、转义、扩展内部空白、选项类型和大整数词法逐字节不变。本地更新标志不进入报文。ACP-006 实际执行并通过。

### HDBG-003 Codex 原生条目、通知与审批

- 用例级别：L1/L3
- 操作步骤：运行 `cargo test --locked -p auriga-harness-protocol --lib redact`。覆盖初始化、模型列表、线程与回合参数、`TurnStartParams` 的结构化输入和扩展、`CodexThreadItem` 各变体、文件变更、计划、协作状态、审批元数据、请求与未知决策。经通知解析入口检查增量、条目、计划、差异、错误及未知方法。为线程、回合、条目、状态表键、未知类型、命令、推理、检索词和路径分别设标记。对可编码的输入和决策使用独立期望字节比较格式化前后输出。
  分别构造 `CodexReviewTarget` 的 `UncommittedChanges`、`BaseBranch`、`Commit`（标题有值及缺省）和 `Custom`，逐一装入 `ReviewStartParams`。为 `branch`、`sha`、`title`、`instructions`、`threadId`、扩展键和值放入互不相同的标记，指令包含空白和转义。对目标本身、请求本身及各自的 `Option` 或集合嵌套逐一执行 `{:?}` 和 `{:#?}`。格式化前后读取原字段，分别将目标及 `delivery = Some("inline")` 的完整参数序列化，与逐样本手写的预期字节比较，禁止用被测编码器生成期望。另以独立的 `delivery` 标记仅做离线格式化检查。
- 预期结果：单体及嵌套均不暴露标记或原始标识。保留已知变体、安全计数、计划说明存在性和原有遮蔽提示。未知方法、条目、协作归属、配置与原始决策仍可从相应字段读取。原生块顺序、空白、转义、扩展键值及大整数词法与基线及独立期望一致。
  四类审查目标的调试输出可区分变体，`Custom` 保留 `[REDACTED]`，请求及嵌套均不展开敏感字段。`review/start` 的目标类型依次为 `uncommittedChanges`、`baseBranch`、`commit`、`custom`。分支、提交哈希、可选标题及指令原文逐项不变，缺省标题时省略 `title`。各组参数按 `threadId`、`target`、`delivery`、扩展字段的顺序编码，均含 `"delivery":"inline"`，完整字节与独立期望及基线一致。

### HDBG-004 双轨提问、授权链接与中立传输容器

- 用例级别：L1/L3
- 操作步骤：运行 `cargo test --locked -p auriga-harness-protocol --lib redact` 及 `cargo test --locked -p auriga-harness-protocol --lib acp_url_empty_and_message_only_fallback`。分别检查两轨提问原始参数、题干、选项、答案、备注、提交与取消、未知反向请求通知及含原始载荷的 `TaggedInboundFrame` 事件、控制响应、反向请求与取消。为合法 HTTPS 链接的主机、路径、查询和片段分别设标记，另测回环 HTTP 和被拒绝的外部 HTTP。核对 `ValidatedExternalAuthUrl` 本身、`AcpElicitationParseOutcome`、上层授权载荷、`BlockedUrlAuthNotice` 和授权访问器，全程不打开链接。
- 预期结果：调试输出保留类型或变体，隐藏全部标识、正文、链接及各组成部分，包括规范化后的域名和截断前后的路径。将旧测试中要求调试输出包含源站的断言改为检查安全类别与源站、路径均不可见。`as_str` 和原有展示访问器仍按既有规则返回原文、来源、主机、路径与查询标志。无效链接仍返回规定原因码。提问回答及取消仍按原协议映射。

### HDBG-005 入站信封、公开错误链与标准错误摘要

- 用例级别：L1/L3/L5
- 操作步骤：用 `cargo test --locked -p auriga-harness-protocol --lib redact` 和 `cargo test --locked -p auriga-harness-protocol --test acp_driver_integration -- ACP-031`。经两轨实际解析入口分别输入成功、错误、通知、反向请求和畸形帧。检查字符串、正负整数请求编号、`RpcCorrelationId`、原生错误对象及父信封。通过 ACP 生产错误映射、Codex RPC 与回合错误转换、`TransportDiagnostics` 实测错误链。注入含标记和控制字符的超长错误与分块标准错误，覆盖空输入、超过 4 KiB 后尾部有效分类及无风险普通文本。逐层检查 `Display`、两种 `Debug`、存在的 `source()` 与公开摘要。
- 预期结果：原始信封字段仍能正确关联，格式化不带方法、编号、结果、原始错误、数据或控制字符注入。公开错误保留不支持、非法载荷、鉴权、限流、配额、策略限制或普通错误的既有分类。`-32601` 不被风险词改判，普通文本不误报。标准错误尾部诊断有界，仅产生既有安全摘要。ACP-031 确实执行，失败路径无额外请求或敏感回显。

### HDBG-006 受管程序实收启动参数、环境与输入字节

- 用例级别：L5
- 操作步骤：执行共用受管测试。除默认两轨外，增加独立的声明式 ACP 样本，将固定前缀、空参数、含空格及多字节参数、同名环境覆写和独立透传值传给受管程序。把 `AURIGA_LOCAL_IPC_ENDPOINT` 合成值交给 `LoginEnvSnapshot::from_filtered_map`。对相同配置分别执行未格式化和先格式化两组隔离操作，使用夹具在子进程内核对实际参数、选定环境和收到的输入。对两轨带首尾空白、换行和非 ASCII 字符的提示，按原始输入块字节比较。另用协议客户端向受管程序发送含扩展与大整数的结构化块，以实收原始片段比较，不经 JSON 值重建。此断言可并入 HDBG-002 的 ACP-006 并在其测试目标执行。
- 预期结果：默认 ACP 参数为空，Codex 仅 `app-server --stdio`。声明式样本按原顺序逐项一致，展示路径不替换实际程序。指定的环境覆写生效，其他样本原样透传，本机通信线索消失，宿主环境未修改。两组各自只执行同一组操作一次。参数、请求数、输入块和扩展字节与修复前一致，无额外调优参数、正文包装或探测。夹具仅报告差异类别和计数。

### HDBG-007 冷启动、原生恢复及不支持路径

- 用例级别：L6
- 操作步骤：执行两轨 `routing_capabilities_and_restore` 和 `detects_false_resume_claim`。先读静态能力并尝试异轨编号，再依次创建、首轮、释放、原生恢复、次轮、关闭。标准 ACP 分别协商仅续接、仅加载、均不支持和虚报两种能力，Codex 使用共享守护。对照修复前未过滤的消息，按进程统计 `initialize`、`initialized`、`model/list` 和 `thread/unsubscribe` 的适用次数、时序与目标，逐帧核对创建、恢复、两次输入及事件终态。
- 预期结果：冷态和异轨拒绝均零启动、零报文。每条实际连接只握手一次，Codex 随后发一次 `initialized`，其余辅助调用与同场景基线一致。ACP 三种普通配置合计回收六个进程，虚报组回收两个，Codex 恢复复用同一进程。成功组仅新建一次，按原会话或线程恢复，得到新的模型及权限观测值，两轮各完成一次。未改维度为 `null` 或省略，无配置回写、历史重放或隐式探测。无能力时明确拒绝且不发恢复请求，虚报时仅依次尝试一次续接和一次加载并检测到矛盾，不补建或跨轨重试。

### HDBG-008 审批回执、取消隔离与进程回收

- 用例级别：L6
- 操作步骤：执行两轨 `approval_selection_and_cancellation` 与 `cancel_isolated_from_sibling`。连续两次请求审批，先选择再取消，逐次核对请求编号、原始回复字节、提交回执和终态。另开 A、B 两会话，等 A 首个流式增量后取消 A，再让 B 完整发送一轮。核对启动参数、握手、全量请求、两条事件流和释放计数。补跑 `cargo test --locked -p auriga-harness-protocol --test codex_app_server_mux -- CMUX-004`。
- 预期结果：每轨审批只启动一个进程，有两份一一对应的提交回执。ACP 选择保留数字 `42`，Codex 短标识还原为含大整数和嵌套对象的原生决策，取消各自按方言回复。ACP 两会话分属两个进程，Codex 两线程共享一个进程。只对 A 发送一次 `session/cancel` 或 `turn/interrupt`，A 仅一次取消终态，B 正常完成，无串流、重启、重发或覆写。两轨全部回收，CMUX-004 实际执行并通过。

### HDBG-009 宿主配置、缓存与诊断回归

- 用例级别：L6
- 操作步骤：运行 `cargo test --locked -p auriga-node --test mock_acp_harness --test mock_codex_app_server --test driver_model_permission_switch --test standard_acp_interop --test codex_app_server_interop --test harness_governance_d1_d11_e2e --test elicitation_barrier_e2e -- acp_057_ acp_058_ acp_061_ acp_resume_and_load issue_426_ d2_d3_ d4_d5_d7_ acp_036_ acp_052_ d10b_url_mode codex_subagent_diagnostic --test-threads=1`。从宿主请求经实际驱动到受管程序，按测试名核对并发探测、只读浏览、单项修改、恢复、静默、换代及子会话诊断的实际请求、启动与事件。
- 预期结果：同代并发探测合并，失败遵循冷却，探针只握手并回收，目录和其他连接的观测不变成当前覆写。浏览无额外唤醒，明确修改只影响对应维度，恢复不回灌。静默提示不杀健康进程，无关变化不重启，换代不串会话。授权及未知方法诊断保持正确归属和安全分类，不泄漏输入、参数或完整链接。

### HDBG-010 独立驱动、旧消费者与工程边界

- 用例级别：L3/L5
- 操作步骤：运行 `cargo test --locked -p auriga-harness-api --test privacy`、`cargo run --locked -p auriga-harness-api --example independent`、`cargo run --locked -p auriga-harness-runtime --example registered`、`cargo test --locked -p auriga-platform --features test-support --test supervision` 和 `cargo test --locked -p auriga-node --test workspace_dependency_rules --test node_layer_rules --test harness_governance_rules`。另在三个隔离的工作区外临时 Cargo 项目中，分别以路径依赖编译原最小驱动示例、独立协议客户端和注册表示例。协议消费者从公开入口构造 `SessionPromptParams` 及 `TurnStartParams`，调用原 `Debug`、克隆和相等比较，检查 `SessionSetModeResult` 与 `ModelListParams` 的默认构造。注册表示例依赖接口包与运行库。逐个以默认及关闭路径依赖默认特性两种配置执行 `cargo check --offline --manifest-path <临时清单>`，核对 `cargo tree --offline --manifest-path <临时清单> -e normal` 和公开重导出。按[工程入口](../../../README.md#快速开始)逐平台核对 `npm run check:spec`、`npm run build:rust`、`npm run check:rust`、`npm run check:web` 及 `cargo deny check` 的证据。
- 预期结果：两项接口隐私测试及两个示例实际成功，独立驱动保留附件边界、原生回复和释放行为。监督测试执行有效父用例并回收子进程。外部工程无需测试特性或工作区特性合并即可编译。保持 12 个 Rust 包、公开字段及已有特征，生产依赖方向与锁文件不变，未引入新依赖。分层、驱动治理、真实构建、三平台测试、协议契约、Chromium 与 WebKit 检查均通过，安全及供应链证据单列。
