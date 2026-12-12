# Tests

## 共用执行条件与真实边界

- 在仓库根目录针对同一受测提交执行。单测入口为 `cargo test --locked -p auriga-host --lib harness_adapter`。下文的集成测试名用 `cargo test --locked -p auriga-host --test <目标> <过滤词>` 运行，不指定过滤词则跑全目标。核对测试名、数量和断言，零匹配不能判通过。
- 每组从新表开始。对调顺序时保留相同声明。每次追加失败都比较前后 ID、描述符、原生前缀及插件和后端指针，再调用原路由并核对计数。整批失败检查返回错误且无目录发布。用局部声明和计数替身触发异常，不改全局缓存、真实配置或凭据。
- 跨进程回归先运行 `cargo test --locked -p auriga-host --test mock_acp_harness --test mock_codex_app_server --no-run`。使用独立临时数据、工作区和登录环境，按需分配本机临时端口。宿主、驱动、进程托管与标准输入输出均走真实实现，协议对端是受管测试程序，无真实厂商或模型验收。成功、失败或取消均回收进程树和临时资源，按平台记录结果，缺环境或入口记 `not-run`。

## 需求关联

| 当前增量路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| specs/acp-driver/spec.md | 驱动目录标识与原生会话前缀唯一归属 | 主 ID 与内置目录冲突阻止发布 | ACP-063、ACP-068 |
| specs/acp-driver/spec.md | 驱动目录标识与原生会话前缀唯一归属 | 显式别名只能指向已登记的主插件 | ACP-064、ACP-068、ACP-069 |
| specs/acp-driver/spec.md | 驱动目录标识与原生会话前缀唯一归属 | 保留前缀与不同插件的同前缀声明被拒绝 | ACP-065、ACP-068 |
| specs/acp-driver/spec.md | 驱动目录标识与原生会话前缀唯一归属 | 合法嵌套前缀保持最长匹配与跨轨隔离 | ACP-066、ACP-069 |
| specs/acp-driver/spec.md | 驱动目录标识与原生会话前缀唯一归属 | 共享后端的生命周期操作按实例去重 | ACP-067 |

## Cases

### ACP-063 主 ID 与内置工厂的双向冲突

- 用例级别：L3
- 操作步骤：运行注册表及内置工厂单测。用 `harness_id()` 直接返回纯空白的测试插件验证空白主 ID，避免使用会将空白还原为 `codex` 的 `CodexDriverPlugin::with_harness_id`。另测空白描述符 ID、空白内置 ACP ID 和主 ID 与描述符不符的插件。重复登记同一实例，再分别交换同名原生、同名 ACP、原生与 ACP 的声明顺序，含带首尾空白的键。对比仅大小写不同的合法项及两个独立宿主的默认目录。
- 预期结果：空白报 `EmptyId`，不符报 `DescriptorIdMismatch`，原生重登报 `DuplicateId`，涉及内置 ACP 的重名均报 `BuiltinIdConflict`。名称校验优先于前缀，互换顺序不改错误类别。合法项去首尾空白并区分大小写。默认目录依次为 `codex`、`pi`、`agy`，自定义项追加，原生 ID 列表排除 ACP。不同宿主不共享命令表或后端。

### ACP-064 别名指向、抢占与重绑

- 用例级别：L3/L4
- 操作步骤：运行注册表及适配器单测。给已登记的主项加两个别名，含首尾空白。分别以空白键、空白目标、未知目标、ACP 目标、别名目标重试。以主 ID、已有别名和内置 ACP 名称作别名，再反向用主 ID 或 ACP 抢占别名。覆盖同目标重绑及改绑另一主项。
- 预期结果：合法别名在有序 ID 和目录中各出现一次，查得同一插件与后端，前缀只出现一次。空白报 `EmptyId`，非主项目标报 `UnknownPrimary`，占用 ACP 名称双向均报 `BuiltinIdConflict`，其余名称冲突报 `AliasConflict`。原绑定保持有效，失败时未占用的键仍可合法绑定。

### ACP-065 前缀独占与失败后的重试

- 用例级别：L3/L4
- 操作步骤：运行单测及 `driver_isolation_and_concurrency`。分别声明空白、带空白的 `acp:`、`auriga-native:`、`pi-rpc:`、`claude-stream:`。两个异名插件分别用独立和共享后端，以正反序声明 `foo:` 与 ` foo: `。另登记第二个真实 Codex 插件实例并使用不同主 ID。对照 `None`、`Foo:` 和 `acp:custom:`。换前缀重试被拒 ID，再为新 ID 使用先前因重名被拒的空闲前缀。
- 预期结果：显式空白报 `EmptyPrefix`，保留完整值报 `ReservedPrefix`，异主同前缀一律报 `PrefixConflict`，含 `codex-thread:`。原所有者唯一，后端相同也不能豁免。无前缀、大小写不同及合法嵌套均允许，两次合法重试均成功。

