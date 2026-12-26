# Tests

## 共用执行条件与真实边界

- VPD-001 至 VPD-008 为专项必验。VPD-001 至 005、008 在 Windows x64 运行。VPD-005 的平台回归与 VPD-006 分列 Windows、Linux、macOS 实跑结果。VPD-007 覆盖 Chromium 和 WebKit。缺环境标 `not-run`，交叉编译、历史记录与模拟结果分别记账。必验缺项不得放行。
- 修前固定 `86e8568f`，只有回归测试和测试观察点可叠加，记录差异。修后在同一干净受测提交验收与审查。保留命令、版本、输入及程序摘要、样本数、退出状态、故障明细与清理结果。脱敏记录放 `testing/runs/fix-vi-076-probe-dirs/`，短根原件留在专项私有临时目录，双向注明位置和摘要。保留首败，不用后续补发、重启或其他脚本的成功抵消。
- Windows 启动测试的 PowerShell 进程加载 [windows-owner.ps1](../../../testing/ci/windows-owner.ps1)，并行构建各用独享 `CARGO_TARGET_DIR`。使用隔离短根、合成配置、工作区、端口和受控子进程。仅处理本轮经身份核对的资源，失败或取消也要确认清理。禁止真实用户数据、厂商调用和在线审计。
- 目录用例从不同句柄绑定父目录。分别调用 `Directory::neutral(Some(&root), name, &OnceLock::new())`，两名为 `acp-probe-cwd` 与 `codex-empty-cwd`。每次成功都核返回目录、根下预期路径和重开实体的身份，Windows 比卷号与文件索引，检查私有权限及 `check_empty()`。两个叶应不同，同名复用应一致。每项失败保留侧别、类别、阶段、系统码、副作用和回滚情况。并发观察设有限期限，超时应退出并报告，不能靠固定睡眠推定先后。
- 对照 [IVW-013](../archive/2026-12-26-integrate-vue-workbench/tests.md#ivw-013-受控驱动实收参数与协议报文) 的冷探测与连续性相关路径、[ACP-057](../../../testing/suites/acp-driver/tests.md) 和[驱动管控](../../../docs/architecture/backend/harness.md)。只验本专项影响范围，不在此签署原整合验收。目录冲突的直接证据与实窗漏探测的现象分别下结论，未捕获系统码的实窗不推定为错误 32。

## 需求关联

| 当前增量路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| specs/host-platform/spec.md | Windows 共享受控目录的并发准备 | 新根首次双目标与同目标复用 | VPD-001、VPD-002、VPD-003、VPD-006、VPD-007、VPD-008 |
| specs/host-platform/spec.md | Windows 共享受控目录的并发准备 | 冲突拒绝和失败释放 | VPD-004、VPD-005、VPD-006、VPD-008 |

## Cases

### VPD-001 首次创建与复用交叠

- 用例级别：L4
- 操作步骤：在 `cargo test --locked -p auriga-platform --lib` 的 Windows 回归中用全新空根。测试构建暂停已持有 `runtime` 删除权限句柄、尚未完成共享重开的创建者，放行另一驱动，确认其确已到达同一父实体和子名。记录其在创建者释放前的进度，再放行创建者并收齐两侧结果。交换 ACP、Codex 角色各一次。修前和修后保持同一交叠条件与成功断言。
- 预期结果：修前识别原故障，竞争打开报告 `Occupied / Validate / Some(32)`，双成功断言失败。修后竞争者须等到创建者释放删除权限并完成身份重开才进入该键的目录操作。双侧均成功，句柄不共享删除。未实际交叠或因观察点死锁超时不能证明复现或修复。

### VPD-002 多轮新根、顺序与既有根对照

- 用例级别：L4
- 操作步骤：对照本地 `testing/runs/fix-vi-076-probe-dirs/probe.rs`，用同一独立探针分别链接修前、修后的 `auriga-platform`，传入不存在的绝对短目录。每轮使用新建空数据根。12 轮不预建 `runtime`，两个线程在 `Barrier::new(2)` 同步后各准备一个目标。另用 3 轮顺次调用，3 轮先取得并释放 `Directory::runtime(&root)` 再并发。逐行核对两侧返回和磁盘叶目录，按组统计失败侧与系统码。
- 预期结果：修前保留实际命中数和对照结果，不要求固定获胜方。修后三组双成功分别为 12/12、3/3、3/3，18 轮均满足身份、权限和空目录条件。禁止将程序退出、路径存在、少一行记录或单侧成功计作双成功。预建仅用于对照。

### VPD-003 同目标复用和异名、异根独立推进

- 用例级别：L4
- 操作步骤：沿用 VPD-001 的受控交叠，先取得并释放本轮 `runtime`，暂停首次准备某一叶的创建者。另一个父句柄请求同一叶，同时准备同根另一叶、另一新根的同名叶。先收齐不相关的两路，再放行创建者。保留返回句柄重复并发打开已存在的两个叶。对 Windows 默认大小写不敏感目录另用同名 ASCII 大小写变体复核。
- 预期结果：同一父实体和同一叶的竞争者受协调。无关两路在释放前即可完成，不被共享表锁或等待者阻塞。全部合法调用均满足身份与权限断言，无跨根、跨目标误用。返回句柄存活不阻止再次共享打开。

### VPD-004 不可信目录与外部占用

- 用例级别：L4/L5
- 操作步骤：各取独立合成根，对已存在且先已释放的受控目录保持协调机制之外的不兼容删除权限句柄，另测不符合要求的访问控制列表、指向合成哨兵的目录重解析点、含哨兵文件的中立叶。逐一调用原准备入口，复查冲突对象、权限与哨兵，随后仅由测试夹具撤销自身设置，在同一根和同名位置重新准备。同时复核 `neutral_pollution_retains_structured_category` 在准备成功、启动前发生污染时拒绝拉起。并运行 `auriga-platform` 中 `plat_106`、`plat_108` 及 `--test controlled`。
- 预期结果：原有占用仍报 `Occupied` 并保留系统码 32，权限、重解析点、污染分别按原条件拒绝，核对 `Permission`、`Redirect`、`NotEmpty` 和实际阶段。不得在故障期间等待外部释放才返回、自动修复权限、跟随链接、清空目录或回退工作区。公开 `exclusive` 对已存在项仍报 `Exists`。条件恢复后同键可重新准备。

### VPD-005 出错、展开与资源回收

- 用例级别：L4/L5
- 操作步骤：测试构建中在协调期间制造准备失败及线程异常展开，确认线程结束，再用相同父实体与子名重新准备。检查本轮在途登记、原有对象与持有句柄，另核 VPD-006 取消后续请求。除 Windows 专属观察点外，三平台各运行 `cargo test --locked -p auriga-platform`，核实受控文件、权限、重定向、独占与回滚用例的实际执行范围。
- 预期结果：错误与回滚按原合同报告，不丢失既有对象。同步准备正常退栈或异常展开均释放协调资源，最后使用者离开后本轮键清除，后继调用在期限内重新核验并成功。同步段无需新增取消接口。Unix 保留原父描述符、身份、权限和拒绝链接规则，Windows 专属分支仅计 Windows 实跑。

### VPD-006 受控驱动的并发合并、缓存与取消

- 用例级别：L4/L5
- 操作步骤：分别运行 `cargo test --locked -p auriga-harness-runtime --lib`，以及 `cargo test --locked -p auriga-node --test driver_model_permission_switch acp_057` 和 `cargo test --locked -p auriga-node --test codex_app_server_interop issue514_`。核对 `probe_cache`、两种中立目录与临时目录回收、三路同作用域并发、取消跟随者、热读、禁用或未就绪、失败与超时冷却、世代失效、停机、复用守护进程等分支。分列进程内缓存测试与实际受控子进程的启动、协议实收和退出。
- 预期结果：同代同目标共享一次实际探测，取消一位不影响其他等待者，取消不写入失败冷却。已缓存、禁用或未就绪无多余拉起，失败窗口内不补发，窗口过后或换代才按需重探，旧结果不覆盖新代。ACP 仅登记入口和显式参数，在中立空目录只收 `initialize` 并回收。Codex 仅 `app-server --stdio`，在本例正常响应下冷探测按 `initialize → initialized → model/list` 执行，不提前建原生会话。默认项不触发额外配置，未改字段为空或省略。停机后受管进程树归零，临时目录按所有权清理。

### VPD-007 Vue 首次打开只请求一次

- 用例级别：L5
- 操作步骤：执行 `npm run build:web` 和 `npm --prefix clients run test:e2e -- tests/e2e/vue-config.spec.ts -g IVW-012`。两内核、两种宽度分别在生产工作台对照受控通信桥记录。查看已纳管会话和模型，再显式打开一次新建、查看候选、取消、回看原会话。
- 预期结果：本机 `harness_config_list` 累计次数依次为 0、1、1，无自动预热、更新或候选回填。此例只计 Vue 请求，不能代替 VPD-008 的实际驱动启动与协议证据。

### VPD-008 同版普通与 MSI 解包实窗六组

- 用例级别：L6
- 操作步骤：按 [Windows 单包指南](../../../testing/guides/windows-node-desktop.md) 第 1、3 节，在干净提交离线执行 `npm run package:windows -- --out <新目录> --offline`，用独立留存的构建输出摘要执行 `npm run check:package:windows -- --out <原目录> --sha256 <摘要> --scratch <新目录>`。核对 Vue 正式资源、两件普通程序与 MSI 解包的 `unpacked/NodeExe`、`unpacked/DesktopExe`，分别复制成原程序名并逐件验摘要。另按指南以 x64 静态运行库构建同版 `mock_acp_harness`、`mock_codex_app_server`，按 Cargo 输出定位程序，独立校验观察器 Node.js 摘要、版本和 SQLite 支持。
  1. 在独占交互桌面为两种程序各串行运行 active、approval、shared，每组新起 PowerShell 7.4 以上进程。调用 `pwsh -NoProfile -File testing/ci/windows/desktop-continuity.ps1 -ReleaseDir <本组程序目录> -AcpMock <ACP> -CodexMock <Codex> -NodeJs <绝对路径> -NodeJsSha256 <独立摘要> -NodeJsVersion <精确版本> -Scenario <场景> -EvidenceRoot <不存在的短路径>`。每组使用全新数据根，不预建 `runtime`。真实 Vue、桌面、独立节点和本机通信均启用，仅下行程序受控。
  2. 从节点启动、首次新建至首发前，以 `desktop-driver-audit.mjs` 核对 `progress.jsonl`、`drivers-*.json` 和每个进程的 `events-*.jsonl`。对照内核作业创建记录、映像、进程号与创建时间。继续运行同一组的实际发送、忙时关闭、关窗推进、重开与完成，停机后对账。active 和 shared 另重启原节点、浏览历史并恢复发送。各组按阶段单独判定。
- 预期结果：六组各自满足以下断言。任何一组首次遗漏、重复、异常收尾或必经阶段缺失均不得计为整组通过。
  1. 节点启动零驱动。每组首次新建仅一次冷探测，`catalog` 实收 ACP、Codex 各一个，探测数 2、模型列表 1。ACP 参数 `["acp"]`，仅在 `acp-probe-cwd` 初始化后退出。Codex 参数 `["app-server","--stdio"]`，仅在 `codex-empty-cwd` 按 VPD-006 的顺序查询。核 `jobObserved == jobTotal`、两件驱动启动记录及 `liveDrivers == 1`，结合后续创建时间确认该阶段只余 Codex 存活，无 `session/new`、`thread/start` 或回合。核对环境白名单、私有通道剥离、启动总数对账，不以双目录存在替代。
  2. 首发才建立原生会话。逐帧核 `session/new`、`session/prompt` 或 `thread/start`、`turn/start` 的工作区、正文、未改配置为空或省略。关闭桌面不停止节点，关窗进度与原会话、原回合及进程身份一致，重开无重发。approval 的原始允许一次选项仅交付一次。shared 两个工作区共用同一进程，原生会话和回合不同，仅第一条收到一次中断，第二条继续并成功完成。
  3. 核对每项唯一终态、回执、展示代际及停机后两库记录。active、shared 重启只读历史时零探测，恢复时仅原生续接一次并发送一次新输入，无历史设置、观测值或上轮选项回环。approval 按脚本核至停机和对账。最终均有成功收尾、驱动退出确认、端点消失和数据锁释放。
