# Spec Delta

## ADDED Requirements

### Requirement: 能力驱动的悬浮弹性输入坞、状态栈与归档离线保护

桌面工作台输入坞 MUST 在上方按需挂载可原地展开的只读 `PlanChecklist` 进度条（全部完成且回合结束后自动隐藏收起）、基于 `queuedInputs` 与可选只读明细的服务端托管排队展示（禁止前端 `splice` 撤回）及离线重连横幅（离线锁定发送）；具写权限时对非归档、非外部预览冷会话的用户主动聚焦或键入非空首字 MUST 异步防抖触发 `session_prewarm`（屏蔽程序自动聚焦与冷却期重复）；`archived === true` 时 MUST 禁用输入框及全部工具栏并提供「取消归档后继续」（派发 `session_archive(archived=false)`）；工具栏 MUST 展示会话锁定驱动徽章（支持按能力发起同驱动分叉或跨驱动新 Worktree 引导，外部预览与归档禁用），并基于 `@kobalte/core` 零原生 `<select>`、零硬编码 CLI 标志按 `HarnessCapabilities` 动态显隐模型、推理强度与权限模式选择器（高危档 MUST 显式警示）。

#### Scenario: 能力组合动态显隐、配置更新、任务进度条状态、冷预热门控及归档离线保护

- **WHEN** 在 Vitest 纯模型单测及 Playwright `chromium` / `webkit` 双内核验证入口（`/?composer-preview=1`）中依次验证：① 切换全能力预设（`codex`：有模型、有推理强度、有高危权限档）、真实 `agy` 预设、无推理强度能力预设（`supportsEffort: false` / `supportedEfforts: []`）与无推理/无权限预设（`pi`），切换模型、高危权限档及展开驱动分叉菜单；② 注入进行中与“全部完成 + 回合结束”的 `PlanChecklist`，同时校验服务端只读排队展示无撤回按钮；③ 触发程序性自动聚焦、用户主动聚焦、空白首字、非空首字及冷却期内重复触发；④ 切换至离线节点会话点击「立即重连」，以及切换至 `archived: true` 已归档会话并点击「取消归档后继续」时
- **THEN** 模型、推理强度与权限模式三类选择器 MUST 精确按 `HarnessCapabilities` 显隐（`supportsEffort` 为假或 `supportedEfforts` 为空时隐藏推理强度，`permissionModes` 为空时隐藏权限模式），高危权限档 MUST 呈现警示样式且切换模型/权限 MUST 派发 `session_config_update`；`PlanChecklist` MUST 支持原地展开/收起并在全部完成且回合结束后自动收起隐藏；服务端排队展示 MUST 保持纯只读；程序性自动聚焦与空白输入 MUST 零触发 `session_prewarm`，用户主动聚焦/有效首字 MUST 触发且受冷却期去重保护；离线态 MUST 锁定发送并允许重连恢复，归档态 MUST 禁用编辑与工具栏并在点击恢复后派发 `session_archive(archived=false)` 解锁

### Requirement: 单一事实源 @ 文件引用浮层、附件租约与活跃回合排队转向操控

输入坞 MUST 维护 `@` 工作区相对路径引用与附件租约芯片并动态切换动作组：输入或点击 `@` MUST 弹出浮层（剔除二进制与 `deleted` 文件），选中剥离 `@query` 并存入带完整相对路径与可选行号的芯片，提交前提取手打 `@path:Lstart-Lend`（同名歧义保留原文）；文件选择与粘贴截图 MUST 校验 `16 MiB` 硬上限（移除释放 `blob_lease_release`），纯图片或纯芯片无正文 MUST 允许发送；活跃回合无草稿显示「停止 / 取消本轮」（具写权限且无选区 `Ctrl+C` 中断），有草稿显示「取消本轮」、「加入排队（`Enter`）」及按 `supportsSteer` 门控的「转向纠偏（`⌘Enter`/`Ctrl+Enter`）」；外部预览区分「登记并接管（`text: null`）」与「发送并接管」；`720px` 与 `390×600` 下 MUST 弹性换行零溢出且零 `innerHTML`。

#### Scenario: @文件过滤与手打提取、16 MiB 附件校验、纯芯片/纯图片发送、活跃回合排队转向与窄视口零溢出

- **WHEN** 在 Vitest 单测与 Playwright `chromium` / `webkit` 双内核中依次执行：① 键入 `@` 或点击 `@` 按钮打开浮层检查二进制（含显式标记与常见二进制扩展名）及 `deleted` 文件过滤结果，键盘选中并剥离 `@query`，测试手打 `@<相对路径>:L1-L5` 与 Monorepo 同名歧义保留行为；② 测试超过 `16 MiB` 的超限文件拒收、正常本地文件/粘贴截图生成芯片、移除芯片触发 `blob_lease_release`，以及纯图片附件或纯 `@` 引用芯片无正文直接发送；③ 在外部预览态验证「登记并接管」与输入后「发送并接管」；④ 在活跃回合下测试具写权限且无草稿时无选区 `Ctrl+C` 快捷中断（对比只读权限、有草稿与有选区均不误中断）、输入草稿后测试「加入排队（`Enter`）」与「转向纠偏（对比 `supportsSteer: true` 与 `false` 的显隐及 `Ctrl/⌘+Enter` 派发 `session_steer`）」；⑤ 在 `720px` 阅读列宽与 `390×600` 窄视口及多主题下校验弹性换行与溢出度量时
- **THEN** 浮层 MUST 剔除所有二进制与 `deleted` 文件且选中后文本 `@query` 精确剥离、完整相对路径与 `:Lstart-Lend` 留存芯片，Monorepo 同名歧义不误替换；超 `16 MiB` 文件 MUST 被拒绝并提示上限，正常附件移除 MUST 释放租约，纯图片或纯芯片无正文 MUST 成功发送有效非空载荷；外部预览无草稿 MUST 发送 `text: null` 登记指令、有草稿 MUST 发送非空接管指令；仅当具写权限、无草稿且无选区时 `Ctrl+C` MUST 派发 `session_cancel`，`Enter` MUST 入队而仅当 `supportsSteer === true` 时显示转向按钮并由 `Ctrl/⌘+Enter` 派发 `session_steer`；全视口与三主题下零原生 `<select>`、零 `innerHTML`、零模糊滤镜且根文档、输入坞及工具栏按钮均零溢出无裁剪
