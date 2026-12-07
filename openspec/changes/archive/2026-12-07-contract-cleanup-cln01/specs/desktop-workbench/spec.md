## MODIFIED Requirements

### Requirement: 多节点工作台活跃回合状态机、防跳台守卫、复合键草稿租约隔离与零落库外部预览槽位

桌面多节点工作台状态存储 MUST 分离判定实况运行与等待用户阻塞门禁（待决审批与待决提问），确保回合完结后确定性回落至完成态；MUST 解耦用户主动筛选切换与活动会话状态流转，杜绝筛选态下操作卡片引发画布跳台；MUST 按复合会话键隔离输入草稿、`@` 工作区引用芯片与待发附件并在四类清理场景按所属节点释放临时 `Blob` 租约；点击外部原生历史只读预览时 MUST 仅驻留独立内存槽位，切走即销毁且零落库；模拟传输驱动 MUST 对齐子/孙会话审批外层归属并覆盖当前有效扩展契约响应。

#### Scenario: 活跃回合状态机闭环、筛选态防跳台、跨会话草稿与四类租约释放、零落库外部预览及确定性 Mock 契约覆盖

- **WHEN** 在 Vitest 纯模型单测与 Playwright `chromium` / `webkit` 双内核回归中依次验证：① 同一会话经历“待决提问 → 运行中 → 待决审批 → 全部完结”完整周期后计算生命周期状态；② 在侧栏处于「待介入」或「运行中」筛选条件时，对当前打开会话执行回答提问或批准审批使其状态转为完成，对照用户随后主动点击另一筛选胶囊时的行为；③ 在同节点多会话与跨节点会话间分别录入草稿文本、`@` 引用芯片与待发临时附件并来回切换，随后仅在当前会话执行发送；④ 分别触发移除未发附件、硬删除会话、断开与移除远程节点及离开未接管的外部预览会话；⑤ 打开外部原生会话预览并校验已登记会话列表长度与内容，随后切回常规会话或登记转正；⑥ 在 `mock-transport.ts` 按权限矩阵调用会话与工作区指令（`session_rename`、`session_config_update`、Worktree 创建/归档清理、`elicitation_respond`、`workspace_files_list`、`workspace_read_file` 含内联、`Blob` 旁路、二进制、`> 512 KiB` 超限返回 `exceedsSizeLimit: true` 与路径穿越拒绝）、本机管理指令（`pairing_request_decide` 角色降级/防提级）及展开子会话检验审批归属时
- **THEN** 会话状态 MUST 精确按 `question -> running -> approval -> done` 收敛且终态零残留运行态；在非用户主动换筛选操作期间 `canKeepActiveThreadPinned` MUST 保持返回 `true` 杜绝画布跳台，仅在用户主动切换筛选后按新条件重选会话；同节点及跨节点切会话草稿、引用芯片与待发附件 MUST 零串台且发送仅消费当前会话自身数据；全部四类清理场景 MUST 按所属 `nodeId` 触发 `blob_lease_release`（单项异常不阻断其余释放）；外部预览槽位 MUST 零写入 `sessions` 并在离开时销毁清理；`mock-transport.ts` 全部现行契约响应与子/孙会话外层 `subagentSessionId` 归属 MUST 确定性通过，且全仓静态检查与双内核全量回归保持全绿零退化

### Requirement: 会话上下文菜单与四类受控生命周期弹窗（重命名/新建/Fork/归档硬删除）

桌面工作台会话行 MUST 提供视口防溢出上下文菜单及四类基于 `@kobalte/core/dialog` 与 `Escape` 焦点栈的模态框：① 重命名对接 `session_rename`；② 新建支持预设路径与 `useWorktree` 开关（默认 `false`）、离线强拦截，以及按驱动实时 `HarnessCapabilities` 与 `defaultPermission` 语义映射的 `model`/`permissionMode` 选择器（无枚举时隐藏并传 `null`，禁硬编码 CLI 标志）；③ Fork 外部预览锁定、异构或不支持时降级 Worktree 新建并校重名；④ 归档/硬删除默认 `cleanupWorktree: false`；双内核 `390×600` 零原生 `<select>`、零 `innerHTML` 与零溢出。

