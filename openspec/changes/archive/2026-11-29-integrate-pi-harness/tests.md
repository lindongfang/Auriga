# Pi 接入配置与 ACP 兼容性验收测试套件

本文由独立 `tester` 依据 [proposal.md](proposal.md)、[design.md](design.md)、[pi-harness-compatibility](specs/pi-harness-compatibility/spec.md) 增量规格及平台真实代码边界编写，定义活跃变更 `integrate-pi-harness` 的可重复、可证伪验收用例。全部运行日志、脱敏协议抓包、环境快照与清理证据保存在本地被 Git 忽略的 `testing/runs/integrate-pi-harness/` 目录，精简逐例结论后续由主执行者回填至 `plan.md` 的 `Verification Results` 章节。

## 共用执行条件与真实边界

- **角色独立性与受测提交绑定**：`tests.md` 编写与后续正式验收均由不继承 `coder` 开发对话的独立 `tester` 会话执行；集成验收绑定单一受测本地分支 Git `commit SHA`（核对 `git rev-parse HEAD` 且受跟踪工作区 `git status` 干净），零用例、仅启动截图或开发自评均不作为通过依据。
- **隔离数据目录、动态回环端口与 Pi 私有状态根**：所有节点、探针与端到端用例均使用仓库 `.tmp/` 下的独占临时 `data_dir`、独立 SQLite 实例、操作系统动态分配的本地回环端口（`127.0.0.1:0` 或动态空闲端口），以及位于 `.tmp/` 下的独立工作区和隔离 Pi 配置/会话/Agent 目录（通过启动配置 `environment` 显式覆盖相关路径变量）。验收全过程仅只读探测并调用本机已安装的 `pi` 入口，当次实测观察到的 `pi` 版本与外部 ACP 服务端版本仅只读记录于 `testing/runs/integrate-pi-harness/` 脱敏报告；严禁在任何 `package.json`、锁文件、`app/Cargo.toml`、配置模板、探针脚本或平台代码中固定、打包、校验或锁定特定 `pi` 版本，验收运行前须在注入任何测试隔离环境变量前先解析并锁定当前 OS 活动用户的真实 Pi 状态根目录（依次检查宿主继承的 `PI_CODING_AGENT_DIR`、`%USERPROFILE%\.pi\agent`，以及从本机已解析 `pi` 可执行入口推导出的用户状态目录），`PIH-013`、`PIH-014` 与 `PV4` 统一复用该动态基线；若无法解析或该状态根目录不存在，则显式将“用户状态零污染”记为未验证（`unverified`）而非静默判为通过；严禁修改、安装、升级、降级或删除用户真实 `~/.pi` 状态根目录及其原生会话、认证与扩展。在用户明确授权使用本机已安装 Pi 完成在线闭环验收后，仅允许向 `.tmp/` 独占临时 `PI_CODING_AGENT_DIR` 按文件级只读复制最小认证/模型配置（`auth.json`、`models.json`、`models-store.json` 及将 `sessionDir` 固定到 `.tmp/` 隔离会话目录的剥离版 `settings.json`，绝不复制用户原生会话、扩展或插件目录），并在 `finally` 中完整删除；`PIH-012` 仍保留空隔离目录无凭据 `-32000` 负向验证，`PIH-013` 对 `auth.json`、`models.json`、`models-store.json` 一律只比对元数据（内容完整性记 `unverified`）且严禁在任何输出或日志中读取、打印 API Key 或模型供应商私密配置。
- **Windows 受管进程树与 Job Object 归零清理**：对齐 [process_owner.rs](../../../../app/src/platform/process_owner.rs)（`OwnedProcess::spawn` 校验 `executable` 与 `cwd` 均为绝对路径、以 `CREATE_SUSPENDED` 直接调用 Win32 `CreateProcessW` 无隐式 Shell 封装并绑定 `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` 后再 `ResumeThread`），实例关闭、节点停止、测试失败或取消时须在协调退出后确认所属 Windows Job Object 活动后代进程数（`ShutdownReport.active_processes`）归零（覆盖外部 ACP 服务端及其拉起的 `pi` RPC 子进程与工具孙进程）；严禁按 `pi`、`pi.exe`、`node`、`node.exe` 进程名批量强杀，超时未收敛时保留 Job 所有权与清理责任。
- **L1–L6 分层执行边界与诚实 `not-run` 规则**：
  - **L1（静态构建与零漂移）**：核验受跟踪产品源码与构建清单无无关修改、无 `pi` 版本绑定、模板/文档无密钥或本机私密路径，并运行 `npm run check`、`npm run build:rust`、`npm run check:spec` 与 `git diff --check`。
  - **L2–L4（供应链审查、模板/文档契约与编解码/Web 表单单元测试）**：覆盖 `testing/probes/pi-harness/discovery/` 候选适配器（如 `pi-acp`）的来源/许可证/审计审查（仅隔离锁定适配器自身测试依赖、绝不引入 `pi`）、Windows 原生 PE 绝对路径 `format: 1` 配置模板校验、实现文档与真实源码一致性，以及 [node_configuration_profile.rs](../../../../app/src/adapters/acp/node_configuration_profile.rs)（`parse_profile` / `decode_profile`）与 [workspace-catalog-view.ts](../../../../clients/web/src/management/workspace-catalog-view.ts)（`validateInstallHarnessInput` / `parseLaunchArgsLines`）的分层对照单测。
  - **L5（受控协议与隔离探针验证）**：参照 [testing/probes/codex-session-loop/README.md](../../../../testing/probes/codex-session-loop/README.md) 边界，使用 `testing/probes/pi-harness/discovery/` 探针以及基于 [strategy.rs](../../../../app/src/adapters/acp/strategy.rs) 与 [state.rs](../../../../app/src/adapters/acp/transport/state.rs) 的真实节点/受控对端，验证 ACP v1/v2 握手、未声明标准客户端委托能力（不提供 `fs`/`terminal` 能力）与非审批反向请求统一返回 `-32601` 下的外部 ACP 服务端 + 本机 `pi` 真实行为、入口拒绝、升级解耦、结构保真、恢复/历史分离、权限断线及取消/关闭收敛。
  - **L6（真实节点与端到端闭环）**：编译并运行内嵌最新前端产物的真实 `acp-remote.exe` 二进制，在隔离 `data_dir`、动态回环端口、同源 Web/WSS、真实外部 ACP 服务端与本机 `pi` 上执行完整端到端验证。
  - **禁止 `LX` 与禁止替身代签**：本套件全部场景均可由命令、探针、单元测试、Windows Job/进程表检查及同源 Web/WSS 工具验证，不设 `LX` 用例；若受测环境缺失本机 `pi` 可调用入口、可用外部 ACP 服务端或与用户真实目录隔离的模型/API 凭据，对应依赖真实执行或真实 LLM 推理轮次的步骤及用例必须如实记为 `not-run` 并列明缺失前置，绝不私自安装 `pi`、绝不读取用户真实 `~/.pi` 凭据，也绝不以文档调研、受控 mock 或 Codex 验收结果冒充 Pi 真实验收通过。
