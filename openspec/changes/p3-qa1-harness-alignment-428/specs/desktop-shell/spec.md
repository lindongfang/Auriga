## MODIFIED Requirements

### Requirement: 主窗口活跃任务关窗拦截确认、异常断连受控重连与桌面管道联合验收

存在活跃运行中 `Run` 或待决权限审批时，桌面壳 MUST 拦截主窗口直接关闭并通知主窗口弹窗确认；用户确认仍要关闭或宿主已断开时 MUST 放行关窗，且正常关窗 MUST 不向宿主发送停机命令。宿主断开后 MUST 支持经主窗口显式重连置换附着客户端并自动恢复下行回调（遇孤立 `host.lock` 不可达时绝不私自删锁），且须提供真实 `AttachedOwnerPipe` 确定性与真实 Codex（原生 `codex app-server` 插件）/ Pi 联合验收测试。

#### Scenario: 活跃任务关窗拦截保留后台运行与断连受控重连不删锁

- **WHEN** 在桌面附着连接持有活跃 `Run` 或待决审批期间触发主窗口关闭判定、随后触发用户显式确认关闭；以及在模拟后台守护进程终止并重启后调用重连、并在 `host.lock` 孤立占位不可达场景调用重连时
- **THEN** 存在活跃任务或待决审批时首次关窗判定 MUST 返回阻止关窗并发出活跃提醒事件，确认放行后 MUST 仅允许关闭窗口而不触发 `HostShutdown`，后台任务继续推进；当连接已断开或查询失败时关窗判定 MUST 直接放行避免窗口卡死；后台重启后受控重连 MUST 先关闭旧客户端、获取新 `LocalOwner` 会话并在不丢失早期帧下挂载下行回调返回最新启动状态；遇孤立 `host.lock` 占位不可达时 MUST 返回失败错误且 `host.lock` 文件完好保留

#### Scenario: 经桌面附着管道的外部会话运维全链路与真实 Codex/Pi 联合验收

- **WHEN** 通过 `AttachedOwnerClient` 连接真实 `HeadlessHost`（确定性模拟桩与独立配置真实 Codex 原生 `app-server` / Pi ACP 适配器）依次执行外部原生会话只读列举/预览、自动登记并发首条提示词触发实时流式增量、`host_doctor` 脱敏诊断与 `host_backup_create` 生成可校验备份，以及守护异常失联后重连验证时
- **THEN** 确定性联合测试下全部控制指令往返与实时增量帧 MUST 准确闭环、外部只读浏览保持控制库/快照库零额外写入、备份封包 MUST 通过结构与摘要校验；在配置有效 `AURIGA_CODEX_APP_SERVER_CMD` 与 `AURIGA_PI_ACP_CMD` 凭据的 L6 联合探针中 MUST 完成 `LocalOwner` 桌面管道下的真实交互并干净回收受管进程组，缺失适配器或凭据时 MUST 显式失败拒绝假阳性
