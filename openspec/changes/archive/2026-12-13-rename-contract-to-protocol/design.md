# Design

## Context

在 3da8cf62，协议测试通过编译期 CARGO_MANIFEST_DIR 读样本和清单。全局共享构建缓存曾指向其他工作树。基线和迁移后使用本仓独立 CARGO_TARGET_DIR，禁用两个绑定更新变量。

## Goals / Non-Goals

保留七包图与所有协议语义。只变更 Rust 包标识和相关路径。保留 @auriga/contract-client、contract.ts、Schema 文件名、命令与错误码。无驱动交互或运行时接线变动。

## Decisions

1. 一次切换 workspace 成员、清单、Cargo.lock、Rust 导入、宿主两类护栏与实际消费入口，不留别名包。用 cargo metadata 复核直接边，并分别检查默认、全特性的正常依赖闭包。协议生产直接依赖限 serde 和 serde_json，schemars 和 ts-rs 限开发。
2. 生成器写入的 TypeScript 首两行含路径和重生成命令。只允许这两行同步替换旧名，用基线文本做精确替换后逐字比对，再跑默认漂移检查。禁止借更新开关接受任何类型差异。Schema 与 wire_samples.json 按 Git blob 原样保留，样本中的旧路径是载荷。若测试构造相同载荷，同样保留。
3. 搜索带连字符、下划线、目录路径和分段 join 的入口。更新 README、AGENTS、架构现状、Schema 说明、可执行测试及长期套件命令。归档历史叙述保留，检查 Markdown 实际链接可达。长期规格按增量归档同步。verify-suite.mjs 会核对长期用例和最新归档来源，故只同步被引用用例定义中的包标识与路径，不修改过往执行结果。提交范围新增 protocol，保留 contract 兼容已有提交。

## Risks / Trade-offs

Rust 源码调用者须一起切换。仅凭全工作区编译可能掩盖依赖污染，因此单独运行协议测试与网关依赖树检查。逐项甄别旧名残留，避免全局替换污染样本或历史记录。

## Migration Plan

以 plan.md 记录的快照复测。先切换包及消费者，再校对生成器和文档，同一集成提交验证。若发现漂移，停止下一包迁移，整体回退本次改名并复跑，无需数据迁移。

## Open Questions

无阻断项。