- **日志脱敏与文档路径卫生**：受跟踪文档禁止使用 Markdown 超链接指向 `.gitignore` 忽略目录（如 `testing/runs/`、`.tmp/`、`node_modules/`、`target/`）或尚未落盘的规划产物，统一使用行内代码反引号路径；所有保存至 `testing/runs/integrate-pi-harness/` 的报告与日志均不得包含 API Key、Token、私钥、配对码或敏感用户会话正文。

## 需求关联

| 当前增量路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| specs/pi-harness-compatibility/spec.md | Pi 接入身份与入口可追溯 | 通过外部 ACP 服务端接入 | PIH-001、PIH-002、PIH-003、PIH-005、PIH-014 |
| specs/pi-harness-compatibility/spec.md | Pi 接入身份与入口可追溯 | 入口缺失或提供非 ACP 输出 | PIH-004、PIH-014 |
| specs/pi-harness-compatibility/spec.md | Pi 能力按当前 ACP 连接处理 | 标准操作不支持 | PIH-005、PIH-006、PIH-014 |
| specs/pi-harness-compatibility/spec.md | Pi 能力按当前 ACP 连接处理 | 程序或适配器升级 | PIH-007 |
| specs/pi-harness-compatibility/spec.md | Pi 内容保真与限制可见 | 收到结构化工具内容 | PIH-008、PIH-014 |
| specs/pi-harness-compatibility/spec.md | Pi 内容保真与限制可见 | 适配器存在结构丢失或输入降级 | PIH-003、PIH-008 |
| specs/pi-harness-compatibility/spec.md | Pi 恢复与历史分别验收 | 恢复成功但无完整重放 | PIH-009、PIH-014 |
| specs/pi-harness-compatibility/spec.md | Pi 恢复与历史分别验收 | 原生引用或适配器映射失效 | PIH-009 |
| specs/pi-harness-compatibility/spec.md | Pi 权限与进程链受节点管理 | 真实权限请求与页面断线 | PIH-010、PIH-014 |
| specs/pi-harness-compatibility/spec.md | Pi 权限与进程链受节点管理 | 取消或关闭未确认 | PIH-011、PIH-014 |
| specs/pi-harness-compatibility/spec.md | Pi 兼容证据与用户数据隔离 | 缺少本地路径或隔离环境 | PIH-012、PIH-014 |
| specs/pi-harness-compatibility/spec.md | Pi 兼容证据与用户数据隔离 | 验证失败后清理 | PIH-013、PIH-014 |

