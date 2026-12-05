## ADDED Requirements

### Requirement: 桌面工作台 `RemoteNotifier` 2A 审批角色警示、推送绑定脱敏摘要与分级撤销治理界面

具备本机管理权限（`local_owner` / `local_admin`）的桌面工作台 `HostOpsPanel` MUST 在 2A 待审队列及审批弹窗中显式区分 `notifier` 与 `client` 角色，批准 `notifier` 前 MUST 突出展示只读 `RemoteNotifier` 受限作用域警示与 64 位分段公钥指纹；在已配对设备列表中 MUST 脱敏呈现 `notifier` 的 `boundPushTargetCount` 与 `client` 的推送绑定就绪状态（严禁在 DOM 渲染原始 HPKE 公钥或完整 `pt_<32hex>`）；撤销确认弹窗 MUST 按角色分级提示级联影响；`remote_client`/`remote_notifier` 视图下上述治理界面 MUST 完全不可见，且遵守零 `innerHTML`、零原生 `<select>` 与双内核窄视口防溢出。

#### Scenario: `local_owner` 审批 `notifier` 2A 请求、核查脱敏绑定摘要、按角色分级撤销及 `remote_client` 视图隔离

- **WHEN** 在 Playwright `chromium` 与 `webkit` 双内核下（覆盖标准视口与 `390×600` 窄视口）及配套前端纯模型单测中，分别以 `local_owner` 与 `remote_client` 加载工作台并传入涵盖 `notifier` 与 `client` 的 2A 待审请求、已配对设备（含 `pushTargetConfigured`、`pushBindingNotifierId`、`boundPushTargetCount` 及实时 `paired_devices` 增量变更）时：① 在 `local_owner` 本机运维面板展开待审队列点击批准 `notifier` 请求并核对弹窗提示；② 查看已配对设备列表中的角色统计、推送中继绑定计数与客户端已绑定/未绑定徽标，同时全量检视 DOM 文本与属性确认不含原始 HPKE 公钥与 `pt_<32hex>` 路由串；③ 分别触发 `notifier` 与 `client` 设备撤销确认弹窗（先测取消再测确认撤销 `notifier` 引发级联状态刷新）；④ 切换至 `remote_client` 节点核对治理区域可见性与 DOM 布局溢出状态时
- **THEN** `local_owner` 界面 MUST 清晰标注 `notifier` 待审请求的受限只读中继提示与分段公钥指纹；已配对列表 MUST 准确呈现脱敏绑定状态与中继受管计数并在 `paired_devices` 更新后实时同步且零出现原始 HPKE 公钥或 `pt_*`；撤销确认弹窗 MUST 准确区分 `notifier`（踢断中继并级联擦除受管推送目标）与 `client`（清除客户端 HPKE 公钥与绑定）影响提示；`remote_client` 下远程设备治理卡片计数保持为 `0`；双内核下全程原生 `<select>` 数为 `0`、零 `innerHTML` 违规、零水平/垂直溢出且零 `console.error`/`pageerror`
