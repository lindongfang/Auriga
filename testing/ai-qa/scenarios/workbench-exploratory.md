# Auriga Desktop Workbench — AI 探索性交互与视觉验收剧本（v1.0）

> **对齐基线**：`main`（`b268e2d`，含 F-02~F-07、FE-01、CLN-01、`#350/#370`、`#360/#371`、`#361/#372`）
> **适用目标**：`clients/apps/desktop-workbench`（Web Mock 预览或本地真实 Host 联调模式）
> **视觉基准**：`.agents/skills/design-system/SKILL.md` & `docs/prototypes/auriga_agent.html`
> **功能基准**：`openspec/specs/desktop-workbench/spec.md`
> **执行方式**：由挂载 Playwright MCP 的独立 QA Agent 按 `.agents/skills/ai-ui-qa/SKILL.md` 逐条执行；每个剧本必须产出可复现证据，严禁仅靠读代码推断结论。

---

## 全局不变量（任一剧本触发即判失败）

1. **零未捕获异常**：全程不得出现未预期的 `console.error`、`pageerror` 或未处理的 Promise rejection。
2. **零布局失控**：在 `1024x700`、`1440x900`、`1920x1080` 三个视口下，根节点不得出现意外水平滚动条；文字不得与相邻图标/徽章重叠；弹窗不得超出视口导致确认按钮不可点。
3. **极简留白与清退项防回流**：
   - 左侧会话栏不得回流代码行数统计；
   - 顶部栏不得回流 Commit / PR 按钮；
   - 右侧检视面板不得回流文件数/子代理数冗余计数、文件丢弃（Discard）按钮或子代理独立停止按钮；
   - 设置中心与输入坞不得残留已物理清退的“并发池 / 熔断 / 预热脉冲 / 读池”文案或控件（对应 `FE-01` / `CLN-01`）。
4. **键盘焦点与 LIFO 退栈**：连续打开多层浮层（如弹窗 → 下拉菜单 / `@` 浮层）时，按 `Escape` 必须严格按后进先出逐层关闭，全部关闭后焦点可正常回到主工作区或输入坞，不陷入焦点黑洞。

---

## 剧本清单

### S1：三栏骨架、响应式断点与极简留白视觉基线
- **状态**：`[ ] 待探索` | **优先级**：`P0`
- **瞄准模块**：`src/workbench/layout/`、`src/workbench/DesktopWorkbenchApp.tsx`
- **探索操作**：
  1. 在 `1440x900` 下打开含多条消息、工具调用和右侧文件变更的活跃会话，检查三栏视觉比例与分割线层级。
  2. 将视口依次缩放到 `1024x700`（窄屏临界）和 `1920x1080`（宽屏），在窄屏下反复折叠/展开左侧导航树与右侧检视面板。
  3. 在设置中心切换外观/主题（若支持），重复检查边框对比度与留白呼吸感。
- **必须成立的不变量**：
  - 中栏对话区始终保底可读宽度，消息气泡与输入框不会被左右栏挤成竖条或溢出屏幕；
  - 侧栏折叠与展开平滑，展开/收起入口清晰且无双滚动条嵌套错位；
  - 对照 `design-system` 检查：留白密度克制、层级清晰、无多余装饰卡片或已清退元素回流。
- **必截屏节点**：`s1-1440-default.png`、`s1-1024-expanded.png`、`s1-1024-collapsed.png`、`s1-1920-wide.png`。

---

### S2：左侧三级导航树、多节点驱动过滤与外部会话懒加载
- **状态**：`[ ] 待探索` | **优先级**：`P0`
- **瞄准模块**：`src/workbench/sidebar/`、`src/workbench/modals/NewSessionModal.tsx`、`src/workbench/sidebar/DirectoryExternalSessions.tsx`
- **关联高风险变更**：`#350/#370`（多节点 `HarnessCapabilities` 跨节点串用与禁用驱动过滤）、`F-03`
- **探索操作**：
  1. 展开左侧「节点 → 工作目录 → 会话」三级树；在窄视口 `1024x700` 下打开侧栏过滤框输入关键字，先按一次 `Escape` 观察是清空/关闭过滤框还是误关外层抽屉。
  2. 分别从**本机节点**和**远程节点**点击「新建会话」弹窗，交替切换节点与 Harness（仅限 `codex`、`agy`、`pi`）：故意先选中一个本机可用但远程禁用的驱动，再切到远程节点。
  3. 从指定目录右侧「更多（`...`）」菜单点击「浏览 / 导入外部会话…」打开外部会话弹窗，选择驱动后打开一个外部只读会话预览，再切回正常会话，观察是否误产生本地持久化脏记录。
  4. 对同一会话连续做「重命名 → 取消弹窗重开（验证表单已重置）→ 右键菜单触发 Fork / 归档」。
