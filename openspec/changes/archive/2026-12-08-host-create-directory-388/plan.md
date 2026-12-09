# Plan

## Execution Model

- 执行：主执行者统筹，`coder` 实现 `WP1`（`crates/contract`、`crates/control-plane`、`crates/host`、`clients/` 与文档同步），完成全部自测并勾选 `tasks.md` `1.x` 后，在本地分支 `issue388_auriga` 提交受测集成 `commit SHA`（保持 `2.1` 为 `- [ ]`）；由不继承开发对话的独立 `tester` 与独立 `reviewer` 针对同一 `commit SHA` 并行执行 `WP2` 验收与检视。
- 隔离：当前在本地功能分支 `issue388_auriga` 串行开发，严禁未经要求执行 `git push`、变基或修改 `.agents/` 资源。
- 门禁：两道独立门禁——① 编码前门禁（`node testing/suites/verify-suite.mjs --change host-create-directory-388` 与 `npm run check:spec` 通过后，由独立 `reviewer` 按绑定 `[Lens-*]` 靶点审阅 6 份产物并达成收敛判据）；② 集成交付门禁（锁定单一本地分支干净 Git `commit SHA`，由独立 `tester` 与独立 `reviewer` 并行验收/检视）。

## Parallel Assessment

- `WP1` 覆盖协议契约、控制面端口/权限、宿主文件系统适配器与前端弹窗/Mock/E2E 的垂直切片，按契约 → 后端 → 前端顺序在同一工作树串行闭环，避免重复冷编译与接口漂移。
- `WP2` 在 `WP1` 锁定干净集成 `commit SHA` 后，由独立 `tester`（执行 `PROT-041`、`DAEM-037`、`WKBN-045` 与全量回归）与独立 `reviewer`（只读检视代码 `git diff` 与绑定靶点）并行执行。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | 落地 `host_create_directory` 协议契约（43 类闭合指令与 TS/JSON Schema 零漂移）、控制面 `SessionWriteToken` 鉴权/`Ephemeral` 幂等/细化脱敏错误透传、宿主单层原子创建与跨平台非法名拦截、前端 `DirectoryBrowserModal` 内联「新建文件夹」交互与可变 Mock/双内核 E2E，并同步更新协议文档与 README（覆盖 `PROT-041`、`DAEM-037`、`WKBN-045`） | none | coder | `crates/contract/src/lib.rs`, `crates/control-plane/src/ports/workspace.rs`, `crates/control-plane/src/domain/ops.rs`, `crates/control-plane/src/app/mod.rs`, `crates/control-plane/src/tests.rs`, `crates/host/src/workspace_fs.rs`, `crates/host/tests/workspace_fs_sandbox.rs`, `clients/packages/contract-client/src/generated/contract.ts`, `clients/apps/desktop-workbench/src/**`, `clients/tests/**`, `schemas/protocol/v1/auriga-protocol.v1.schema.json`, `docs/architecture/protocol.md`, `README.md` | 完整垂直切片实现、跨端生成产物、单测/集成/E2E 回归及受测集成提交 | `cargo test -p auriga-contract --all-targets --all-features --locked`、`cargo test -p auriga-control-plane --locked`、`cargo test -p auriga-host --test workspace_fs_sandbox --locked`、`npm run check:web`、`$env:CARGO_BUILD_JOBS="2"; npm run check:rust` |
| WP2 | 针对锁定集成 `commit SHA` 执行独立 `tester` 验收（`PROT-041`、`DAEM-037`、`WKBN-045`）与独立 `reviewer` 交付检视并达成两步收敛闭环 | WP1 | tester + reviewer | 只读受测集成快照及被忽略目录 `testing/runs/host-create-directory-388/`（门禁通过后在纯文档提交回填 `plan.md`/`tasks.md` 并执行原子四步归档） | `plan.md` 门禁状态与 `## Verification Results` 摘要及归档后长期规格/套件同步 | `node testing/suites/verify-suite.mjs --change host-create-directory-388`、`npm run check:spec` |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 全部跨端代码、绑定生成产物与回归测试集中于单一受测集成快照 | `npm run check:spec && npm run check:web` 与 `$env:CARGO_BUILD_JOBS="2"; npm run check:rust` |
| 2 | WP2 | 依赖 WP1 干净集成 `commit SHA` 完成独立验收与交付检视后进入纯文档归档 | `npm run check:spec` |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `node testing/suites/verify-suite.mjs --change host-create-directory-388` 与 `npm run check:spec`（仓库根目录） | 校验 6 份产物完整性、双向绑定、相对链接与 `PROT-041`/`DAEM-037`/`WKBN-045` 100% 映射覆盖，退出码 `0` |
| PV2 | `npm run check:web`（仓库根目录，确认 `127.0.0.1:4173` 空闲） | TS 严格检查（含 `clients/tests/contract-types.test.ts` 正负向断言）、ESLint（含 `eslint-plugin-solid`）、边界扫描、Vitest 全量单测、`vite build` 与 Playwright `chromium` + `webkit` 双内核全量 E2E 通过，退出码 `0` |
| PV3 | `$env:CARGO_BUILD_JOBS="2"; npm run check:rust`（仓库根目录） | `build:web`、`cargo fmt --all --check`、全工作区 `clippy -D warnings`、全库/二进制/集成/文档测试及 TS/JSON Schema 零漂移校验通过，退出码 `0` |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁（方案与用例靶向审阅） | 独立 `reviewer`（不继承规划/起草对话） | `[Lens-Platform]` `[Lens-Contract]` `[Lens-Security]` `[Lens-Frontend]`：核查 6 份产物对齐、`43` 类指令变体与脱敏 `Debug`、`SessionWriteToken` 与 `Ephemeral` 幂等、`validate_single_directory_name` 跨平台非法名与非递归 `fs::create_dir`、`HostCreateDirectoryError` 零路径泄露，以及嵌套 `Escape` 焦点栈优先收起新建条不关闭外层弹窗 | `verify-suite.mjs --change host-create-directory-388` 与 `npm run check:spec` 通过，且 R1/R2 无有效 `blocker`/`major` | passed | R1 clean-pass：独立 `reviewer`（会话 `d38d0478-c070-46b3-9d8c-f929636e7799`）全量审阅 6 份产物并实测校验通过，0 blocker / 0 major / 3 minor（实施时直接吸收刷新保提示、E2E 按名定位与前导空格零隐式 trim 三项建议） |
| 集成交付门禁（绑定集成 Commit SHA） | 独立 `reviewer`（不继承开发对话） | `[Lens-Platform]` `[Lens-Contract]` `[Lens-Security]` `[Lens-Frontend]`：核查锁定 `commit SHA` 实际代码 diff、单层 `create_dir` 与路径穿越/权限边界、TS/JSON Schema 零漂移、全日志零泄漏与双内核 E2E 断言真实性 | 独立 `tester` 全部用例通过且两步收敛审达成 `passed` | passed | R1 clean-pass：独立 `reviewer`（会话 `6ea3392e-2846-4c20-b327-23fd167353c9`）与独立 `tester`（会话 `ebedfef1-dfbf-45bc-9d3f-926515307a1e`）针对 `ac5f3351d81b1aedd65ffb137e5f207a551839d5` 并行检视验收通过，0 blocker / 0 major / 2 minor，3/3 用例全绿 |

