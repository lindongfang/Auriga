# Tests

## 共用执行条件与真实边界

在仓库根目录、同一干净受测提交上运行，关闭契约更新开关。使用临时节点目录、测试密钥、独占临时端口与合成载荷，禁止记录令牌或附件正文。完成、取消或失败均关闭本次连接与受管进程、清理临时目录。使用真实 Rust 编解码器、控制面和 SQLite，节点集成测试可用模拟驱动产生事件，不验证真实模型。核对测试数与断言，缺环境或入口记为 not-run。

## 需求关联

| 当前增量路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| specs/client-protocol/spec.md | 只读扩展的未知值兼容和执行拒绝 | 状态包含未来事件 | PROT-054 |
| specs/client-protocol/spec.md | 只读扩展的未知值兼容和执行拒绝 | 请求包含未来操作或授权事件 | PROT-054、PROT-055 |
| specs/client-protocol/spec.md | 配对与临时附件旁路兼容 | 轮询令牌仅通过线上响应交付 | PROT-053 |
| specs/client-protocol/spec.md | 配对与临时附件旁路兼容 | 附件默认边界和有效期 | PROT-057 |

## 长期回归

| 长期规格路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| openspec/specs/device-trust/spec.md | P-256 ES256 远程设备断言验签与防重放 | 合法 ES256 远程设备断言通过核验并按账本角色签发授权 | PROT-056 |
| openspec/specs/client-protocol/spec.md | 协议加法演进与安全枚举失败关闭兜底 | 未知客户端形态与未知权限范围失败关闭 | PROT-056 |
| openspec/specs/client-protocol/spec.md | 线上协议样本回归与跨端 TypeScript 契约同步 | v1 线上消息样本全量解析与 TypeScript 契约漂移检测 | PROT-054、PROT-058 |

## Cases

### PROT-053 配对响应调试脱敏与线上往返

- 用例级别：L5
- 操作步骤：运行 `cargo test -p auriga-protocol --locked`。为同一 `RemotePairingSubmitOutcome` 设置唯一合成令牌，分别检查普通及美化 Debug、JSON 字段和反序列化结果。
- 预期结果：两种调试文本均不含令牌，JSON 的 `pollToken` 精确保值，`requestId`、`status`、`expiresAtMs` 及整对象往返一致。

### PROT-054 扩展请求与状态跨端兼容

- 用例级别：L5
- 操作步骤：运行 PROT-053 的协议测试、`npm --prefix clients run check:static` 与 `npm --prefix clients run test:unit`。在 v1 状态响应的 subscriptions、grants 已知项间混入未来事件，另构造未来 operation、grant 和 revoke 带未来 kind 的请求，往返完整帧并核对导出物。
- 预期结果：已知项保留原值和位置，未知字符串分别进入对应 Unknown，重编码为 `unknown`，不映射到已有操作或事件。TypeScript 与 JSON Schema 均包含两种枚举的规范输出，生成校验无漂移，既有合法样本仍可读。

### PROT-055 未知扩展请求拒绝且无副作用

- 用例级别：L6
- 操作步骤：运行 `cargo test -p auriga-node --test read_only_extensions --locked` 和 `cargo test -p auriga-control-plane -p auriga-control-store --locked`。经真实节点握手协商只读扩展，以本机所有者启用 counter 并授权一种事件。记录策略、成功幂等条目和投递计数，分别发送 PROT-054 的异常请求，覆盖新标识和已有成功请求标识。检查拒绝前后状态并用新标识查询，验证合法撤权、在途撤权与关闭，回归未协商及非所有者访问。
- 预期结果：已协商所有者的未知请求一律返回 InvalidRequest，不能重放成功，策略与原成功记录不变，未新增成功条目、授权或投递。合法操作仍生效，撤权后新事件不再投递，关闭可收尾，原协商与授权限制不放宽。

### PROT-056 账本授权与网关隔离

- 用例级别：L6
- 操作步骤：运行 `cargo test -p auriga-control-plane -p auriga-remote-gateway --locked` 以及 `cargo test -p auriga-node --test workspace_dependency_rules --test m5_remote_notifier_and_hpke --locked`。核对测试账本登记的客户端、中继分别携有效断言和匹配 Hello 握手，再试错配、未知角色或未知形态。对比认证结果和 Welcome，检查签发可见性与工作区依赖闭包。
- 预期结果：仅信任域按账本授予 RemoteClient 或 RemoteNotifier，网关沿用认证范围，中继无会话读取权。错配及未知身份不能获准，不能自报提权。协议只保留握手一致性校验，网关传递依赖的其他工作区包仅有 auriga-protocol，签发边界未放宽。

### PROT-057 临时附件上限与租约默认值

- 用例级别：L5
- 操作步骤：运行 PROT-053 的协议测试及 `cargo test -p auriga-transcript-store -p auriga-client -p auriga-desktop -p auriga-node --locked blob`。核对客户端、桌面、节点入口与存储默认值来源。测试 16777216 和 16777217 字节，另把存储实例上限调小，测试其边界和多一字节。分别省略 `ttlSeconds` 和传入 0、60、3601。
- 预期结果：线上和默认存储共用一个 16 MiB 定义，等于上限可通过大小检查，多一字节被拒绝。收紧仅影响该存储实例。省略值解码为 600 秒，显式值原样解码，节点分别限制为 1、60、3600 秒，不影响配对有效期。

### PROT-058 协议模块与公开路径兼容

- 用例级别：L5
- 操作步骤：运行 `cargo check --workspace --all-targets --locked` 与 PROT-053 的协议测试。核对协议模块、根重导出、既有调用点和 v1 样本，检查长度头为 0、262144、262145 的边界。
- 预期结果：握手、帧、命令响应、事件订阅、错误、测试和契约导出按职责分开，无新增包或连接状态。除约定移除的角色授权方法及新增枚举分支外，原导入路径可编译，既有线上字段和版本保持兼容。合法上限通过长度检查，零值和超限在分配前拒绝。
