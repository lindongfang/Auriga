# Plan

## Execution Model

- 执行：主执行者负责冲突合并（与最新 `origin/main` 对齐）及 `WP1` 业务与回归测试实现（`crates/platform`、`crates/contract`、`crates/control-plane`、`crates/host`、`clients/` 与文档同步），完成后提交干净集成快照 `commit SHA`（保持 `tasks.md` `2.1` 为 `- [ ]`）；由不继承开发对话的独立 `tester` 与独立 `reviewer` 针对同一 `commit SHA` 并行执行 `WP2` 验收与检视。
- 隔离：当前在分支 `issue356_auriga` 工作，严禁 `rebase` 改写历史或直接推送 `main`。
- 门禁：两道独立门禁——① 编码前/变更产物校验（`verify-suite.mjs --change host-list-directories-356` 与 `npm run check:spec` 通过后，独立 `reviewer` 按绑定 `[Lens-*]` 靶点审阅 6 份产物并达成 `passed`）；② 集成交付门禁（绑定受测集成 `commit SHA` 由独立 `tester` 与 `reviewer` 并行验收与收敛检视）。

## Parallel Assessment

- `WP1` 涉及协议契约、平台原语、控制面、宿主与前端的垂直切片，已在同一工作树串行闭环并与最新 `origin/main` 完成合并验证；`WP2` 在 `WP1` 锁定干净 `commit SHA` 后交由独立 `tester` 与 `reviewer` 并行执行。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | 落地 `~` 展开与跨平台根目录枚举、`host_list_directories` 协议契约（42 类指令）与 TS/JSON Schema 同步、控制面 `SessionWriteToken` 鉴权与 `Ephemeral` 幂等、宿主只读目录枚举、桌面端清理假预设与统一 `DirectoryBrowserModal` 及与 `origin/main` 合并同步（覆盖 `PROT-040`、`DAEM-036`、`WKBN-043`） | none | coder | `crates/platform/src/paths.rs`, `crates/contract/src/lib.rs`, `crates/control-plane/src/**`, `crates/host/src/**`, `crates/host/tests/workspace_fs_sandbox.rs`, `clients/**`, `schemas/protocol/v1/auriga-protocol.v1.schema.json`, `README.md`, `docs/architecture/protocol.md` | 完整垂直切片实现、跨端生成产物、单测/E2E 与合并提交 | `cargo test -p auriga-platform paths`、`cargo test -p auriga-contract`、`cargo test -p auriga-control-plane`、`cargo test -p auriga-host --test workspace_fs_sandbox`、`npm run check:web`、`npm run check:rust` |
| WP2 | 针对锁定集成 `commit SHA` 执行独立 `tester` 验收与独立 `reviewer`（产物审阅 + 交付检视）并达成门禁闭环 | WP1 | tester + reviewer | 只读受测集成快照及被忽略目录 `testing/runs/host-list-directories-356/`（门禁通过后在纯文档提交回填 `plan.md`/`tasks.md` 并执行归档四步） | `plan.md` 门禁状态与 `## Verification Results` 摘要及归档后长期规格/套件同步 | `node testing/suites/verify-suite.mjs --change host-list-directories-356`、`npm run check:spec` |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 已将全部跨层实现与 `origin/main` 合并在单一受测快照中 | `npm run check:spec && npm run check:web && npm run check:rust` |
| 2 | WP2 | 依赖 WP1 干净集成 `commit SHA` 完成独立验收与交付审查后方可归档 | `npm run check:spec` |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `node testing/suites/verify-suite.mjs --change host-list-directories-356` 与 `npm run check:spec`（仓库根目录） | 校验 6 份产物、全部长期套件、相对链接与映射覆盖率 100%，退出码 `0` |
| PV2 | `npm run check:web`（仓库根目录） | TS 严格检查、ESLint（含 `eslint-plugin-solid`）、边界扫描 10/10、Vitest 129 项单测、`vite build` 与 Playwright 双内核 50 项 E2E 全绿 |
| PV3 | `$env:CARGO_BUILD_JOBS="2"; npm run check:rust`（仓库根目录） | `build:web`、`cargo fmt --check`、全工作区 `clippy -D warnings`、全库/二进制/集成/文档测试及契约零漂移全绿 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁（产物与用例靶向审阅） | 独立 `reviewer`（不继承开发/起草对话） | `[Lens-Platform]` `[Lens-Contract]` `[Lens-Security]` `[Lens-Frontend]`：核查 6 份产物一致性、`~` 展开/Windows `GetLogicalDrives` 边界、`SessionWriteToken` 鉴权、脱敏 `Debug` 与嵌套弹窗 `z-index`/LIFO `Escape` 焦点栈 | `verify-suite.mjs --change host-list-directories-356` 与 `npm run check:spec` 通过且无有效 `blocker`/`major` | passed | R1 clean-pass：独立 `reviewer`（会话 `c32d5740-ba76-411f-b206-3fa25c635256`）针对 `433f65599090fc19874f68911a0cbfdcd1f16f9b` 审阅，0 blocker / 0 major / 0 minor |
| 集成交付门禁（绑定集成 Commit SHA） | 独立 `reviewer`（不继承开发对话） | `[Lens-Platform]` `[Lens-Contract]` `[Lens-Security]` `[Lens-Frontend]`：核查受测 `commit SHA` 实际实现、`origin/main` 合并完整性、零文件内容读取、零日志敏感路径泄漏及测试断言有效性 | 独立 `tester` 全量用例通过且审查收敛 `passed` | passed | 受测 commit `433f65599090fc19874f68911a0cbfdcd1f16f9b`（已合入 `origin/main` `b268e2df`），独立 `tester` 与独立 `reviewer` 均通过（0 blocker / 0 major / 0 minor） |

