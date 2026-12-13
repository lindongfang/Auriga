# Tests

## 共用执行条件与真实边界

在同一干净受测提交上执行，核对测试名与非零执行数。工作区外示例使用临时目录及独立构建目录。宿主回归使用既有隔离配置、工作区和受管替身子进程，检查实际进程参数与协议报文。结束、失败或取消后清理本次资源。替身不证明真实厂商服务可用，也无法测量模型缓存命中率。缺入口或环境记 `not-run`。脱敏记录放在 `testing/runs/extract-harness-api/`。

## 需求关联

| 当前增量路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| proposal.md | Success Criteria | SC1 | HAPI-001、HAPI-002 |
| proposal.md | Success Criteria | SC2 | HAPI-002、HAPI-003、HAPI-005 |
| proposal.md | Success Criteria | SC3 | HAPI-004、HAPI-005 |

## Cases

### HAPI-001 工作区外独立驱动

- 用例级别：L5
- 操作步骤：将最小示例放入工作区外的独立 Cargo 工程，清单仅直接依赖本次的 `auriga-harness-api`。在该目录执行 `cargo tree -e features` 和 `cargo run`，检查驱动描述、能力、工厂构造、建会话、结构化事件收发、取消和关闭。
- 预期结果：无需工作区特性合并、额外运行时依赖或宿主配置即可完成上述调用。接收端能逐字段核对事件，取消与关闭均有可观察结果，示例正常退出。

### HAPI-002 交互应答与提交结果分离

- 用例级别：L5
- 操作步骤：通过独立示例或 `cargo test -p auriga-harness-api` 发送含嵌套扩展字段的审批选项，选中后先暂缓确认，再分别模拟原生提交成功和失败。对未实现的可选操作调用默认实现。
- 预期结果：选项标识及原始 JSON 保真。应答送达时尚未报告提交成功，确认成功才完成成功路径，失败可区分且不挂起。默认实现明确返回不支持。

### HAPI-003 配置隔离与受限读取

- 用例级别：L5
- 操作步骤：运行 `cargo test -p auriga-harness-api` 或独立示例。返回非空初始观测，分别检查默认创建配置、默认回合及仅显式指定一项的调用。提供仅识别指定附件标识的读取替身，以等于内容长度、少一字节的上限和未知标识请求读取。
- 预期结果：观测不生成覆写，未指定维度保持空。调用方能按标识和上限裁决读取，恰好等限可读，超限或未知标识由替身拒绝。接口无需宿主目录、任意路径或数据库句柄。

### HAPI-004 十包依赖门禁与共享类型

- 用例级别：L5
- 操作步骤：运行 `cargo metadata --no-deps --format-version 1`、`cargo tree -p auriga-harness-api -e normal,build` 和 `cargo test -p auriga-node --test workspace_dependency_rules --test harness_governance_rules`。检查宿主原路径重导出，在编译检查中将两处的 `DriverTrack` 和 `NativeLifecycle` 同名类型直接互赋，核对内置注册表及默认生命周期。
- 预期结果：工作区恰有十包，接口库不依赖其他工作区包，传递依赖无宿主、下行协议实现、数据库和客户端契约。两组类型互赋无需转换，默认仍为独立会话进程，内置注册与共享守护选择未迁出或改变。

### HAPI-005 宿主启动参数与恢复后零覆写

- 用例级别：L5
- 操作步骤：运行 `cargo test -p auriga-node --test harness_governance_d1_d11_e2e`，核对 d1、d2_d3、d4_d5_d7 的进程参数、默认建连、显式模型切换、卸载恢复和共享进程复用断言。运行 `cargo test -p auriga-node --test standard_acp_interop acp_resume_and_load_refresh_observed_without_loopback_override`，分别核对 ACP 恢复和加载后的下一轮请求。
- 预期结果：ACP 按登记参数启动，Codex 替身实收 `app-server --stdio`，无额外配置或提示词标志。默认建连无隐式配置，非默认初始项只下发一次，切换仅影响指定项。常规及恢复后的 `turn/start` 未改项为 null 或省略，尤其不强写 `approvalPolicy`。ACP 的 `resume`、`load` 仅刷新观测，后续 `session/prompt` 无回传观测的配置操作。共享守护复用与回收符合原断言，避免引入破坏缓存的额外重启。
