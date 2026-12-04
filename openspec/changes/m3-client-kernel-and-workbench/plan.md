# Plan

## Execution Model

- 执行：主执行者统筹，后续在独立于起草 `tests.md` 的全新 `coder` 会话中按合并顺序推进各工作包并同步单测与文档；集成阶段绑定本地功能分支干净 Git `commit SHA`，由不继承开发对话的独立 `tester` 与独立 `reviewer` 并行验收与检视。
- 隔离：编码前门禁与集成交付门禁的 `tester` / `reviewer` 均使用不继承 `coder` 对话的独立子会话；`WP1`~`WP4` 在本地功能分支 `feat/m3-client-kernel-and-workbench` 按精确写范围推进，互不重叠。
- 门禁：收敛为两道独立门禁——① 编码前门禁（`node testing/suites/verify-suite.mjs --change m3-client-kernel-and-workbench` 与 `npm run check:spec` 通过后，独立 `reviewer` 双视角审阅 6 份产物并达成受控两步收敛后在 `## Code Review` 标为 `passed`）；② 集成交付门禁（绑定受测 `commit SHA`，独立 `tester` 实测验收 + 独立 `reviewer` 双视角交付检视与受控两步收敛）。

## Parallel Assessment

- `WP1`（`crates/host/src/desktop/`、`crates/host/src/bin/auri_desktop.rs`、`crates/host/tests/`：`DesktopEventEmitter` 与 `forward_server_frame_to_main` 抽象、`AttachedOwnerClient` 单锁排空切直通、`DesktopBootstrapState` 透传 `connected` 与 `WelcomeFrame`、`desktop_stage_ephemeral_blob` 原始字节 IPC `InvokeBody::Raw` + `x-auriga-*` 头与 Rust 集成测试）与 `WP2`（`clients/packages/contract-client/`：纯 `ES2023`/`exactOptionalPropertyTypes` 约束下的 `FrameSessionTransport`、`recoverLaggedStream` 与 `timeline.ts` 归并投影）仅通过 `design.md` 冻结的协议接口耦合，无共享文件写冲突，可逻辑独立或顺序推进；
- `WP3`（`clients/apps/desktop-workbench/src/components/`、`clients/tests/unit/{timeline,components}*.test.ts`：`@kobalte/core` 无头弹窗/选择器、`components/timeline/` 受控安全时间线与严格审批原语及纯 `.ts` 模型/安全辅助 Vitest Node 单测，不增 `jsdom`，`.tsx` 渲染交由 `WP4` 双内核实测）消费 `WP2` 导出的传输/投影模型，写范围仅限 `components/` 与对应纯 TS 单测；
- `WP4`（`clients/apps/desktop-workbench/src/workbench/`、`src/app.tsx`、`src/styles/`、`clients/tests/e2e/`、`clients/tests/unit/workbench*.test.ts`、`docs/roadmap.md`：多栏会话工作台、`TauriFrameTransport`、`?smoke=1` 隔离保留 `DesktopSmokeApp`、`MockWorkbenchTransport`、Playwright `chromium` + `webkit` 双内核全量 `.tsx` 交互/XSS/溢出/失焦回归与路线图进度同步）汇聚 `WP1`~`WP3`，完成全仓集成构建与检验；
- `WP5`（门禁收尾）锁定干净 `commit SHA`，完成独立 `tester` 与 `reviewer` 并行门禁收敛。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | 抽离 `DesktopEventEmitter` 与 `forward_server_frame_to_main`，扩展 `AttachedOwnerClient` 单锁原子排空切直通与 `DesktopBootstrapState` 透传 `connected` + 完整 `WelcomeFrame`，将 `desktop_stage_ephemeral_blob` 升级为 `tauri::ipc::Request` `InvokeBody::Raw` + `x-auriga-*` 头（`<= 16 MiB`），补齐 Rust 下行推帧、窗口隔离与预握手集成测试（`DESK-004`、`DESK-005`、`DESK-007`、`SC1`） | none | coder | `crates/host/src/desktop/`, `crates/host/src/bin/auri_desktop.rs`, `crates/host/tests/` | 桌面壳双向帧事件推送、原始字节附件上行、预握手元数据透传与 Rust 集成验证 | `cargo test -p auriga-host --locked && cargo test -p auriga-host --features desktop-shell --locked` |
| WP2 | 在 `@auriga/contract-client` 实现零 DOM/零 Tauri/纯 `ES2023`（`exactOptionalPropertyTypes`）的 `FrameSessionTransport`、`recoverLaggedStream`（按 `minPageEventSeq <= localAppliedSeq + 1` 多页倒序补齐、`hasWriteGap` 兜底与刷新已展开子会话）与 `timeline.ts`（`(nodeId, sessionId)` 多节点隔离、`applyHistoryPage` 条目级单调快照覆盖与隔离 `lastEventSeq`、Diff/只读折叠/大输出提取）及 Vitest 并发单测（`WKBN-001`、`WKBN-002`、`SC2`、`SC3`） | none | coder | `clients/packages/contract-client/`, `clients/tests/contract-types.test.ts`, `clients/tests/unit/contract-client*.test.ts` | 纯协议传输与恢复内核、纯逻辑时间线投影与并发单测 | `npm --prefix clients run check:static && npm --prefix clients run test:unit` |
| WP3 | 在 `@auriga/desktop-workbench` 落地基于 `@kobalte/core` 的无头 `ConfirmDialog`/`SelectField` 及 `src/components/timeline/` 受控安全时间线与严格审批原语（大输出摘要与可注入 `loadBlobRange` 按 HTTP `Range` 分片加载、连续只读折叠组、Diff 视图、子 Agent 正序分页委派卡、多选项审批卡与零 `innerHTML`）及 Vitest Node 纯 `.ts` 逻辑/安全辅助单测（不增 `jsdom`，`.tsx` 真实渲染交由 `WP4` 双内核验证；`WKBN-003`、`WKBN-004`、`SC4`） | WP2 | coder | `clients/apps/desktop-workbench/src/components/`, `clients/tests/unit/timeline*.test.ts`, `clients/tests/unit/components*.test.ts` | 受控安全时间线原语组件库、Kobalte 弹窗/选择器与纯 TS 逻辑单测 | `npm --prefix clients run check:static && npm --prefix clients run test:unit` |
| WP4 | 扩展 `DesktopBridgePort` 原始字节 IPC 与实现 `TauriFrameTransport`（`connected === true` 复用预握手免重复 `Hello`）；采用 SolidJS `createStore` 实现多栏工作台与样式（`SessionsSummary` 订阅、权限裁剪、内置预设 Harness 新建、零进程首屏与倒序分页、二次确认硬删除、队列输入与附件 `blob_lease_release`）；在 `src/app.tsx` 锁定 `?smoke=1` 兼容 `desktop-smoke.spec.ts` 而 `/` 挂载正式工作台；落地 `MockWorkbenchTransport` 与 Playwright `chromium` + `webkit` 双内核全量 `.tsx` 交互/同源 `/__mock_blobs/` `206`/防 XSS/零失焦/零溢出回归并同步 `docs/roadmap.md`（`DESK-007`、`WKBN-003`~`WKBN-006`、`SC1`、`SC5`~`SC6`） | WP1, WP2, WP3 | coder | `clients/apps/desktop-workbench/src/workbench/`, `clients/apps/desktop-workbench/src/app.tsx`, `clients/apps/desktop-workbench/src/styles/`, `clients/tests/e2e/`, `clients/tests/unit/workbench*.test.ts`, `docs/roadmap.md` | 全功能多栏桌面工作台、`TauriFrameTransport`、`MockWorkbenchTransport` 与双内核端到端回归 | `npm run check:web && npm run check && npm run build:rust` |
| WP5 | 固定本地功能分支干净集成 `commit SHA`，交独立 `tester` 与独立 `reviewer` 并行验收与双视角检视，闭环全部发现并回填精简 `Verification Results` 摘要与勾选集成门禁任务（`DESK-004`、`DESK-005`、`DESK-007`、`WKBN-001`~`WKBN-006`） | WP4 | tester & reviewer | `openspec/changes/m3-client-kernel-and-workbench/plan.md`, `openspec/changes/m3-client-kernel-and-workbench/tasks.md` | 绑定单一 `commit SHA` 的验收/审阅闭环证据与纯文档收尾 commit | `npm run check:spec`、`npm run check` 与 `npm run build:rust` |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 首先打通 `AttachedOwnerClient` 与 `auri_desktop` 下行 `ServerFrame` 推帧及预握手复用元数据 | `cargo test -p auriga-host --locked && cargo test -p auriga-host --features desktop-shell --locked` |
| 2 | WP2 | 冻结并验证 `@auriga/contract-client` 纯协议状态机、游标恢复与时间线归并投影逻辑 | `npm --prefix clients run check:static && npm --prefix clients run test:unit` |
| 3 | WP3 | 消费 `WP2` 投影模型实现 `components/timeline/` 全套安全原语与 Kobalte 控件并维持零反向导入 | `npm --prefix clients run check:static && npm --prefix clients run test:unit` |
| 4 | WP4 | 汇聚 `WP1`~`WP3` 落地 `workbench/` 多栏工作台与样式、`TauriFrameTransport`、`?smoke=1` 兼容、Mock 驱动与双内核 Playwright 全量 `.tsx` 回归及文档同步 | `npm run check && npm run build:rust` |
| 5 | WP5 | 锁定受测集成 `commit SHA` 后交独立 `tester` 与独立 `reviewer` 完成双视角交付门禁收敛 | `npm run check:spec && npm run check && npm run build:rust` |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `npm run check:spec`（仓库根目录） | OpenSpec 增量结构、四列映射覆盖率、`tasks ↔ plan` 双向绑定与 `verify-suite.mjs` 0 错误通过 |
| PV2 | `cargo test -p auriga-host --locked && cargo test -p auriga-host --features desktop-shell --locked`（仓库根目录） | `DESK-004`、`DESK-005`、`DESK-007` 覆盖：`AttachedOwnerClient` 下行推帧、主窗口定向发射、预握手 `WelcomeFrame` 元数据及无回归 |
| PV3 | `npm --prefix clients run check:static && npm --prefix clients run test:unit`（仓库根目录） | `WKBN-001`、`WKBN-002`、`WKBN-003`（纯 TS 逻辑层）、`WKBN-004`（纯 TS 逻辑层）、`WKBN-006` 静态部分：TS 严格检查、ESLint `eslint-plugin-solid`、`security-boundaries.test.mjs`、`workspace-boundaries.test.mjs` 与 Vitest Node 并发单测全绿 |
| PV4 | `npm run check:web`（仓库根目录） | `WKBN-003`~`WKBN-006` 全量 `.tsx` 渲染与交互：含 Vite 构建（`dist/web/`）与 Playwright `chromium` + `webkit` 双内核全交互、防 XSS、防溢出、聚焦零丢失与 `/?smoke=1` `desktop-smoke.spec.ts` 回归通过 |
| PV5 | `npm run check && npm run build:rust`（仓库根目录） | 全仓 `check:spec`、`check:web`、`rustfmt`、`clippy -D warnings`、工作区全量单测/文档测试及桌面/无头双二进制构建通过 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁（方案与用例靶向审阅） | 独立双视角 R1（`ab0d066e` Tech/Sec、`cad79ac0` Spec/QA）→ 全新冷启动 R2（`e076ff6f`） | `[Lens-Contract]` `[Lens-Security]` `[Lens-Frontend]` `[Lens-Governance]` 双向帧回调锁内排空防丢帧与预握手防重发、`@auriga/contract-client` 零 DOM/Tauri 边界、`StreamLagged` 退订补齐竞态、SolidJS `createStore` 零失焦、零 `innerHTML`/XSS 免疫、`auriga-blob` Range 鉴权、Playwright 双内核可行性及 `tests.md` 防假阳性 | `verify-suite.mjs --change m3-client-kernel-and-workbench` 与 `npm run check:spec` 通过且达成受控两步收敛放行判据 | passed | R1 -> R2 (clean-pass)：R1 检出 2 blocker / 7 major / 4 minor 已全部修齐并由原 R1 只读核销关闭；R2（`e076ff6f`）冷启动复核 0 blocker / 0 major / 0 minor 放行 |
| 集成交付门禁（绑定集成 Commit SHA） | 独立双视角 R1（`78a42384` Tech/Sec、`bebb1301` Spec/QA）→ 全新冷启动 R2（`5d15240f`） | `[Lens-Contract]` `[Lens-Security]` `[Lens-Frontend]` `[Lens-Governance]` 受测 `commit SHA` 全量 `git diff`、ESLint 与边界门禁、双内核实测结果、防 XSS 与 `auri-desktop` 双向帧桥接真实性及 `Verification Results` 摘要真实性 | 全部有效高危问题在新 commit 达成受控两步收敛闭环 | passed | R1 -> R2 (clean-pass)，绑定受测集成 SHA `15b8acd6ec3b1ef6449e92def6942f801d92a164`：R1（`7909ae67`）检出 0 blocker / 6 major / 5 minor（含与独立 tester 重合项）已全部于 `15b8acd6` 修复并由原 R1 与独立 tester（`ac13ac77`）核销关闭；全新冷启动 R2（`5d15240f`）复核 0 blocker / 0 major 放行（记录 1 条非阻塞 minor 观察 R2-Min-1：`workbench-tauri-transport.test.ts` 早期帧回调非空/消费断言增强，核心锁内原子排空已由 `m3_desktop_shell.rs` 实测覆盖，按 clean-pass 放行） |

