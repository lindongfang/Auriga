# Tests

## 共用执行条件与真实边界

- 在仓库根目录对同一干净受测提交执行。先用 `cargo test --locked -p auriga-host --test mock_acp_harness --test mock_codex_app_server --no-run` 构建对端。下文集成测试按 `cargo test --locked -p auriga-host --test <目标> <过滤词>` 分别运行，省略过滤词时跑全目标。逐项核对实际测试名、数量和断言，零匹配不算通过。
- 使用局部注册表和内存源码样本模拟未来插件。运行真实宿主适配器、扫描器及标准输入输出协议，转发次数由计数后端记录，跨进程对端为受管测试程序。未验证真实厂商程序、模型或远端缓存命中率。使用独立临时数据目录、工作区和环境快照，端口按需由系统分配。成功、失败或取消后回收受管进程树与临时资源，保护用户配置和凭据。分平台记录，缺环境记 `not-run`，脱敏日志留在 `testing/runs/isolate-native-prefix-ownership/`。

## 需求关联

| 来源文档 | 章节 | 成功判据 | 用例 |
| --- | --- | --- | --- |
| proposal.md | Success Criteria | SC1 | NPO-001、NPO-002、NPO-004 |
| proposal.md | Success Criteria | SC2 | NPO-003 |
| proposal.md | Success Criteria | SC3 | NPO-001、NPO-003、NPO-004 |

## Cases

### NPO-001 同一前缀从待认领转为唯一归属

- 用例级别：L3/L4
- 操作步骤：运行 `cargo test --locked -p auriga-host --lib harness_adapter`。以同一前缀和会话 ID 对比两份局部装配输入。先将前缀保留，分别向标准 ACP、无前缀及其他原生目标请求，并模拟目标参数自称拥有该前缀。再移出保留表，在真实局部注册表登记所有者、别名及不同前缀的另一插件，用目录快照重复校验。对照生产装配，分别尝试登记 `pi-rpc:`、`claude-stream:`、`auriga-native:`、`acp:`，覆盖首尾空白、空前缀及重复占用。
- 预期结果：保留期所有目标均返回 `CapabilityUnsupported`，仅改目标参数无法认领。迁出并登记后仅所有者和别名通过，目录只有一个该前缀。生产保留值精确冲突报 `ReservedPrefix`，空白报 `EmptyPrefix`，不同主项重复占用报 `PrefixConflict`，失败不改变原绑定。生产内置原生插件仍只有 Codex，Pi 与 agy 仍用标准 ACP。

### NPO-002 最长匹配与五个会话入口

- 用例级别：L5
- 操作步骤：运行 `driver_isolation_and_concurrency` 和 NPO-001 中的隔离单测。正反序登记 `foo:`、`foo:ext:`，另设别名和无前缀插件，对恢复、预览、删除、派生、回退逐一核对转发计数。涵盖两个待认领前缀、宿主保留值、裸 ID、长短嵌套、同轨与错轨的 `acp:`。单测另查大小写、空白项、漏列非保留目标和伪造原生 `acp:`。以可执行的 agy 测试对端恢复 `acp:valid` 作正对照。运行同目标内的预取消与进行中取消探测。
- 预期结果：去首尾空白后按大小写取最长非空匹配，顺序无关，漏列非保留目标仍参与匹配。仅命中目标或其别名可转发，每次对应计数增加一，裸 ID 交目标校验。错轨、保留值及伪造的同值冲突在转发前返回 `CapabilityUnsupported`，计数不变且无 ACP 进程启动。合法 ACP 恢复启动一个进程。预取消零派发，进行中取消不再派发后续探测。

### NPO-003 混合目录的源码隔离检查

- 用例级别：L1/L3
- 操作步骤：运行 `harness_governance_rules`。用同一规则生成器处理含原生插件和声明式标准 ACP 描述符的局部目录，核对生成的规则集合。用模拟认领后的规则扫描实际 `spi.rs` 生产代码。在共享层、装配文件和公共 ACP 代码样本中分别放入合法 ACP 标识及越界原生字面量。用原生短前缀和带首尾空白的嵌套长前缀，在长前缀所属目录分别测试单独命中和同一字符串另含独立短前缀。运行全量生产源码扫描、探针标记与跨目录导入自检。对照 `git diff acf80f73..HEAD -- crates/host` 核对扫描范围和内置注册项。
- 预期结果：规则仅覆盖原生主项，标准 ACP 自有标识与公共实现通过。模拟认领后共享隔离代码无遗留厂商前缀。共享层、装配文件或公共 ACP 代码硬编码原生 ID、前缀、环境变量或存储目录均报违规。嵌套同起点按最长归属，另一位置泄漏仍报错。驱动横向导入和伪造探针豁免仍被拦截。真实源码扫描通过，未新增全局豁免、跳过共享文件、移除隔离断言或注册占位驱动。

### NPO-004 双轨启动和恢复后的实际请求

- 用例级别：L5
- 操作步骤：分别运行 `harness_governance_d1_d11_e2e` 的 `d1_plugin` 与 `d2_d3`、`agy_acp_guardrails` 的 `acp_031`、`codex_app_server_interop` 的 `issue_426`、`standard_acp_interop` 的 `acp_resume_and_load`。核对进程实收参数和 JSON，比较默认建会话、首轮、显式改模型、卸载恢复及后续常规回合。结合 NPO-002 的 `codex_alias` 核对同代并发探测与命令换代。
- 预期结果：默认 Codex 仅 `app-server --stdio`，agy 仅 `acp`，显式自定义参数原样传递。默认 `thread/start`、`session/new` 与常规 `turn/start`、`session/prompt` 无额外配置，未改项省略或为 `null`。显式改模型只传所改项。`thread/resume`、`session/resume` 或后者不支持时的 `session/load` 复用原标识，恢复观测值不回写为下一轮覆写，无额外设置请求。同代并发探测只执行一次，不串用其他驱动或旧代缓存。