- **必须成立的不变量**：
  - 跨节点切换时，新建会话弹窗的可用 Harness 列表、默认模型与权限能力严格绑定目标节点，绝不残留上一节点的 `HarnessCapabilities`，禁用驱动不可被选中或提交；
  - 外部会话仅按单驱动懒加载预览，不污染主会话树持久化状态；
  - 右键菜单在视口最底部会话项上打开时会自动向上翻转，不被视口底边裁切。
- **必截屏节点**：`s2-new-session-node-switch.png`、`s2-external-preview.png`、`s2-context-menu-bottom.png`。

---

### S3：弹性输入坞、`@` 文件引用浮层与跨会话草稿隔离
- **状态**：`[ ] 待探索` | **优先级**：`P0`
- **瞄准模块**：`src/workbench/composer/`、`src/workbench/workbench-store.ts`
- **关联高风险变更**：`F-02`（草稿租约隔离）、`F-05`（弹性输入坞与排队/转向）、`FE-01`
- **探索操作**：
  1. 在会话 A 输入一段多行文本并键入 `@` 触发 `AtMentionPopover`，用键盘上下键选中一个深层路径文件（或同名不同目录文件），观察芯片栏（`ComposerChipsBar`）与正文的同步关系；随后用 Backspace 删除该引用或点芯片上的移除按钮。
  2. 把窗口调窄到 `1024x700` 且输入 6 行以上长文本使输入坞撑高，再次在行尾输入 `@`，检查浮层是否被输入坞或顶部边界遮挡。
  3. 不发送会话 A 的草稿和附件芯片，直接高频切换到会话 B 输入另一段文本，再切回会话 A。
  4. 在运行中的会话里测试**排队发送**与**转向（Steer）**操作，并打开 `DriverForkPopover` 检查能力驱动的控件显隐（不支持某能力的驱动不得显示无效按钮）。
  5. 发送完成后立刻观察输入坞状态：草稿、引用芯片、附件租约是否彻底清空；尝试仅发空白字符看是否被拦截。
- **必须成立的不变量**：
  - `@` 浮层定位紧贴输入光标或输入坞上方，无固定偏移错位；同名文件能区分路径不产生歧义；
  - 会话 A 与 B 的文本草稿、附件芯片严格隔离，来回切换 5 次以上不串台、不丢失；
  - 发送成功后芯片与正文同步清零，不会残留上一轮引用。
- **必截屏节点**：`s3-at-popover-narrow.png`、`s3-chips-and-multiline.png`、`s3-running-queue-steer.png`。

---

### S4：提问卡、审批卡门禁与子代理待决状态冒泡
- **状态**：`[ ] 待探索` | **优先级**：`P0`
- **瞄准模块**：`src/workbench/conversation/PendingAttentionBar.tsx`、`src/components/timeline/ElicitationCard.tsx`、`ApprovalCard.tsx`、`SubagentDelegationCard.tsx`
- **关联高风险变更**：`F-02`（子代理门禁冒泡与折叠回退）、`F-04`
- **探索操作**：
  1. 进入含待处理**提问卡（Elicitation）**的会话：切换多个横向问题 Tab，测试单选/多选边界（尝试取消最后一项选中看是否锁死），提交后检查已提交摘要是否完整包含题干与答案。
  2. 进入含待处理**权限审批卡（Approval）**的会话：刻意在存在未决提问或未决审批时，尝试在底部输入坞强行发送新轮次消息。
  3. 展开长命令或补丁预览类高危审批卡，检查命令全文是否可读（不能被吸顶条死截断导致盲批），区分测试「拒绝（Reject）」与「取消（Cancel）」反馈。
  4. 折叠包含子代理待决审批的节点或离开该子代理视图，观察左侧会话状态徽章与顶部 `PendingAttentionBar` 是否正确冒泡待审批提醒，点击吸顶条能否一步跳回对应卡片。
