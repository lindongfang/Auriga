# Tests

## 共用执行条件与真实边界

- 在同一受测提交上执行。使用独立的宿主数据目录、日志目录、工作区、命令表和登录环境快照，按需分配临时本机端口。每组在成功、失败和取消后回收受管进程树和测试资源。原始记录保存在 `testing/runs/separate-harness-integration-routing/`，按平台和用例记实际执行情况。零匹配、无断言及缺少二进制或独立凭据的用例记 `not-run`。
- L5 使用真实宿主、驱动、标准输入输出、进程托管和协议控制面。对端使用 `mock_acp_harness` 和 `mock_codex_app_server` 捕获实际参数和 JSONL。计数替身仅用于核验派发和注入底层错误。L6 使用已安装的真实 CLI，在隔离的工作区和 Harness 状态下运行，记录真实握手或请求结果。
- 下文的宿主集成测试目标使用 `cargo test --locked -p auriga-host --test <目标> <过滤词>` 运行。先以 `cargo test --locked -p auriga-host --test mock_acp_harness --test mock_codex_app_server --no-run` 构建替身。核对匹配的测试名称和数量。

## 需求关联

| 当前增量路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| specs/acp-driver/spec.md | Harness 轨道与集成来源独立解析 | 目录诊断探测和会话操作采用一致驱动 | ACP-078、ACP-081、ACP-082 |
| specs/acp-driver/spec.md | Harness 轨道与集成来源独立解析 | 本机集成配置按可信来源保护 | ACP-079 |
| specs/acp-driver/spec.md | Harness 轨道与集成来源独立解析 | 目录不可读或驱动轨道冲突时失败关闭 | ACP-068、ACP-080 |

| 长期规格路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| openspec/specs/acp-driver/spec.md | 驱动目录标识与原生会话前缀唯一归属 | 主 ID 与内置目录冲突阻止发布 | ACP-068 |
| openspec/specs/acp-driver/spec.md | 驱动目录标识与原生会话前缀唯一归属 | 显式别名只能指向已登记的主插件 | ACP-068 |
| openspec/specs/acp-driver/spec.md | 驱动目录标识与原生会话前缀唯一归属 | 保留前缀与不同插件的同前缀声明被拒绝 | ACP-068 |
| openspec/specs/acp-driver/spec.md | DriverPluginRegistry 绝对二分选路与零暗中滑轨 | Auto 默认优先原生、环境变量回退 ACP 与禁止运行期静默切轨 | ACP-080、ACP-081 |
| openspec/specs/client-protocol/spec.md | 声明式按需集成 Harness 配置与目录契约扩展 | `HarnessCatalogEntry`、声明式配置字段与 `harness_config_remove` 往返、脱敏、旧版兼容及 45 变体跨端零漂移 | ACP-079 |

## Cases

### ACP-068 生产入口无替换通道与装配错误传播

- 用例级别：L1/L3/L4
- 操作步骤：运行 `cargo test --locked -p auriga-host --lib --bin auri`、`harness_governance_rules` 和 `driver_isolation_and_concurrency` 的 `public_registration`。用有效目录分别尝试公共注册入口的重名、前缀冲突和错误轨道声明，核验原路由和钩子计数。再对已登记的原生计数后端及标准 ACP 诱饵，分别注入插件目录和命令表读锁失败，调用目录、配置清单、诊断、能力探测、新建及外部只读入口，比较注入前后计数及配置文件。用 `doctor_surfaces_connected_host_failure` 核验已连接的 `auri doctor` 收到 `host_doctor` 错误后的退出码和离线路径。用 `doctor_does_not_probe_a_different_driver_track` 覆盖在线宿主轨道与当前 CLI 轨道冲突的 `--probe-acp` 请求并检查探测派发。另在本机宿主不可连接的条件下核验离线诊断。验证保守能力和生命周期端口的结果，随后取消和停机。另以局部工厂冲突触发整批装配失败，检查缓存、宿主启动、离线 `doctor` 和探针的错误映射。
- 预期结果：普通注册冲突保留已生效目录及路由，生产入口拒绝绕过注册校验。描述符和后端轨道不一致以及注册式标准 ACP 声明被拒绝，未发布失败项。插件锁失效时注册返回 `RegistryUnavailable`。目录或命令表不可读时，有错误回包的调用返回 `InternalUnavailable`，无错误返回的内部端口提供保守能力或生命周期值。在线 `auri doctor` 报告 `host_doctor` 的 RPC 错误，以非零状态退出，离线诊断入口计数为零。显式探测发现在线宿主与本机轨道不一致时返回 `InternalUnavailable`，在任何握手派发前停止。宿主不可连接时单独执行离线诊断。故障操作的原生和 ACP 派发计数不变，配置文件无改写。停机对先前接管的每个后端取消和排空各一次。整批装配失败不发布局部目录、不触发插件钩子或探测，宿主启动返回脱敏错误，诊断能明确区分不可用和未安装。错误不带原始 ID、命令或环境值。

