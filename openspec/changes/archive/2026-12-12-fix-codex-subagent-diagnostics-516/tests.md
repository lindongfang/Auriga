# Tests

## 共用执行条件与真实边界

在仓库根目录运行。跨进程用例先执行 `cargo test -p auriga-host --locked --test mock_acp_harness --test mock_codex_app_server --no-run`。使用隔离工作区、临时双库和日志目录，客户端进程内连接宿主，无固定端口。宿主、驱动和标准输入输出管道均为真实实现，对端为受管模拟进程，不调用真实模型。结束或取消时关闭宿主、回收进程树并清理临时目录。核对每个过滤词实际命中测试，缺环境记 `not-run`。

## 需求关联

| 当前增量路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| specs/acp-driver/spec.md | Codex 子线程未知反向请求的诊断归属 | 两个子线程与根线程交错发送未知请求 | ACP-070、ACP-071、ACP-072 |
| specs/acp-driver/spec.md | Codex 子线程未知反向请求的诊断归属 | 委派已登记但尚未发布时收到未知请求 | ACP-070、ACP-071 |

## Cases

### ACP-070 已登记未发布时的子线程诊断与来源隔离

- 用例级别：L3
- 操作步骤：运行 `cargo test -p auriga-host --locked --lib codex_subagent_diagnostic`。经 `build_codex_thread_route_config` 的建连与通知回调登记根和两个合法子线程 A、B。保持委派未发布，交错调用未知请求回调，给 A、B、根与未登记线程各用不同方法名。立即从容量充足的事件队列读取全部结果，前后核对两条发布信号。
- 预期结果：无需等待发布即可逐方法匹配到 A、B 原始子 ID 和根的 `None`，未登记来源无事件。队列中只有 `UnsupportedReverseRequest`，两条发布信号始终为假。使用修复前的映射时，应在子 ID 多出 `codex-thread:` 的断言处失败。

### ACP-071 双子交错请求的真实线缆响应与只读诊断

- 用例级别：L5
- 操作步骤：运行 `cargo test -p auriga-host --locked --test elicitation_barrier_e2e codex_subagent_diagnostic`。令 `mock_codex_app_server` 在同一常规回合连续发送 A、B 委派及交错的子、根、未登记线程未知请求，使用不同请求 ID 和可区分的方法名，包含控制字符和参数内的敏感哨兵。另给 A 发送一次审批和一次提问，由客户端显式裁决。收集流事件至回合结束，按方法名比对归属，按请求 ID 核对管道响应，停机后扫描宿主日志和双库。
- 预期结果：两条委派各自的原始子 ID 与对应诊断的外层 `TimelineDelta` 及内层 `diagnostic_notice` 一致，A 的审批、提问也使用 A。交互须在委派发布后出现，诊断与委派的先后不限。根诊断无子 ID，未登记线程无诊断或交互。每个未知请求仅回一次原 ID 的 `-32601`，无 `result`、自动允许或额外待决卡片，回合正常完成。诊断方法名已清洗，流事件、回包、日志和双库均无哨兵。`thread/start`、`turn/start` 原始 JSON 中未改的模型、推理强度、沙箱和审批策略均省略或为 `null`。

### ACP-072 根会话恢复、跨轨拒绝及原有交互回归

- 用例级别：L5
- 操作步骤：运行 `cargo test -p auriga-host --locked --test codex_app_server_interop --test elicitation_barrier_e2e --test harness_governance_d1_d11_e2e --test standard_acp_interop -- acp_035_ acp_036_ acp_038_dual_track acp_046_ acp_055_ d10b_unknown_reverse d1_plugin_routing d2_d3_empty_model acp_resume_and_load --test-threads=1`。核对现有原生生命周期、交互取消、休眠恢复、跨轨拒绝、诊断和线缆断言。
- 预期结果：根原生 ID 保留单个 `codex-thread:` 前缀，休眠后从历史记录恢复至原始根线程，跨轨 ID 被拒绝。子审批和提问的发布及取消行为保持，根未知请求仍回 `-32601` 且不泄露参数。内置 Codex 启动参数仅为 `["app-server","--stdio"]`，常规建连和回合无隐式覆写，`thread/resume` 后的下一轮不回填观测配置，标准 ACP 的 `session/resume` 和 `session/load` 恢复均不补发设置命令。