## Main E2E

```yaml
mode: required
```

- **真实入口**：Rust 集成测试直接装配真实 `HeadlessHost`、`AttachedOwnerClient` 与 `MockAcp` 验证桌面附着管道的双向 `ServerFrame` 实时流转与 `WelcomeFrame` 预握手元信息；浏览器端通过 Playwright `chromium`（Blink）与 `webkit`（WebKit）双内核驱动构建后的 `@auriga/desktop-workbench` 应用（连接高保真 `MockWorkbenchTransport`），实测会话列表、零进程快照首屏与分页、工具大输出按需 Range、子 Agent 展开、多选项审批、免顶号队列/附件租约释放、恶意 XSS 防护与高频零失焦。
- **数据隔离与物理硬件边界**：Rust 测试使用独立临时 `--data-dir` / `--log-dir` 并在结束后回收进程树释放 `host.lock`；浏览器测试使用本地独立 Vite 预览服务与内存模拟宿主，绝不触碰用户真实数据；当前仅拥有 Windows 物理设备，macOS / Linux 真机视觉观感缺环境时严格如实记为 `not-run`。

## Risks

- **前端首次注册 `auriga://server-frame` 监听前的早期帧竞态**：由 `AttachedOwnerClient` 在注册回调前先在有界队列缓冲并在绑定回调瞬间锁内原子排空，配合前端“先 `listen`、再 `bootstrap()`、后发 `Subscribe`/`Command`”顺序规避。
- **`createStore` 高频流式增量下的组件重渲染导致输入框失焦**：坚持按条目标识精细更新 `text` / `isComplete` 路径，不在流式更新路径替换数组或外层容器引用，并以 Playwright `webkit` + `chromium` 连续打字测试守护。
- **`MockWorkbenchTransport` 与真实宿主行为漂移**：Mock 传输层直接基于 `FrameSessionTransport` + `auriga-contract` 生成的 TS 类型运行，所有控制帧格式与 `SessionActor` 状态转换语义由同一套 `RawFrameChannel` 驱动并辅以 Rust 实测 `DESK-007`。

