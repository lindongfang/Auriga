## ADDED Requirements

### Requirement: 左侧「节点-目录-会话」三级可折叠导航树、筛选与断连重连

桌面工作台左侧导航栏 MUST 按「环境节点 → 项目目录 → 会话列表」三级结构组织会话并支持层级折叠，顶部 MUST 提供基于受控原语（严禁原生 `<select>`）的环境节点范围选择器、可展开本地过滤框、一键折叠/展开全部目录与新建入口，以及覆盖 `全部`、`待介入`、`运行`、`已完成` 与 `已归档` 的状态筛选胶囊；同一节点下存在同名末级目录时，目录展示名称 MUST 跨平台（兼容 Windows `\` 与 POSIX `/`）自动补齐上层父路径段直至消除歧义；导航树 MUST 支持目录置顶、单目录默认最多展示 3 条会话并折叠其余历史条目、断连节点一键发送重连探针，且会话行 MUST 仅简洁呈现状态圆点、标题、关联分支与单色驱动图标（不展示代码增删行数噪音）；底部 MUST 固定渲染当前活跃节点/启用驱动摘要与统一设置入口。

#### Scenario: 三级导航树折叠、跨平台同名目录消歧、状态筛选、超 3 条折叠、断连探针与底部设置入口

- **WHEN** 在单元测试（传入含 Windows `\` 盘符、UNC 与 POSIX `/` 路径的同节点同名目录及超过 3 条会话的目录）与 Playwright `chromium` / `webkit` 双内核独立侧栏预览视图中，依次执行切换环境节点范围、按状态胶囊与关键字过滤、置顶/取消置顶目录、展开/收起超过 3 条的历史会话、折叠节点或全部目录、点击断连节点重连探针按钮及点击底部设置按钮，并核对会话行文本与 DOM 结构时
- **THEN** 同节点同名目录 MUST 自动补齐父路径段消歧（Windows 与 POSIX 路径分隔符均正确解析）；状态筛选胶囊计数与列表过滤 MUST 准确联动；超 3 条目录默认仅显示 3 条且支持展开与收起；断连节点一键重连 MUST 触发探针回调；会话行 MUST 不含 `+N / -M` 代码增删行数噪音且原生 `<select>` 计数为 `0`；底部设置按钮 MUST 触发设置入口回调

### Requirement: 防脉冲单驱动外部原生会话按需懒加载与零落库双路径接管

左侧目录内外部原生会话浏览器 MUST 默认收起且在工作台启动、刷新或切换节点范围时 MUST 保持零自动扫描（`external_sessions_list` 调用次数严格为 `0`）；仅当用户显式点击指定目录下的「加载外部历史会话」后，方能按当前选中的单一 Harness（`Codex` / `Antigravity` / `Pi` 单驱动切换胶囊，并拦截过期乱序响应）调用 `external_sessions_list` 与游标「加载更多」；当所选驱动返回 `capability_unsupported` 时 MUST 展示可读降级提示；点击外部会话条目 MUST 调用 `external_session_preview` 将内容写入独立只读预览槽位（含截断提示且绝不新增本地已登记会话），并支持「登记并接管（`external_session_prompt` 传 `text: null`）」与「直接发消息接管（传非空 `text`）」两条接管路径。

#### Scenario: 零自动扫描、单驱动懒加载与不支持降级、零落库预览与双路径接管

- **WHEN** 在 Playwright `chromium` 与 `webkit` 双内核中打开侧栏预览视图：先观测首屏加载及切换节点范围选择器后的命令调用记录；随后在目录内显式点击「加载外部历史会话」、点击「加载更多」游标分页、切换至不支持枚举的 `Pi` 驱动、切回 `Codex` 点击两条外部会话分别查看只读预览（含超长早期截断提示）并分别通过「登记并接管」与「直接发消息接管」完成接管时
- **THEN** 首屏启动与节点范围切换期间 `external_sessions_list` 调用次数 MUST 严格为 `0`；点击加载与切驱动每次 MUST 仅请求单个 Harness；`Pi` 返回 `capability_unsupported` 时 MUST 呈现明确友好提示；点击预览 MUST 写入只读预览槽位并显示截断提醒而不写入已登记会话列表；两条接管路径均 MUST 准确调用 `external_session_prompt`（无文本路径传 `text: null`，直发路径传非空 `text`）并将新登记会话切入常规会话列表

### Requirement: 会话上下文菜单与四类受控生命周期弹窗（重命名/新建/Fork/归档硬删除）

桌面工作台会话行 MUST 提供视口防溢出上下文菜单及四类基于 `@kobalte/core/dialog` 与 `Escape` 焦点栈的模态框：① 重命名对接 `session_rename`；② 新建支持手动路径与预设芯片（禁任意目录遍历）、Worktree 开关及离线强拦截跳转；③ Fork 对外部预览锁定，同驱动且支持时走 `session_fork`，否则降级独立 Worktree 新建并校重名；④ 归档/彻底删除区分可逆与不可逆，`cleanupWorktree` 每次打开默认强制不勾选 `false`；全部界面在双内核 `390×600` 下零原生 `<select>`、零 `innerHTML` 与零溢出。

#### Scenario: 上下文菜单、四类受控弹窗生命周期、Fork 降级护栏、默认不清理 Worktree 与 390×600 双内核零溢出

- **WHEN** 在单元测试与 Playwright `chromium` / `webkit` 双内核（含 `1280×800` 与 `390×600` 窄视口及抽屉/弹窗打开态）中依次验证：① 打开上下文菜单执行重命名；② 打开新建会话弹窗测试常用预设填充、Worktree 切换与选中离线节点时的强拦截及「前往环境设置」回调；③ 分别在外部只读预览、支持原生分叉的 `Codex` 会话（切同驱动 vs 切 `Antigravity` 异构驱动）及重名分支输入下触发 Fork 弹窗；④ 对含受管未清理 Worktree 的会话先后打开归档弹窗（不勾选清理直接确认）与彻底删除弹窗（先验证默认未勾选再显式勾选清理确认），以及对已归档会话取消归档时
- **THEN** `session_rename`、`session_create`、`session_fork`、`session_archive` 与 `session_delete_hard` 均 MUST 按精确参数发出；离线节点新建 MUST 禁点提交且回调环境设置跳转；外部预览 MUST 无法触发分叉；异构或不支持原生分叉 MUST 自动降级为独立 Worktree 新建且重名/非法分支 MUST 被拦截；`cleanupWorktree` 复选框每次打开 MUST 默认为 `false`（未勾选传 `false`，显式勾选传 `true`）；双视口全流程 MUST 零原生 `<select>`、零 `innerHTML`、零 `backdrop-filter: blur()`、零 `console.error`/`pageerror` 且 `document.documentElement` 与 `[data-testid="workbench-shell"]` 零水平/垂直溢出