## Main E2E

```yaml
mode: required
```

- 端到端链路与真实/替身边界：
  - **Rust 端到端（`DAEM-037`）**：在真实 `HeadlessHost` + `SqliteControlStore` + `TrustGate` + `HostWorkspaceFsAdapter` 下通过 `LocalOwner`、`RemoteClient`、`RemoteNotifier` 与 `LocalAdminCli` 原生通道实测 `host_create_directory`、`host_list_directories`、`session_create` 联动、各类非法名/只读/重名拦截与全日志扫描零泄漏。
  - **桌面前端双内核端到端（`WKBN-045`）**：在 Playwright `chromium` 与 `webkit` 双内核（覆盖 `1280×800` 与 `390×600` 视口）访问 `/?multinode=1`，通过实例隔离可变 `mock-transport` 虚拟目录树完成本机与远程在线节点「新建文件夹」、非法名/只读/重名错误提示、嵌套 `Escape` 逐层退栈及创建后直接选中/进入目录并创建项目会话。

## Risks

- [Windows 下并发链接多测试二进制触发虚拟内存上限 `os error 1455`] → 运行 `npm run check:rust` 显式设置 `$env:CARGO_BUILD_JOBS="2"`，并将集成测试以 `--test-threads=2` 执行。
- [并行工作树占用 `127.0.0.1:4173` 导致 Playwright 命中旧页面] → 运行 `npm run check:web` 前先确认 `4173` 端口空闲。
- [`DirectoryBrowserModal` 内联新建条与外层 `NewSessionModal` 的 `Escape` 栈冲突] → 通过 `useEscapeHandler` 为新建条单独注册 `tier: "modal_substate"`（高于 `modal` 优先级），由双内核 E2E 实测按 `Esc` 依次仅收起新建条、目录浏览弹窗、外层弹窗。
- [在 `tauri-apps` / `m3_desktop_shell.rs` 中删除 `desktop_pick_directory` 会破坏最小白名单基线] → 严禁触碰 `desktop_pick_directory` 白名单定义。

## Handoff

