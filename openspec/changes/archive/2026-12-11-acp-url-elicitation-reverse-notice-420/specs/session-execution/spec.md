# Spec Delta: session-execution

## ADDED Requirements

### Requirement: URL 模式网页授权仅限本机拥有者操作、完整 URL 仅驻留宿主内存与只读诊断卡片投射

控制面 MUST 对 `elicitation_open_url` 与 `mode: "url"` 的 `elicitation_respond` 强制校验 `LocalOwnerOnly` 权鉴，非本机拥有者一律返 `Unauthorized` 且不消费卡片；已校验完整 URL MUST 仅驻留宿主内存，零落库零日志零外发；未知反向请求与拦截危险 URL MUST 经 `SessionActor` 投射为只读 `DiagnosticNotice` 且不污染 `AttentionTracker` 或升级 `transcript.db`。

#### Scenario: URL 模式授权仅限 LocalOwner 打开系统浏览器与完成确认，完整 URL 零落库零日志零外发

- **WHEN** 处于 `ElicitationMode::Url` 待决状态时，依次由 `RemoteClient`、`LocalAdmin`、`RemoteNotifier` 与 `LocalOwner` 调用 `elicitation_open_url` 及带 `UrlAuthCompleted`/`Cancelled` 的 `elicitation_respond`（分别覆盖未装配浏览器端口与已装配真实浏览器端口的场景），随后全量检索宿主机运行日志、`control.db`、`transcript.db`、回放缓存、历史分页返回及外部流事件中是否包含完整授权 URL 中的私密查询参数时
- **THEN** `RemoteClient`、`LocalAdmin` 与 `RemoteNotifier` 调用 `elicitation_open_url` 或针对 `mode: "url"` 调用 `elicitation_respond` MUST 一律返回 `Unauthorized` 且待决卡片保持 `Pending` 不被消费；未装配浏览器端口下 `LocalOwner` 调用 `elicitation_open_url` MUST 返回 `CapabilityUnsupported` 并保留卡片可重试/取消；已装配端口下 `LocalOwner` 打开系统浏览器后卡片推进为 `browserOpened: true` 且确认完成后冻结终态；全链路日志、数据库、流广播与历史分页结果中完整敏感授权 URL 及私密查询参数出现次数严格为 `0`

#### Scenario: 未知反向请求与拦截危险 URL 投射为只读 DiagnosticNotice 卡片且不污染 AttentionTracker

- **WHEN** 活跃会话收到驱动观察到的 `UnsupportedReverseRequest` 或因危险 `url` 被失败关闭而产生的 `BlockedExternalUrlAuth` 事件后，检查在线 `TimelineDelta`、`AttentionTracker` 待处理计数，以及宿主重启或 `transcript` 落库后的 `session_history_page` 回读结果（核对 `transcript.db` Schema 版本）时
- **THEN** `SessionActor` MUST 串行生成 `TimelineItemKind::DiagnosticNotice` 卡片并写入 `transcript.db` 回合事件流（保持 `CURRENT_TRANSCRIPT_SCHEMA_VERSION == 6` 零迁移），`AttentionTracker` 待介入/阻塞提醒计数 MUST 不因该只读通知增加，且跨重启 `session_history_page` MUST 无损还原完全脱敏的 `DiagnosticNoticePayload`