## Cases

### PIH-001 零产品代码漂移、无 Pi 版本绑定与全仓静态构建基线验证

- 用例级别：L1
- 操作步骤：在受测固定 `commit SHA` 上核对 `git status` 与相对分叉基线的 `git diff --name-only`，检查 `app/src/`、`app/Cargo.toml`、`app/Cargo.lock`、`clients/web/src/`、根 `package.json`、`package-lock.json` 与 `clients/web/package.json`（及锁文件）未混入未授权产品改动且未引入 `pi` 包或版本约束；扫描 `testing/probes/pi-harness/`、`docs/implementation/` 与配置模板确认无 `pi` 版本锁定/白名单逻辑、无用户真实绝对路径且无明文密钥或测试凭据；随后在仓库根目录执行 `npm run check`、`npm run build:rust`、`npm run check:spec` 与 `git diff --check`，并将实际命令、测试计数与退出码写入 `testing/runs/integrate-pi-harness/`。
- 预期结果：产品源码与根/Rust/Web 依赖清单均保持零无关漂移，全仓任何清单、锁文件、配置模板或脚本均不绑定、打包或校验特定 `pi` 版本；模板与文档通过无密钥、无真实本机路径审查；`npm run check`、`npm run build:rust`、`npm run check:spec` 与 `git diff --check` 全部返回退出码 `0` 且输出有效非零编译/测试计数。

### PIH-002 探针供应链许可证审查、Windows 原生 PE 模板契约与说明文档边界核验

