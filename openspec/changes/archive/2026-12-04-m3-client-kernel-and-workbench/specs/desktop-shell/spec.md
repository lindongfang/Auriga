# desktop-shell Spec Delta

## MODIFIED Requirements

### Requirement: 严格 CSP、最小 `capabilities` 与 `auriga-blob` 安全协议及上行旁路

桌面壳主窗口 MUST 配置封闭内容安全策略（禁内联脚本、`eval`、外部连接与外部导航）及最小权限白名单（禁任意 Shell 与宽泛文件系统插件）；`auriga-blob` MUST 核验主窗口与平台 `Origin`（Windows `http://tauri.localhost`，Unix `tauri://localhost`），越权返 `403`，合法请求支持共享删除 `Range` 分片读取与安全响应头并降级主动格式；同时 MUST 提供本机上行 `Blob` 旁路、双向控制帧桥接及预握手复用状态透传。

#### Scenario: `auriga-blob` 严格 `Origin` 校验、分片读取、非安全格式降级与上行旁路

- **WHEN** 分别模拟来自三平台主窗口的合法 `Range` 分片请求、对 SVG/HTML 样本的请求、缺失或伪造 `Origin` 与非主窗口的越权请求、外部 URL 导航尝试，以及经桌面壳本机附件旁路写入临时附件并释放租约时
- **THEN** 合法分片请求 MUST 返回 `206` 与完整 `Content-Range` 及全部三项安全响应头，非安全格式 MUST 强制以 `text/plain` 或 `application/octet-stream` 下发而不执行内嵌脚本，越权或缺失 `Origin` 请求 MUST 返回 `403` 且不泄漏内容，外部导航 MUST 被拦截，本机上行临时附件 MUST 写入本地存储并返回受租约保护的 `blobId`

#### Scenario: 桌面壳双向控制帧事件推送与预握手复用

- **WHEN** 桌面壳完成守护附着握手后初始化主窗口，并经双向帧桥接下发订阅与控制指令时
- **THEN** 启动状态摘要 MUST 透传已握手权威节点与能力信息供前端复用而不重复发送握手帧，服务端异步推送的全部订阅增量、快照更新与断开帧 MUST 实时定向送达主窗口事件通道而不广播至非主窗口
