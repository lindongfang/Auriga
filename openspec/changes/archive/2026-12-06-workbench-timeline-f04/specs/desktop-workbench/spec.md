## ADDED Requirements

### Requirement: 零 innerHTML 块级 Markdown 与流式词法着色渲染器

桌面工作台组件层 SHALL 提供纯 AST/Token 驱动、严格零 `innerHTML` 的块级 Markdown 与流式代码块词法着色渲染器，支持 CRLF 归一化、流式未闭合代码块围栏、多语言族词法高亮、一键复制代码及危险协议链接纯文本降级。

#### Scenario: CRLF 归一化、流式未闭合代码块词法高亮与危险链接安全降级
- **WHEN** 渲染器接收包含 CRLF（`\r\n`）换行、标题/列表/引用/行内代码、流式尚未闭合的 fenced 代码块（涵盖 Shell 含 URL `#` 片段、CSS 含 `#hex` 色值、Python 与 Rust/TypeScript），以及 `javascript:`/`data:`/`vbscript:`/`file:` 等危险协议链接的不可信文本
- **THEN** 渲染器 MUST 先执行 CRLF 归一化并将正文与代码全部以结构化 SolidJS 节点渲染（严禁任何 `innerHTML` / 原始 HTML 注入）
- **AND** 流式未闭合代码块 MUST 即时识别围栏语言、保持高亮渲染并展示流式输出中指示，且提供一键复制代码按钮
- **AND** Shell 仅将行首或空白后的 `#` 识别为注释（URL 中 `#fragment` 不误判为注释），CSS `#hex` 色值 MUST 着色为字面量而非注释，仅 `http(s)://` 链接保留受控外链，危险协议链接一律降级为不可点击纯文本

### Requirement: 主子共用结构化时间线、4 档过程展示密度与提问审批清单变更卡片套件

桌面工作台 `src/components/timeline/` 原语层 MUST 在绝对不反向导入任何 `src/workbench/*` 模块的前提下，提供主会话与子 Agent 1:1 共用的结构化时间线渲染器，落地 `expanded` / `all` / `compact` / `zen` 4 档过程展示密度过滤、只读任务清单卡、本轮文件变更卡、多题左右翻页提问卡、双形态权限审批卡及非对称消息气泡操作。

#### Scenario: 4 档过程展示密度过滤与专注模式保底可见规则
- **WHEN** 共用时间线渲染器分别以 `expanded`、`all`（标准）、`compact`（精简）与 `zen`（专注）四种展示密度渲染包含思考块、只读工具组、常规工具调用、只读任务清单、子 Agent 委派、文件变更、运行中/失败工具及待决审批与待决提问的时间线
- **THEN** `expanded` MUST 默认展开思考块、只读工具组、任务清单、常规工具输出与子代理面板；`all` MUST 将连续只读探索工具合并为默认折叠摘要组并对常规工具输出施加 `196px` 封顶与按需 `auriga-blob` 分片拉取全文能力；`compact` MUST 将连续已完成可折叠中间活动收敛为单行「已执行 N 步工作流」折叠条
- **AND** `zen` MUST 隐藏中间思考/工具/变更/用量卡片与被同轮后续回复取代的中间助手消息，但待决审批、待决提问、带待决冒泡门禁的子代理、运行中与失败工具调用及错误提示条目（含错误状态工具或失败 `unknown` 提示）在 `zen` 模式下 MUST 永不隐藏

#### Scenario: 多题左右翻页 `ElicitationCard` 推荐预选计数隔离、自由取消与终态锁定回显
- **WHEN** 渲染多子题结构化提问卡 `ElicitationCard`（含 `recommended` 默认预选项与 `allowCustomInput` 门控）并执行切题、取消选中最后一项、填写补充说明及提交或跳过裁决
- **THEN** 卡片 MUST 严格区分「推荐预选」与「已确认」进度计数，支持顶部题号 Tab 与底部上一题/下一题左右翻页，单选与多选点击已选项时 MUST 允许自由取消最后一项，且自定义补充说明输入与提交载荷 MUST 受 `allowCustomInput` 严格门控
- **AND** 提交或跳过成功后卡片 MUST 立即终态锁定，并提供「全部对照 / 左右翻看」两种只读模式完整回显每道题干、所选答案及自定义补充说明（跳过态明确标识已跳过）

#### Scenario: 双形态 `ApprovalCard`、只读 `PlanChecklistCard`、`TurnFileChangesCard` 与气泡非对称操作
- **WHEN** 时间线渲染命令/补丁双形态 `ApprovalCard`、`PlanChecklistCard`、`TurnFileChangesCard`、`SubagentDelegationCard` 及带能力门控的用户/助手气泡
- **THEN** `ApprovalCard` MUST 区分命令与补丁预览形态、100% 依据服务端 `options` 动态渲染按钮并保留显式「取消本轮」分支，子代理冒泡审批 MUST 标注来源并提供跳转查看子 Agent；`PlanChecklistCard` MUST 保持纯单向只读且禁止任何假勾选控件；`TurnFileChangesCard` MUST 展示文件增删统计并触发点击审阅回调；`SubagentDelegationCard` 折叠态 MUST 同步呈现子代理待审/待答/运行冒泡计数徽章并在展开后 1:1 复用共用时间线渲染器
- **AND** 用户气泡 MUST 保留 `cancelled_queued`「已取消（未派发）」徽章并按 `supportsRevert` 门控「重新编辑」（二次确认明确声明仅回退对话、不改动磁盘文件）；已完成助手气泡 MUST 展示模型（取自会话 `model` 或条目可选覆盖）与同轮 `TurnUsage` 统计（可选运行时耗时仅在提供时展示，且 `zen` 模式下隐藏非必要的 `TurnUsage` 遥测卡片/统计）、按 `supportsFork` 门控单条 `Fork` 并保留 `RawInspector` 原始载荷检查入口

### Requirement: 会话顶栏工作区拓扑胶囊、顶部唯一待介入聚合提醒条与冷历史锚点分页画布

桌面工作台 `src/workbench/conversation/` 画布容器层 SHALL 连接多节点会话状态存储，提供会话顶栏与工作区拓扑详情弹层、对话区顶部唯一待介入聚合提醒条、顶部向上分页滚动锚点保持与底部悬浮「最新输出」回底胶囊，并在 `chromium` 与 `webkit` 双内核（含 `390x600` 窄视口）下保持零溢出与零控制台错误。

#### Scenario: 顶栏工作区拓扑与密度切换、顶部唯一提醒条定位与冷历史滚动锚点保真
- **WHEN** 用户在对话画布中点击顶栏工作区胶囊打开拓扑详情与 Fork 入口、切换 4 档展示模式并使用 `Esc` 关闭弹层、在顶部唯一聚合提醒条通过 `◀ / ▶` 切换未决提问/待审并点击「定位处理」、或在长对话中点击顶部「加载更早历史轮次」及底部「最新输出」回底胶囊
- **THEN** 顶栏弹层 MUST 接入全局 LIFO `Escape` 焦点栈优先逐层收起；顶部待介入提醒条 MUST 聚合主会话与嵌套子/孙会话全部待提问与待审批计数（绝不提供高危盲批按钮），点击「定位处理」后 MUST 自动展开目标祖先子代理链、平滑滚动至目标卡片并施加高亮闪烁
- **AND** 向上加载更早历史轮次插入时间线顶部后 MUST 计算高度差并保持当前阅读滚动锚点不跳动，全部交互在 `390x600` 窄视口及 `chromium` + `webkit` 双内核下零水平/垂直溢出且无未捕获错误