- 用例级别：L2
- 操作步骤：审查 `testing/probes/pi-harness/discovery/` 目录的包清单、锁文件及候选外部 ACP 服务端（如 `pi-acp`）来源、仓库维护状态、许可证及 `npm --prefix testing/probes/pi-harness/discovery audit --audit-level=high`（如探针含第三方包），确认仅锁定适配器自身测试依赖而不引入 `pi` 本体且与产品锁文件完全隔离；校验 `testing/probes/pi-harness/profiles/` 下的 `format: 1` 配置模板采用 Windows 绝对路径原生 PE 占位符（如 `C:\...\node.exe`）、独立参数数组与隔离环境变量占位，且通过 `parse_profile` 严格格式解析；对照 `app/src/adapters/acp/node_configuration_profile.rs`、`app/src/adapters/acp/strategy.rs`、`app/src/platform/process_owner.rs` 与 `clients/web/src/management/workspace-catalog-view.ts` 逐条核对 `docs/implementation/pi-harness.md` 与 `docs/implementation/pi-harness-web.md`。
- 预期结果：探针依赖供应链与许可证合规结论明确、零未处理高危审计告警且零 `pi` 版本锁定；`format: 1` 启动模板满足 Windows 绝对路径原生 PE 无 Shell 约束、无密钥、无本机私密路径并可通过 `parse_profile`；两份实现与使用说明准确反映单入口模型、Windows `CreateProcessW` 约束、空标准客户端委托能力及 Web 表单字段限制，未虚报未实现能力。

### PIH-003 format: 1 底层配置编码合同与通用 Web 表单暴露字段分层验证

- 用例级别：L2、L3
- 操作步骤：运行针对 `app/src/adapters/acp/node_configuration_profile.rs`（`parse_profile`、`decode_profile`、`setup`）与 `app/src/adapters/acp/strategy.rs`（`validate_setup_caps`、`new_session`）的 Rust 单测与目录文档测试，传入含空格、双引号、非 ASCII 字符及保留首尾空白的 UTF-16LE Base64 参数、显式环境覆盖、非空 `mcp_servers` 与自定义 `extra`（分别测试对端已声明与未声明对应能力位，以及保留键冲突）；同时运行针对 `clients/web/src/management/workspace-catalog-view.ts`（`validateInstallHarnessInput`、`parseLaunchArgsLines`、`parseLaunchEnvLines`、`parseAdditionalDirectoriesLines`）的 Vitest 单测，验证含多行首尾空白的参数文本、`env`、`wire` 与 `additionalDirectories` 输入序列化结果。
- 预期结果：底层 `format: 1` 通道完整无损往返 UTF-16LE 参数中的空格、引号、非 ASCII 与首尾空白，`mcp_servers` 与 `extra` 在对端声明支持对应能力时原样进入出站载荷，未声明能力位或含保留键时被精确拒绝为 `AcpError::UnsupportedCapability` / `CatalogError::InvalidConfiguration`；通用 Web 表单仅输出绝对路径 `executable`、按行 `trim` 过滤空行后的 `args`、`environment`、`wire` 与 `additionalDirectories`，固定提交 `mcpServers: []` 与 `extra: {}`，验证结果严格分层记录两者范围差异。

### PIH-004 缺失入口、相对路径、非 PE 脚本及非 ACP 原始输出拒绝验证

- 用例级别：L3、L5
- 操作步骤：在隔离环境下通过 `app/src/platform/process_owner.rs`（`OwnedProcess::spawn`）与节点启动/ACP 连接路径分别提交四类负向场景：(1) `executable` 为相对文件名（如 `node.exe` 或 `pi`）；(2) `executable` 为绝对路径 `.ps1` PowerShell 脚本；(3) `executable` 为指向不存在文件的绝对路径；(4) 绝对路径原生可执行入口在建连后直接向标准输出打印原始 Pi RPC JSON 或普通非 ACP 文本而非合规 ACP `initialize` 响应（同时在 `environment` 中注入带标记的测试哨兵环境变量用于脱敏检查）。
- 预期结果：相对路径 `executable` 被 `OwnedProcess::spawn` 直接拒绝为 `ProcessOwnerError::InvalidSpec`；`.ps1` 脚本与缺失路径均在 Win32 `CreateProcessW` 阶段确定性失败（`ProcessOwnerError::Windows`），绝不通过 `powershell.exe` / `cmd.exe` 隐式包装兜底，也绝不静默安装、下载或锁定 `pi`；非 ACP 输出（包括 Pi RPC）被明确拒绝为协议/初始化错误，不降级为 RPC 或模拟握手，且所有错误日志与返回值均不包含哨兵环境变量值。

