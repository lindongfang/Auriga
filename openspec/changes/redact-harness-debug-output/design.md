# Design

## Context

[提案](proposal.md)对应联合方案第 1 步。基线 `08422674` 的两套可扩展结构宏把调用处的 `derive(Debug)` 用在含 `RawValue` 和 `extra` 的结构上。格式化会递归打印所有内容，外层已有的局部遮蔽保护不了单独打印的内层值。`HarnessRegistryConfig` 还会把映射键和整份 `HarnessCommandSpec` 展开。已有隐私测试只覆盖部分类型。

## Goals / Non-Goals

只在格式化边界输出有限的结构信息。保留正常传参、原文访问、对外安全分类和诊断展示接口。沿用 [Harness 管控原则](../../../docs/architecture/backend/harness.md)和[运行与质量基线](../../../docs/architecture/operations.md#22-脱敏)。不新增日志采集、协议请求、原始数据副本或调试开关。不接触账号或模型服务，不测算实际缓存命中率。

## Decisions

### 格式化与传输分离

- 对 [ACP](../../../crates/harness-protocol/src/engines/acp/protocol.rs) 和 [Codex](../../../crates/harness-protocol/src/engines/codex_app_server/protocol.rs) 两套原生可扩展类型，在各自结构生成处统一实现 `Debug`。默认仅写静态类型名和扩展数量，保留 `Default` 等既有实现，序列化、相等性和解析逻辑不动。即使新增扩展键也不遍历内容。
- 单独核对宏外的初始化、配置发现、请求标识、入站信封、原生错误、审批决策、提问与通知，包括 `CodexThreadItem`、文件变更、计划、反向请求、授权链接和中立传输容器。只保留固定变体、必要的长度、数量、存在性及已知枚举。既有安全摘要和分类断言继续有效，任意标识、方法名、原始错误、URL 的域名与路径都不进入调试输出。保留授权展示访问器和既有对外错误类别，检查生产映射、标准错误摘要和错误链。通用库的裸 `String`、`RawValue` 或调用者显式取出的原文不受本地类型的格式化实现控制。
- `CodexReviewTarget` 有独立的手写格式化实现。即使外层 `ReviewStartParams` 不展开目标，单独打印仍可能泄漏用户输入。只区分 `UncommittedChanges`、`BaseBranch`、`Commit` 和 `Custom`，不展开分支、提交哈希、标题或指令，保留 `Custom` 的 `[REDACTED]`。按 HDBG-003 分别检查目标、父请求和多层嵌套的普通与多行输出。独立比对原字段及目标和请求的完整编码，覆盖标题存在与缺省，不改变[目标映射](../../../crates/harness-runtime/src/harness_adapter/drivers/codex/approvals.rs)和[原生交付方式](../../../crates/harness-runtime/src/harness_adapter/drivers/codex/session.rs)。
- [运行库](../../../crates/harness-runtime/src/harness_adapter/mod.rs)仅汇总固定前缀、参数、环境项与登记项的数量和展示路径存在性。禁止遍历注册键或格式化 `OsString`。原有 `effective_args`、环境过滤、查询和路径选择保持不变。
- 使用显式安全字段可避免在生成完整敏感字符串后再猜测敏感词，也无需变更公开字段类型、所有权或特征约束。测试只回报断言类别和计数。合成数据中的空白、未知扩展和 `2^53` 以上整数按原始字节比对，不经浮点数解析后重建。

### 跨包验证

先在未改生产代码的版本运行新增回归，分别复现协议和运行库的泄漏。以同一批输入固定独立的期望字节与受控进程实收结果，再重复运行。用 [Node 一致性夹具](../../../crates/node/tests/driver_conformance/mod.rs)复用真实启动、收发和回收路径，独立断言握手与辅助调用的数量，避免仅依赖过滤辅助方法后的业务比较。新增环境与参数样本限测试进程，按受管进程接口传递，禁止改宿主全局环境。临时目录与进程按既有夹具回收。详细输出仅留脱敏统计。

子进程实收报文和宿主消费的事件分别核对。按未改生产代码的受管基线，标准 ACP 默认回复含三个有序增量。Codex 启动回执和 `turn/started` 各产生一次相同编号的开始事件，回复中的进程号取自同次启动记录。分别检查审批前后、取消和兄弟回合的事件类型、内容、根会话归属与终态。关闭句柄后限时读到发送端关闭，出现任何多余事件均失败。以丢失中段、重复终态和迟到增量为负例。

敏感值的正向和反向检查均使用固定类别消息。布尔比较失败时不回显表达式、左右值或原始错误。另在隔离副本触发失败，核实失败输出与编译后断言消息。开发编译诊断只保留错误类别和源码位置，去除编译器回显的合成样本。

## 出站启动参数与线缆 JSON 对照表

下表以受控夹具为例。`W`、`S`、`T`、`P` 分别代表隔离工作目录、原生会话、线程和同一次用户输入。

| 交互阶段 | 出站启动参数 / 线缆 JSON 载荷 | Observed / Override 隔离与零隐式覆写核验 |
|---|---|---|
| 启动 | ACP 测试程序 `[]`，Codex `["app-server","--stdio"]`。另用声明式 ACP 合成配置核对固定前缀在前、自定义参数在后 | 核对有效环境、显式测试覆盖与内部 IPC 线索剥离，不追加调优参数，不记录值 |
| 握手 | ACP `initialize` 按协商版本，Codex `initialize` 后 `initialized` | 比对同一夹具的握手和辅助方法次数，格式化不引发探测 |
| 创建 | `session/new {"cwd":"W","mcpServers":[]}` 或 `thread/start {"cwd":"W"}` | 没有显式初始配置时不注入模型、权限、推理或沙箱设置 |
| 两轮输入 | `session/prompt {"sessionId":"S","prompt":[{"type":"text","text":"P"}]}` 或 `turn/start {"threadId":"T","input":[{"type":"text","text":"P"}]}` | 两轮分别对照用户原文，另核对结构化块和扩展字节。未改项为 `null` 或省略 |
| 原生审查 | `review/start {"threadId":"T","target":{"type":"baseBranch","branch":"B"},"delivery":"inline"}`，另核对未提交更改、指定提交和自定义指令 | 对照手写期望字节，保留分支、提交哈希、可选标题和指令原文，缺省标题时省略 `title`。仅离线编码，无额外审查请求 |
| 释放与恢复 | ACP `session/resume` 或 `session/load` 仅含 `sessionId`、`cwd` 和空 `mcpServers`。Codex `thread/resume` 仅含 `threadId` 与 `cwd` | 原生返回配置仅更新观测，不在下轮回灌，不补建、不重放展示历史 |
| 审批与取消 | 保留请求标识、ACP 数字选项与 Codex 未知决策原文。分别发送 `session/cancel` 或 `turn/interrupt` | 提交回执对应原请求，取消只影响目标会话，兄弟回合完成 |

## Risks / Trade-offs

- [只保护外层或只检查常规格式] → 单体、嵌套、普通与多行均查，同时验证分类存在。直接检查生产错误映射和诊断，避免测试伪造一条安全错误。
- [丢失原始字段也能使标记消失] → 正向比对实收参数与编码字节，再反查格式化结果。失败信息不回显输入。
- [共享目录混用旧程序] → 同一工作树编译测试及两个受管程序，核对进程退出、请求顺序与实际执行数。区分不同平台、受控程序和真实厂商驱动。

## Migration Plan

本批以两包格式化和直接回归作为同一回退单元，无数据库、环境或接口迁移。若发生兼容性或行为偏差，暂停后续依赖步骤，保留禁止泄漏的断言与安全输出，撤回产生偏差的改动并重跑相同输入。不得通过恢复敏感输出、重试未知请求或清理用户数据回退。
