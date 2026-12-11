# Spec Delta: acp-driver

## ADDED Requirements

### Requirement: 标准 ACP URL 模式网页授权协商校验与双轨未知反向请求观察上报

标准 ACP 仅在会话连接 `initialize` 声明 `{"elicitation":{"form":{},"url":{}}}`（冷探测零声明）；`mode: "url"` MUST 校验白名单（仅 `https://` 与 loopback `http://`），合法上报道出 `HarnessElicitationUrlAuth` 等待确认回写，非法立即回写 `{"action":"cancel"}` 并触发 `BlockedExternalUrlAuth`；ACP 与 Codex 未知反向请求 MUST 保持 `-32601` 不阻塞并触发脱敏 `UnsupportedReverseRequest` 观察。

#### Scenario: 标准 ACP url 模式网页授权能力协商、严格 URL 白名单校验与危险协议失败关闭

- **WHEN** 对比无交互路由的标准 ACP 冷探测 `initialize` 与带 `elicitation_router` 会话建连的 `initialize` 请求载荷，并在会话回合内依次下发合法 `https://` / loopback `http://localhost` 与非法 `javascript:` / 非 loopback `http://` / 含 `@` userinfo 的 `elicitation/create { mode: "url" }`，对合法请求分别提交网页授权完成确认与取消时
- **THEN** 会话建连 `initialize` MUST 声明 `{"elicitation":{"form":{},"url":{}}}`（冷探测保持无 `elicitation.url`）；合法 `mode: "url"` 请求 MUST 归一化为 `HarnessElicitationRequest`（含 `mode: Url` 与脱敏摘要字段）且确认/取消后向子进程写入 `{"action":"accept"}` / `{"action":"cancel"}`；全部非法 URL MUST 被失败关闭立即回复 `{"action":"cancel"}`（零递增待决计数）并同步触发携带安全分类摘要的 `BlockedExternalUrlAuth` 观察事件，完整敏感 URL 零出现在任何 `Debug` 或日志中

#### Scenario: 标准 ACP 与 Codex App Server（单会话与 Mux）未知反向请求 `-32601` 不阻塞并触发脱敏诊断观察

- **WHEN** 标准 ACP 子进程与 Codex App Server 子进程（分别覆盖单会话与多工作区 `Mux` 并发共享守护）在会话回合中发出未识别的 JSON-RPC 反向请求方法（含控制字符或敏感参数载荷）时
- **THEN** 双方驱动 MUST 不阻塞该连接或其余并发 `Mux` 槽位，持续立即向子进程回复 JSON-RPC `-32601 Method not found` 并完成同一回合与后续输出；同时 MUST 清洗方法名控制字符、丢弃未知请求原始载荷并触发仅包含所属会话路由与清洗后方法名的 `UnsupportedReverseRequest` 观察回调（`Mux` 多槽位零串台）