### PIH-005 隔离探针 ACP v1/v2 握手、空客户端能力声明与反向请求 -32601 真实取证

- 用例级别：L5
- 操作步骤：在 `.tmp/` 下创建全新独占隔离目录与独立工作区，通过环境变量重定向使外部 ACP 服务端（如 `pi-acp`）拉起本机已安装 `pi` 且完全隔离用户真实主目录；执行 `testing/probes/pi-harness/discovery/` 探针以只读方式采集并记录当次观测到的本机 `pi` 版本与外部 ACP 服务端 `agentInfo`/`info`（`name`、`version`），分别发送 ACP v1 与 v2 `initialize`（标准客户端能力不声明 `fs`/`terminal` 委托，对齐 `app/src/adapters/acp/strategy.rs` 的初始化结构）；随后通过真实节点连接状态机（`app/src/adapters/acp/transport/state.rs`）触发会话并捕获对端是否向客户端发起 `fs/*`、`terminal/*` 等未声明反向请求。
- 预期结果：探针与节点只读记录当次观测的外部 ACP 服务端和本机 `pi` 信息，不校验或绑定特定 `pi` 版本；对端对平台已实现的 ACP v1/v2 按规范响应时正确绑定协商版本与能力，不支持版本明确拒绝；任何非 `session/request_permission` 的反向请求均由 `reserve_unsupported` 严格返回 JSON-RPC `-32601`（`Method not found`），报告如实记录在平台不提供客户端文件/终端委托能力时 `pi-acp` + 本机 `pi` 是转为 Pi 内置本地工具执行还是被 `-32601` 阻断，不私自新增客户端委托能力。

### PIH-006 标准能力缺失与未声明操作独立报错（不影响其余可用能力）验证

- 用例级别：L5、L6
- 操作步骤：在真实外部 ACP 服务端（当其实际缺少 `session/list`、`session/load`、`session/resume`、`session/close`、`additionalDirectories`、`mcp` 或特定非文本输入能力中的部分能力时）与受控 ACP 协议对端对照上，依次触发未提供或未声明的标准操作；校验节点策略层、WSS 控制接口与 Web 工作台展示的错误归因，并在同一接入实例/会话上继续执行已支持的标准操作（如新建会话、文本输入或读取当前连接输出）。
- 预期结果：对端未支持或未声明的标准能力在策略与接口层明确报告操作不支持或对应标准错误（绝不伪报成功、绝不静默新建替代会话或编造私有桥接）；同一接入下的其他已支持标准能力仍保持独立可用且不在界面或报告中将整个 Pi 接入判为不可用；报告逐项区分“对端不支持”、“平台未实现”与“已可用能力”。

### PIH-007 Pi 本体与外部 ACP 服务端升级更换后无缝重协商与历史归属隔离验证

- 用例级别：L5
- 操作步骤：保持平台全部源码、目录 schema 与启动配置结构不变，在受控协议对端及可替换隔离外部 ACP 入口上构造前后两代组件组合（`Combo-A` 与升级/更换后的 `Combo-B`，变更 `agentInfo.version`、声明能力集或协商版本，并覆盖“升级后兼容”与“升级后某标准操作变为不支持”两分支）；先完成 `Combo-A` 建连与部分能力验证并保存带版本归属的报告，再将入口切换/升级至 `Combo-B` 建立全新连接并调用标准操作。
- 预期结果：平台无需修改代码、配置字段或维护版本白名单即可按新连接的实际 ACP `initialize` 协商结果运行；兼容升级沿标准路径继续可用，升级导致的不兼容操作直接返回实际错误而不静默更换原生会话；`Combo-A` 的历史验收记录原样保留其原组合版本归属不被覆盖，针对 `Combo-B` 尚未重新执行验收的能力范围显式标为未验证且不阻断运行时标准调用。

