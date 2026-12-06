# Spec Delta

## ADDED Requirements

### Requirement: 双栏弹窗式设置中心、环境节点运维、失败关闭配对与本机 2A 角色降级治理

工作台设置中心 MUST 按「环境节点 → Harness → 会话与权限 → 外观与排版 → 快捷键 → 维护与诊断」排序渲染双栏弹窗（窄屏切换顶部标签栏且 `390×600` 零溢出），按四级 `AccessScope` 裁剪入口，并在粘贴配对码后立即擦除密码框 DOM 值及支持 2A 批准时单向降级为 `RemoteNotifier`（禁止越权提级与泄露原始 HPKE 公钥或 `pt_*`）。

#### Scenario: 四级 `AccessScope` 裁剪、环境节点启停与失败关闭配对码擦除
- **WHEN** 用户在 `remote_only` 模式下开启本机宿主、在 `local_owner` 模式下二次确认停机（`host_shutdown`）或重连本机宿主，或在远程节点详情页二次确认仅断开本地连接并释放暂存附件租约（`desktop_remove_remote_node`），以及在配对抽屉密码框粘贴或输入 `auriga-pair:v1:` 配对码
- **THEN** 合法配对码仅接受 `https://` 或 `wss://` 无参数端点与 64 位十六进制 SPKI 指纹并立即令 DOM 密码框 `input.value === ""`，非法格式失败关闭阻断提交；`remote_client` 与 `remote_notifier` 物理隐藏本机运维及网关管理入口。

#### Scenario: 本机远程网关热启确认、配对码倒计时与 2A 最小权限角色降级及分级撤销
- **WHEN** `local_owner` 或 `local_admin` 确认网关热启回显信息（监听地址、TLS 模式、分组 SPKI 指纹）、刷新单次配对码倒计时、对 `client` 申请的待审 2A 请求选择确认原角色或单向降级为 `notifier` 提交 `pairing_request_decide`、对 `notifier` 申请核验禁提级警示，或按角色分级二次确认撤销已配对设备
- **THEN** 请求按 `grantedRole` 写入或拒绝越权提级，已授权设备列表仅展示角色徽章、分组指纹与脱敏推送绑定计数（`Client` 委派中继或 `Notifier` 绑定数），全量 DOM 零暴露原始 HPKE 公钥或 `pt_*` 令牌。

### Requirement: Harness 全局并发进程池、只读安装指引、自定义路径防注入与风控熔断横幅

Harness 标签页 MUST 在顶部展示「全局并发进程池（`X / globalMax`、`4 / 8 / 12 / 16` 预设与 `1..=16` 步进器）」，驱动行回显 `PATH` 路径或只读官方终端安装命令（禁内置安装更新与自定义凭证），拦截 Windows `.cmd` / `.bat` 路径并在网关开启时提示 `Antigravity` 单租户合规建议；仅当启用驱动 `circuitState === "open"` 时展示工作台顶栏下方及行内脱敏熔断横幅并支持手动重置。

#### Scenario: 全局并发池调参、Windows 批处理拦截、只读安装指引与熔断横幅重置
- **WHEN** 管理员保存全局并发进程池上限（`host_concurrency_update`）、查看未检测驱动的只读安装命令、在 `customProgram` 输入 `.cmd` 或 `.bat` 路径、在网关开启时检查 `Antigravity` 行提醒，或当任一启用驱动进入 `circuitState === "open"` 时点击顶栏下方横幅或行内「手动重置熔断」按钮
- **THEN** 全局并发上限限制于 `1..=16`、批处理路径被内联拦截、不存在任何内置安装或凭证表单；熔断横幅在 `open` 时精确出现且不泄露敏感凭据，重置（`harness_circuit_reset`）成功返回 `closed` 后顶栏与行内横幅同步消失。

### Requirement: 维护诊断三卡片、物理绝对路径备份校验与全局命令中心导航

维护与诊断标签页 MUST 集成 `host_doctor` 脱敏自检、支持本机/远程节点切换的 `storage_stats` 与二次确认 `storage_compact_cold`（`remote_client` 隐匿物理路径与本机运维项），以及强制拦截 `~` 与相对路径的 `host_backup_create` 与只读终端恢复命令；`⌘K` 命令中心 MUST 支持键盘导航跳转会话（含已归档自动切筛选）、跳过二进制源码并令已删文件直达 `Split` 视图及切换主题/密度/设置页。

#### Scenario: 诊断自检、多节点存储权限裁剪与物理绝对路径备份拦截
- **WHEN** 管理员运行 `host_doctor` 审计脱敏报告、切换本机与远程节点查看存储账单并二次确认执行冷态瘦身，或在备份路径框输入 `~/backup.auribak`、相对路径与合法绝对路径后提交 `host_backup_create`，以及切换为 `remote_client` 访问维护页
- **THEN** `~` 与相对路径被前端校验明确拦截，合法物理绝对路径生成 `.auribak` 结果并展示只读 `auri backup restore` 复制命令；`remote_client` 可查看远程存储账单但隐藏宿主机物理路径、健康自检与一致性备份卡。

#### Scenario: `⌘K` 命令中心键盘导航、已归档会话筛选切换与工作区文件过滤直达
- **WHEN** 用户按下 `⌘K` / `Ctrl+K`（或点击顶栏命令触发器）打开命令中心，使用 `ArrowUp`/`ArrowDown`/`Enter` 或搜索过滤选中已归档会话、未删除源码文件、已删源码文件（`changeKind === "deleted"`）、二进制文件或主题/展示密度/设置页入口
- **THEN** 二进制文件被跳过不出现在文件结果中；选中已归档会话自动切换侧栏筛选至 `archived` 并激活会话；选中已删源码文件直达 `Split` 对比模式；按 `Escape` 按 LIFO 焦点栈收起弹窗而不中断活跃运行回合。
