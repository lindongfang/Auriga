# Spec Delta

## ADDED Requirements

### Requirement: 全字段时间线结构化投影与主子会话树待决门禁聚合

纯协议客户端时间线投影引擎 MUST 在零浏览器 DOM 与零桌面宿主绑定下，完整透传并投影历史快照与实时增量的全部结构化字段（含文件变更对比、轮次用量遥测、冷态折叠元数据、任务规划清单与多题提问卡），并在后续增量携显式 `null` 时保留既有非空结构化载荷；针对整棵主子会话树，纯逻辑聚合器 MUST 按稳定条目键与单调事件序号去重汇总全部活跃 `pending` 态权限审批与结构化提问，并向祖先子会话累加子树待决计数。

#### Scenario: 历史分页与实时流式增量全字段投影及嵌套孙会话待决门禁聚合冒泡

- **WHEN** 在 `@auriga/contract-client` 纯 Node 单元测试中分别执行：① 通过历史分页与实时 `append` / `replace` 流式增量注入携带 `fileDiff`、`turnUsage`、`compactedAtMs`、`payloadRawBytes`、`planChecklist` 与 `elicitationCard` 的条目，再发送包含显式 `null` 结构化字段的后续增量帧；② 构造包含根会话、一级子会话与二级嵌套孙会话的多层委派树，在各层交错注入 `pending` 态 `approval_card` 与 `elicitation_card`，随后向其中部分卡片写入较晚事件序号的 `approved` / `submitted` / `cancelled` 终态覆盖或尝试构造环状父子索引时
- **THEN** 历史回读与实时增量投影条目 MUST 精确完整透传全部六个结构化字段且显式 `null` 更新 MUST 不清除已有非空载荷；`collectSessionTreePendingGates` MUST 准确返回根及各级嵌套子/孙会话的活跃 `pending` 审批与提问清单、正确将孙会话待决计数向上累加至直接父子会话与各级祖先、在收到终态更新后立即移出待决列表并清零祖先冒泡计数，且在存在异常环引用时 MUST 有界终止而不发生无限循环

### Requirement: 多节点工作台活跃回合状态机、防跳台守卫、复合键草稿租约隔离与零落库外部预览槽位

桌面多节点工作台状态存储 MUST 分离判定实况运行与等待用户阻塞门禁（待决审批与待决提问），确保回合完结后确定性回落至完成态；MUST 解耦用户主动筛选切换与活动会话状态流转，杜绝筛选态下操作卡片引发画布跳台；MUST 按复合会话键隔离输入草稿、`@` 工作区引用芯片与待发附件并在四类清理场景按所属节点释放临时 `Blob` 租约；点击外部原生历史只读预览时 MUST 仅驻留独立内存槽位，切走即销毁且零落库；模拟传输驱动 MUST 对齐子/孙会话审批外层归属并覆盖全量扩展契约响应。

#### Scenario: 活跃回合状态机闭环、筛选态防跳台、跨会话草稿与四类租约释放、零落库外部预览及确定性 Mock 契约覆盖

- **WHEN** 在 Vitest 纯模型单测与 Playwright `chromium` / `webkit` 双内核回归中依次验证：① 同一会话经历“待决提问 → 运行中 → 待决审批 → 全部完结”完整周期后计算生命周期状态；② 在侧栏处于「待介入」或「运行中」筛选条件时，对当前打开会话执行回答提问或批准审批使其状态转为完成，对照用户随后主动点击另一筛选胶囊时的行为；③ 在同节点多会话与跨节点会话间分别录入草稿文本、`@` 引用芯片与待发临时附件并来回切换，随后仅在当前会话执行发送；④ 分别触发移除未发附件、硬删除会话、断开与移除远程节点及离开未接管的外部预览会话；⑤ 打开外部原生会话预览并校验已登记会话列表长度与内容，随后切回常规会话或登记转正；⑥ 在 `mock-transport.ts` 按权限矩阵调用会话与工作区指令（`session_rename`、`session_config_update`、Worktree 创建/归档清理、`elicitation_respond`、`workspace_files_list`、`workspace_read_file` 含内联、`Blob` 旁路、二进制、`> 512 KiB` 超限返回 `exceedsSizeLimit: true` 与路径穿越拒绝）、本机管理指令（`pairing_request_decide` 角色降级/防提级、`host_concurrency_update`）及展开子会话检验审批归属时
- **THEN** 会话状态 MUST 精确按 `question -> running -> approval -> done` 收敛且终态零残留运行态；在非用户主动换筛选操作期间 `canKeepActiveThreadPinned` MUST 保持返回 `true` 杜绝画布跳台，仅在用户主动切换筛选后按新条件重选会话；同节点及跨节点切会话草稿、引用芯片与待发附件 MUST 零串台且发送仅消费当前会话自身数据；全部四类清理场景 MUST 按所属 `nodeId` 触发 `blob_lease_release`（单项异常不阻断其余释放）；外部预览槽位 MUST 零写入 `sessions` 并在离开时销毁清理；`mock-transport.ts` 全部新契约响应与子/孙会话外层 `subagentSessionId` 归属 MUST 确定性通过，且全仓静态检查与双内核全量回归保持全绿零退化