- **必须成立的不变量**：
  - 存在挂起的提问或审批门禁时，系统不会误判会话为空闲，也不允许用户绕过门禁直接发新轮次导致状态撕裂；
  - 提问卡与审批卡的视觉层级和状态徽章语义清晰，不发生因果混淆；
  - 子会话被折叠时，其待决审批依然冒泡到父级入口，绝不“隐身卡死”。
- **必截屏节点**：`s4-attention-bar-and-elicitation.png`、`s4-approval-diff-preview.png`、`s4-subagent-bubble-badge.png`。

---

### S5：对话时间线、4 档过程密度与 GFM Markdown 表格渲染
- **状态**：`[ ] 待探索` | **优先级**：`P1`
- **瞄准模块**：`src/components/timeline/`、`src/components/markdown/`
- **关联高风险变更**：`#360/#371`（零 `innerHTML` 的 GFM 表格 AST 受控渲染）、`#361/#372`（4 档过程密度补齐）、`F-04`
- **探索操作**：
  1. 在包含思考块（`ReasoningBlock`）、只读工具组（`ReadOnlyToolGroup`）、写入工具卡（`ToolCallCard`）、计划清单（`PlanChecklistCard`）和变更文件卡（`TurnFileChangesCard`）的长对话中，依次切换全部 **4 档过程展示密度**。
  2. 重点检查包含 **GFM Markdown 表格**的消息：覆盖宽表格（6+ 列）、单元格含行内代码/长 URL/中英文混排、以及表格紧邻多行代码块的情况，检查是否撑爆对话气泡或破坏对齐。
  3. 在长工具输出或流式输出期间，手动向上滚动阅读历史消息，观察页面是否强行把滚动条抢回底部；确认“回到底部”悬浮按钮在需要时出现、到达底部时消失。
  4. 对比历史轮次的 `TurnFileChangesCard`：确认只读工具默认折叠、输出框有合理高度上限与独立滚动，不会把整个时间线拉到上万像素高。
- **必须成立的不变量**：
  - 4 档密度切换即时生效且不触发整页闪烁或滚动位置大幅跳变；
  - GFM 表格在窄屏 `1024x700` 下可局部横向滚动，不把整条消息或右侧栏顶出视口，且无原始 HTML 标签泄露渲染；
  - 代码块内含 URL 或 `//` 注释时无高亮误染、无断行吞字。
- **必截屏节点**：`s5-density-compare-min-vs-expanded.png`、`s5-gfm-table-narrow.png`、`s5-long-tool-and-scroll-btn.png`。

---

### S6：右侧检视面板、双栏 Split Diff 审阅与子 Agent 协同工作台
- **状态**：`[ ] 待探索` | **优先级**：`P1`
- **瞄准模块**：`src/workbench/inspector/`、`src/components/code/`
- **关联高风险变更**：`F-06`（右侧检视面板、`CodeReviewModal`、`SubagentWorkbenchModal`）
- **探索操作**：
  1. 在右侧 `InspectorPanel` 单击变更文件列表项（验证单击即开，无需双击），打开 `CodeReviewModal`。
  2. 在审阅弹窗内切换「只读源码视图」与「Split Diff 视图」，点击不同文件并在 `1024x700` 窄屏下检查双栏 Diff 的列宽、行号对齐与长行处理。
  3. 从右侧栏或时间线 `SubagentDelegationCard` 打开 `SubagentWorkbenchModal`，检查子 Agent 对话是否复用主时间线样式（含 Markdown 表格、工具卡片、补丁展示），并核查不存在误导性的“独立停止子代理”按钮。
  4. 连续执行「打开源码审阅弹窗 → 切到子 Agent 弹窗 → 按 `Escape` 关闭」，检查遮罩层层级与页面底层滚动锁定。
