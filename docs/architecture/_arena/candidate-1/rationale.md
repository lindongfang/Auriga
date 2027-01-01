# 方案一评审说明

> 注：本文为早期按中央控制平面模型生成的历史候选说明归档（详见 `../README.md`），不作为当前实施依据。

## 采用的形态

本候选采用 Rust 模块化单体控制平面配合独立 Runner 进程。它为任务意图、工作流状态、幂等记录与 outbox 提供了单一事务边界，同时在不引入首日跨服务分布式事务的前提下将 Harness 执行与任务状态隔离开。

## 拒绝的备选方案

- 拒绝在 v1 全面拆分为微服务：任务生命周期、调度器、工作流与命令去重将演变为复杂的分布式协调；后续抽离路径保留在清晰的模块边界与事件契约中。
- 拒绝进程内动态 Rust 插件：插件的 panic、内存缺陷或依赖冲突会直接击穿控制平面进程边界。
- 暂缓纯浏览器单端方案：桌面与移动端用户后续可能需要本地通知与工作区控制；仍以 Web 客户端先行，将移动端原生打包保留为可选项。
- 首版不引入 Kafka：NATS JetStream 已直接满足命令投递、重放、消费者确认与低运维开销需求，待实测保留期或吞吐超出边界后再重新评估。

## 采用的设计原则

- 使用枚举、强类型标识、DAG 与不可变检查点记录建模领域。
- 将边界解析集中于 API、插件与持久化适配层。
- 所有生命周期命令保持幂等，并以递增 lease epoch 隔离陈旧 Runner 租约。
- 每个 Runner 与工作区作为独立写入者，不共享可变工作区状态。
- 按“Fake 插件底座 → 单垂直切片 → 隔离 → 工作流 → 协作 → 多端客户端”分阶段交付。

## 参考来源

- Tokio 异步运行时：https://tokio.rs/
- NATS JetStream 持久化与重投：https://docs.nats.io/concepts/jetstream
- Tauri 桌面与移动端打包：https://tauri.app/
- WebAssembly Component Model 与 WASI：https://component-model.bytecodealliance.org/
- OpenTelemetry Rust 状态：https://opentelemetry.io/docs/languages/rust/
