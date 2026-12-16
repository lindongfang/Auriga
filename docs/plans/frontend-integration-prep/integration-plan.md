# 前后端分支差异矩阵、整合实施与回退方案

> 本文为前端整合准备专项**交付 8（前后端整合差异矩阵）**与**交付 9（前后端整合实施及回退方案）**。
> **基准声明**：全部结论基于 2026-12-15~16 对前端分支 `codex/desktop-workbench-ui-20261214`（基线 `e6dd9b72` + 本专项第3~5批修复）、后端重构分支 `codex/backend-refactor-20261215`（只读核查 `64109ca8`）与主干 `main`（`8e94db30`，已通过 `#586` 确立后端架构为主线基准）的只读 Git 差异实证。本专项**严格未执行跨分支合并或改动后端 worktree**。

---

## 一、分支拓扑与整合总体策略

### 1.1 三分支实时拓扑（截至核查时点）

| 分支 | 定位与现状 | 与共同祖先 `d8839e46` 偏离 | 桌面前端状态 | 后端与 Tauri 壳状态 |
|---|---|---|---|---|
| `codex/desktop-workbench-ui-20261214`（前端分支） | Vue 3 桌面工作台生产化 + 本专项视觉/质量治理 | 领先 2 提交（含本专项工作区未提交修复） | `clients/apps/desktop-workbench/`，**Vue 3 唯一生产入口**，已清退 SolidJS/Kobalte | 旧 Rust 结构（`crates/control-plane` + `crates/desktop`），含 4 文件前端侧 Rust 增量 |
| `main`（主干） | 已执行 `0a35c160`（`#586` 将后端架构分支设为主线基准）及 `#594` | 领先 14 提交 | `clients/apps/desktop/`，**仍是旧 SolidJS + `@kobalte/core`** | 新 11 后端 crate + `clients/apps/desktop/src-tauri/` |
| `codex/backend-refactor-20261215`（后端重构分支） | 持续推进后端存储/协议/驱动/恢复重构 | 领先 49 提交（领先 `main` 36 提交，`main` 领先其 1 提交 `#594`） | `clients/apps/desktop/`，**仍是旧 SolidJS + `@kobalte/core`** | 最新 11 后端 crate + `clients/apps/desktop/src-tauri/` + 新协议契约与 `desktop-layout.test.mjs` |

### 1.2 核心策略判定：为什么严禁直接 `git merge`

直接把 `codex/desktop-workbench-ui-20261214` 与 `codex/backend-refactor-20261215` 做 `git merge` 会同时触发 **5 类毁灭性冲突**：
1. **目录重命名与嵌套冲突**：后端分支已把 `clients/apps/desktop-workbench/` 改为 `clients/apps/desktop/`，并把 `crates/desktop/` 迁入 `clients/apps/desktop/src-tauri/`；而前端分支删除了 `src/` 并重写了 `desktop-workbench/vue/`，Git 合并会造成 `src/`（旧 SolidJS）与 `vue/` 混并、`crates/desktop` 复活并触发 `desktop-layout.test.mjs` 与 `VPRD-001` 双重报错。
2. **`@auriga/contract-client` 双向演进互踩**：前端独有 `timeline-index.ts`（288 行，O(1) 增量索引，性能领先 24~61 倍）与 `subscriptionPrefix`；后端升级了 `generated/contract.ts`、`recovery.ts`（327 行变更）、`timeline.ts`（127 行变更）并去掉了 `compareProjectedItems`/`mergeProjectedItem` 的 `export`。单向覆盖任何一边都会直接破坏性能或协议兼容性。
3. **两套门禁脚本正面撞车**：后端新增 `clients/tests/desktop-layout.test.mjs`（硬校验 `apps/desktop/src/main.ts`、`tsconfig.app.json` 与 `src-tauri` 隔离），前端新增 `clients/tests/production-build.test.mjs`（硬校验 `apps/desktop-workbench` 与 `../crates/desktop/tauri.conf.json` 且禁止 `src/` 目录存在）。
4. **Rust 工作区结构不兼容**：前端分支的 4 个 Rust 文件增量分别位于已废弃的 `crates/control-plane/` 与 `crates/desktop/`，无法直接自动合并到 `crates/node/` 与 `clients/apps/desktop/src-tauri/`。
5. **规格、测试套件与 CI 流水线分叉**：`openspec/specs/desktop-workbench/spec.md`（574 行差异）、`testing/suites/desktop-workbench/tests.md`（787 行差异）、`openspec/config.yaml`（92 行差异）和 `.github/workflows/ci.yml`（103 行差异）在两侧并行演进。