- **必须成立的不变量**：
  - 右侧面板保持精简窄栏，无文件丢弃（Discard）等越权破坏操作；
  - `CodeReviewModal` 切换文件响应及时，不显示上一个文件的残留 Diff；
  - 弹窗打开时背景时间线不可穿透滚动，关闭后原阅读滚动位置保持不变。
- **必截屏节点**：`s6-inspector-panel.png`、`s6-code-review-split-diff-1024.png`、`s6-subagent-workbench-modal.png`。

---

### S7：弹窗式设置中心、多节点权限边界与 `⌘K` 全局命令面板
- **状态**：`[ ] 待探索` | **优先级**：`P0`
- **瞄准模块**：`src/workbench/settings/`、`src/workbench/modals/CommandCenterModal.tsx`
- **关联高风险变更**：`#361/#372`（修复多节点远程会话覆盖设置本机管控权限 + 补齐快捷键/4 档密度/命令中心动作）、`F-07`、`FE-01`
- **探索操作**：
  1. **关键跨节点边界验证**：先选中一个**远程节点的会话**，再通过顶部入口或 `⌘K` 打开 `SettingsModal`；依次切到 `EnvironmentsTab`、`HarnessesTab`、`PolicyTab`、`AppearanceTab`、`ShortcutsTab`、`DiagnosticsTab`，重点检查在远程会话上下文中修改或查看权限管控设置时，是否错误覆写了本机节点策略或显示了错乱的目标节点归属。
  2. 检查设置中心导航顺序：环境节点在前、Harness 配置紧随其后且仅围绕 `codex` / `agy` / `pi`，无不支持的直连 SSH / 自定义 Base URL / 自定义密钥表单回流。
  3. 任意位置按 `⌘K`（Windows/Linux 按 `Ctrl+K`）唤起 `CommandCenterModal`：
     - 用关键字模糊搜索并执行“切换过程密度”“打开设置中心”“新建会话”“切换会话”等动作；
     - 在输入坞正聚焦且 `@` 浮层打开时按 `⌘K`，验证两个浮层不会叠在一起抢键盘上下键。
  4. 按 `ShortcutsTab` 中列出的快捷键逐一在主界面实测，核对文案标注的按键与实际生效行为完全一致。
- **必须成立的不变量**：
  - 远程会话上下文绝不串改本机节点的管控权限策略；
  - `⌘K` 与 `@` 浮层互斥，键盘上下导航与回车仅作用于最顶层浮层；
  - 所有弹窗关闭后，页面焦点自动回到合理位置且快捷键不失效。
- **必截屏节点**：`s7-settings-environments-harnesses.png`、`s7-settings-policy-remote-context.png`、`s7-command-center-open.png`。

---

### S8：归档只读锁、极端文案压力与误操作幂等性
- **状态**：`[ ] 待探索` | **优先级**：`P1`
- **瞄准模块**：`src/workbench/modals/ArchiveDeleteSessionModal.tsx`、`ConfirmDialog.tsx`、`RawInspectorDrawer.tsx`
- **探索操作**：
  1. 打开一个**已归档会话**：尝试在输入坞打字、粘贴、点击发送、点击历史审批/提问按钮或触发转向操作。
  2. 在 `ConfirmDialog` / `NewSessionModal` / `ArchiveDeleteSessionModal` 上快速双击确认按钮，观察是否重复发请求或产生重复会话条目。
  3. 构造极端显示数据（若 Mock 可输入或通过重命名构造）：超长连续无空格会话标题（80+ 字符）、含特殊字符/Emoji 的标题、空结果过滤态，检查侧栏、顶栏和弹窗标题的 `text-overflow: ellipsis` 截断表现。
  4. 打开 `RawInspectorDrawer` 查看原始协议载荷，确认大 JSON 渲染不卡死页面，且关闭抽屉后界面状态正常。
- **必须成立的不变量**：
  - 已归档会话处于严格只读锁状态，界面有明确只读态提示且所有写入口均禁用或隐藏；
  - 极端长标题仅在容器内省略号截断，不撑宽侧边栏或挤掉右侧操作图标；
  - 快速连点确认按钮具备防抖或禁用保护，不触发重复副作用与报错。
