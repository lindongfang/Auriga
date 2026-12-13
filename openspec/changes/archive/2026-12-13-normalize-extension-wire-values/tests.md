# Tests

## 共用执行条件与真实边界

使用真实共享客户端、Rust 编解码和契约导出器。仅用可控的 RawFrameChannel 模拟对端，直接注入 JSON 解析结果，不经过 Rust 预处理。使用合成数据，结束时关闭传输端口。无需真实节点、凭据或 Harness。

## 需求关联

| 当前增量路径 | Requirement | Scenario | 用例 |
| --- | --- | --- | --- |
| specs/client-protocol/spec.md | TypeScript 扩展状态的运行时兼容 | 客户端直接接收新版节点的扩展状态 | PROT-059、PROT-060 |

## Cases

### PROT-059 共享传输端口规范化原始扩展状态

- 用例级别：L5
- 操作步骤：运行 `npm --prefix clients run test:unit -- tests/unit/contract-client-transport.test.ts` 和 `npm --prefix clients run check:static`。完成握手，发送 read_only_extension 请求，保存匹配成功帧的深拷贝。在 subscriptions 与 grants 中混排三个已知事件、重复的未来字符串、unknown、constructor 和 __proto__，另测空列表。分别注入非数组列表、错配 action 和服务端拒绝，检查并发其他请求与下一次正常查询，再关闭端口并投递迟到响应。
- 预期结果：仅匹配的扩展成功数据被规范化。turn_completed、turn_failed、approval_pending 保持原值，其他字符串逐项变为 unknown，顺序、重复次数、空列表、标识、版本、启用状态和计数均保持。原帧与副本深度相等，返回列表与原列表不共享引用。畸形列表和错配响应仅拒绝对应请求，服务端错误保持原语义，回调不抛错，请求不挂起。并发及后续合法请求成功，关闭后待决请求被拒绝，迟到响应无效。

### PROT-060 开放枚举保留线上兜底且契约生成无诊断屏蔽

- 用例级别：L5
- 操作步骤：不设置 `AURIGA_UPDATE_TS_BINDINGS` 或 `AURIGA_UPDATE_JSON_SCHEMA`，使用独立空目标目录执行 `cargo test -p auriga-protocol --locked`，核对完整编译诊断、开放枚举导出测试、v1 样本及两项生成物比对。检查 ts-rs 特性和导出调用点，对照变更前版本逐字比较 contract.ts 与 auriga-protocol.v1.schema.json。检查未来扩展事件及操作的 Rust 解码和重新编码。
- 预期结果：未知字符串仍解码为 Unknown 并编码为 unknown，已知事件不变。各开放枚举的 TypeScript 联合类型恰含一次对应线上兜底值，保留已知成员和声明文档，未内联缺失兜底的类型。两项生成物与基线逐字一致，样本校验通过。完整编译输出无 ts-rs 对 serde(other) 的解析警告，未启用 no-serde-warnings、全局压制或日志过滤。
