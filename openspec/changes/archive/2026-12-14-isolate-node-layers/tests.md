# Tests

## 共用执行条件与真实边界

工作树根目录运行，记录提交、平台与实际用例数。零用例不算通过，缺环境记 `not-run`。使用独占临时目录、本机端点和受管子进程，结束或失败后清理。真实运行 Node、auri 与本机通信，协议异常使用受控输入，不涉及真实 Harness。

## 需求关联

| 来源文档 | 章节 | 成功判据 | 用例 |
| --- | --- | --- | --- |
| proposal.md | Success Criteria | SC1 | NLI-001、NLI-002、NLI-005 |
| proposal.md | Success Criteria | SC2 | NLI-003、NLI-004、NLI-005 |
| proposal.md | Success Criteria | SC3 | NLI-003、NLI-005 |

## Cases

### NLI-001 两入口共享私有分层

- 用例级别：L3
- 操作步骤：执行 `cargo build --locked -p auriga-node --lib --bin auri`，从库与命令行入口追踪装配、通道和帧读写。
- 预期结果：两目标构建成功。runtime 保留锁、监听生命周期、凭据和 ingress 调用，实际本机帧泵、嵌入通道和适配器分别归入 transport::local、transport::embedded 与 adapters。传输不取得完整应用、密钥或存储，控制面和网关仍独立。

### NLI-002 统一准入与停机

- 用例级别：L5
- 操作步骤：执行 `cargo test --locked -p auriga-node --test embedded_lifecycle --test m3_daemon_startup_and_trust` 和 `cargo test --locked -p auriga-control-plane --lib sess_003_enforces_5s_handshake_timeout_non_hello_and_bad_version`，核对两条控制通道接入同一握手入口。
- 预期结果：嵌入 Hello 得到 Welcome，本机合法通信可用，冒充受信端被拒。统一入口拒绝首帧非 Hello、版本不符和握手超时。取消停机等待、回复队列满及 auri stop 后均可释放目录锁并重启。

### NLI-003 分层规则识别真实源码与越界样例

- 用例级别：L2
- 操作步骤：执行 `cargo test --locked -p auriga-node --test node_layer_rules`，确认覆盖 Node 两入口、控制面及网关真实源码。对现有和拟迁入路径检查正反例，包含全限定路径、嵌套 use、别名、重导出、内联模块、非默认 cfg 和依赖改名。
- 预期结果：真实源码、合法端口调用和注释通过。业务或传输直连存储、远程传输取得应用、授权、平台、驱动、工作空间或文件访问均报违规。生产 hpke 仅限 domain::trust 和 domain::hpke_digest，服务端网络与证书实现仅限远程传输。各负例命中对应限制。

### NLI-004 生产与测试依赖分离

- 用例级别：L3
- 操作步骤：执行 `cargo test --locked -p auriga-node --test workspace_dependency_rules`、`cargo test --locked -p auriga-node --features test-support --test node_layer_rules`。对照 `cargo tree --locked -p auriga-node -e normal,features` 与清单核查生产直接边和测试特性。
- 预期结果：网关工作区传递依赖仅协议，控制面与双库隔离，两库互不依赖且均不依赖 Node。Node 生产不直接依赖 rusqlite，测试客户端特性不因开发依赖进入生产。允许测试专用依赖，开启 test-support 仍拒绝跨层访问。

### NLI-005 外部编译反例与迁移条件

- 用例级别：L3
- 操作步骤：执行 `cargo test --locked -p auriga-node --doc`，核查 compile_fail 片段和失败原因。对照生产公开接口、测试重导出、授权构造器可见性、常规测试入口及设计风险记录。
- 预期结果：访问私有层、完整应用、存储或非法构造授权因预定访问限制编译失败。SDK 无新增权限，测试导出不提供越权构造入口，签发仅限 domain::trust。常规回归包含源码检查及编译反例。明确记录宏展开、动态回调和包装函数盲区，控制面与网关各自在合包前重新核验。
