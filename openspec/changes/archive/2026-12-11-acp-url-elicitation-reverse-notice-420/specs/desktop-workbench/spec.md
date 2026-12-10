# Spec Delta: desktop-workbench

## ADDED Requirements

### Requirement: 桌面工作台 URL 模式网页授权安全确认卡与未知反向请求只读诊断提示卡

桌面工作台 `ElicitationCard` 在 `mode === "url"` 时 MUST 仅消费脱敏 `urlAuth`：仅本机 `local_owner` 显示打开系统浏览器（`elicitation_open_url`）、完成授权与取消按钮，远程节点 MUST 仅展示本机授权只读引导且零按钮；`DiagnosticNoticeCard` MUST 纯声明式只读渲染诊断通知，严禁使用 `innerHTML`。

#### Scenario: 本机 URL 网页授权确认交互、远程只读引导隔离与 DiagnosticNoticeCard 只读防 XSS 渲染

- **WHEN** 在 Vitest 单元测试与前端规范检查中验证：① `ElicitationCard` 在 `local_owner` 与 `remote_client` 作用域分别渲染携带 `mode: "url"` 与 `urlAuth` 的卡片（覆盖触发 `elicitation_open_url`、提交 `url_auth_completed` 与 `cancelled` 及远程拒权）；② `DiagnosticNoticeCard` 与时间线投影层接收 `UnsupportedReverseRequest` 与 `BlockedExternalUrlAuth` 并经历史分页/流式合并渲染；③ 对桌面包执行静态检查、安全边界检查与 Playwright 双内核回归时
- **THEN** 本机 `local_owner` 场景下 MUST 依次通过 `elicitation_open_url` 与 `elicitation_respond` 闭环交互且卡片仅展示脱敏来源摘要与状态引导；远程节点（`remote_client`/`remote_notifier`/`local_admin`）下 `mode: "url"` 卡片 MUST 彻底隐藏打开浏览器与完成确认按钮，仅展示本机只读操作引导；`DiagnosticNoticeCard` MUST 纯声明式只读安全转义渲染诊断摘要（零 `innerHTML`、零交互操作指令）；全部类型检查、`eslint-plugin-solid`、安全边界检查及 Playwright 双内核套件 MUST 全绿通过