### PIH-008 结构化内容保真、未知结构安全保留与适配器/表单限制分层报告验证

- 用例级别：L5、L6
- 操作步骤：在隔离会话中经真实外部 ACP 服务端（具备隔离凭据时）及受控 ACP 协议对端发送并接收多类型结构化内容：文本分片（`agent_message_chunk`）、思考流（`agent_thought` / `agent_thought_chunk`）、工具创建与多次原位更新（`tool_call` / `tool_call_update`，含状态变更、差异及路径字段）、大整数/乱序对象等必要原始字段以及未知 `sessionUpdate` / 扩展字段；同时验证由底层 `format: 1` 传入的非空 `mcp_servers` / `extra` 或非文本输入块（`image` / `resource`）在外部适配器侧的真实传递表现。
- 预期结果：平台及视图完整保留已实现的思考、文本、工具首次原位更新与后续文字相对顺序及必要原始字段，未知结构按通用规则安全保留并提示展示限制（不静默丢弃且不执行主动内容）；若真实外部适配器忽略 `mcp_servers`/`extra` 等启动配置、丢失思考/差异字段或将不支持的输入类型静默转为文本，报告严格附上抓包对比证据将未保真项记为失败或限制（不由平台伪造缺失结构），并清楚区分“外部适配器局限”与“通用 Web 表单当前固定 `mcpServers: []`、`extra: {}`”。

### PIH-009 原生恢复与历史重放分离验证及失效原生引用/映射拒绝验证

- 用例级别：L5、L6
- 操作步骤：在隔离节点与真实外部 ACP 服务端/受控对端上分别测试：(1) 同一显式接入来源与 `nativeSessionId` 在释放或断开重建后通过 `session/resume` 恢复成功但对端不支持标准全量历史重放（或重放不完整）时，检查继续输入执行与视图历史限制提示；(2) 若对端支持 `session/load` / V2 重放，核验标准重放完成与本地展示状态区分，确认平台不把展示缓存重灌给 Pi 充当上下文且不私自读取适配器映射文件或 Pi 原生会话文件；(3) 传入已失效/不存在的 `nativeSessionId` 或模拟外部适配器会话映射损坏/丢失，触发恢复、读取与继续输入操作。
- 预期结果：恢复成功但无完整重放时，“上下文恢复与可执行状态”和“历史不完整”分别表达，页面明显提示历史不完整及缓存丢失无法补回，绝不宣称历史同步完成；原生引用或适配器映射失效时，标准恢复与新输入明确报告失败及已知范围，绝不静默新建替代会话，也绝不按正文、文件路径或时间猜测原生身份。

### PIH-010 空客户端能力下真实权限请求裁决、页面断线存活与失效请求阻断验证

- 用例级别：L5、L6
- 操作步骤：在隔离节点、真实外部 ACP 服务端（配合隔离工作区内需要权限判定的命令，若适配器在空客户端能力下完全不发起权限请求则辅以受控 ACP 对端对照）与可信 Web/WSS 客户端上执行两段测试：(1) 观察外部 ACP 服务端 + `pi` 在未声明客户端 `fs`/`terminal` 委托能力时是否实际发出 `session/request_permission`；发出请求并挂起后立即断开当前控制端 WSS 页面再重连（或切换另一有权客户端查看），随后完成唯一定向裁决与持久化交付；(2) 在另一权限请求挂起后使连接代际失效、原请求被取消或节点重启，随后尝试复用旧待决记录提交允许裁决。
- 预期结果：页面 WSS 断线不终止节点对 ACP 服务端及 `pi` 进程树的管理，在途执行、输出与有效待决审批在断线后保持可达；有效请求须经过控制权核验、唯一裁决与可靠落库后再交付，已失效/取消/跨代际请求绝不重发或默认批准；若实测确认真实外部适配器在空客户端能力下不产生 `session/request_permission`，报告须如实记录“外部适配器未提供该能力”，严禁以受控对端替身结果代签真实适配器审批通过。

