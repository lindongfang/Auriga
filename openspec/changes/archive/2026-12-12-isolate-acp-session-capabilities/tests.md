# Tests

## 共用执行条件与真实边界

- 每组使用独立临时数据、日志和工作区目录以及测试专用登录环境快照。通过本地进程内客户端连接 `HeadlessHost`，无需固定端口。宿主、控制面、受管进程和标准输入输出管道均走真实实现，`mock_acp_harness` 与 `mock_codex_app_server` 仅替代协议对端。L5 覆盖跨进程链路，不作为外部厂商程序或云端模型的 L6 验收。
- 从仓库根目录运行 `cargo test -p auriga-host --locked --lib`、`cargo test -p auriga-harness-driver --locked` 和 `cargo test -p auriga-host --locked --test mock_acp_harness --test mock_codex_app_server --test driver_model_permission_switch --test standard_acp_interop --test codex_app_server_interop --test workspace_dependency_rules --test harness_governance_rules`。核对指定用例实际命中，夹具只提供对端进程，不计作断言。缺平台、入口或环境记 `not-run`。
- 按进程、工作区和会话标识关联启动参数、握手与出站 JSON。仅保留测试数据，日志和数据目录不得含诱饵凭据。正常、失败或取消均关闭句柄及宿主，检查进程登记和操作系统中的受管进程树归零，清理本次临时目录。执行记录仅存 `testing/runs/isolate-acp-session-capabilities/`。
- 复跑长期套件 ACP-057、ACP-058 以及 `probe_cache` 单测。核对仅查目录时同一集成、同一世代的并发请求合并为一次中立目录 `initialize`，零 `session/new` 和 `session/prompt`。核对空握手保留既有候选及配套默认，失败冷却、停机取消、换代淘汰及旧代迟到成功或失败隔离仍成立。新代可在旧代未完成时独立探测。

## 需求关联

| 当前增量路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| specs/acp-driver/spec.md | 标准 ACP 目录发现与当前连接能力隔离 | 同世代异构工作区新建、并发与恢复 | ACP-061 |

## Cases

### ACP-061 ACP 握手能力矩阵、同世代跨会话隔离、部分成功与零覆写

- 用例级别：L3/L4/L5（Windows/macOS/Linux）
- 操作步骤：运行 `driver_model_permission_switch` 中的 `acp_061` 及下述协议、宿主和恢复回归。每组先使用干净宿主，组内固定集成 ID、配置世代和适配器实例，不改启动命令或重载环境。
  1. 覆盖冷态、未声明能力、v1 `listSessions`、v2 `capabilities.session.list` 和 `session: {}`，分别解析 `promptCapabilities.image` 为真、假和缺失。对照原生 Codex 和 `ProbeHarnessPort` 的 `codex`、`pi`、`agy`、`unsupported-harness`。
  2. 用各工作区同名相对文件控制 `initialize`。A 支持图片、列举、恢复与加载，B 明确禁用图片、资源链接、列举、恢复与加载。两边分别报告不同默认模型和权限。另测 B 不返回任何候选及默认值、B 返回包含 A 默认项的候选但省略默认值。每次均检查本连接握手和会话响应。
  3. 分别按 A→B、B→A 及并发建连，按会话标识核对两侧已建连的 `session_list` 摘要及 `session_configs()` 快照，另读目录。串行时在第二次建连后复查先前会话，并发时等待两个连接均完成再分别核对。对 A、B 各发送默认首轮，再用各自有权访问且符合内联预算的图片验证操作和线缆。
  4. 关闭旧句柄，用原生会话 ID 重新握手，分别覆盖双路径均不支持、支持 `session/resume`、仅支持 `session/load`。成功恢复时让新连接与旧连接的图片能力不同，以恢复响应给出区别于握手的新默认或省略默认，核对恢复后首轮。
  5. 检查探针、新建、恢复的进程启动参数和实际 JSON 请求。回归标准 ACP 与 Codex 的多轮和空闲恢复。另令 ACP 先成功切换权限再拒绝模型，向两轨及探针传入未声明的会话和回合扩展选项。
- 预期结果：按会话逐项比对，目录结果仅用于确认缓存行为。
  1. 冷态 ACP 六位全假。成功握手后交互审批和提问为真，原生恢复、外部列举、外部预览、图片分别等于本次 `resume` 或 `load`、`list`、`load`、`image`。v2 空 `session` 对象仍可恢复，不能加载。两轨与探针按实际支持声明，未声明的选项描述符为空。
  2. A、B 在两种顺序及并发下都只显示本连接的能力、模型和权限。本次会话响应明确报告的值优先于同一连接的握手。B 新建且未声明默认时，摘要与观测值均为空，不借 A 的默认值或候选首项。B 未报候选时会话候选也为空。无用户修改时待下发和保留的覆写项均为空。
  3. 目录六位跟随最近成功写入的同代握手，A 后接空候选的 B 仍保留 A 的目录候选及配套默认。新候选非空时按对应维度替换，即使有同名候选也不沿用旧默认值。A 的下行包含 `image` 块，B 返回 `CapabilityUnsupported` 且该图片请求不下行。
  4. 两条恢复路径都不可用时返回 `CapabilityUnsupported`，不发 `session/resume`、`session/load` 或 `session/new`。成功恢复按新握手和本次响应更新，正确使用原生 ID 和所支持的方法，目录及先前连接不得重新启用新握手禁用的能力。恢复响应遗漏的默认项不借用其他会话，允许保留同一会话自身的既往观测。
  5. 启动仅带必要入口和用户配置参数，无私加 `-c`、`--model` 等。未改配置的 `session/new`、`session/resume`、`session/load`、`session/prompt` 与 `turn/start` 未改项均省略或为 `null`，新建后与恢复后首轮均无 `session/set_model`、`session/set_mode` 或其他配置请求。部分失败的 `SessionConfigApplyError.applied_patch` 只含实际生效的权限。未声明的 `session_options`、`turn_options` 明确返回 `CapabilityUnsupported`，无对应调用下行。