- 分支：`issue388_auriga`，受测集成快照 `ac5f3351d81b1aedd65ffb137e5f207a551839d5` 已通过独立 `tester` 与独立 `reviewer` 门禁验收，现仅提交纯文档收尾与原子归档（严禁擅自 `push`）。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| F-R1-01 | R1 reviewer | minor | ac5f3351d81b1aedd65ffb137e5f207a551839d5 | `DirectoryBrowserModal.tsx` 中 `creating()` 为真时仅禁用新建/刷新/提交/取消按钮，工具栏导航与列表行选中仅检查 `loading()`；且创建成功后 `closeCreateBar(true)` 早于 `loading()` 结束使焦点未在创建后落回「新建文件夹」按钮（`Esc`/取消路径正常归还） | none | open | 非阻断；按门禁规程继承受测 SHA 结论直接归档，后续 UI 打磨可一并优化 |
| F-R1-02 | R1 reviewer | minor | ac5f3351d81b1aedd65ffb137e5f207a551839d5 | `WKBN-045` 双内核 E2E 使用即时 Mock，未注入延迟桩单独断言请求在途 `disabled` 锁与关闭输入条后的 `toBeFocused()` 断言 | none | open | 非阻断；代码并发锁逻辑已人工审阅确认，后续可在 E2E 补强 |

## Verification Results

- 受测版本：`ac5f3351d81b1aedd65ffb137e5f207a551839d5`（`git status --short` 干净）
- 执行者与环境：独立 `tester`（会话 `ebedfef1-dfbf-45bc-9d3f-926515307a1e`）与独立 `reviewer`（会话 `6ea3392e-2846-4c20-b327-23fd167353c9`），Windows 本机（`rustc 1.98.1`、Node v22、`CARGO_BUILD_JOBS=2`，原始日志存至 `testing/runs/host-create-directory-388/`）
- 验证命令及退出码：
  - `node testing/suites/verify-suite.mjs --change host-create-directory-388`：退出码 `0`（3 cases，日志 `01-verify-suite.log`）
  - `npm run check:spec`：退出码 `0`（13 specs/changes、51 archived、12 suites 293 cases、241/241 scenarios，日志 `02-check-spec.log`）
  - `cargo test -p auriga-contract --all-targets --all-features --locked`：退出码 `0`（32/32 通过，含 TS & JSON Schema 43 变体零漂移，日志 `03-contract.log`）
  - `cargo test -p auriga-control-plane --locked`：退出码 `0`（93/93 + 14 doctests 通过，日志 `04-control-plane.log`）
  - `cargo test -p auriga-host workspace_fs --locked` & `--test workspace_fs_sandbox --locked`：退出码 `0`（8/8 + 5/5 通过，日志 `05-host-sandbox.log`）
  - `npm run check:web`（`127.0.0.1:4173` 空闲态）：退出码 `0`（TS/ESLint/10 项边界扫描 + Vitest 23 文件 149/149 + `vite build` + Playwright `chromium` & `webkit` 64/64 通过，`WKBN-045` 分别为 `2.9s` / `18.6s`，日志 `06-check-web.log`）
  - `$env:CARGO_BUILD_JOBS="2"; npm run check:rust`：退出码 `0`（`build:web`、`fmt --check`、`clippy -D warnings`、全工作区 `--lib --bins`、`--tests -- --test-threads=2`、`--doc` 全绿，日志 `07-check-rust.log`）

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| PROT-041 | tester | `ac5f3351d81b1aedd65ffb137e5f207a551839d5` | `passed` | 契约 32/32、控制面 93/93 + 14 doctests 及 TS 正负编译断言通过；覆盖双向序列化、哨兵 `Debug` 脱敏、43 变体零漂移、`SessionWriteToken` 权鉴、`Ephemeral` 幂等与 6 类脱敏细分错误透传（`03-contract.log`、`04-control-plane.log`、`06-check-web.log`）。 |
| DAEM-037 | tester | `ac5f3351d81b1aedd65ffb137e5f207a551839d5` | `passed` | 宿主 `workspace_fs` 8/8 与真实 `HeadlessHost` 沙箱 5/5 通过；覆盖 `~/` 与绝对路径创建、联动 `host_list_directories` / `session_create`、跨平台非法名/冲突拦截、4 并发互斥、`RemoteNotifier`/`LocalAdmin` 越权拦截与轮转日志零泄漏（`05-host-sandbox.log`、`07-check-rust.log`）；Windows 本机未执行 `#[cfg(unix)]` `0o555` 探针。 |
| WKBN-045 | tester | `ac5f3351d81b1aedd65ffb137e5f207a551839d5` | `passed` | Vitest 149/149 与 Playwright `chromium` + `webkit` 64/64 通过；覆盖纯模型校验、实例隔离可变 Mock 树、1280×800 与 390×600 双视口本机/远程「新建文件夹」、非法名/重名/只读拒写提示、嵌套 `Esc` 逐层退栈及创建建会话闭环，零溢出、零报错（`06-check-web.log`）。 |

- 未执行项与已知限制：Windows 本机未编译执行 `#[cfg(unix)]` 非 root `0o555` 只读父目录探针（需由 macOS/Linux CI 矩阵补齐）；`check:rust` 中既有 L6 外部 CLI、物理 TPM 与 Release 基准 `#[ignore]` 项本次未启用。
- 问题关闭依据：0 blocker / 0 major；仅两项 non-blocking `minor`（`F-R1-01`、`F-R1-02`）已如实登记于 `## Findings`。
