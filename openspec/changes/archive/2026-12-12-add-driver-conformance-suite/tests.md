# Tests

## 共用执行条件与真实边界

- 在仓库根目录针对同一提交，先用 `cargo test --locked -p auriga-host --test mock_acp_harness --test mock_codex_app_server --no-run` 编译对端，再运行 `cargo test --locked -p auriga-host --test driver_conformance` 覆盖 DCONF-001 至 DCONF-005。专项回归用 `cargo test --locked -p auriga-host --test <目标> <过滤词>`。核对实际运行的测试名和数量，零匹配不能通过。
- 每组隔离临时工作区、登录环境快照、日志和受管进程登记表。真实宿主适配器和驱动通过标准输入输出连接受管测试程序，无需端口或用户凭据。核对对端实收记录，等待有时限。成功、失败及取消均关闭会话和适配器，回收本组进程树后释放临时目录。原始执行日志仅存于 `testing/runs/add-driver-conformance-suite/`。

## 需求关联

| 来源文档 | 章节 | 成功判据 | 用例 |
| --- | --- | --- | --- |
| proposal.md | Success Criteria | SC1 | DCONF-001、DCONF-003、DCONF-007 |
| proposal.md | Success Criteria | SC2 | DCONF-001、DCONF-002、DCONF-003、DCONF-004、DCONF-005 |
| proposal.md | Success Criteria | SC3 | DCONF-006 |
| proposal.md | Success Criteria | SC4 | DCONF-007 |

## Cases

### DCONF-001 固定选路与当前连接能力

- 用例级别：L5
- 操作步骤：两种夹具走同一流程，先以异轨原生标识请求恢复，再正常建连。保持 ACP 适配器、注册和配置世代不变，依次在不同工作区用 `init.json` 声明支持恢复、仅支持加载和两者都不支持。补跑 `codex_app_server_interop` 的 `acp_038_dual_track`、`driver_isolation_and_concurrency` 的 `cross_native_plugin` 与 `driver_model_permission_switch` 的 `acp_061`。
- 预期结果：异轨请求在启动前返回 `CapabilityUnsupported`，无进程或请求增量。正常会话的轨道、进程形态、实收协议和能力符合独立预期。ACP 三次 `supports_native_resume` 依次为真、真、假，不沿用旧连接能力。Codex 保留共享守护声明，原生失败不转 ACP。

### DCONF-002 启动、新建及恢复后的常规回合

- 用例级别：L5
- 操作步骤：各组均不指定配置，发送首轮，关闭句柄后以原标识尝试恢复。让成功的恢复应答返回不同的观测配置，核实宿主已读到变化再发下一轮。逐进程比对实收参数与完整请求序列。补跑 `standard_acp_interop` 的 `acp_resume_and_load`、`codex_app_server_interop` 的 `issue_426` 和 `harness_governance_d1_d11_e2e` 的 `d2_d3`。
- 预期结果：ACP 夹具无参数，Codex 仅 `app-server --stdio`。ACP v1 的 `session/new` 仅含工作区和空 `mcpServers`，Codex 的 `thread/start` 仅含工作区。支持时按声明实收 `session/resume`、仅 `session/load` 或 `thread/resume`，带原标识及必要工作区字段。两轮 `session/prompt` 或 `turn/start` 只发送目标标识与当轮原始输入，未改模型、权限、推理强度等省略或为 `null`，无额外设置、历史重放或缓存参数。不支持时允许重新握手，必须返回 `CapabilityUnsupported`，无恢复、补建或后续回合请求。

### DCONF-003 识别虚报恢复能力

- 用例级别：L5
- 操作步骤：仅在声明同时支持恢复和加载的 ACP 夹具上设置 `AURIGA_MOCK_FAIL_RESUME_AND_LOAD=1`。沿用公共恢复流程，核对能力、对端实收顺序、实际错误和公共断言返回的差异。
- 预期结果：针对同一标识依次实收一次 `session/resume` 和一次 `session/load`，均被拒绝，未补建。仅公共断言精确指出声明支持而实际返回 `CapabilityUnsupported` 时负例通过。缺帧、超时、其他错误或任意崩溃都不能算检出虚报。

### DCONF-004 审批原文与显式取消

- 用例级别：L5
- 操作步骤：依据当前会话的交互审批能力，分别触发选择与取消两次审批。用收到的原始选项提交，逐次核对请求标识、选项原文、提交回执和对端实收回复。
- 预期结果：ACP 的选项 `42` 保持数字类型，Codex 的 `futureRule` 对象保留嵌套字段及整数字面量 `900719925474099312345`。每次回执确认提交，回复命中原请求。显式取消分别返回无选项的 `cancelled` 和 `cancel`。未声明审批时说明不适用原因，不伪造审批或通过结果。

### DCONF-005 回合取消、会话隔离与退出

- 用例级别：L5
- 操作步骤：同一适配器打开两个会话，核对原生标识、进程号和受管归属。等首个会话有输出后取消，检查对端目标和终态，再用另一会话原句柄完成回合。关闭后复查登记表和系统存活进程，包含 DCONF-003 的失败路径。
- 预期结果：两会话标识不同，ACP 分属两个进程，Codex 共享同一守护。仅目标收到 `session/cancel` 或 `turn/interrupt` 并进入取消终态。另一会话无串流，原进程存活并正常完成回合。退出前有非空进程证据，关闭后登记归零且本组进程均已退出。

### DCONF-006 三平台执行报告与实机边界

- 用例级别：L1/L5
- 操作步骤：对照 `.github/workflows/ci.yml` 和 `package.json`，逐平台检查 Windows、macOS、Linux 默认捕获模式下 `cargo test --workspace --tests --all-features --locked -- --test-threads=2` 的目标、输出及退出状态。核对两驱动、负例与真实 Harness 的记录。
- 预期结果：工作区自动发现并执行套件，成功项可见，报告区分适用能力、实际结果与不适用或未执行原因。断言失败会使命令失败。报告不含路径、原文、命令明细或凭据。无执行证据的平台单记 `not-run`。真实 CLI 本单不调用，单列 `not-run` 及原因，沿用 ACP-044、ACP-086 与 #529 的独立入口。

### DCONF-007 新驱动接入与工程门禁

- 用例级别：L1
- 操作步骤：运行 `cargo test --locked -p auriga-host --test workspace_dependency_rules --test harness_governance_rules`。对照接入说明、注册点和公共流程，逐项追踪 ACP 与 Codex 如何提供预期和观测。核对 `acp-driver`、`session-execution` 长期套件及宿主专项的对应关系。
- 预期结果：两项门禁实际执行并通过。说明列明新增驱动涉及的公共模块、夹具注册、复跑命令和保留的方言专项。两种夹具共享判据，公共流程不按驱动名分支，不接收夹具自报通过。新增同类驱动仅需提供夹具、能力预期并登记，无需修改公共判据，无重复用例编号。
