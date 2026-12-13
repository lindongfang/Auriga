# 接收与生成边界
## Context
RawFrameChannel 的类型声明不能转换运行时 JSON。ts-rs 12.0.1 的 VariantAttr 未支持 serde(other)，直接打印 31 组警告。
## Goals / Non-Goals
落实 SC1 和 SC2。保持版本、线缆、依赖和输出不变。不为未使用共享端口的外部程序承诺自动转换。
## Decisions
- 在 FrameSessionTransport 核对请求与 action 后，仅处理 read_only_extension 成功数据。已知集合由生成类型穷举约束，按值判断，防止原型属性漏过。复制两组数组和状态，保留原帧；畸形列表拒绝对应请求，不让回调抛错挂起。出站操作仍交宿主按已定义规则校验。
- 只对 serde(other) 的 Unknown 使用测试期 ts(skip)，由专用开放枚举导出函数合并 ts-rs 已知联合和 serde_json 序列化的实际兜底值。保留声明文档，校验兜底唯一及生成物零漂移。不开 no-serde-warnings，不过滤运行日志，不修改依赖。
## Risks / Trade-offs
ts-rs 内部派生结果将缺兜底，必须经统一导出且避免内联，测试守护全量输出。未来事件不代表任何已知授权。
## Migration Plan
同一提交更新实现、回归与协议说明。无需迁移数据。
## Open Questions
无。
