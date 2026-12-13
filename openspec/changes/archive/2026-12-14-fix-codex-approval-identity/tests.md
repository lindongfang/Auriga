# Tests

## 共用执行条件与真实边界

每次测试使用独立数据目录、空工作区与专用本机通道。仅同一次测试的两代宿主共用数据库，前一进程完全退出后才启动后一进程。结束、失败或取消均清理本次受管进程树和临时资源。仅在 `testing/runs/fix-codex-approval-identity/` 保存脱敏运行证据。

自动回归先在仓库根目录运行 `cargo build -p auriga-node --locked --test mock_codex_app_server --test mock_acp_harness`。使用真实宿主、协议客户端、控制库与展示库，只有 Codex 服务端由可控子进程替代。Windows 真实桌面另用已授权模型，单列结果。缺凭据、环境或入口记 `not-run`，测试过滤命中零项不得判通过。

## 需求关联

| 当前增量路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| specs/host-daemon/spec.md | Codex 既有会话跨宿主重启的审批隔离 | 重启后再次审批并拒绝过期决定 | DAEM-041 |

## Cases

### DAEM-041 同一 Codex 会话跨宿主进程审批与旧裁决隔离

- 用例级别：L6
- 操作步骤：运行 `cargo test --locked -p auriga-node --test codex_app_server_interop codex_approval_restart`。首进程完成审批，记录卡片终态与审计。新进程恢复原会话和原生线程，再触发审批。以有权客户端和合法选项先提交旧卡编号，再裁决新卡，最后重复裁决新卡，每次使用不同请求编号。核对驱动收到的响应、历史和审计。另运行同一测试目标的 `issue_426_codex_resume_observation_blind_approval_and_delayed_temp_cleanup_e2e` 检查实际标准输入输出报文。Windows 按实机指南运行 `pwsh -NoProfile -File testing/suites/desktop-workbench/vue-upgrade.ps1 -RealCodex -Model $TestModel -Interaction RestartApproval`，停机前依次拒绝、取消，重启后仅允许一次完整匹配的固定数字输出命令，核对本次线程的原生工具结果。
- 预期结果：新旧卡编号不同。旧编号被拒绝，新卡仍待决，无新增审计或原生响应。新卡合法裁决只生效一次，按所选原生决定原样响应，重复裁决被拒绝。每张卡仅有一条对应审计，旧记录和历史终态不变。真实桌面三张卡编号各异，三条审计与原生拒绝、取消和单次允许结果逐一对应。启动参数仅含核准入口，常规建会话和 `turn/start` 未改配置为 `null` 或省略，`thread/resume` 恢复的观测值不回写，不注入额外提示或重建线程。