### ACP-078 目录、诊断与会话入口共用有效驱动

- 用例级别：L4/L5
- 操作步骤：运行 `cargo test --locked -p auriga-host --lib harness_adapter`、`cargo test --locked -p auriga-host --bin auri doctor_probe_uses_local_paths_instead_of_merging_daemon_paths` 和 `agy_acp_guardrails` 的 `daem_024`。在隔离宿主上给 Codex、Pi、agy 和自定义 ACP 装配可区分的程序、参数和能力响应。对每个 ID 调用目录、运行配置、在线和离线诊断、按需能力探测、带默认配置新建、恢复、外部列举及预览。对同轨的在线诊断增加两种配置，让 CLI 和宿主使用不同的可执行路径，以及宿主有路径而 CLI 无对应程序，分别核对普通 `auri doctor` 和显式 `--probe-acp` 的整行诊断与实收探测请求。沿用动态原生别名的调用计数检查，并直接比较使用同一标准 ACP 后端的内置 agy 和自定义项。
- 预期结果：目录 `driverTrack`、诊断和配置能力的轨道与下行实际协议一致。普通在线诊断保留宿主整行。显式探测的路径、能力和握手结果均来自当前 CLI 环境。路径不同时按 CLI 的可执行文件握手。CLI 缺少程序时，行内没有可执行路径或握手结果，且不借用宿主路径生成成功结果。Codex 只调用原生入口并使用正确前缀。Pi、agy、自定义项只调用通用 ACP，分别使用对应的展示名、命令及默认参数。内置 agy 和自定义项的轨道同为 `standard_acp`，来源和可移除性不同。外部只读使用本轨协商及只读方法，无新增或提示回合请求。别名沿用其绑定的轨道和前缀，缓存按 ID 隔离。

### ACP-079 可信来源、旧配置与本机管理协议

- 用例级别：L4/L5
- 操作步骤：运行 `harness_governance_d1_d11_e2e` 的 `d1_plugin`（包括 `d1_plugin_legacy_catalog_add_preserves_builtin_settings_and_argv`）、`cargo test --locked -p auriga-host --lib legacy_default_integration_preserves_explicit_config_in_both_commit_orders`、`cargo test --locked -p auriga-control-plane harness_config_commands_enforce_scope_and_redact_remote_paths` 和 `cargo test --locked -p auriga-contract`。用隔离宿主覆盖全新数据目录、无来源的旧配置、内置项 `declarative_acp` 和自定义项 `builtin_plugin` 的旧配置。保留合成名称、路径、模式及合法 `customArgs`，比较读前、读后与重启后的记录。以本机所有者或管理员测试旧版省略 `source`、正确来源、伪造来源和显式 `Unknown` 的写入，并以目录返回的准确默认值提交 Pi、agy 的旧客户端添加请求。先从没有配置文件的环境自动发现内置项，记录内存项，提交精确默认添加后读取落盘文件，再用没有对应可执行程序的快照重开同一数据目录。覆盖重复添加、已有自定义设置时重试、逐一篡改名称、参数、路径、模式或启用标记的请求。对同一内置 ID 验证精确默认添加和显式管理员设置的两种提交顺序，比较设置值和世代，再开存储核对落盘。给 agy 命令表配置可与目录默认 `acp` 区分的合法参数，在精确默认添加后核对响应、落盘字段和子进程实收参数。更新合法内置设置后测试内置移除与自定义移除。以远端会话客户端和通知客户端重复配置清单查询、更新和移除。
- 预期结果：内置项的更新与清单返回 `builtin_plugin`、`removable: false`，自定义项返回 `declarative_acp`、`removable: true`。旧来源从可信目录归一化，读操作保留合法设置且无全量改写。旧客户端精确默认添加可建立受保护 Pi、agy 条目。原先只在内存中的自动发现项在首次显式添加时按原值落盘。重开后即使无法发现对应程序，目录仍 `integrated: true`，运行配置的值保持一致。两种提交顺序下，重开存储后均保留全部显式设置。显式设置先提交时，默认添加返回已有记录，设置和世代均保持不变。目录 `defaultArgs` 仅用于识别匹配请求，新记录无显式 `customArgs` 覆盖，agy 实收命令表配置的参数。其他冲突来源和 `Unknown` 返回 `InvalidRequest`，配置文件与派发计数不变。内置移除返回 `removed: false`，自定义移除同步清单和落盘，已有活动会话按既有流程排空。空 `customArgs`、合法自定义参数与目录 `defaultArgs` 维持原有返回语义。远端写入返回 `Unauthorized`，有读权限的远端清单继续抹除路径和启动参数，无相应令牌的远端被拒绝。旧请求和响应可解码，契约产物无漂移。