#### Scenario: 上下文菜单、四类受控弹窗生命周期、Fork 降级护栏、默认不清理 Worktree 与 390×600 双内核零溢出

- **WHEN** 在单元测试与 Playwright `chromium` / `webkit` 双内核（含 `1280×800` 与 `390×600` 窄视口及抽屉/弹窗打开态）中依次验证：① 打开上下文菜单执行重命名；② 打开新建会话弹窗测试常用预设填充、Worktree 切换、切换设置默认权限预设后选择 `codex` 与无权限模式枚举驱动 `pi` 验证 `session_create.{model, permissionMode}` 透传，以及选中离线节点时的强拦截与「前往环境设置」回调；③ 分别在外部只读预览、支持原生分叉的 `Codex` 会话（切同驱动 vs 切 `Antigravity` 异构驱动）及重名分支输入下触发 Fork 弹窗；④ 对含受管未清理 Worktree 的会话先后打开归档弹窗（不勾选清理直接确认）与彻底删除弹窗（先验证默认未勾选再显式勾选清理确认），以及对已归档会话取消归档时
- **THEN** `session_rename`、`session_create`、`session_fork`、`session_archive` 与 `session_delete_hard` 均 MUST 按精确参数发出（其中 `codex` 携带合法驱动候选 `model` 与与 `defaultPermission` 语义匹配的 `permissionMode`，`pi` 精确透传 `permissionMode: null`）；离线节点新建 MUST 禁点提交且回调环境设置跳转；外部预览 MUST 无法触发分叉；异构或不支持原生分叉 MUST 自动降级为独立 Worktree 新建且重名/非法分支 MUST 被拦截；`cleanupWorktree` 复选框每次打开 MUST 默认为 `false`（未勾选传 `false`，显式勾选传 `true`）；双视口全流程 MUST 零原生 `<select>`、零 `innerHTML`、零 `backdrop-filter: blur()`、零 `console.error`/`pageerror` 且 `document.documentElement` 与 `[data-testid="workbench-shell"]` 零水平/垂直溢出

### Requirement: 极简本地 Harness 四要素配置、只读安装指引与自定义路径防注入

桌面工作台 MUST 在新建会话、外部会话胶囊与预设中支持 `codex`、`agy` 与 `pi` 选项；仅对 `local_owner` / `local_admin` 在设置中心「Harness」标签页渲染四要素驱动卡片——① 驱动名称与单色图标、② 启用/停用开关、③ `PATH` 自动探测状态（未检测时提供只读官方终端安装命令复制框，禁内置安装更新与凭证表单）、④ `customProgram` 原生路径覆写（拦截 `.cmd`/`.bat` 与控制字符）；设置中心与 `topBanner` 均 MUST NOT 渲染全局并发池、风控熔断横幅或单租户合规提醒；`remote_client` / `remote_notifier` 下入口 MUST 隐藏且双内核零溢出。

#### Scenario: 四要素极简驱动卡片、Windows 批处理拦截、只读安装指引与远程权限隐藏

- **WHEN** 在单元测试及 Playwright `chromium` 与 `webkit` 双内核（覆盖 `1280×800` 与 `390×600` 视口及三套主题）中分别以 `local_owner` 与 `remote_client` / `remote_notifier` 加载设置中心：在 `local_owner` 下检查「Harness」标签页卡片结构、切换驱动启用状态、查看未检测驱动只读终端安装命令复制框、在 `customProgram` 输入 `.cmd`/`.bat` 路径与合法原生路径保存，并检查工作台顶栏与「Harness」标签页及传输命令日志时
- **THEN** 「Harness」标签页 MUST 仅渲染四要素驱动卡片，全局并发进程池卡片、顶栏/行内风控熔断横幅及单租户网关合规说教卡片计数均 MUST 严格为 `0`（不依赖且不派发已移除的 `host_concurrency_update` 或 `harness_circuit_reset`）；`.cmd` 与 `.bat` 路径（不区分大小写、含首尾引号）MUST 被前端内联拦截，不存在任何内置安装或凭证输入表单；`remote_client` 与 `remote_notifier` 下本地 Harness 配置入口 MUST 完全不可见，双视口三主题下零双轴溢出、零原生 `<select>`、零 `innerHTML` 与零控制台报错