### ACP-066 最长前缀与五个会话入口

- 用例级别：L5
- 操作步骤：运行 `driver_isolation_and_concurrency` 的 `cross_native_plugin` 测试及 `spi` 隔离单测。正反序注册 `foo:`、`foo:ext:`，增加别名和无前缀插件，再尝试冲突注册。分别向主项、别名、其他原生插件和标准 ACP 发起恢复、预览、删除、派生、回退，覆盖长短前缀、`acp:`、保留原生前缀和裸 ID。
- 预期结果：每个入口均仅向最长匹配的主项或其别名转发一次。跨插件、跨轨和未认领保留前缀在转发前返回 `CapabilityUnsupported`，目标计数不变且无进程拉起。标准 ACP 自有标识在本轨通过隔离检查，裸 ID 留给目标驱动校验。追加失败不改变分流。

### ACP-067 按插件通知、按后端取消与排空

- 用例级别：L5
- 操作步骤：运行适配器单测。主项 A 有两个别名，B 使用不同前缀并与 A 共用后端，C 使用独立后端。追加一个携带独立计数器的冲突插件。逐次调用 `apply_plugin_host_options`、`notify_host_started`、`cancel_shared_daemon_now` 和异步 `shutdown`，核对每项增量。
- 预期结果：每次选项或启动通知 A、B、C 各收到一次。每次取消和排空中共享后端与独立后端各收到一次。别名不增加调用，失败项全部计数为零，注册失败本身不触发换代、钩子或下行请求。

### ACP-068 生产入口无替换通道与装配错误传播

- 用例级别：L1/L3/L4
- 操作步骤：执行 `cargo test --locked -p auriga-host --lib --bin auri` 和 `harness_governance_rules`。用正常库的集成测试核对公开建表、`register_plugin`、`register_native_backend`、`register_alias` 拒绝占用已有名称。检查生产导出、命令热更新及单测私有替身。在单测中先登记一个原生计数后端并调用一次 `start_session`，再模拟注册表写锁失效并尝试追加插件。以原 ID 再调用一次 `start_session`，随后执行 `cancel_shared_daemon_now` 和异步 `shutdown`。用局部工厂冲突结果验证失败映射，追踪 ID 和描述符缓存、环境配置、适配器、宿主启动、离线 `doctor`、存储统计与探针的调用链。
- 预期结果：公开建表已保护内置 ACP 名称，无空表默认构造、任意 ID 挂载或替换开关可绕过检查。仅私有 `#[cfg(test)]` 可替换已登记后端并保留描述符、前缀与别名。写锁失效时追加报 `RegistryUnavailable`。原生后端的建会话计数从 1 增至 2，既有 ID 仍路由到原生插件，标准 ACP 的建会话计数保持为 0。原后端取消与排空计数各为 1。缓存不返回残缺结果，装配失败在选项、启动通知和控制面接管前中止，零探测、零回退。宿主返回脱敏 `HostStartError::Runtime`，命令行启动与离线诊断报告失败，统计和探针返回本地错误或 `InternalUnavailable`。错误不带原始 ID、命令或环境值。命令表仍允许更新。

### ACP-069 别名缓存隔离与双轨线缆回归

- 用例级别：L5
- 操作步骤：运行 `driver_isolation_and_concurrency` 的 `codex_alias`、`harness_governance_d1_d11_e2e` 的 `d1_plugin` 和 `d2_d3`、`agy_acp_guardrails` 的 `acp_031`、`codex_app_server_interop` 的 `issue_426`、`standard_acp_interop` 的 `acp_resume_and_load`。仅给显式别名配置命令，与同一适配器内独立前缀的探测后端并发请求能力，再更新命令。检查受管进程实收参数与新建、常规回合、恢复及下一轮的实收 JSON。
- 预期结果：按请求 ID 解析命令，并发同代探测只执行一次，换代与缓存互不串用。默认 Codex 参数仅 `app-server --stdio`，agy 仅 `acp`，用户显式参数原样传递。无额外启动标志或暗改环境。默认 `thread/start`、`session/new` 除必要工作区等字段外无配置覆写，常规 `turn/start`、`session/prompt` 未改模型、权限、推理强度与工作区均省略或为 `null`。`thread/resume`、`session/resume` 及不支持时的 `session/load` 只更新观测值，后续一轮无配置回写、额外设置请求或展示快照回灌。