### PIH-011 会话取消可靠终态判定、Windows Job 后代进程树归零与防误杀隔离验证

- 用例级别：L5、L6
- 操作步骤：在 Windows 隔离环境中以 `OwnedProcess::spawn` 启动外部 ACP 服务端及其拉起的 `pi` RPC 子进程，并在测试分三阶段依次执行独立断言：**阶段 (1) 单会话取消（共享实例与第二会话存活）**：在同一外部 ACP 实例上并发建立会话 `S1` 与对照会话 `S2`，对长耗时运行中的 `S1` 发起 `session/cancel`（分别验证返回可靠取消终态与注入取消无确认超时两分支），并在取消完成后令 `S2` 执行一次标准操作；**阶段 (2) 正常关闭整实例/节点（Job 归零与 Job 外进程防误杀）**：在节点受管 Job 之外另起一个独立对照进程后显式关闭该 ACP 实例或停止节点，核查 `app/src/platform/process_owner.rs` 的 `ShutdownReport`（`disposition`、`active_processes`）及 Windows 进程快照；**阶段 (3) 关闭超时未收敛（保留清理责任）**：在独立受控子孙进程滞留场景下触发关闭超时预算，观察 `ShutdownReport` 并随后解除滞留复核最终收敛。
- 预期结果：阶段 (1) 中 `S1` 仅在取得可靠原生取消终态时解除前台阻挡、超时未确认时不冒充已停止或放行后续危险派发，常驻 `pi-acp`/`pi` 进程可继续保留，且同共享实例上的 `S2` 全程不受影响并能完成标准操作；阶段 (2) 中整实例/节点正常关闭后所属 Windows Job Object `active_processes == 0`（外部 ACP 服务端、`pi` 及全部工具孙进程全部退出），且 Job 之外的对照进程全程存活不受影响（绝不按 `pi`/`node` 进程名批量强杀）；阶段 (3) 中关闭未收敛时返回 `ShutdownDisposition::Incomplete` 且继续保留 Job 所有权与清理责任而非误报已释放，解除滞留后复核 `active_processes == 0`。

### PIH-012 缺失本地 Pi 入口或无凭据隔离负向与零自动安装验证

- 用例级别：L5、L6
- 操作步骤：验证验收运行入口与前置探针在两类负向条件下的行为：(1) 当受测机器未检测到可用本机 `pi` 可调用入口或外部 ACP 服务端入口时触发探测与验收入口；(2) 当已定位本机 `pi` 与外部 ACP 服务端但在空白未注入认证的隔离 `PI_CODING_AGENT_DIR` 下触发 `initialize` 与 `session/new`（保留作空隔离目录无凭据负向测试，与已获用户授权的 `.tmp/` 在线模型/认证文件只读隔离实测互补）；检查输出结果、仓库锁文件状态及 `pi` 安装变化。
- 预期结果：缺失对应入口或未提供任何凭据的隔离环境中，相关依赖真实执行或模型推理的步骤明确输出 `not-run` 或按 ACP `-32000` 返回未认证错误并列明已完成检查范围；任何脚本均不自动下载、安装、升级或固定 `pi` 版本，不改写用户真实 `~/.pi` 或混用用户原生会话目录。

### PIH-013 验证失败与取消后清理、临时数据解锁可删及用户 ~/.pi 只读零污染验证