- **必截屏节点**：`s8-archived-readonly-lock.png`、`s8-long-title-truncation.png`、`s8-raw-inspector-drawer.png`。

---

### S9：Harness 全行为样式矩阵与安全/能力边界验收（`/?multinode=1&showcase=1`）
- **状态**：`[ ] 待探索` | **优先级**：`P0`
- **目标入口**：`http://localhost:<port>/?multinode=1&showcase=1`（只读权限对比另测 `&scope=local_admin`）
- **瞄准模块**：`src/components/timeline/`、`src/components/markdown/`、`src/workbench/conversation/`、`src/workbench/composer/`、`src/workbench/mock-transport.ts`
- **探索操作与 13 项行为样式矩阵**：
  1. **主展示会话全览与历史锚点（`sess-showcase-harness`）**：
     - 打开 `Harness 全行为样式验收` 会话，先记录当前阅读视口内条目，点击顶部「加载更早历史轮次」加载 Turn 0，验证新插入的历史不导致当前阅读锚点大幅跳动，并检查新增 Turn 0 中的连续 3 条只读工具是否折叠为 `ReadOnlyToolGroup`。
  2. **用户指令气泡（`user_prompt`）**：
     - 检查 `cancelled_queued` 气泡是否带有「已取消（未派发）」徽章、禁止出现「重新编辑」按钮且 `<script>` / `javascript:` 仅以纯文本安全转义渲染；
     - 检查常规用户气泡前 `@src/app.ts:L12-L21` 文件引用芯片可点击并有视觉反馈；点击「重新编辑」输入修改后点「重新发送…」，核实二次确认明确声明「仅回退后续对话记录，工作区磁盘文件保持不变」（随后取消以保留基线）。
  3. **助手回复（`assistant_message` + 富文本安全边界 + `turn_usage` 归并）**：
     - 核查驱动单色图标 + 规范驱动名 `Codex` + 模型徽章；合法 `https://` 外链可点而 `javascript:` / `data:` 危险链接降级为不可点击纯文本；6 列 GFM 宽表局部横向滚动不撑爆中栏；`bash` / `css` / `rust` 末尾流式未闭合代码块实时词法高亮与流式光标正常；同轮 `turn_usage` 归并至底栏显示且保留「复制」「Fork」入口。
  4. **思考过程与连续只读工具组（`reasoning_block` + `ReadOnlyToolGroup`）**：
     - 检查默认「标准」密度下思考块与连续只读工具组均为单行折叠摘要，点击展开/收起流畅且字数/总耗时显示清晰。
  5. **工具调用全状态与 `auriga-blob` 分片加载（`tool_call`）**：
     - 依次核查「执行中」（旋转图标）、「失败」（告警色标）、「已完成短输出带耗时胶囊」、「内嵌 DiffView」与「长日志 `196px` 封顶预览」；
     - 点击长日志底部「展开全部日志」并点击「加载全文」触发 `auriga-blob://localhost/blob-showcase-huge01` HTTP `206` 分片读取，继续加载直至出现 `256 KiB` 页内安全上限提示，且全程零网络 404 报错。
  6. **任务规划清单与本轮文件变更汇总（`plan_checklist` + `file_diff`）**：
     - 核查 `plan_checklist` 仅展示 `已完成/进行中/待执行` 与百分比进度条，**严禁存在任何可勾选 `<input type="checkbox">` 假交互**，并对照底部输入坞上方悬浮只读进度条；
     - 核查 `file_diff` 中 `新增 / 修改 / 删除 / 移动 (a → b) / 已截断` 全部徽标与总 `+N/-M` 统计，单击行项可正常打开 `CodeReviewModal` 并成功通过 `showcase` Blob 桩读取大文件内容。
  7. **双形态权限审批卡（`approval_card`）**：
     - 对比「命令操作 4 选项（`appr-showcase-cmd-4`）」与「补丁审批含可折叠 `DiffView` 2 选项（`appr-showcase-patch-2`）」，核查 `allow_always` 与 `reject_always` / `取消本轮` 的危险色阶区分、零协议内部英文枚举裸露、点击后立即防重锁并冻结为 `已裁决 · <标签>` 或 `已取消`。
  8. **多子题与跳过态结构化提问卡（`elicitation_card`）**：
     - 在 `elicit-showcase-multi` 切换题号 Tab，核查「已确认 X/2 · 含推荐预选」与全部确认后计数切换、补充说明输入框；提交后切换「全部对照 / 左右翻看」完整回显答案；
     - 在 `elicit-showcase-skip` 点击「跳过提问」，验证立即锁定为「已跳过本次提问」。
  9. **子 Agent 委派与冒泡定位（`subagent_delegation` + `PendingAttentionBar`）**：
     - 核查运行中子 Agent（脉冲圆点 + `1 待审` 冒泡徽章）与失败子 Agent（失败态中文胶囊）；点击顶部唯一 `PendingAttentionBar` 的 `◀ / ▶` 切换与「定位处理」，可直达子 Agent 弹窗内待审卡片并支持正序分页「加载更多子步骤」。
  10. **未知扩展卡、独立用量条与右键载荷菜单（`unknown` + `turn_usage` 独立降级）**：
      - 核查 `showcase-unknown-1` 渲染为「事件摘要」卡片不静默丢失；无归属 `showcase-usage-standalone` 渲染为独立内联用量脚注条；在条目上右键弹出「复制 / 查看原始载荷」打开 `RawInspectorDrawer` 并按 `Escape` 关闭。
  11. **4 档过程展示密度切换（`expanded` / `all` / `compact` / `zen`）**：
      - 切到 `compact` 验证连续已完成思考/工具收敛为「已执行 N 步工作流」折叠条，点击可局部展开；
      - 切到 `zen` 验证隐藏思考/已完成常规工具/Diff/用量/过渡消息，但**待审批、待提问、运行中工具、失败工具与含待决门禁的运行中子代理绝不隐藏**。
  12. **多 Harness 能力退化、空工作区与只读权限边界**：
      - 切换到 `sess-showcase-agy`（`Antigravity` 标准 ACP）：确认驱动显示名为 `Antigravity`；用户消息无「重新编辑」、助手消息无「Fork」、输入草稿时不显示「转向纠偏」；
      - 切换到 `sess-showcase-empty`：确认展示「项目工作区已就绪」卡片及可点击快捷起步按钮；
      - 在 `&scope=local_admin` 只读视角下重新打开 `sess-showcase-harness`：确认未决审批/提问卡显示只读锁定提示、交互按钮禁用/隐藏，无任何写操作越权暴露。
  13. **正交视口与浅色主题复测**：
      - 在 `1024x700` 窄屏复查 GFM 宽表、补丁审批 Diff、长日志、多子题提问 Tab 与撑高输入坞无根节点水平溢出；
      - 在设置中心切换至 `Daylight` 浅色主题，核查代码高亮、Diff 红绿行、审批危险色阶与只读徽章的文字对比度。
