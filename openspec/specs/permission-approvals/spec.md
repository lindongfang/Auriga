# permission-approvals Specification

## Purpose

定义 Auriga 严格权限审批的对外可观察行为契约，涵盖下行 ACP `PermissionOption` 与精确 `optionId` 的原样透传、仅限持有会话写令牌连接触发的多端先到唯一裁决、伪造选项与越权来源拒斥、原子记录不含敏感正文的审批来源最小审计，以及会话取消或宿主停机时未决审批一律失败关闭原则。

## Requirements

### Requirement: 严格权限审批原样透传、先到唯一裁决与失败关闭

受管 Harness 发起反向权限审批时，宿主 MUST 通过唯一根 `SessionActor` 同步零丢项登记并透传原始选项（ACP `PermissionOption` 与 Codex 全量 `availableDecisions`，缺失兜底 4 项），仅附薄 `kind` 归类并在回写时词法无损盲透传原始决策 JSON；严格履行写令牌鉴权、先到唯一生效、伪造拒绝与取消/停机失败关闭。

#### Scenario: 多端并发抢批先到唯一生效、原样透传 optionId 与伪造选项拒绝

- **WHEN** 受管 Harness 发起带多个自定义 `optionId` 与扩展属性的权限审批请求，先有客户端提交伪造的 `optionId`，随后两个已授权客户端并发提交不同的合法裁决，最后有本机管理范围连接尝试审批时
- **THEN** 伪造 `optionId` 请求 MUST 被拒绝且不消费该审批；先到合法客户端 MUST 唯一生效并将精确匹配的 `optionId` 原样回送给 Harness，后到抢批客户端 MUST 收到失败错误且 Harness 仅收到一次响应；本机管理范围连接的审批请求 MUST 返回未授权错误

#### Scenario: 原生 `availableDecisions` 动态全量投影、未知规则盲透传与缺失安全兜底

- **WHEN** 原生 Codex 插件依次发起：（1）携带 `availableDecisions`（含多条标准决策及携带超大整数或嵌套规则的未知自定义规则对象）的审批请求，客户端选中该未知自定义规则选项提交裁决；（2）未携带 `availableDecisions` 字段的旧版服务端审批请求时
- **THEN** 场景（1）审批卡片 MUST 零丢项完整呈现全部 `availableDecisions` 项（含薄 `kind` 归类），回写至底层 `codex app-server` 的 JSON MUST 按原始规则对象与精确大整数字面量词法原样盲透传；场景（2）MUST 安全兜底生成完整 4 项标准选项（`accept`、`acceptForSession`、`decline`、`cancel`）并正常回写选定项

#### Scenario: 子 Agent 委派后 0ms 瞬时并发审批不丢单与父取消连带关闭

- **WHEN** 主会话在同一个输出批次委派子 Agent 后零毫秒间隔立即连续发出子会话权限审批请求（与主会话或另一子会话并发存在），客户端并发抢批其中一条并随后对根主会话发起取消时
- **THEN** 全部子会话审批 MUST 经唯一根 `SessionActor` 零丢单登记并携带各自 `subagentSessionId` 推送审批卡片；并发抢批仅最先到达者唯一生效并精准回送对应子请求；根主会话取消后其余未决子审批 MUST 立即自动失败关闭回送取消裁决

#### Scenario: 会话取消或宿主停机时未决审批自动失败关闭

- **WHEN** 存在未决权限审批时分别执行会话取消指令以及触发宿主确定性停机流程时
- **THEN** 全部未决审批 MUST 立即向 Harness 回送取消裁决并更新审批卡片为已终止状态，绝不默认授予任何工具执行权限

### Requirement: 审批来源最小审计持久化与敏感正文脱敏

每次有效权限审批裁决在向受管 Harness 回送结果之前，宿主 MUST 先通过控制面存储原子持久化最小审计记录，且仅记录主会话标识、可选归属子会话标识（`subagentSessionId`）、审批标识、裁决结果、选定 `optionId`、来源通道类别、来源身份标识（如本机桌面或已配对设备标识）与裁决时间戳；控制面审计表与结构化日志中 MUST 严禁出现提示词正文、工具输入参数、工具输出正文或敏感密钥。

#### Scenario: 审批裁决先落库最小审计且绝不含敏感正文

- **WHEN** 携带预设敏感提示词与工具参数秘文样本的主会话及子会话触发权限审批并完成选定授权后，检查控制面数据库审计表及宿主日志文件时
- **THEN** 控制面数据库 MUST 持久保存该次审批的主会话标识、可选子会话标识、来源通道、设备或本机身份标识及选定 `optionId`，且审计记录与日志文件中 MUST 零出现提示词或工具参数秘文样本
