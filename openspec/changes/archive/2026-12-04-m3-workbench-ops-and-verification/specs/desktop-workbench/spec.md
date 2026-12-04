# desktop-workbench Spec Delta

## ADDED Requirements

### Requirement: 外部原生会话零落库浏览、只读预览与一键登记恢复

桌面工作台 MUST 为具备会话读权限的连接提供外部原生会话面板，支持按工作区路径与受控 `@kobalte/core` 选择的 Harness ID 分页列举原生会话、以受控纯文本（零 `innerHTML`）只读预览历史，并对 `CapabilityUnsupported` 展示优雅降级提示；具写权限时支持一键登记打开或提交首条续聊消息并切入主会话订阅 `CursorStream`，浏览阶段零新增本地落库条目。

#### Scenario: 外部原生会话分页列举、不支持降级提示、防 XSS 只读预览与登记切入主会话

- **WHEN** 在桌面工作台中切换至外部原生会话面板，依次执行列出第一页并点击“加载下一页”加载游标分页、切换至不支持 `session/list` 的 Harness 观测 `CapabilityUnsupported` 响应、预览内含 `<script>`/`onerror`/`javascript:` 恶意载荷的外部会话条目、以及在具备写权限下点击“登记并打开”或提交首条续聊消息时
- **THEN** 分页列表 MUST 准确追加下一页且完整展示已登记标识，原生 `<select>` 计数为 `0`；不支持 `session/list` 时 MUST 显示可读降级说明而工作台维持可用；预览条目中的恶意载荷 MUST 仅以纯文本安全显示且零脚本执行；点击登记或继续后 MUST 调用 `external_session_prompt` 并切换回主会话视图激活对应 `sessionId` 订阅，而未登记前的浏览/预览 MUST 零新增对话列表项

### Requirement: 权限裁剪的宿主运维、脱敏诊断、一致性备份、原始载荷检查器与生命周期提醒

工作台 MUST 按 `grantedScope` 仅对 `local_owner` / `local_admin` 开放宿主运维面板（`remote_client` / `remote_notifier` 隐藏全部管理入口，`local_admin` 可正常直达而不受会话读写无权阻塞），支持实时状态观测、常用预设管理、`host_doctor` 脱敏诊断、`host_backup_create` 备份向导（明示终端 `auri backup restore` 指引）、二次确认停机、受控 `RawInspector` 原始 JSON 抽屉，以及关窗活跃确认与断连重连前端闭环。

#### Scenario: 宿主运维面板权限裁剪、脱敏诊断、一致性备份向导、停机确认与 `RawInspector`

- **WHEN** 分别以 `local_owner`、`local_admin`、`remote_client` 与 `remote_notifier` 授权加载工作台，在合规范围下查看实时宿主状态、管理常用工作区预设、触发 `host_doctor` 与 `host_backup_create`、打开关机二次确认（先取消再确认），并在时间线某条含恶意文本的条目上打开 `RawInspector` 抽屉时
- **THEN** `remote_client` 与 `remote_notifier` 下宿主运维导航及所有管理按钮 MUST 不可见，`local_admin` 下工作台 MUST 正常进入运维视图且不卡死于会话权限错误；常用预设可保存并回填至新建与外部会话入口；`host_doctor` 与 `host_backup_create` MUST 准确回显脱敏字段与备份指纹/路径并附带终端恢复指引；`host_shutdown` MUST 经 `@kobalte/core` 确认弹窗防护后才发出；`RawInspector` MUST 以受控纯文本 `<pre><code>` 完整呈现条目 JSON 字段且零触发 XSS

#### Scenario: 关窗活跃确认弹窗、异常断连显式重连与双内核新面板防溢出零退化

- **WHEN** 在 Playwright `chromium`（Blink）与 `webkit`（WebKit）双内核窄视口与标准多栏视口下分别触发 `auriga://close-guard-active` 关窗拦截事件并点击确认关闭按钮、注入 `auriga://host-disconnected` 断连通知随后点击“重新连接宿主”并完成握手、以及切换查看外部原生会话面板与宿主运维面板中的超宽路径/JSON 检查器，并复跑既有 `/?smoke=1` 冒烟用例时
- **THEN** 收到关窗拦截事件 MUST 弹出 `@kobalte/core` 确认弹窗且点击确认后触发桥接确认关窗，点击取消则保持打开；断连重连点击后 MUST 先清理旧流与状态、重新引导建连并恢复 `HostStatus` / `SessionsSummary` 订阅与顶部已连接状态徽标；全部新增面板与检查器在双内核窄视口下根文档 `document.documentElement` 与外层壳 `[data-testid="desktop-shell"]` MUST 满足 `scrollWidth <= clientWidth`、`scrollHeight <= clientHeight` 零水平/垂直溢出（且内部 `.scroll-region` 保持 `scrollWidth <= clientWidth` 零水平外溢），既有 `/?smoke=1` 与 `/` 核心用例全部通过且零 `console.error`/`pageerror`