> **推荐整合策略（基线移植法 / Rebase-on-Backend-Main）**：
> 1. **等待时机**：待 `codex/backend-refactor-20261215` 合入 `main`（或切出稳定的整合快照基线）后启动整合。
> 2. **建新整合分支**：从合入后端后的 `main` 切出新整合分支 `feat/integrate-vue-desktop-workbench`。
> 3. **定点移植与双向合并**：以新 `main` 的 11 个 Rust crate、`src-tauri`、CI/OpenSpec 流程与最新 `contract.ts` 为底盘，按「`contract-client` 双向合并 → Vue 工作台整体替换 `clients/apps/desktop/` 旧 SolidJS 源码 → 协议适配 → Rust 增量定向移植 → 规格/套件/门禁统一」5 步原子提交落地。

---

## 二、前后端全量整合差异矩阵（交付 8）

### 2.1 目录拓扑、包结构与构建门禁差异

| 维度 | 前端分支 (`desktop-workbench-ui`) | 后端分支 (`backend-refactor`) | 冲突等级 | 整合处置方案 |
|---|---|---|---|---|
| 桌面前端目录 | `clients/apps/desktop-workbench/` | `clients/apps/desktop/` | **高** | 建议统一沿用后端/主干目录名 `clients/apps/desktop/`（见 [DEC-004](decisions-needed.md)），包名保持 `@auriga/desktop-workbench` 不变 |
| Tauri 桌面壳位置 | `crates/desktop/`（`frontendDist: "../../clients/apps/desktop-workbench/dist/web"`） | `clients/apps/desktop/src-tauri/`（`frontendDist: "../dist/web"`） | **高** | **采纳后端位置** `clients/apps/desktop/src-tauri/`；实测两侧 `tauri.conf.json` 的 CSP 与 `capabilities/main.json` **0 差异完全一致** |
| 前端框架依赖 | `vue`、`pinia`、`reka-ui`、`@vitejs/plugin-vue`、`vue-tsc`、`eslint-plugin-vue`（`@lucide/vue` 与 `tailwindcss` 建议清理，见 `DEC-002`） | `solid-js`、`@kobalte/core`、`vite-plugin-solid`、`eslint-plugin-solid` | **高** | 整合时彻底清除后端分支 `clients/package.json` 与 `apps/desktop/package.json` 中的 SolidJS/Kobalte 依赖，切入 Vue 3 工具链并同步 `clients/package-lock.json` |
| 桌面布局门禁 `desktop-layout.test.mjs` | 不存在 | 必跑门禁：断言 `apps/desktop/src-tauri` 被 ESLint / `tsconfig.json` / `tsconfig.app.json` / Vite watcher 排除，且断言 `apps/desktop/src/main.ts` 存在 | **高** | **保留 `src-tauri` 排除校验**，将入口探测路径从 `src/main.ts` + `tsconfig.app.json` 更新为 `vue/main.ts` + `tsconfig.vue.json`（若 `DEC-004` 决定直接用 `vue/`） |
| 生产构建门禁 `production-build.test.mjs` (`VPRD-001`) | 硬编码 `apps/desktop-workbench` 与 `../crates/desktop/tauri.conf.json` | 不存在 | **高** | **保留并迁入整合分支**：更新路径指向 `apps/desktop` 与 `apps/desktop/src-tauri/tauri.conf.json`，保留零 SolidJS/Kobalte/mock 断言 |
| Vue 边界门禁 `vue-boundaries.test.mjs` & `eslint.config.mjs` | 扫描 `apps/desktop-workbench/{vue,markdown,code}` | 仅含 SolidJS ESLint 规则，无 `vue-boundaries` | **中** | **保留并迁入**：路径改为 `apps/desktop/{vue,markdown,code}`，同步把 `src-tauri/**` 加入 ESLint ignores 与 Vite `server.watch.ignored` |
| 前端脚本集合 (`clients/package.json`) | 含 `typecheck:vue`、`bench:timeline`、`bench:workbench`、`bench:soak`、`production-build.test.mjs` | 含 `desktop-layout.test.mjs` 与 `"dependencies": { "auriga": "file:.." }` | **中** | 合并脚本集合：`check:static` 同时跑 `desktop-layout.test.mjs`、`workspace-boundaries`、`security-boundaries`、`vue-boundaries` 与 `typecheck:vue`；`check` 包含 `production-build.test.mjs`；保留全部 3 个 `bench:*` 脚本 |

### 2.2 协议契约 `generated/contract.ts` 差异矩阵（73 行变更，含 4 项 Breaking Changes）

