# 桌面切换前的回归对照

原测试与组件夹具保存在双入口版本 `5f538b0d`，下表逐文件链接到该版本。原版运行环境及依赖以该提交的 `clients/` 为准。当前正式入口仅在 `clients/tests/` 运行。协议、传输、时间线索引、Markdown、代码差异和密度引擎测试保留在当前工程。

[旧单入口演练脚本](https://github.com/lindongfang/Auriga/blob/5f538b0de84d9c9bcd1fedf59f259b7a45778c38/testing/suites/desktop-workbench/vue-only.ps1) 已由正式构建检查、原生启动脚本和同制品回退验收取代。

下表对应当前单测或双内核文件名中的 `vue-<功能>`。历史测试引用的组件和模拟传输已退出。表中只列回归方向，单项结果以测试日志为准。

| 历史文件 | 正式入口回归 |
| --- | --- |
| [unit/components-model.test.ts](https://github.com/lindongfang/Auriga/blob/5f538b0de84d9c9bcd1fedf59f259b7a45778c38/clients/tests/unit/components-model.test.ts) | appearance, cards, lifecycle |
| [unit/conversation-canvas.test.ts](https://github.com/lindongfang/Auriga/blob/5f538b0de84d9c9bcd1fedf59f259b7a45778c38/clients/tests/unit/conversation-canvas.test.ts) | timeline, references |
| [unit/external-preview.test.ts](https://github.com/lindongfang/Auriga/blob/5f538b0de84d9c9bcd1fedf59f259b7a45778c38/clients/tests/unit/external-preview.test.ts) | external |
| [unit/storage-helpers.test.ts](https://github.com/lindongfang/Auriga/blob/5f538b0de84d9c9bcd1fedf59f259b7a45778c38/clients/tests/unit/storage-helpers.test.ts) | system |
| [unit/timeline-cards-and-density.test.ts](https://github.com/lindongfang/Auriga/blob/5f538b0de84d9c9bcd1fedf59f259b7a45778c38/clients/tests/unit/timeline-cards-and-density.test.ts) | density-contract, cards, gates |
| [unit/timeline-helpers.test.ts](https://github.com/lindongfang/Auriga/blob/5f538b0de84d9c9bcd1fedf59f259b7a45778c38/clients/tests/unit/timeline-helpers.test.ts) | timeline, tools |
| [unit/workbench-blob-text-loader.test.ts](https://github.com/lindongfang/Auriga/blob/5f538b0de84d9c9bcd1fedf59f259b7a45778c38/clients/tests/unit/workbench-blob-text-loader.test.ts) | tools, files |
| [unit/workbench-composer.test.ts](https://github.com/lindongfang/Auriga/blob/5f538b0de84d9c9bcd1fedf59f259b7a45778c38/clients/tests/unit/workbench-composer.test.ts) | prompts, config, messages |
| [unit/workbench-inspector-model.test.ts](https://github.com/lindongfang/Auriga/blob/5f538b0de84d9c9bcd1fedf59f259b7a45778c38/clients/tests/unit/workbench-inspector-model.test.ts) | files, review, agents |
| [unit/workbench-multinode.test.ts](https://github.com/lindongfang/Auriga/blob/5f538b0de84d9c9bcd1fedf59f259b7a45778c38/clients/tests/unit/workbench-multinode.test.ts) | nodes, directory |
| [unit/workbench-ops-inspector.test.ts](https://github.com/lindongfang/Auriga/blob/5f538b0de84d9c9bcd1fedf59f259b7a45778c38/clients/tests/unit/workbench-ops-inspector.test.ts) | system, gateway, stage |
| [unit/workbench-session-recovery.test.ts](https://github.com/lindongfang/Auriga/blob/5f538b0de84d9c9bcd1fedf59f259b7a45778c38/clients/tests/unit/workbench-session-recovery.test.ts) | context, prompts |
| [unit/workbench-session-review.test.ts](https://github.com/lindongfang/Auriga/blob/5f538b0de84d9c9bcd1fedf59f259b7a45778c38/clients/tests/unit/workbench-session-review.test.ts) | review |
| [unit/workbench-settings-command.test.ts](https://github.com/lindongfang/Auriga/blob/5f538b0de84d9c9bcd1fedf59f259b7a45778c38/clients/tests/unit/workbench-settings-command.test.ts) | commands, settings |
| [unit/workbench-shell-foundation.test.ts](https://github.com/lindongfang/Auriga/blob/5f538b0de84d9c9bcd1fedf59f259b7a45778c38/clients/tests/unit/workbench-shell-foundation.test.ts) | production, appearance |
| [unit/workbench-showcase-mock.test.ts](https://github.com/lindongfang/Auriga/blob/5f538b0de84d9c9bcd1fedf59f259b7a45778c38/clients/tests/unit/workbench-showcase-mock.test.ts) | directory（示例退役） |
| [unit/workbench-sidebar-modals.test.ts](https://github.com/lindongfang/Auriga/blob/5f538b0de84d9c9bcd1fedf59f259b7a45778c38/clients/tests/unit/workbench-sidebar-modals.test.ts) | sidebar, management, external, fork |
| [unit/workbench-smoke.test.ts](https://github.com/lindongfang/Auriga/blob/5f538b0de84d9c9bcd1fedf59f259b7a45778c38/clients/tests/unit/workbench-smoke.test.ts) | directory, lifecycle |
| [unit/workbench-store.test.ts](https://github.com/lindongfang/Auriga/blob/5f538b0de84d9c9bcd1fedf59f259b7a45778c38/clients/tests/unit/workbench-store.test.ts) | management, prompts, directory |
| [unit/workbench-tauri-transport.test.ts](https://github.com/lindongfang/Auriga/blob/5f538b0de84d9c9bcd1fedf59f259b7a45778c38/clients/tests/unit/workbench-tauri-transport.test.ts) | directory, nodes, lifecycle |
| [unit/vue-window.test.ts](https://github.com/lindongfang/Auriga/blob/5f538b0de84d9c9bcd1fedf59f259b7a45778c38/clients/tests/unit/vue-window.test.ts) | directory, lifecycle |
| [e2e/conversation-timeline.spec.ts](https://github.com/lindongfang/Auriga/blob/5f538b0de84d9c9bcd1fedf59f259b7a45778c38/clients/tests/e2e/conversation-timeline.spec.ts) | timeline, gates, cards |
| [e2e/desktop-smoke.spec.ts](https://github.com/lindongfang/Auriga/blob/5f538b0de84d9c9bcd1fedf59f259b7a45778c38/clients/tests/e2e/desktop-smoke.spec.ts) | production, directory |
| [e2e/desktop-workbench.spec.ts](https://github.com/lindongfang/Auriga/blob/5f538b0de84d9c9bcd1fedf59f259b7a45778c38/clients/tests/e2e/desktop-workbench.spec.ts) | production, preferences, folders, management |
| [e2e/markdown-table.spec.ts](https://github.com/lindongfang/Auriga/blob/5f538b0de84d9c9bcd1fedf59f259b7a45778c38/clients/tests/e2e/markdown-table.spec.ts) | table |
| [e2e/workbench-composer.spec.ts](https://github.com/lindongfang/Auriga/blob/5f538b0de84d9c9bcd1fedf59f259b7a45778c38/clients/tests/e2e/workbench-composer.spec.ts) | prompts, config, references |
| [e2e/workbench-inspector.spec.ts](https://github.com/lindongfang/Auriga/blob/5f538b0de84d9c9bcd1fedf59f259b7a45778c38/clients/tests/e2e/workbench-inspector.spec.ts) | agents, files, stage |
| [e2e/workbench-session-recovery.spec.ts](https://github.com/lindongfang/Auriga/blob/5f538b0de84d9c9bcd1fedf59f259b7a45778c38/clients/tests/e2e/workbench-session-recovery.spec.ts) | context |
| [e2e/workbench-session-review.spec.ts](https://github.com/lindongfang/Auriga/blob/5f538b0de84d9c9bcd1fedf59f259b7a45778c38/clients/tests/e2e/workbench-session-review.spec.ts) | review |
| [e2e/workbench-settings-command.spec.ts](https://github.com/lindongfang/Auriga/blob/5f538b0de84d9c9bcd1fedf59f259b7a45778c38/clients/tests/e2e/workbench-settings-command.spec.ts) | commands, settings, drivers, gateway, system |
| [e2e/workbench-shell.spec.ts](https://github.com/lindongfang/Auriga/blob/5f538b0de84d9c9bcd1fedf59f259b7a45778c38/clients/tests/e2e/workbench-shell.spec.ts) | appearance, production |
| [e2e/workbench-sidebar.spec.ts](https://github.com/lindongfang/Auriga/blob/5f538b0de84d9c9bcd1fedf59f259b7a45778c38/clients/tests/e2e/workbench-sidebar.spec.ts) | sidebar, external, folders |
| [e2e/vue-component.spec.ts](https://github.com/lindongfang/Auriga/blob/5f538b0de84d9c9bcd1fedf59f259b7a45778c38/clients/tests/e2e/vue-component.spec.ts) | commands（示例组件退役） |
| [e2e/vue-workbench.spec.ts](https://github.com/lindongfang/Auriga/blob/5f538b0de84d9c9bcd1fedf59f259b7a45778c38/clients/tests/e2e/vue-workbench.spec.ts) | production, prompts, stage, appearance |
| [e2e/vue-preview.spec.ts](https://github.com/lindongfang/Auriga/blob/5f538b0de84d9c9bcd1fedf59f259b7a45778c38/clients/tests/e2e/vue-preview.spec.ts) | directory, lifecycle, commands |
| [component/picker.ts](https://github.com/lindongfang/Auriga/blob/5f538b0de84d9c9bcd1fedf59f259b7a45778c38/clients/tests/component/picker.ts) | commands（示例组件退役） |
| [dual-build.test.mjs](https://github.com/lindongfang/Auriga/blob/5f538b0de84d9c9bcd1fedf59f259b7a45778c38/clients/tests/dual-build.test.mjs) | production-build.test.mjs |