## Handoff

- **功能分支**：`feat/m3-client-kernel-and-workbench`（基线自最新 `main` `3971cd72`）。
- **权威输入**：`AGENTS.md`、`openspec/config.yaml`、`docs/architecture/{overview,frontend,protocol,security,decisions}.md`、`docs/roadmap.md`、`openspec/changes/m3-client-kernel-and-workbench/{proposal,design,tests,plan,tasks}.md` 及 `specs/`。
- **交接要求**：编码前门禁在 `## Code Review` 标 `passed` 后，必须在**独立于起草 `tests.md` 的全新 `coder` 会话**按 `WP1`~`WP4` 顺序/并行规则实施；`coder` 勾选 `1.x`~`4.x` 并提交干净受测集成 `commit SHA`（保持 `5.1` 为 `- [ ]`）后，移交独立 `tester` 与独立 `reviewer` 并行验收和检视。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| R1-SQ-B1 / R1-TS-F3 | R1 Spec/QA (`cad79ac0`) & Tech/Sec (`ab0d066e`) | blocker | pre-code | `WP3` 承诺 Vitest 组件单测，但 `clients/vitest.config.ts` 锁定 `environment: "node"` 且无 JSX/`jsdom` 运行时 | pre-code（不增 `jsdom`，`design.md`/`plan.md`/`tasks.md`/`tests.md` 明确 `WP3` Vitest 仅测纯 `.ts` 模型辅助逻辑，全部 `.tsx` 真实渲染与交互在 `WP4` Playwright 双内核实测） | closed | 原 R1（`cad79ac0`/`ab0d066e`）已核销；已通过 R2（`e076ff6f`）冷启动收敛 |
| R1-SQ-B2 / R1-TS-F5 | R1 Spec/QA (`cad79ac0`) & Tech/Sec (`ab0d066e`) | blocker | pre-code | `WP4` 需修改工作台多栏样式但 `Write Scope` 遗漏 `clients/apps/desktop-workbench/src/styles/` | pre-code（已将 `clients/apps/desktop-workbench/src/styles/` 纳入 `WP4` `Write Scope`，串行依赖 `WP3` 无写冲突） | closed | 原 R1（`cad79ac0`/`ab0d066e`）已核销；已通过 R2（`e076ff6f`）冷启动收敛 |
| R1-TS-F1 / R1-SQ-M5 | R1 Tech/Sec (`ab0d066e`) & Spec/QA (`cad79ac0`) | major | pre-code | `AttachedOwnerClient` 下行回调挂载时机未唯一锁定存在早期丢帧窗口，且 `TauriFrameTransport` 未校验 `connected == false` 存在假就绪竞态 | pre-code（`design.md` §1 & `DESK-007` 锁定“先 `listen` → 再 `bootstrap()` 触发单锁排空切直通 → 校验 `connected === true`”唯一初始化时序） | closed | 原 R1（`ab0d066e`/`cad79ac0`）已核销；已通过 R2（`e076ff6f`）冷启动收敛 |
| R1-TS-F2 / R1-SQ-M3 | R1 Tech/Sec (`ab0d066e`) & Spec/QA (`cad79ac0`) | major | pre-code | `StreamLagged` 恢复仅检全局 `persistedWatermarkSeq` 会跨轮次漏页/死循环、漏补已展开子会话、且 `applyHistoryPage` 未锁单调替换与子水位隔离 | pre-code（`design.md` §2/§3 & `WKBN-002` 改为按 `minPageEventSeq <= localAppliedSeq + 1` 翻页、有界收敛、刷新已展开子会话、`applyHistoryPage` 条目级单调快照替换及隔离 `lastEventSeq`） | closed | 原 R1（`ab0d066e`/`cad79ac0`）已核销；已通过 R2（`e076ff6f`）冷启动收敛 |
| R1-TS-F4 | R1 Tech/Sec (`ab0d066e`) | major | pre-code | `desktop_stage_ephemeral_blob` 使用 `Vec<u8>` JSON 反序列化对 JS `Uint8Array` 必败且 `16 MiB` 产生 4× JSON 膨胀 | pre-code（`design.md` §1.4、`WP1`/`WP4` 与 `DESK-007` 改用 `tauri::ipc::Request` `InvokeBody::Raw` + `x-auriga-*` 头原始字节传输及 `16 MiB` 前端前置校验） | closed | 原 R1（`ab0d066e`）已核销；已通过 R2（`e076ff6f`）冷启动收敛 |
| R1-SQ-M1 | R1 Spec/QA (`cad79ac0`) | major | pre-code | `WP4` 替换 `src/app.tsx` 挂载后与既有 `desktop-smoke.spec.ts`（`DESK-006`）存在污染/兼容模糊 | pre-code（`design.md` §5、`WP4` 与 `WKBN-006` 锁定 `?smoke=1` 保留纯净 `DesktopSmokeApp` 并更新 `desktop-smoke.spec.ts`，`/` 干净挂载 `DesktopWorkbenchApp`） | closed | 原 R1（`cad79ac0`）已核销；已通过 R2（`e076ff6f`）冷启动收敛 |
| R1-SQ-M2 | R1 Spec/QA (`cad79ac0`) | major | pre-code | `DESK-007` 要求验证双窗口隔离，但 `auri_desktop.rs` 为 `[[bin]]` 不可从集成测试直接调用多窗口 | pre-code（`design.md` §1.2、`WP1` 与 `DESK-007` 抽离 `DesktopEventEmitter` trait 与 `forward_server_frame_to_main` 公共可测抽象） | closed | 原 R1（`cad79ac0`）已核销；已通过 R2（`e076ff6f`）冷启动收敛 |
| R1-SQ-M4 / R1-TS-F6 | R1 Spec/QA (`cad79ac0`) & Tech/Sec (`ab0d066e`) | major | pre-code | Playwright 非 Tauri 浏览器上下文中直接 `fetch("auriga-blob://...")` 存在跨内核拦截风险 | pre-code（`design.md` §4 & `WKBN-003` 改用可注入 `loadBlobRange` 端口，E2E 映射同源 `/__mock_blobs/<blobId>` 交 `page.route` 返回 `206`） | closed | 原 R1（`cad79ac0`/`ab0d066e`）已核销；已通过 R2（`e076ff6f`）冷启动收敛 |
| R1-SQ-Min1-3 / R1-TS-F7 | R1 双视角 | minor | pre-code | `WP4` 移除不存在 `SC7` 引用、明确内置 Harness 预设选项、遵守纯 `ES2023` 与 `exactOptionalPropertyTypes` 约束 | pre-code（已全部吸收至 `design.md` 与 `plan.md`） | closed | 原 R1（`cad79ac0`/`ab0d066e`）已核销；已通过 R2（`e076ff6f`）冷启动收敛 |
| R1-TS-1 | WP5 R1 Tech/Sec (`78a42384`) | major | `7909ae67` | `loadSessionFirstScreenAndSubscribe` 缺代际序号与 `mounted` 守卫，并发/快速切换会话时可能残留未退订的 `activeStream` 或早退清除加载态 | `15b8acd6`（已在 `DesktopWorkbenchApp.tsx` 补齐 `sessionLoadSeq`、`mounted` 守卫与赋值前防御性 `activeStream?.stop()`） | closed | 原 R1 Tech/Sec（`78a42384`）已核销关闭；已通过 R2（`5d15240f`）冷启动收敛放行 |
| R1-TS-2 | WP5 R1 Tech/Sec (`78a42384`) | major | `7909ae67` | `mergeStreamDelta` 新增主条目及重复/旧代际帧触发 `mainItems` 全量浅拷贝，击穿 `TimelineView` 块缓存并重置已展开卡片状态 | `15b8acd6`（已在 `workbench-store.ts` 提前拦截旧代际/重复帧，主条目新增改用 `reconcile(..., { key: "itemKey" })`，并补齐 E2E 展开保活断言） | closed | 原 R1 Tech/Sec（`78a42384`）已核销关闭；已通过 R2（`5d15240f`）冷启动收敛放行 |
| R1-TS-3..6 | WP5 R1 Tech/Sec (`78a42384`) | minor | `7909ae67` | `recovery.ts` 换代异步 `onReset` 缺 `.catch`；`timeline.ts`/`workbench-store.ts` 增量元数据 `!== undefined` 判空；`ToolCallCard` Range 偏移推进与 `blobTotalBytes` 重置；`DesktopWorkbenchApp`/`tauri-transport` 异常处理、子分页游标标志与释放竞态 | `15b8acd6`（已全部按建议修复并在 `timeline-helpers.test.ts` 与 `contract-client-timeline-recovery.test.ts` 补充单测） | closed | 原 R1 Tech/Sec（`78a42384`）已核销关闭；已通过 R2（`5d15240f`）冷启动收敛放行 |
| T1-F1 / R1-SQ-1 | WP5 Tester (`ac13ac77`) & R1 Spec/QA (`bebb1301`) | major | `7909ae67` | `WKBN-004` 遗漏点击审批卡本地“取消”按钮提交 `{ outcome: "cancelled" }` 裁决及 `approval_decide` 载荷精确断言 | `15b8acd6`（已在 `mock-transport.ts` 增设 `appr-local-cancel` 并在 `desktop-workbench.spec.ts` 补齐选中/取消载荷精确断言与按钮/标签检查） | closed | 独立 Tester（`ac13ac77`）与原 R1 Spec/QA（`bebb1301`）已核销关闭；已通过 R2（`5d15240f`）冷启动收敛放行 |
| T1-F2 / R1-SQ-2 | WP5 Tester (`ac13ac77`) & R1 Spec/QA (`bebb1301`) | major | `7909ae67` | `WKBN-005` 遗漏归档/取消归档（`session_archive`）、重新挂载附件入队（`attachmentBlobIds`）及命令序列精确断言 | `15b8acd6`（已在 `desktop-workbench.spec.ts` 补齐归档/取消归档、只读切换指令序列、携附件 `session_prompt`、`session_delete_hard` 与 `session_cancel` 断言） | closed | 独立 Tester（`ac13ac77`）与原 R1 Spec/QA（`bebb1301`）已核销关闭；已通过 R2（`5d15240f`）冷启动收敛放行 |
| T1-F3 / R1-SQ-3 | WP5 Tester (`ac13ac77`) & R1 Spec/QA (`bebb1301`) | major | `7909ae67` | `WKBN-006` 在 `/` 缺失 `tauri-windows`/`tauri-linux` `--safe-*` 校验、超宽不可换行长串注入双视口防溢出及流式 DOM 防空跑断言 | `15b8acd6`（已在 `mock-transport.ts` 新增 `injectWideOverflowSamples`，并在 `desktop-workbench.spec.ts` 补齐三平台 `--safe-*`、双视口溢出、`svg` XSS、降级链接纯文本及流式内容渲染断言） | closed | 独立 Tester（`ac13ac77`）与原 R1 Spec/QA（`bebb1301`）已核销关闭；已通过 R2（`5d15240f`）冷启动收敛放行 |
| R1-SQ-4 / T1-F4 | WP5 R1 Spec/QA (`bebb1301`) & Tester (`ac13ac77`) | major | `7909ae67` | `DESK-007` 缺失 `SubscriptionRejected`、`SubscriptionClosed`、`StreamLagged` 异步回调转发与多类帧发射，以及 `bootstrap()` 瞬间同步排空单测 | `15b8acd6`（已在 `m3_desktop_shell.rs` 补齐 7 类 `ServerFrame` 发射、`SubscriptionRejected`/`SubscriptionClosed` 真实回调及受控管道 `StreamLagged`/`StreamReset`/`SubscriptionClosed`/`Goodbye` 测试，并在 `workbench-tauri-transport.test.ts` 补测同步排空） | closed | 独立 Tester（`ac13ac77`）与原 R1 Spec/QA（`bebb1301`）已核销关闭；已通过 R2（`5d15240f`）冷启动收敛放行 |
| R1-SQ-5 / T1-F5 | WP5 R1 Spec/QA (`bebb1301`) & Tester (`ac13ac77`) | minor | `7909ae67` | `WKBN-002` 多子会话实时增量交错隔离，及 `WKBN-003` 折叠前隐藏计数、`forward_from_first` 方向与超大 Blob `256 KiB` 限长提示断言 | `15b8acd6`（已分别在 `contract-client-timeline-recovery.test.ts` 与 `desktop-workbench.spec.ts` 补齐验证） | closed | 独立 Tester（`ac13ac77`）与原 R1 Spec/QA（`bebb1301`）已核销关闭；已通过 R2（`5d15240f`）冷启动收敛放行 |

