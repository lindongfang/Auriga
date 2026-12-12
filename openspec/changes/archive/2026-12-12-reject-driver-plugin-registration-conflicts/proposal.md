# 拒绝驱动插件 ID 和原生会话前缀的隐式冲突

## Why

现有宿主允许同名插件后写覆盖，构建内置目录时会跳过同名的标准 ACP（Agent Client Protocol）条目，汇总会话前缀时还会合并不同所有者。第二个原生插件接入前，需要在装配阶段发现这些冲突，避免同一个会话标识被两个插件接受。

## Success Criteria

用户原话「现在开始推进 issue506」。[子单 #506](https://github.com/lindongfang/Auriga/issues/506) 的变更边界和验收标准如下。

> 在 `crates/host/src/harness_adapter/registry.rs` 与 `drivers/mod.rs` 校验生产目录。区分显式别名、测试替身与不同插件，保留同一后端实例去重。只负责装配时的冲突，存量数据归属另单处理。

- SC1 重复主 ID、内置 ACP 与原生同名、不同所有者占用同一前缀均给出确定错误，原条目保持不变。
- SC2 同一插件显式别名可用，共享后端只排空一次。保留合法嵌套前缀的最长匹配和跨轨拒绝。
- SC3 正反两种注册顺序都覆盖，含空白 ID、保留前缀和别名冲突。生产入口不得经测试替换路径绕过检查。

## What Changes

- 统一校验原生主 ID、显式别名、内置 ACP 名称与原生前缀。单次注册失败保留原表，整批装配失败阻止发布目录。
- **BREAKING** 宿主内部 Rust 注册和装配接口显式返回错误。别名只关联已登记的主插件，取消公开覆盖语义，替换后端仅限单元测试。
- 将现有共享后端、跨轨拦截和独立缓存测试改用合法的装配方式，补充双向冲突与失败后行为断言。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- `acp-driver` 增加宿主驱动目录的身份与原生会话前缀唯一性要求，保留现有静态选路和停机行为。

## Impact

重点修改 `crates/host/src/harness_adapter/` 的注册表、内置工厂和适配器，沿宿主启动、离线诊断、存储统计与测试探针调用链传递装配错误。同步宿主单测、集成用例和接入说明。保留可更新的命令配置、线上协议、数据库、依赖、权限及真实驱动清单。

## Exploration

- [总单 #505](https://github.com/lindongfang/Auriga/issues/505) 与 #506 限定本次处理装配冲突。预留前缀转正式认领及静态扫描规则由 [#507](https://github.com/lindongfang/Auriga/issues/507) 处理，配置来源与移除权限、历史归属与迁移分别留给 #508、#509 和 #510。
- 基线 `85b85bac` 的注册表测试允许共享后端的两个插件占用同一前缀，独立 Codex 实例也被用作别名。按 SC1 和 SC2 分离插件身份与后端实例，具体接口是本方案的工程取舍。
- 已核对 [术语表](../../../../docs/architecture/glossary.md)、[架构决策 ADR-0028 至 ADR-0030](../../../../docs/architecture/decisions.md) 和 [Harness 管控原则](../../../../docs/architecture/backend/harness.md)。沿用现有插件注册表和声明式内置列表，无新增领域术语、跨模块权威或架构决策。
