# Desktop 工程归并

## Why

依据 ADR-0042 与 Desktop 工程迁移计划，先稳定桌面原生壳与现有入口，再独立集成 Vue。

## Success Criteria

用户询问「我们能先把 desktop 弄好，然后再集成 vue 前端吗」并回复「同意」。保留当前工作台功能与独立 Vue 工作现场，不推送。

- SC1 将工作台与原生壳归入 clients/apps/desktop，更新 Cargo、npm、Tauri、测试与 CI 引用。名称、标识和数据位置不变。
- SC2 前端静态检查和 Vite 监听排除 src-tauri，保留安全配置与双内核验证。
- SC3 分离构建不变，验证拉起、附着、退出再接入及多节点链路。

## What Changes

迁移现有工程与路径，增加边界回归，保持公开协议和运行时行为。

## Capabilities

### New Capabilities

无。

### Modified Capabilities

无。沿用 desktop-shell 和 desktop-workbench。

## Impact

工作区布局、资源路径、脚本与检查。无数据迁移或新增依赖。

## Exploration

沿用既定目录与职责，独立工作树实施。用户同意先处理 Desktop，Vue 切换另行安排。无待决产品问题。