## Main E2E

```yaml
mode: required
```

- 端到端链路与真实/替身边界：
  - **Rust 端到端（`DAEM-036`）**：在真实 `HeadlessHost` + `SqliteControlStore` + `TrustGate` + `HostWorkspaceFsAdapter` 下通过 `LocalOwner`、`RemoteClient`、`RemoteNotifier` 与 `LocalAdmin` 通道实测 `host_list_directories` 与 `session_create`（`~` 展开）、`.git` 目录/Worktree 文件标记、禁用文件读取与日志全扫描零泄漏；
  - **桌面前端双内核端到端（`WKBN-043`）**：在 Playwright `chromium` 与 `webkit` 双内核使用受控 `mock-transport` 多节点环境（`/?multinode=1`）完整演练本机节点与远程在线节点点击「浏览文件夹」、盘符/主目录切换、面包屑/子目录进入、Git 仓库徽章、`Esc` 仅关目录弹窗及路径回填。

## Risks

- [Windows 并发链接 `auriga-host` 多集成测试二进制可能触发虚拟内存上限 `os error 1455`] → 运行 `npm run check:rust` 时显式设置 `$env:CARGO_BUILD_JOBS="2"`，已在合并后实测全绿通过。
- [并行工作树复用 `127.0.0.1:4173` 端口导致 Playwright E2E 命中其他分支 Vite 服务] → 运行 `npm run check:web` 前核对 `4173` 端口空闲，确保命中的是当前工作区构建产物。
- [删除 `desktop_pick_directory` 会破坏 `m3_desktop_shell.rs` 桌面壳最小权限白名单校验] → 明确保留 `desktop_pick_directory` 占位签名与白名单配置，并在注释说明统一改走 `host_list_directories`。

## Handoff

- 分支：`issue356_auriga`，基于 `origin/main` 合并同步；本地门禁全部通过后交独立 `tester` 与 `reviewer` 并行验收，随后按原子四步归档并推送分支创建 PR。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |

## Verification Results

- 独立 `tester`（会话 `76f78027-1d1c-4397-93b2-2efed4f4e87a`）已基于受测集成 commit `433f65599090fc19874f68911a0cbfdcd1f16f9b` 完成全部验证，原始日志保存于 `testing/runs/host-list-directories-356/`：
  - `node scripts/verify-suite.mjs --change host-list-directories-356`：3 条用例（`PROT-040`、`DAEM-036`、`WKBN-043`）校验通过（`01-verify-suite.log`）
  - `npm run check:spec`：通过（`02-check-spec.log`）
  - `PROT-040`（`cargo test -p auriga-contract --all-targets --all-features --locked` / `auriga-control-plane --locked`）：32 条契约测试及 91 单测 + 14 文档测试全绿（`04-contract.log`、`05-control-plane.log`）
  - `DAEM-036`（`cargo test -p auriga-platform paths --locked` / `auriga-host --test workspace_fs_sandbox --test workspace_dependency_rules --test m3_desktop_shell --all-features --locked -- --test-threads=2`）：6 + 4 + 8 + 5（3 existing ignored）通过，`cargo clippy --workspace --all-targets --all-features --locked -- -D warnings` 零警告通过（`03-platform-paths.log`、`06b-host-tests-all-features.log`、`08-clippy.log`）
  - `WKBN-043`（`npm run check:web`）：10 项边界测试、21 文件 129 条单测、Vite 生产构建及 Playwright `chromium` + `webkit` 双内核 50/50 端到端测试全部通过（`07-check-web.log`）
