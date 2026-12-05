## ADDED Requirements

### Requirement: 桌面工作台 `Antigravity (agy)` 会话预设、本地 Harness 配置与风控熔断运维交互

桌面工作台 MUST 在新建会话、外部原生会话面板与常用工作区预设的受控选择器中内置 `agy`（`Antigravity (agy)`）选项；仅在具备宿主管理权限（`local_owner` / `local_admin`）的本机运维面板 `HostOpsPanel` 中提供「本地节点 Harness 与风控护栏」运维区域与扩展的 `host_doctor` 诊断视图，支持配置启用开关、自定义可执行路径、受限并发上限（`agy` 严格限定 `1..=3`）、查看合规提示（零凭证触碰与远程网关开启时的 BYOK 建议），并在任意 Harness 进入熔断态时在运维面板与本机主工作区展示脱敏风控告警横幅及受控「手动重置熔断」交互；`remote_client` 与 `remote_notifier` 下所有本地 Harness 配置与熔断控制入口 MUST 完全不可见，且全部新增界面在 `chromium` 与 `webkit` 双内核下保持零原生 `<select>`、零 `innerHTML` 及零水平/垂直溢出。

#### Scenario: `local_owner` 配置 `agy`、触发风控熔断手动重置与 `remote_client` 入口隐藏及双内核无溢出

- **WHEN** 在 Playwright `chromium` 与 `webkit` 双内核中分别以 `local_owner` 与 `remote_client` 加载工作台，在 `local_owner` 下进入宿主运维面板修改 `agy` 启用开关/自定义路径/并发上限并保存、触发 `host_doctor` 查看 `agy` 诊断与合规提示、观测风控熔断告警横幅后点击手动重置，以及在 `remote_client` 下检查对应导航与控件可见性时
- **THEN** `local_owner` 下配置保存、扩展诊断回显与熔断手动重置均 MUST 按预期更新界面状态并恢复正常态；`remote_client` 下全部本地 Harness 配置与熔断控制入口 MUST 不可见；全过程原生 `<select>` 数为 `0`、无 `innerHTML` 违规、无 `console.error`/`pageerror`，且窄视口下 `document.documentElement` 与 `[data-testid="desktop-shell"]` 满足零水平/垂直溢出
