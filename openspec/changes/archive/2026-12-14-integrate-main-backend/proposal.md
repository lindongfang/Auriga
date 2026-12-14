# 主线非 Vue 改动整合

## Why

主线已更新平台、双库和工作区，本分支已将控制面和网关合入 Node 并迁移桌面壳。直接套用旧目录会丢失分层检查或覆盖桌面入口。

## Success Criteria

用户提出「main 分支除了 vue 的 PR，其他都拉下来，然后基于当前实现，和当前修改整合？」并同意按原顺序移植、混合提交暂缓 Vue 专属部分。用户进一步确认「579 整体排除，其他同意」，同步排除其中的后端和测试改动。在独立工作树执行，不改本地 main，不推送。

- SC1 可从六个源提交追溯到本地提交与例外。跳过 #579，保留当前 Desktop 入口及 Node、Client 边界。
- SC2 平台监督、驱动隔离和工作树归属可验证，CI 保留跨平台覆盖。
- SC3 双库独立。回执与历史按主线契约处理，重启、并发、断线恢复和旧样本回归通过。
- SC4 Rust、Schema、共享 TypeScript 一致。验证原生壳与旧入口，单列后续 Vue 任务和未执行项。

## What Changes

按 #577、#581、#582、#578、#584、#583 移植。保留 #583 自身的活动增量及验收记录，禁止重复归档。同步非 Vue 的协议、依赖、测试、文档和 CI。暂缓 Vue 视图、专属用例及相关工作台切换规格。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

- acp-driver：Codex 原生附件受控交付。
- host-daemon：启动范围关闭。
- host-platform：平台监督和资源回收。
- client-protocol：历史续读和请求标识。
- control-store：回执隔离和生命周期。
- session-execution：请求键一致性。
- session-transcript：主子历史和详情读取。

## Impact

涉及共享协议、平台、驱动、两库、工作区、Node、Rust Client、原生壳和持续集成。保留现有宿主数据位置与信任边界。仅使用隔离测试数据。

## Exploration

固定共同祖先 d379cddb、本分支 0603e4e4、主线 11e02c3b。按用户确认的范围移植，保留主线 Vue 成果供后续整合。本次不解决未来完整合并的历史冲突，不新增产品规则。