| 序号 | 协议符号 / 字段 | 后端分支变更内容 | 破坏级别 | 前端精确受影响位置 | 整合改造要求 |
|---|---|---|---|---|---|
| **P-01** | `PairingRequestDecidedResult.approvedDevice` 与 `CommandResponse["device_approve"]` | 类型从 `PairedDeviceSummary` 精简为 **`DeviceApprovedResult`**（仅 `{ deviceId, role, authGeneration }`，**移除 `revoked`、`publicKeyFingerprint` 等字段**） | **Breaking（编译+运行时双破坏）** | 生产代码：[gateway.ts](../../../clients/apps/desktop-workbench/vue/backend/api/gateway.ts#L73-L75) 硬断言 `d.revoked === false` 与 `d.publicKeyFingerprint === p.fingerprint`；测试夹具：`tests/unit/vue-gateway.test.ts`、`tests/e2e/vue-gateway.spec.ts`、`tests/contract-types.test.ts` | 修改 `gateway.ts:74-75` 仅校验 `d && d.deviceId === p.device && d.role === grant && count(d.authGeneration)`；同步更新单测与 E2E Mock 返回值 |
| **P-02** | `SessionCreatedResult` (`session_create`) | **移除 `capabilities: HarnessCapabilities`**，仅留 `{ sessionId, generation }` | **Breaking（测试夹具破坏）** | 生产代码核查安全（[management.ts](../../../clients/apps/desktop-workbench/vue/actions/management.ts#L249-L259) 与 `L304` 仅读 `sessionId`/`generation`）；受影响为 `tests/unit/vue-{config,fork,management,context}.test.ts`、`tests/e2e/vue-{config,fork,management,folders,commands,external,preferences,settings,sidebar}.spec.ts`、`tests/support/settings-session.ts`、`tests/contract-types.test.ts` | 批量清理测试夹具中 `session_create` Mock 响应的多余 `capabilities` 字段并通过 `tsc` 严检 |
| **P-03** | `CommandResponse["session_rename"]` & `CommandResponse["session_config_update"]` | 返回值从 `SessionSummary` 精简为 **`SessionMutationAck`**（仅 `{ sessionId }`） | **Breaking（测试夹具破坏）** | 生产代码核查安全（[index.ts](../../../clients/apps/desktop-workbench/vue/backend/api/index.ts#L128-L129) 与 [management.ts](../../../clients/apps/desktop-workbench/vue/actions/management.ts#L311-L312) 均只读 `ack.sessionId === id`）；受影响为 `tests/unit/vue-{config,management}.test.ts`、`tests/e2e/vue-{config,management}.spec.ts`、`tests/contract-types.test.ts` | 批量将测试夹具中的 `session_rename` / `session_config_update` 响应改为 `{ sessionId }` |
| **P-04** | `ContractErrorCategory` | 新增枚举值 **`"receipt_unavailable"`**（控制面命令回执暂不可查） | **中（穷举/分类适配）** | [index.ts](../../../clients/apps/desktop-workbench/vue/backend/api/index.ts#L34-L36) 与 `L146-L151`（按白名单判定 `rejected`，其余落入 `unknown`，**天然安全不误判为拒绝**）；`tests/contract-types.test.ts` | 保持 `"receipt_unavailable"` 归入 `unknown`（符合「不可据此判定宿主拒绝」安全语义），补充单测覆盖并确认提示文案准确 |
| **P-05** | `WorkspaceFilesListResult.changesAvailable?: boolean` | 新增可选布尔字段（区分「无改动」与「无法取得变更清单」），且后端 `transport.ts` 新增格式严格校验 | **中（可选增强）** | [turn.ts](../../../clients/apps/desktop-workbench/vue/actions/turn.ts#L30-L33)、[management.ts](../../../clients/apps/desktop-workbench/vue/actions/management.ts#L371-L380) 与 `FileBrowser.vue` | 首批整合保证 Mock 数据若携带 `changesAvailable` 必须为 `boolean`（防触发 `transport.ts` 的 `protocol_incompatible`）；前端展示「无法取得变更清单」降级态按 [DEC-006](decisions-needed.md) 排期 |
| **P-06** | `DisplayFacts`、`HistoryFieldRef`、`HistoryDetailParams/Result`、`history_detail` 指令及 `TimelineHistoryItem.display/details`、`TimelineDelta.display` | 后端 `transcript-store` 重构引入结构化展示事实与按需详情拉取（`history_detail`） | **低（后向兼容可选字段）** | `contract-client/src/{timeline,timeline-index}.ts`、`vue/features/timeline/*` | 首批整合在 `TimelineIndex` 中完整透传 `display`/`details` 字段以保协议零丢弃；前端消费 UI 与 `history_detail` 按需展开按 [DEC-006](decisions-needed.md) 决定归入首批或次批 |
| **P-07** | `SessionHistoryPageParams`（`continuation` / `recoveryId` / `recoveryAfterSeq` / `targetSeq` / `expandedScopes`）与 `SessionHistoryPageResult`（`boundarySeq` / `recoveryId` / `requiredScopes` / `firstTurn` / `lastTurn` / `firstTurnComplete` / `lastTurnComplete` / `nextContinuation`） | 配合后端新版断流补齐与按 `continuation` 翻页 | **高（与 `recovery.ts` 强耦合）** | `contract-client/src/recovery.ts`、[index.ts](../../../clients/apps/desktop-workbench/vue/backend/api/index.ts#L154-L173)、[streams.ts](../../../clients/apps/desktop-workbench/vue/actions/streams.ts#L49-L128) | 必须随 `contract-client/src/recovery.ts` 同步适配，详见第 2.3 节 |

### 2.3 `@auriga/contract-client` 双向演进合并清单（核心技术难点）

| 文件 | 前端分支独有资产（**必须保留**） | 后端分支独有演进（**必须吸收**） | 冲突与合并动作 |
|---|---|---|---|
| `src/generated/contract.ts` | 无独有变更 | 73 行新协议（`P-01`~`P-07`） | **直接采用后端分支最新版本** |
| `src/index.ts` | 导出 `export * from "./timeline-index.js"` | `SessionTransportPort.subscribeStream` 增加 `onSubscribeSend` 选项 | **手工合并**：同时保留 `timeline-index.js` 导出与 `onSubscribeSend` 定义 |
| `src/transport.ts` | `RawFrameChannel.subscriptionPrefix?: string` 与 `nextSubscriptionId` 拼接前缀（防止 Tauri 复用事件总线时的迟到订阅帧串扰） | ① `onSubscribeSend` 进度回调；② `workspace_files_list.changesAvailable` 类型强校验；③ 断连报错前缀 `命令未收到确认，执行结果未知。` | **手工合并**：两者处于不同代码块，完全无语义冲突；保留 `subscriptionPrefix` 并吸收全部 3 项后端加固，同步核查单测报错文案断言 |
| `src/timeline.ts` | 导出 `compareProjectedItems` 与 `mergeProjectedItem` 供 `timeline-index.ts` 复用 | 透传 `display`/`details`/`nextContinuation`/`mainNextContinuation`；新增 `applyInitialHistory`、`projectLiveText`、`historicalOnly` 选项；**移除上述两函数的 `export`** | **手工合并（极易踩坑！）**：以**后端新版 `timeline.ts` 为底**，**恢复 `compareProjectedItems` 与 `mergeProjectedItem` 的 `export` 关键字** |
| `src/timeline-index.ts` | 288 行 O(1) 增量索引（`bench:timeline` 10k 历史 15.5 µs，性能提升 24~61 倍，前端 `vue/models/timeline.ts` 重度依赖） | **不存在**（后端仍用全量数组投影） | **保留并适配**：更新 `TimelineIndex` 中对 `Row` 的合并逻辑，复用后端 `projectLiveText` 并透传 `display`、`details`、`nextContinuation`、`mainNextContinuation`，跑通 `bench:timeline` 验证零回退 |
| `src/recovery.ts` | 含 `includeSubagentIndex` 与 `onLagged(notice, appliedSeq)` 回调，返回 `subagentIndexResult` | **327 行深度重构**：基于 `recoveryId` / `requiredScopes` / `nextContinuation` / `maxPages` 精确补齐；移除 `includeSubagentIndex` 与 `onLagged`；新增 `onGap`、`onRecoveryProgress`、支持 `outcome: "paused" \| "gap"` | **重点联调改造**：采用后端新版 `recovery.ts` 引擎，同步改造前端 [api/index.ts](../../../clients/apps/desktop-workbench/vue/backend/api/index.ts#L154-L173) 与 [actions/streams.ts](../../../clients/apps/desktop-workbench/vue/actions/streams.ts#L49-L128)（改用 `onGap` / `onRecoveryProgress` 与新版 `onRecovered` 返回结构，见 [DEC-006](decisions-needed.md)），并同步升级 `tests/unit/vue-streams.test.ts` 等单测 |

### 2.4 前端分支上的 4 个 Rust 文件增量（后端分支均尚未包含）

经对后端分支 `git grep` 核实，以下 2 项前端分支上的 Rust 增量在后端重构分支中**尚未合入**，需评估是否随整合定向移植：

| 增量编号 | 前端分支文件位置 | 改动内容与业务价值 | 后端分支对应目标路径 | 整合评估 |
|---|---|---|---|---|
| **R-01** | `crates/control-plane/src/app/operations.rs` + `crates/control-plane/src/domain/session_hub.rs` | 新增 `refresh_probed_harness_capabilities`：当按需探测拿到驱动的模型列表与推理强度后，将真实能力无损回填至该驱动名下处于冷态的既有会话摘要并推送刷新（避免冷态会话在打开配置菜单前一直显示空选项） | `crates/node/src/app/`（原 `operations.rs` 拆分位置）+ `crates/node/src/domain/session_hub.rs` | **强推荐移植**（见 [DEC-005](decisions-needed.md)）：需按后端最新 `crates/node` 内部模块边界与 `harness_governance_rules.rs` 重新实现并补 Rust 单测，**禁止照搬旧 `crates/control-plane` 代码** |
| **R-02** | `crates/desktop/src/desktop/attached_pipe.rs` + `crates/desktop/src/bin/auri_desktop.rs` | 新增 `active_subscriptions` 追踪表与 `reset_active_subscriptions()`：桌面窗口执行 `F5` / `Ctrl+R` 重载页面时自动退订上次页面的全部残留订阅，防止多次刷新后触达单连接订阅数上限导致新页面断流 | `clients/apps/desktop/src-tauri/src/desktop/attached_pipe.rs` + `clients/apps/desktop/src-tauri/src/bin/auri_desktop.rs` | **必选移植**（见 [DEC-005](decisions-needed.md)）：解决桌面端刷新即泄漏订阅的真实稳定性故障，且 `attached_pipe.rs` 模块职责与前端分支高度一致，移植风险低 |

### 2.5 规格、长期测试套件、CI 与文档冲突热点

| 资产类别 | 差异体量与具体冲突 | 整合处置原则 |
|---|---|---|
| `.github/workflows/ci.yml` | 103 行差异：后端新增 `testing/ci/client-consumers.mjs`、`testing/ci/harness-consumers.mjs`、`testing/ci/driver-resource-cycles.ps1` 与 `auriga-node` 矩阵；前端新增 Vue 构建、`VPRD-001` 与双内核 Playwright 作业 | **以新 `main` 的 CI 为底盘**，将前端作业路径从 `apps/desktop-workbench` 改为 `apps/desktop`，并保留 `check:static`、`test:unit`、`production-build.test.mjs`、`test:e2e` 与 `bench:timeline` |
| `openspec/config.yaml` & `testing/suites/verify-suite.mjs` | 后端引入 `openspec-config.mjs`（92 行配置演进与 YAML 结构校验）和 `verify-suite.mjs` 34 行更新 | **采用新 `main` 版本**，确保整合后 `npm run check:spec` 保持全仓 100% 绿灯 |
| `openspec/specs/desktop-workbench/spec.md` & `testing/suites/desktop-workbench/tests.md` | 分别相差 574 行与 787 行：前端分支已将 Vue 生产工作台的全部场景与 133 项归档变更（含本专项修补的 `VPRM-006` 映射）沉淀进长期规格；后端分支仍停留在旧工作台规格 | **桌面工作台规格与用例以 Vue 前端分支为准**，合入新 `main` 时同时核对后端侧新增的 `session-transcript`/`client-protocol`/`control-store` 长期规格是否涉及桌面工作台交叉条款 |
| `testing/suites/desktop-workbench/vue-*.{ps1,mjs}`（11 个原生壳脚本）& `testing/evidence/vue-cutover.md` | 前端分支独有，后端分支不存在 | **整套迁入整合分支**，并批量核对脚本中是否存在硬编码 `apps/desktop-workbench` 或 `crates/desktop` 路径 |
| `AGENTS.md` / `README.md` / `docs/architecture/*` | 后端分支更新了 11-crate 工作区规则与后端架构；前端分支更新了 Vue 唯一入口与本专项 `docs/plans/frontend-integration-prep/` 文档 | 后端章节以新 `main` 为准，前端章节与本专项规划文档以前端分支为准，执行全仓双向链接复核 |

---

## 三、前后端整合分步实施路线（交付 9）

> **执行前提**：
> 1. `codex/backend-refactor-20261215` 已合入 `main` 且 CI 全绿；
> 2. [人工决策清单](decisions-needed.md) 中的整合前置决策 **`DEC-004`、`DEC-005`、`DEC-006`** 已获用户拍板；
> 3. 本专项第3~5批修复已安全合入前端分支（或已作为整合源提交冻结）。

### 3.1 六步原子实施顺序（每步独立可验证、可回退）

```mermaid
flowchart LR
  S0["Step 0: 冻结双边基线与建整合分支"] --> S1["Step 1: 双向合并 @auriga/contract-client"]
  S1 --> S2["Step 2: Vue 工作台替换 clients/apps/desktop"]
  S2 --> S3["Step 3: 适配协议 Breaking 与 recovery.ts"]
  S3 --> S4["Step 4: 定向移植 Rust 增量与对齐规格/CI"]
  S4 --> S5["Step 5: 全量自动化门禁 + 真机原生联调"]
```

#### Step 0：基线冻结与分支准备
- **操作**：确认前端分支所有修改（含本专项第3~5批修复）已形成干净提交记为 `<FE_SHA>`；拉取已合入后端重构的最新 `main` 记为 `<BE_MAIN_SHA>`；从 `<BE_MAIN_SHA>` 切出整合分支 `feat/integrate-vue-desktop-workbench`。
- **退出验证**：`git status` 干净；在基线上记录 `cargo check --workspace` 与 `npm run check:spec` 初始基线。

#### Step 1：`@auriga/contract-client` 双向合并与性能零回退验证
- **操作**：
  1. 保留新 `main` 的 `src/generated/contract.ts` 与 `src/recovery.ts`。
  2. 手工合并 `src/index.ts`（恢复 `timeline-index.js` 导出）、`src/transport.ts`（合入 `subscriptionPrefix`）、`src/timeline.ts`（恢复 `compareProjectedItems`/`mergeProjectedItem` 导出）。
  3. 迁入前端 `src/timeline-index.ts`，更新其内部条目合并逻辑以透传 `display`/`details`/`nextContinuation`/`mainNextContinuation` 并调用 `projectLiveText`。
  4. 合并 `clients/tests/unit/contract-client-*.test.ts` 与 `clients/tests/contract-types.test.ts`，新增针对 `subscriptionPrefix`、`changesAvailable` 校验与 `TimelineIndex` 透传 `display`/`details` 的单测。
- **退出验证**：
  - `npm --prefix clients run bench:timeline`：**PASS**（10k 历史单会话中位数维持 `~15-20 µs` 量级，零全量重读/重排）；
  - `npx --prefix clients vitest run tests/unit/contract-client-*.test.ts tests/contract-types.test.ts`：**PASS**。

#### Step 2：Vue 3 工作台整体替换 `clients/apps/desktop/`（保留 `src-tauri/`）
- **操作**：
  1. **严格保护 `clients/apps/desktop/src-tauri/` 不动**；删除 `clients/apps/desktop/src/`、`index.html`、`tsconfig.app.json` 等旧 SolidJS 文件。
  2. 从 `<FE_SHA>` 将 `clients/apps/desktop-workbench/` 下的 `vue/`、`markdown/`、`code/`、`index.html`、`package.json`、`vite.config.ts`、`tsconfig.json`、`tsconfig.vue.json`、`env.d.ts` 迁入 `clients/apps/desktop/`；在 `vite.config.ts` 补齐 `server.watch.ignored` 对 `src-tauri/**` 的排除，在 `tsconfig*.json` 补齐 `"exclude": ["src-tauri"]`。
  3. 合并 `clients/package.json` 与 `clients/eslint.config.mjs`（清退 SolidJS/Kobalte 依赖，装入 Vue 3 工具链，配置 `apps/desktop/src-tauri/**` 忽略），重生成 `clients/package-lock.json`。
  4. 同步升级路径门禁：`clients/tests/desktop-layout.test.mjs`、`clients/tests/production-build.test.mjs`（`VPRD-001`）、`clients/tests/vue-boundaries.test.mjs`、`clients/playwright.config.ts`、`clients/tests/{bench,soak}.config.ts` 及全部 `vue-*.{test,spec}.ts` 中的 `apps/desktop-workbench` / `crates/desktop` 路径。
- **退出验证**：
  - `node --test clients/tests/desktop-layout.test.mjs clients/tests/vue-boundaries.test.mjs clients/tests/workspace-boundaries.test.mjs clients/tests/security-boundaries.test.mjs`：**PASS**；
  - `Push-Location clients; node --test tests/production-build.test.mjs; Pop-Location`：**PASS**（`VPRD-001` 确认无 SolidJS/Kobalte 残留且 `src-tauri/tauri.conf.json` 指向 `../dist/web`）。

#### Step 3：协议 Breaking Changes 适配与新版 `recovery.ts` 接通
- **操作**：
  1. **修复 `P-01`**：修改 `apps/desktop/vue/backend/api/gateway.ts:74-75`，按 `DeviceApprovedResult`（`deviceId`、`role`、`authGeneration`）校验批准回执。
  2. **适配 `P-07` 与新版 `recovery.ts`**：更新 `apps/desktop/vue/backend/api/index.ts`（`follow` 入口移除已删的 `includeSubagentIndex`/`onLagged`，接入 `onGap`/`onRecoveryProgress`）与 `apps/desktop/vue/actions/streams.ts`（以新版 `onRecovered` 与 `onGap` 重构断流补齐状态机；若 `DEC-006` 选方案 A，则暂不在首批新增 `history_detail` UI，仅保证普通历史分页与断流恢复闭环）。
  3. **核对 `P-04`/`P-05`**：确认 `"receipt_unavailable"` 归入 `unknown` 且所有 `workspace_files_list` Mock 符合 `changesAvailable?: boolean` 校验。
  4. **批量清理测试夹具（`P-01`~`P-03`）**：更新 17+ 份单测/E2E 夹具中的 `session_create`、`session_rename`、`session_config_update` 与 `pairing_request_decide` Mock 载荷。
- **退出验证**：
  - `npm --prefix clients run check:static`（全量 `tsc`、`eslint`、4 份边界测试、`vue-tsc`）：**PASS**；
  - `npm --prefix clients run test:unit`（全部 507+ 单测）：**PASS**；
  - `npm --prefix clients run test:e2e`（全部 432+ 双内核 Playwright E2E）：**PASS**；
  - `npm --prefix clients run bench:workbench`（双内核 6/6 性能基准）：**PASS**。

#### Step 4：Rust 增量定向移植、规格与 CI 统一
- **操作**：
  1. 按 [DEC-005](decisions-needed.md) 决议，向 `clients/apps/desktop/src-tauri/src/desktop/attached_pipe.rs` 与 `src/bin/auri_desktop.rs` 移植 **R-02**（页面刷新自动退订 `reset_active_subscriptions`），向 `crates/node/` 移植 **R-01**（冷态会话能力回填 `refresh_probed_harness_capabilities`），并各补确定性 Rust 集成测试。
  2. 合并 `openspec/specs/desktop-workbench/spec.md`、`testing/suites/desktop-workbench/tests.md` 与 11 个 `vue-*.{ps1,mjs}` 原生验证脚本（同步路径至 `clients/apps/desktop`）。
  3. 合并 `.github/workflows/ci.yml`、根 `README.md`、`AGENTS.md` 与 `docs/` 索引。
- **退出验证**：
  - `npm run check:spec`：**PASS**（全仓 100% 规格-用例映射绿灯）；
  - `cargo test --workspace`（含 `workspace_dependency_rules` 与 `harness_governance_rules`）：**PASS**；
  - `node testing/ci/client-consumers.mjs` 与 `node testing/ci/harness-consumers.mjs`：**PASS**。

#### Step 5：合入前全量验收与真机原生联调
- **操作**：
  1. 补跑本专项此前标记 `not-run` 的 `npm --prefix clients run bench:soak`（5~8 分钟双内核长时内存浸泡），确保无内存持续攀升。
  2. 在真实本地 Tauri 桌面壳 + 新版 `auriga-node` 宿主下联调关键真机路径（补齐本专项 `NA-01`~`NA-03` 覆盖）：
     - 启动附着与 `F5`/`Ctrl+R` 连续刷新 10 次不泄漏订阅（验证 `R-02`）；
     - 真实窗口三键（Windows）、红黄绿灯安全区（macOS）与 Linux 桌面壳外观；
     - 会话创建/重命名/配置覆写、设备配对审批（验证 `P-01`~`P-03` 真实回执）、断流滞后恢复（验证新版 `recovery.ts` 与 `transcript-store` 真实联动）、大文件附件上传与 `auriga-blob://` 预览；
     - 推送功能分支并建 PR，待 GitHub Actions 三平台（Windows / macOS / Linux）CI 全绿后再合入 `main`。

---

### 3.2 分步回退方案与止损策略

整合全程采用**单步骤原子提交（每 Step 1~2 个独立 commit，严禁混改）**，确保任意环节异常可在分钟级精准止损回退，绝不污染 `main` 或丢弃前端已有工作：

| 失败触发阶段 | 风险特征 | 即时回退动作 | 数据与资产保护 |
|---|---|---|---|
| **Step 1 失败**（`contract-client` 合并后 `bench:timeline` 性能退化 > 20% 或单测失败） | `TimelineIndex` 与新版 `timeline.ts`/`recovery.ts` 耦合出错 | `git reset --hard <BE_MAIN_SHA>` 回到 Step 0，隔离排查 `timeline-index.ts` 与 `timeline.ts` 的合并 diff | `<FE_SHA>` 与 `<BE_MAIN_SHA>` 完全不受影响 |
| **Step 2 失败**（`desktop-layout.test.mjs` 或 `VPRD-001` 门禁无法同时通过） | `src-tauri` 隔离配置漏网或 Vite/ESLint 扫描越界 | 回退到 Step 1 完成提交，检查 `tsconfig*.json` `exclude`、`eslint.config.mjs` `ignores` 与 `vite.config.ts` `watch.ignored` | 保留 Step 1 的 `contract-client` 成果，不重做协议合并 |
| **Step 3 失败**（新版 `recovery.ts` 与前端 `streams.ts` 联调发现协议语义偏差或 E2E 大面积回归） | `recoveryId`/`requiredScopes` 边界条件或子会话补齐逻辑需后端配合微调 | **方案 1（止损降级）**：暂保留 Step 1~2 提交，在 Step 3 对齐问题并单开 issue 与后端协商；**方案 2（暂缓整合）**：关闭/暂停整合 PR，保持 `<BE_MAIN_SHA>` 与 `<FE_SHA>` 各自独立推进 | `main` 零受影响，旧 SolidJS 仍可用作临时基线 |
| **Step 4 失败**（`R-01` 移植触碰 `crates/node` 依赖门禁或 `harness_governance_rules` 报错） | Rust crate 单向依赖冲突 | 单独 `git revert` `R-01` 提交，先合入纯前端 + `R-02`（`src-tauri` 侧独立无跨 crate 风险），将 `R-01` 拆为独立后端小 PR | 不阻塞主线 Vue 工作台合入 |
| **Step 5 失败或合入 `main` 后发现三平台实机严重回归** | 某平台 WebView 白屏、CSP 阻断真实 `auriga-blob://` 加载或原生附着异常 | 若未合入 `main`：阻止 PR 合并并在分支补修；若已合入 `main`：使用单条 `git revert -m 1 <MERGE_SHA>`（或按 Step 逆序 revert）整体退回合入前 `<BE_MAIN_SHA>`（注意：由于 Step 2 已清退 SolidJS，**回退必须整包回退整合 PR，禁止部分回退导致半套 SolidJS 与半套 Vue 混杂**） | 通过 Git 历史完整还原，不修改用户本机控制库或原生会话数据 |

### 3.3 整合风险登记与缓解表

| 风险 ID | 风险描述 | 概率 / 影响 | 提前缓解措施 |
|---|---|---|---|
| **INT-R1** | `recovery.ts` 327 行深度重构移除了 `onLagged`/`includeSubagentIndex`，前端 `streams.ts` 的断流恢复与待办门控一致性校验逻辑需要重写，若边界遗漏会导致滞后补齐后进入误报 `gap` 态 | **高 / 高** | Step 3 优先补写覆盖「主会话滞后 + 展开子会话 + `hasWriteGap` + `paused` 续传」的 `vue-streams.test.ts` 确定性单测，并在 Step 5 用真实 `auriga-node` 压测触发滞后恢复 |
| **INT-R2** | `timeline-index.ts` 与后端新增 `display`/`details`/`projectLiveText` 合并时，若误退化为全量克隆/重排序，会破坏 10k 历史 15.5 µs 的增量性能基线 | **中 / 高** | 将 `npm --prefix clients run bench:timeline` 作为 Step 1 的硬性退出门禁，核查 `fullReads === 0`、`rebuilds === 0`、`fullSorts === 0` |
| **INT-R3** | 桌面应用目录更名（`desktop-workbench` → `desktop`）遗漏脚本硬编码，导致 Windows/macOS/Linux 某平台打包脚本或 `vue-*.ps1` 找不到路径 | **中 / 中** | Step 2 & Step 4 完成后执行全仓只读正则扫描 `desktop-workbench|crates/desktop`，逐条核销非文档/非包名的路径引用 |
| **INT-R4** | `production-build.test.mjs` 与 `desktop-layout.test.mjs` 对目录结构和入口命名要求不同步 | **高 / 中** | 在 Step 2 同步修订两份测试脚本，并纳入 `npm --prefix clients run check` 串行共测，确保两条门禁互不打架 |
| **INT-R5** | 整合期间同时实施架构重构（`RF-1`~`RF-5`）导致 diff 爆炸、问题难以归因 | **中 / 高** | 严格遵守 [架构调整与重构计划](architecture-and-refactor-plan.md) 节奏：**先纯净整合并稳过三平台 CI，再在 `main` 上按 `RF-0`→`RF-5` 独立小 PR 分批重构** |
