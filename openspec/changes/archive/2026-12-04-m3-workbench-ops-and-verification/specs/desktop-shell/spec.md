# desktop-shell Spec Delta

## MODIFIED Requirements

### Requirement: 严格 CSP、最小 `capabilities` 与 `auriga-blob` 安全协议及上行旁路

桌面壳主窗口 MUST 配置封闭内容安全策略（禁内联脚本、`eval`、外部连接与外部导航）及最小权限白名单（禁任意 Shell 与宽泛文件系统插件）；`auriga-blob` MUST 核验主窗口与平台 `Origin`（Windows `http://tauri.localhost`，Unix `tauri://localhost`），越权返 `403`，合法请求支持共享删除 `Range` 分片读取与安全响应头并降级主动格式；同时 MUST 提供本机上行 `Blob` 旁路、双向控制帧桥接、预握手复用状态透传、受控主窗口关闭确认与异常断连重连命令，且全部受控桌面命令均 MUST 纳入主窗口最小白名单校验。

#### Scenario: `auriga-blob` 严格 `Origin` 校验、分片读取、非安全格式降级与上行旁路

- **WHEN** 分别模拟来自三平台主窗口的合法 `Range` 分片请求、对 SVG/HTML 样本的请求、缺失或伪造 `Origin` 与非主窗口的越权请求、外部 URL 导航尝试，以及经桌面壳本机附件旁路写入临时附件并释放租约时
- **THEN** 合法分片请求 MUST 返回 `206` 与完整 `Content-Range` 及全部三项安全响应头，非安全格式 MUST 强制以 `text/plain` 或 `application/octet-stream` 下发而不执行内嵌脚本，越权或缺失 `Origin` 请求 MUST 返回 `403` 且不泄漏内容，外部导航 MUST 被拦截，本机上行临时附件 MUST 写入本地存储并返回受租约保护的 `blobId`；且 `capabilities/main.json` 严格仅开放 `"main"` 窗口所需的最小核心事件与已登记桌面命令白名单，零包含任意 Shell、文件系统或对话框插件权限

#### Scenario: 桌面壳双向控制帧事件推送与预握手复用

- **WHEN** 桌面壳完成守护附着握手后初始化主窗口，并经双向帧桥接下发订阅与控制指令时
- **THEN** 启动状态摘要 MUST 透传已握手权威节点与能力信息供前端复用而不重复发送握手帧，服务端异步推送的全部订阅增量、快照更新与断开帧 MUST 实时定向送达主窗口事件通道而不广播至非主窗口

## ADDED Requirements

### Requirement: 主窗口活跃任务关窗拦截确认、异常断连受控重连与桌面管道联合验收

存在活跃运行中 `Run` 或待决权限审批时，桌面壳 MUST 拦截主窗口直接关闭并通知主窗口弹窗确认；用户确认仍要关闭或宿主已断开时 MUST 放行关窗，且正常关窗 MUST 不向宿主发送停机命令。宿主断开后 MUST 支持经主窗口显式重连置换附着客户端并自动恢复下行回调（遇孤立 `host.lock` 不可达时绝不私自删锁），且须提供真实 `AttachedOwnerPipe` 确定性与真实 Codex/Pi 联合验收测试。

#### Scenario: 活跃任务关窗拦截保留后台运行与断连受控重连不删锁

- **WHEN** 在桌面附着连接持有活跃 `Run` 或待决审批期间触发主窗口关闭判定、随后触发用户显式确认关闭；以及在模拟后台守护进程终止并重启后调用重连、并在 `host.lock` 孤立占位不可达场景调用重连时
- **THEN** 存在活跃任务或待决审批时首次关窗判定 MUST 返回阻止关窗并发出活跃提醒事件，确认放行后 MUST 仅允许关闭窗口而不触发 `HostShutdown`，后台任务继续推进；当连接已断开或查询失败时关窗判定 MUST 直接放行避免窗口卡死；后台重启后受控重连 MUST 先关闭旧客户端、获取新 `LocalOwner` 会话并在不丢失早期帧下挂载下行回调返回最新启动状态；遇孤立 `host.lock` 占位不可达时 MUST 返回失败错误且 `host.lock` 文件完好保留

#### Scenario: 经桌面附着管道的外部会话运维全链路与真实 Codex/Pi 联合验收

- **WHEN** 通过 `AttachedOwnerClient` 连接真实 `HeadlessHost`（确定性模拟 ACP 与独立配置真实 Codex/Pi 适配器双轨）依次执行外部原生会话只读列举/预览、自动登记并发首条提示词触发实时流式增量、`host_doctor` 脱敏诊断与 `host_backup_create` 生成可校验备份，以及守护异常失联后重连验证时
- **THEN** 确定性联合测试下全部控制指令往返与实时增量帧 MUST 准确闭环、外部只读浏览保持控制库/快照库零额外写入、备份封包 MUST 通过结构与摘要校验；在配置有效 `AURIGA_CODEX_ACP_CMD` 与 `AURIGA_PI_ACP_CMD` 凭据的 L6 联合探针中 MUST 完成 `LocalOwner` 桌面管道下的真实交互并干净回收受管进程组，缺失适配器或凭据时 MUST 显式失败拒绝假阳性