- **必须成立的不变量**：
  - 全程零 `console.error`、零 `pageerror`、零 `/__mock_blobs/*` 404 请求；
  - 11 类 `TimelineItemKind` + 2 类自动折叠聚合全部可正常渲染且无未受控 HTML 注入；
  - `plan_checklist` 无假 checkbox，危险协议链接无 `href`，`zen` 密度不吞掉任何运行中/失败/待决条目；
  - 不支持 `steer` / `fork` / `revert` 的标准 ACP 会话不显示对应无效按钮。
- **必截屏节点**：`s9-showcase-overview-1440.png`、`s9-tools-blob-and-states.png`、`s9-approval-cmd-vs-patch.png`、`s9-elicitation-echo-and-skip.png`、`s9-density-compact-and-zen.png`、`s9-multi-harness-and-empty.png`、`s9-narrow-1024-and-daylight.png`。

---

## 执行收口约定

1. 每轮跑完后，QA Agent 将报告写入 `testing/ai-qa/artifacts/<YYYYMMDD-HHMM>/report.md`，所有截图存于同一目录。
2. 人工确认后的真实 P0/P1 缺陷，在修复 PR 中必须同步补充到对应的 `clients/tests/e2e/workbench-*.spec.ts` 中，并将本文件对应剧本或子项标注为 `[x] 已固化至 E2E (<文件名>)`，避免下一轮重复消耗探索轮次。