- 用例级别：L5、L6
- 操作步骤：在注入任何测试隔离环境变量前，先按“共用执行条件”动态解析当前 OS 活动用户的真实 Pi 状态根目录（与 `PIH-014` 及 `PV4` 复用同一动态基线）；若真实状态根目录存在，在整套 Pi 探测与验收开始前对该目录执行只读快照（记录相对文件树清单、字节数、修改时间戳与普通文件内容 SHA-256 摘要，其中 `auth.json`、`models.json`、`models-store.json` 及其同文件身份别名仅通过打开后的 `FileHandle` 比对元数据而不读取凭据字节，内容完整性标为 `unverified`），若在宿主上不存在或无法定位则明确标注待比对基线缺失（记 `unverified`）；随后在 L5/L6 测试中（含授权复制最小配置至 `.tmp/` 执行在线实测及主动注入运行时失败与中途取消路径）触发完整关闭与清理流程后检查：所有测试所属 Job Object 活动进程数、`.tmp/` 下隔离 `data_dir` 与隔离 Pi 状态目录是否已解除句柄占用并可彻底删除、以及写入 `testing/runs/integrate-pi-harness/` 的脱敏失败证据是否保留；全部用例结束后再次对同一动态解析的真实用户 Pi 状态根目录采集只读快照并逐项比对。
- 预期结果：失败、取消或在线实测退出路径均能完整终止本次拥有的进程树（Job 活动进程数归零），临时 `data_dir`、SQLite 文件与 `.tmp/` 隔离工作根（含短暂复制的测试配置）无文件锁残留且可完整删除；`testing/runs/integrate-pi-harness/` 保留脱敏后的失败/取消原因与证据摘要且零敏感凭据/模型密钥泄漏；当动态解析的真实用户 Pi 状态根目录存在时，前后快照对比 100% 零新增、零改写、零删除；若宿主上无法定位或不存在真实用户 Pi 状态根目录，则在报告中显式将该污染对比项标为未验证（`unverified`），不得静默记为通过。

### PIH-014 Windows 真实节点（acp-remote.exe）+ 同源 Web/WSS + 外部 ACP 服务端 + 本机 Pi 端到端闭环验证

- 用例级别：L6
- 操作步骤：编译内嵌最新 Web 静态产物的真实 `acp-remote.exe`，在独占 `.tmp/` 临时 `data_dir`、OS 动态分配本地回环端口与隔离 Pi 配置/会话/Agent 目录（未授权或无凭据模式下空白隔离，在第四轮用户授权下则向 `.tmp/` 独占配置根只读复制最小 `auth.json`/`models.json`/`models-store.json` 与剥离版 `settings.json` 并固定 `sessionDir` 至 `.tmp/` 独占会话目录）启动节点并完成浏览器同源配对；通过真实目录接口与 Web 工作台登记工作目录、安装指向外部 ACP 服务端与本机 `pi` 的 Windows 原生 PE 绝对路径配置并验证无凭据 `-32000` 与 `wire2`/`additionalDirectories` 拒绝；在线模式下先观测 Web `登记新建` 空会话在首条消息前不落盘（立即发现为空），随后在 Web 表单使用不含 `\\?\` 的标准 Windows 绝对路径发现隔离区已落盘的真实 Pi 原生会话并执行 `显式纳管`（取得控制权且 `loadState = loaded_replayable`），依次观测 ACP 协商与当次只读观测到的双组件版本记录、支持与不支持标准能力呈现、真实 LLM 提示回合与内置工具结构流、隔离扩展权限请求（经页面 WSS 断线重连后保留同审批并在页面裁决提交）、文件编辑及 `session/load` / `session/resume` 历史与重放分离、取消、显式关闭与 Windows Job 后代进程树归零核验，并在结束前再次复用 `PIH-013` 的动态真实用户 Pi 状态根目录基线复核只读快照（未定位或不存在时显式标为 `unverified`）。
- 预期结果：真实 `acp-remote.exe` 节点、同源 Web/WSS、外部 ACP 服务端与本机 `pi` 在 `.tmp/` 隔离状态下完整贯通配置、握手、在线建会话、真实推理/工具流、真实权限请求重连与裁决、恢复边界及 Job 归零释放闭环；全流程零敏感凭据/API Key/模型网关泄漏、零进程/锁文件残留、零 `pi` 版本绑定且用户本机真实 `~/.pi` 状态与原生会话 100% 完好无损。