## Verification Results

- **受测集成 Commit SHA**：`15b8acd6ec3b1ef6449e92def6942f801d92a164`（独立 `tester` `ac13ac77` 于 Windows 物理本机实测核销，受跟踪文件零改动；完整原始日志保存在本地被忽略目录 `testing/runs/m3-client-kernel-and-workbench/retest-pv-results.log`）。
- **命令汇总**：
  - `npm run check:spec`：passed（10 specs/changes + 8 archived + schema + `verify-suite.mjs` 9 cases / 74/74 scenarios 全绿）；
  - `cargo test -p auriga-host --features desktop-shell --locked`：passed（61 passed, 0 failed, 8 ignored；含 `m3_desktop_shell.rs` 4 passed / 1 ignored `desk_003`；前序同源无头基线 `cargo test -p auriga-host --locked` 57 passed, 0 failed, 7 ignored）；
  - `npm --prefix clients run check`：passed（`check:static` 10/10 passed、Vitest `test:unit` 7 files / 20 tests passed、Vite `build` 104 modules、Playwright `test:e2e` `chromium` + `webkit` 10/10 passed）。
- **逐例实测结论**：
  - `DESK-004`（L3/L5）：`passed`（Windows 1 项通过：封闭 CSP、最小 `capabilities` 仅 `["main"]`、无宽泛插件及 8 组正/负导航拦截）；macOS/Linux：`not-run`（缺物理机，交三平台 CI 矩阵执行）。
  - `DESK-005`（L4/L5）：`passed`（Windows 1 项 + 附着释放闭环通过：魔数校验与 SVG/HTML/XML 降级、三平台/错配/缺失/多值 `Origin` 返 `403`、`206`/`416`/`413`、删后读完、分配前 `>4096 B`/`>16 MiB` 与越权/受管/慢连接拦截、停机清理与 `BlobLeaseRelease`）；Unix `#[cfg(unix)]` 短路径 UDS 清理及 macOS/Linux 真机：`not-run`。
  - `DESK-007`（L5）：`passed`（Rust 1 项 + Vitest 3 项通过：7 类 `ServerFrame` 主窗口定向发射非主窗零广播、`AttachedOwnerClient` 单锁原子排空早期缓冲帧与同步 waiter 隔离、`CommandResult`/`WatchUpdate`/`StreamDelta`/`StreamReset`/`StreamLagged`/`SubscriptionRejected`/`SubscriptionClosed`/`Goodbye` 全回调送达、原始字节 `16 MiB` 与头校验、前端 `onServerFrame → onHostDisconnected → bootstrap` 顺序、零重发 `Hello` 及 `connected: false` 拒绝）；macOS/Linux：`not-run`。
  - `WKBN-001`（L2/L4）：`passed`（Vitest 5 项 + 静态边界/类型门禁通过：纯 `ES2023` 零 DOM/Tauri、并发 `handshake()` 合流与预握手零 `Hello`、乱序 `CommandResult` 与冲突/错配/错误分类、`Watch` 单调修订与幂等退订、`Goodbye`/`onDisconnect` 清理）。
  - `WKBN-002`（L2/L4）：`passed`（Vitest 4 项通过：`CursorStream` 去重、`StreamReset` 换代与异步错误收敛、跨两页 `StreamLagged` 恢复与刷新已展开子会话、`hasWriteGap` 有界收敛、`(nodeId, sessionId)` 多节点隔离、`applyHistoryPage` 单调快照替换不误拼接、子水位隔离、只读折叠与 Diff/Blob 提取）。
  - `WKBN-003`（L3/L5）：`passed`（Vitest 4 项 + Playwright `chromium`/`webkit` 2 项通过：思考折叠、只读组折叠前隐藏与展开、内存长输出展开、`Range` 206 按 `Content-Range` 计数、300 KB 超大 Blob 限长提示、三平台 `buildPlatformBlobUrl`、结构化 Diff、子 Agent 正序分页与嵌套递归展开及实时增量保活）。
  - `WKBN-004`（L3/L5）：`passed`（Vitest 2 项 + Playwright `chromium`/`webkit` 2 项通过：4 选项/2 选项原样渲染零布尔控件、提交延迟期间防重禁用、选中与本地点击取消按钮精确提交 `{ outcome: "selected", optionId }` 与 `{ outcome: "cancelled" }`、子会话归属标识与远端 `Replace` 终态冻结）。
  - `WKBN-005`（L5）：`passed`（Vitest 2 项 + Playwright `chromium`/`webkit` 2 项通过：`local_admin`/`remote_notifier` 只读裁剪、`local_owner` 零原生 `<select>` 新建会话、`sess-beta` 零进程快照指令序列校验、归档/取消归档与筛选器、二次确认先取消后硬删除、运行中免顶号入队、附件移除释放 `blob_lease_release`、携新附件入队及 `session_cancel` 收敛）。
  - `WKBN-006`（L3/L5）：`passed`（静态门禁 10 项 + `desktop-smoke.spec.ts` `/?smoke=1` 双内核 2 项 + `desktop-workbench.spec.ts` `/` 双内核 2 项通过：恶意 XSS 载荷零执行/零 `script`/`img`/`svg` 且危险链接降级纯文本、高频流式增量期间输入零失焦、`/` 窄视口（`390×600`）与多栏视口（`1280×800`）下三平台 `data-platform` `--safe-*` 计算值与超宽文本零溢出、全程零 `console.error`/`pageerror`）。
- **物理环境边界**：当前仅拥有 Windows 物理设备，macOS 与 Linux 真机桌面壳外观、WebView 实机交互与商用代码签名缺乏物理环境或凭据，明确记为 `not-run`（不降级为 `LX` 或凭推断代签）。
