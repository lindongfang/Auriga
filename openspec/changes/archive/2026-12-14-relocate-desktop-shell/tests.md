# Tests

## 共用执行条件与真实边界

正式验收绑定干净的集成提交，在 Windows、macOS、Linux 分别记录结果。使用独立工作树、全新 Cargo 目标目录、临时用户数据与日志目录、独立端口。先在根目录执行 `npm ci`、`npm --prefix clients ci`、`npm run build:web`、`cargo build -p auriga-node --bin auri --locked`、`cargo test -p auriga-node --test mock_acp_harness --test mock_codex_app_server --no-run --locked`。原生链路用真实桌面与节点，受管任务使用仓库替身。浏览器桥接替身仅证明前端行为。成功、失败和取消后都关闭本轮创建的窗口、监听器和进程树，清理临时目录。逐项核对断言和执行数，缺环境或入口记 `not-run`，日志放在 `testing/runs/relocate-desktop-shell/`。

## 需求关联

| 当前增量路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| proposal.md | Success Criteria | SC1 | RDS-001、RDS-002、RDS-006 |
| proposal.md | Success Criteria | SC2 | RDS-003、RDS-004、RDS-007 |
| proposal.md | Success Criteria | SC3 | RDS-005、RDS-006、RDS-007 |

## Cases

### RDS-001 工作区与路径唯一性

- 用例级别：L1
- 操作步骤：核对 `git ls-files`、`cargo metadata --locked --no-deps --format-version 1`、`npm --prefix clients ls --workspaces --depth=0`、锁文件与现行 CI、构建、资源、测试和打包引用。对照迁移前清单与应用配置。
- 预期结果：仅有一份 `clients/apps/desktop` 工作台与其 `src-tauri` 壳，无生效旧路径或私人文件迁入。保留 `@auriga/desktop-workbench`、`auriga-desktop`、`auri-desktop`、`dev.auriga.workbench`、原数据目录规则及现有视图入口。

### RDS-002 两个工作目录的资源与夹具

- 用例级别：L5
- 操作步骤：从根执行 `npm run build:web`，从 `clients/apps/desktop` 执行 `npm run build`。分别在两处执行 `cargo test --locked -p auriga-desktop --test m3_desktop_shell`。核对 Tauri 配置相对位置、图标和实际产物。
- 预期结果：两处均能定位同一工作区、测试夹具和自定义目标目录下的二进制，`../dist/web` 包含当前入口，图标可读，DESK-007 等桥接测试实际运行通过，无旧目录缓存依赖。

### RDS-003 前端扫描与原生监听分离

- 用例级别：L5
- 操作步骤：在临时副本的 `src-tauri` 和其生成目录放入带类型和语法错误的 TS 探针，执行 `npm --prefix clients run check:static`，再移到前端源码作失败对照并移除。用 Vite 开发服务器和独立 Tauri 开发监听分别记录更新事件，修改原生 Rust 源码、生成文件及前端入口，最后取消监听。
- 预期结果：ESLint 和 TypeScript 忽略原生目录且能检出前端错误。原生变更不引发 Vite 热更新或整页刷新，Rust 修改仍触发原生重建，前端修改正常生效，取消后无残留监听。

### RDS-004 原生权限和附件来源

- 用例级别：L5
- 操作步骤：对照迁移前窗口能力、内容安全策略和导航配置，执行 `cargo test --locked -p auriga-desktop --test m3_desktop_shell desk_004` 及同命令的 `desk_005` 过滤项，核对合法附件范围读取和非法来源拒绝断言。
- 预期结果：窗口授权、脚本及连接来源未放宽，全局 Tauri 注入仍关闭。合法范围返回对应字节，跨来源请求被拒绝且无正文泄漏。

### RDS-005 独立构建与显式进程内模式

- 用例级别：L5
- 操作步骤：分别执行 `cargo build --locked -p auriga-desktop --bin auri-desktop` 与 `cargo build --locked -p auriga-node --bin auri`。分别用 `cargo tree --locked -e normal -p <包名>` 检查生产依赖和平台工具检查动态链接。运行 `cargo test --locked -p auriga-node --test workspace_dependency_rules`、`cargo test --locked -p auriga-desktop --features in-process --test in_process`。
- 预期结果：普通桌面生产依赖不可达 Node，无头节点不引入窗口和 WebView 图形运行库，显式进程内构建与测试通过。

### RDS-006 冷启动、热附着与退出续接

- 用例级别：L6
- 操作步骤：执行 `cargo build --release --locked -p auriga-node -p auriga-desktop --bin auri --bin auri-desktop` 和 `cargo test --locked -p auriga-desktop --test m3_desktop_shell desk_003 -- --ignored`。结合 DESK-002、008，在临时目录冷启动真实桌面，启动受控任务，触发关窗提醒并取消，再仅退出桌面并重开。另测守护异常终止和锁占用。
- 预期结果：获得 LocalOwner，冷启动与热附着分别满足 1.5 秒和 300 毫秒基线。取消关窗保留窗口，重开后守护及任务进程标识、会话代际不变，任务继续推进。失联明确提示，不擅自删除目录锁。

### RDS-007 多节点与双内核工作台

- 用例级别：L6
- 操作步骤：执行 `cargo test --locked -p auriga-desktop --test m4_desktop_multinode_and_remote_mode`。安装 Chromium、WebKit 后执行 `npm run check:web`，在两个内核分别通过桥接事件计数核对启动、节点切换、断连恢复和页面重开。另记录原生窗口启动结果。
- 预期结果：旧配置保留配对信息，真实节点配对、公钥固定、自连拒绝、附件路由和重连断言通过。两个内核均执行非零用例，每个节点每代只有一套有效连接和订阅，旧监听释放，同标识会话及附件不串节点。
