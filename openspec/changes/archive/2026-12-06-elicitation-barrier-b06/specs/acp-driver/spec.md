## ADDED Requirements

### Requirement: 双轨结构化提问反向请求拦截、子会话透传与看门狗人工挂起协同

下行驱动引擎与宿主适配器 MUST 在标准 ACP 会话拦截 `elicitation/create`（配置处理器时于 `initialize` 声明表单能力），在 Codex 原生会话拦截 `item/tool/requestUserInput`，归一化为 `1..N` 子题与 `allowCustomInput`，透传根或经发布栅栏确认的子会话标识，并计入人工交互挂起计数暂停 `TurnIdleWatchdog`；未归属、非表单 `mode` 或短连接请求 MUST 立即拒绝且不计入看门狗；对端取消、断连或停机 MUST 立即清理并失败关闭；所有相关结构体 `Debug` MUST 脱敏隐匿题干、选项与回答正文。

#### Scenario: ACP 与 Codex 双轨反向提问归一化、子会话归属及两阶段响应回写

- **WHEN** 受管 ACP 子进程发起 `elicitation/create`（覆盖标准 `requestedSchema` 单选/多选/布尔/自由文本与多题 `questions` 扩展）或受管 Codex 子进程发起 `item/tool/requestUserInput`（含根线程与已发布子线程 `threadId`），上层回送提交裁决或取消裁决时
- **THEN** 驱动与宿主适配器 MUST 将合法请求归一化为带唯一 ID 与 `1..N` 子题结构的 `HarnessElicitationRequest`（子线程请求须等待发布栅栏并携带 `Some(subagent_session_id)`），在将编码后的 `{ "action": "accept", "content": ... }` / `{ "action": "cancel" }` 或 `{ "answers": ... }` 写入子进程 `stdin` 队列后回传 `response_committed == true`；非法参数、非表单 `mode` 或未知来源请求 MUST 立即拒绝且不递增在途计数；各结构体 `Debug` MUST 不包含题干、选项文本或自由补充正文

#### Scenario: 在途提问暂停看门狗防误杀、对端取消与停机自动清理

- **WHEN** 会话存在合法在途提问且等待用户作答时长超过 `turn_idle_timeout`，随后用户提交回答使驱动继续产生审批与输出；或者在作答前对端发送 `$/cancel_request` / `serverRequest/resolved`、连接断开或触发宿主停机时
- **THEN** 挂起期内 `TurnIdleWatchdog` MUST 不误杀进程，且提交回答后在途计数归零并按完整 `turn_idle_timeout` 重新起算以放行后续审批与回复；对端取消、连接断开或停机 MUST 立即递减在途计数、触发 `ElicitationCancelled` 或以取消裁决退出且不残留挂起任务或子进程