### ACP-080 原生失败和跨轨会话标识隔离

- 用例级别：L4/L5
- 操作步骤：运行 `cargo test --locked -p auriga-host --lib harness_adapter`、`codex_app_server_interop` 的 `acp_038_dual_track` 和 `driver_isolation_and_concurrency` 的 `cross_native_plugin`。分别模拟内置 Codex 后端缺失、隔离环境无 Codex 可执行程序、原生子进程启动或握手失败、`thread/start` 返回错误。对每次故障先记录标准 ACP 启动与方法计数，保留可执行的 ACP 诱饵，并注入废弃的双轨环境变量。测试建会话、诊断探针及只读入口对故障的报告。交换原生和 ACP 会话 ID，验证恢复、预览、删除、派生和回退的拦截位置。
- 预期结果：缺失或失败通过适用入口返回现有错误或明确失败诊断。Codex 原生启动成功并返回建连错误的分支能在 JSONL 中观察到该错误对应的原生请求。各故障分支的标准 ACP 子进程和 RPC 计数增量均为零。跨轨标识在派发前返回 `CapabilityUnsupported`，两侧计数均不增加。最长前缀归属、别名、裸 ID 的后端校验及正常错误映射保持原行为。

### ACP-081 启动参数与常规会话的下行线缆

- 用例级别：L5
- 操作步骤：运行 `harness_governance_d1_d11_e2e` 的 `d1_plugin` 和 `d2_d3`、`agy_acp_guardrails` 的 `acp_031`、`driver_model_permission_switch` 的 `acp_057`、`codex_app_server_interop` 的 `issue_426` 和 `standard_acp_interop` 的 `acp_resume_and_load`。比较 Codex、Pi、agy、自定义 ACP 对端实收的 `argv` 和环境，以及默认建会话、首轮、恢复和后续回合的 JSONL。分别让 ACP 接受 `session/resume` 和在同轨正常降级至 `session/load`，让恢复应答返回不同的观测配置。对照用户显式提交的单维设置和带空格的 `customArgs`。并发请求能力，再在探测进行时取消宿主，检查 RPC 和进程计数。
- 预期结果：Codex 默认参数为 `app-server --stdio`，agy 为 `acp`，Pi 和通用自定义 ACP 默认无附加参数。仅用户合法显式参数和平台既有 shim 固定前缀透传，无额外启动标志或暗改环境。默认 `thread/start`、`session/new` 仅含协议所需参数，未改项省略或为 `null`。常规 `turn/start` 与 `session/prompt` 的未改模型、权限、推理强度和工作区均省略或为 `null`，无额外 `session/set_model`、`session/set_mode` 或配置选项写请求。恢复及后续回合无观测值回写、提示词重放或缓存相关扩展参数，显式单维设置只透传已更改项。前置能力探测按同世代合并，使用短时受管进程，限于既有握手，不创建会话、不触发模型回合，取消后回收进程且无迟到缓存写入。

### ACP-082 真实 CLI 握手与原生会话探针

- 用例级别：L6
- 操作步骤：有隔离环境和适用凭据时，运行 `codex_app_server_interop` 的 `acp_038_real_codex_app_server_lifecycle_probe`，用 `-- --ignored` 执行。对可直接启动且支持 ACP 的 Pi 和 agy，以相同方式运行 `driver_model_permission_switch` 的 `acp_044_real_pi_acp_probe` 或 `acp_044_real_agy_acp_probe`，并通过宿主 `host_doctor` 或 `auri doctor --probe-acp` 进行真实连接。对已授权的独立 Codex 登录可另运行 `acp_038_real_codex_app_server_turn_probe` 验证真实回合，单独记录结果。只操作本次创建的会话并回收其资源。
- 预期结果：真实 Codex 通过宿主原生轨完成握手、新建、列举与只读请求，产生 `codex-thread:` ID。实际可用的 Pi 和 agy 在宿主诊断以标准 ACP 完成握手，诊断能力轨道为 `standard_acp`，报告按工具分别记录。若运行认证 Codex 回合，则有模型输出和可只读预览的本次会话。无合格环境的子项各自记 `not-run`。
