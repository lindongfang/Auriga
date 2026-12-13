# Tests

## 共用执行条件与真实边界

以 plan.md 记录的迁移前提交和干净受测提交为准，各自使用独立的本地 CARGO_TARGET_DIR，取消设置 AURIGA_UPDATE_TS_BINDINGS 和 AURIGA_UPDATE_JSON_SCHEMA。按 README 准备依赖。使用真实 Cargo、Rust 编解码器、生成器和客户端类型检查。PROT-050 仅用内存字节流与合成数据，无需监听端口。PROT-051 双内核检查需要本机回环端口 4173，确保端口空闲，由 Playwright 启停预览服务。工作区集成测试使用隔离数据和各自的测试端口，不连接用户数据库。临时消费者放在工作区外的独立临时目录，成功、失败或取消时均回收本次进程及临时目录。日志留在 `testing/runs/rename-contract-to-protocol/`，缺环境记 `not-run`，零用例不算通过。

## 需求关联

| 当前增量路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| specs/client-protocol/spec.md | 公开协议版本化 JSON Schema 单一真源导出与防漂移门禁 | 公开协议 JSON Schema 导出逐字一致、样本兼容校验及生产零新依赖 | PROT-048、PROT-049、PROT-050、PROT-052 |
| specs/client-protocol/spec.md | 结构化文件 Diff（Blob 旁路引用）与 Token 缓存遥测时间线契约 | Diff 与 Token 遥测往返、旧版样本兼容及 TypeScript 契约零漂移 | PROT-049、PROT-051 |
| specs/client-protocol/spec.md | 扩展驱动交互/模态能力矩阵与声明式会话/轮次选项契约 | 新增能力位与扩展选项契约的 v1 前向兼容、敏感脱敏及 46 变体零漂移导出 | PROT-049、PROT-051 |

## Cases

### PROT-048 工作区依赖与远程网关隔离

- 用例级别：L1
- 操作步骤：运行 `cargo metadata --locked --format-version 1 --no-deps`，对照基线成员、依赖声明与锁文件。对 auriga-protocol 和 auriga-remote-gateway 分别执行 `cargo tree --locked -e normal -p <包名>`，再加 `--all-features` 重跑。执行 `npm run check:rust`、`npm run build:rust` 和 `cargo deny check`，核实 workspace_dependency_rules 和 harness_governance_rules 实际执行。
- 预期结果：七包中仅协议包改名，路径为 crates/protocol，无兼容别名，host、control-plane、transcript 和 remote-gateway 四条直接消费边保持。两种配置下网关仅传递依赖一个其他工作区包 auriga-protocol，后者无工作区依赖，生产直接依赖仅 serde 和 serde_json，schemars 与 ts-rs 仅作开发依赖。构建、护栏及许可证检查全部通过。

### PROT-049 基线资产比对与默认生成器校验

- 用例级别：L3
- 操作步骤：用 `git rev-parse <提交>:<路径>` 比较迁移前后 schemas/protocol/v1/auriga-protocol.v1.schema.json 及 crates/{contract,protocol}/tests/fixtures/v1/wire_samples.json 的 Git 对象。按原始字节读取两版 clients/packages/contract-client/src/generated/contract.ts，仅将基线首行 crates/contract 换成 crates/protocol、次行 auriga-contract 换成 auriga-protocol 后逐字节比较。运行 `cargo test -p auriga-protocol --locked`，检查 ts_bindings、json_schema 和样本正反例结果及执行后 Git 差异。
- 预期结果：Schema 与样本各自的对象 ID 不变，保留载荷内的旧路径。TS 比较完全一致。默认生成器逐字校验通过且没有写回。Schema 的 $defs 覆盖 ClientFrame、ServerFrame、WatchState、AttentionDigestPlaintext 及错误类型，CommandPayload 与 CommandResponse 各有 46 个闭合变体，全量 v1 样本通过，非法指令被拒。

### PROT-050 工作区外独立编解码

- 用例级别：L5
- 操作步骤：在独立 Cargo 项目仅按绝对路径依赖 crates/protocol 下的 auriga-protocol。用 `auriga_protocol::codec::encode_frame_bytes` 编码字符串并由 `read_frame` 读回 String。再分别输入四字节大端长度 0、MAX_CONTROL_FRAME_BYTES + 1 的空载荷头、长度 1 后接单字节左花括号、合法帧截去最后一字节的流，执行 `cargo test`。同步内存调用无异步取消接口，以提前结束的读取覆盖中断。
- 预期结果：独立编译通过，长度头与 JSON 字节数相等，字符串无损还原。异常依次返回 EmptyFrame、FrameTooLarge、Json 和 Io，未接受部分帧。

### PROT-051 时间线、能力与扩展选项兼容

- 用例级别：L2/L3
- 操作步骤：执行 `cargo test -p auriga-protocol --all-targets --all-features --locked` 与 `npm run check:web`。核对 prot_027、prot_028、prot_046 和全量样本断言，覆盖时间线增量与历史、六项能力、含候选与自由文本及有无默认值的双作用域描述符、创建、更新、摘要和两种提示参数。分别使用完整、缺字段、未知枚举及带合成敏感值的输入，核对 clients/tests/contract-types.test.ts 正负例。
- 预期结果：受限预览、diffBlobId、cachedInputTokens 和选项值无损往返，字段为 camelCase、枚举为 snake_case。缺失 Diff 和用量不输出，旧数据六位默认 false，描述符和两类选项为空，空选项省略。未知变更种类与作用域降级为 Unknown，Debug 不含敏感值。@auriga/contract-client 保持可选字段，正确调用及省略写法通过，错误参数、响应误配和非法选项触发预期类型错误，无未生效的 @ts-expect-error。

### PROT-052 现行入口与历史证据

- 用例级别：L1
- 操作步骤：以 `git grep -n -E 'auriga[-_]contract|crates/contract|join\("contract"\)'` 查受测提交，逐项检查清单、脚本、Rust 导入、样本读取、README、AGENTS、架构、Schema 指南和长期套件命令。按文件所在目录解析相关 Markdown 链接，运行 `npm run check:spec`。归档前对照本次增量，归档后复核长期规格。
- 预期结果：现行命令和文件引用均可解析到新入口，无旧包依赖或失效链接。历史描述、更名对照和样本数据保留原义。长期规格按归档时点同步，规格检查通过，未改动客户端包名、协议版本、存储格式或驱动行为。
