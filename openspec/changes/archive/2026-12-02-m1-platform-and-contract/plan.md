# Plan

## Execution Model

- 执行：主执行者统筹，`coder` 按工作包推进并完成各子包自测与文档同步，集成后由独立 `tester` 验收、独立 `reviewer` 交付检视。
- 隔离：编码前门禁与集成交付门禁的 `tester` / `reviewer` 均使用不继承 `coder` 开发对话的独立子会话；`WP1` 与 `WP2` 若串行推进共享同一功能分支工作区，若确需并行写入则隔离工作区与 `CARGO_TARGET_DIR`。
- 门禁：收敛为两道独立门禁——① 编码前门禁（`node testing/suites/verify-suite.mjs --change m1-platform-and-contract` 与 `npm run check:spec` 通过后，由独立 `reviewer` 一次性合审 6 份规划产物并标 `passed`）；② 集成交付门禁（绑定单一本地分支干净 Git `commit SHA`，由独立 `tester` 与 `reviewer` 并行验收/检视）。

## Parallel Assessment

- `WP1`（`crates/platform` 与 7-Crate 依赖登记）与 `WP2`（`crates/contract` 统一帧层与准入失败关闭同步）核心 Rust 源码目录相互正交，但在根 `Cargo.toml`、`Cargo.lock` 与 `docs/dependencies.md` 存在共享文件写入；在单开发工作区下推荐按 `WP1 → WP2 → WP3 → WP4 → WP5` 串行推进以减少锁文件冲突（若使用独立工作区并行 `WP1` / `WP2`，合入后须重新锁定 `Cargo.lock` 并重跑全仓检查）。
- `WP3` 强依赖 `WP2` 冻结并导出最新的 `clients/packages/contract-client/src/generated/contract.ts`。
- `WP4`（`deny.toml` 与 CI 门禁）需在 `WP1` 与 `WP2` 全部新依赖确定并写入 `Cargo.lock` 后收口校验。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | 落地第 7 个 Crate `auriga-platform` 三平台系统原语（`PLAT-001`~`PLAT-011`）并扩展 7-Crate 与第三方边界机器门禁及 commit scope（`SC1`、`SC2`） | none | coder | `Cargo.toml`, `Cargo.lock`, `crates/platform/`, `crates/host/Cargo.toml`, `crates/host/tests/workspace_dependency_rules.rs`, `commitlint.config.mjs`, `docs/dependencies.md`, `docs/architecture/platform.md` | 零工作区依赖与零异步依赖的 `auriga-platform` 及三平台集成测试、扩展后的依赖方向与第三方禁令门禁、文档同步 | `cargo test -p auriga-platform --locked` 与 `cargo test -p auriga-host --test workspace_dependency_rules` |
| WP2 | 落地 `auriga-contract` 统一帧层、`256 KiB` 硬上限同步编解码、首批强类型指令、枚举兜底、v1 样本回归及 `contract.ts` 同步刷新，并同步准入失败关闭逻辑（`PROT-001`~`PROT-006`、`SC4`、`SC5`） | none | coder | `Cargo.toml`, `Cargo.lock`, `crates/contract/`, `crates/control-plane/`, `crates/remote-gateway/`, `crates/host/src/`, `clients/packages/contract-client/src/generated/contract.ts`, `docs/dependencies.md` | `ClientFrame` / `ServerFrame`、`codec` 模块、强类型指令、`Unknown` 失败关闭、v1 样本回归测试及最新 `contract.ts` | `AURIGA_UPDATE_TS_BINDINGS=1 cargo test -p auriga-contract` 后 `cargo test -p auriga-contract -p auriga-control-plane -p auriga-remote-gateway -p auriga-host --locked` |
| WP3 | 基于最新 `contract.ts` 收紧 `@auriga/contract-client` 强类型 `SessionTransportPort`（`sendCommand` 与 `subscribeWatch`）、前端工作台适配及独立 `tests/tsconfig.json` 负向类型断言（`PROT-007`、`SC5`） | WP2 | coder | `clients/package.json`, `clients/packages/contract-client/src/index.ts`, `clients/apps/desktop-workbench/`, `clients/tests/` | 强类型指令与监听端口、`clients/tests/tsconfig.json`（`noEmit`）`// @ts-expect-error` 负向类型检查用例与通过严格编译的客户端单测 | `cargo test -p auriga-contract ts_bindings` 与 `npm run check:web` |
| WP4 | 新增根目录 `deny.toml` 并接入 `.github/workflows/ci.yml` 供应链门禁（`PLAT-012`、`SC3`） | WP1, WP2 | coder | `deny.toml`, `.github/workflows/ci.yml`, `docs/dependencies.md` | 与 `docs/dependencies.md` 第 3 节一致的 `deny.toml` 及 CI `cargo-deny` 门禁步骤 | `cargo deny check`（若本机已安装）及全仓 `npm run check`、`npm run build:rust` |
| WP5 | 固定本地功能分支干净集成 `commit SHA`，执行独立 `tester` 全量验收与独立 `reviewer` 交付检视，并完成摘要回填与归档前收口 | WP1, WP2, WP3, WP4 | tester & reviewer | `openspec/changes/m1-platform-and-contract/plan.md`, `openspec/changes/m1-platform-and-contract/tasks.md` | `tests.md` 全项实测摘要、问题闭环记录与交付检视 `passed` 结论 | `npm run check`、`npm run build:rust` 与 `npm run check:spec` |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 首先确立 7-Crate 工作区成员、`Cargo.lock` 与三平台系统原语基础依赖 | `cargo test -p auriga-platform --locked` 与 `cargo test -p auriga-host --test workspace_dependency_rules` |
| 2 | WP2 | 合入统一帧层、强类型指令、失败关闭准入、`serde_json` 正常依赖登记与刷新后的 `contract.ts`，统一 `Cargo.lock` | `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings` 与 `cargo test --workspace --all-targets --locked` |
| 3 | WP3 | 基于 WP2 刷新并校验通过的 `contract.ts`，同步前端强类型传输端口与负向编译断言 | `cargo test -p auriga-contract ts_bindings` 与 `npm run check:web` |
| 4 | WP4 | 基于最终锁定的 `Cargo.lock` 配置 `deny.toml` 与 CI `cargo-deny` 门禁 | `npm run check`、`npm run build:rust` 与 `cargo deny check` |
| 5 | WP5 | 在所有开发与入库验收代码提交至单一干净 `commit SHA` 后执行独立验收与交付检视 | `npm run check:spec` 与三平台 CI 流水线（或本地实测及远端 CI 证据核对） |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `npm run check:spec`（仓库根目录） | OpenSpec 规范、增量格式、四列映射覆盖率、相对链接与计划/任务双向绑定 0 错误通过 |
| PV2 | `cargo test -p auriga-platform --locked`（仓库根目录） | `PLAT-001`~`PLAT-011` 本机操作系统原生行为与并发/进程树/超时/短路径 IPC 用例全部通过 |
| PV3 | `cargo test -p auriga-contract -p auriga-control-plane -p auriga-remote-gateway -p auriga-host --locked`（仓库根目录） | `PROT-001`~`PROT-006`、`PLAT-012`（7-Crate 依赖图门禁）及 `compile_fail` 文档测试全部通过 |
| PV4 | `npm run check` && `npm run build:rust`（仓库根目录） | `PROT-007`、`ts_bindings` 逐字一致性、`check:web`（严格 TypeScript + 边界扫描）、`rustfmt`、`clippy -D warnings`、工作区全量单测与构建全部通过 |
| PV5 | `cargo deny check`（仓库根目录，本地按工具可用性执行，CI 必跑） | `PLAT-012`：全工作区依赖通过 `advisories`、`licenses`、`bans`、`sources` 审计且退出码为 `0` |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁（方案与用例靶向审阅） | 独立 reviewer（Tech/Sec + Spec/QA 双视角） | `[Lens-Platform]` `[Lens-Contract]` `[Lens-Security]` `[Lens-Governance]` 用户确认依据、7-Crate 单向边界、`auriga-platform` 安全与资源回收、`auriga-contract` 硬上限与枚举失败关闭、`tests.md` 覆盖充分性 | `verify-suite.mjs --change m1-platform-and-contract` 与 `npm run check:spec` 通过且达成受控两步收敛放行判据 | passed | 新版双视角 R1(`25e90dad` Tech/Sec + `52a2eb48` Spec/QA, clean-pass) 零新增有效高危直通（0 findings）；历史 R1(`16067ef3`) -> R2(`cfa51a29`/`9dabaa32`) 闭环 `REV-001`~`REV-012`，放行进入 WP1~WP5 编码 |
| 集成交付门禁（绑定集成 Commit SHA） | 独立 reviewer（Tech/Sec + Spec/QA 双视角 + R2 冷启动） | `[Lens-Platform]` `[Lens-Contract]` `[Lens-Security]` `[Lens-Governance]` 受测 `commit SHA` 全量 `git diff`、三平台 `unsafe` 收口、进程组与 IPC 核验、防 OOM 分配前校验、契约样本及 `Verification Results` 真实性 | 全部有效高危问题在新 commit 达成两步收敛闭环 | passed | 受测 `5c37928` → R1(`e4433bb8` Spec/QA Clean Pass；`d94cb615` Tech/Sec 检出 `R1-TS-001`~`003`) → 修复提交 `df65cf0` → 原 R1 增量核验关闭 + 独立 `tester`(`6cd9d248`) 回归通过 → R2 冷启动(`f4127c2b`, 0 findings) 放行 |

## Main E2E

```yaml
mode: not-applicable
reason: no-user-surface
basis: M1-1 仅交付底层平台原语库（auriga-platform）、统一协议帧层契约（auriga-contract）与供应链审计门禁（cargo-deny），尚未装配可启动的无头守护进程命令（auri daemon）或桌面界面（将在 M1-3 与 M3 分别执行端到端主链路验收）。
alternative_checks:
  - 在 Windows、macOS、Linux 三平台执行 auriga-platform 系统原语真实集成测试（目录与云同步排除、文件独占锁、短路径本机 Owner 通道对端凭据与受管进程树拒绝、受管子进程组及子孙进程回收、登录环境快照）。
  - 执行 auriga-contract 长度前缀 256 KiB 硬上限编解码测试、安全枚举未知值失败关闭测试、v1 线上样本回归测试及 ts-rs 契约零漂移门禁。
  - 执行全仓 npm run check、npm run build:rust 及 cargo-deny check 供应链合规检查。
```

## Risks

- **Unix PID/PGID 回收时序竞态与 `PR_SET_PDEATHSIG` 线程语义**：存活探测管道父侧创建时立即设 `FD_CLOEXEC`，仅在子进程 `pre_exec` 单线程阶段清除写端 `FD_CLOEXEC`（防并发 `spawn` 误继承写端）；`SIGKILL` 后等待 `EOF` 附加有限超时兜底；明确仅由常驻监督线程调用进程拉起接口（禁止可回收线程池线程调用），并在完全排空或兜底超时后再 `child.wait()` 与注销 PGID。
- **Unix 登录 Shell 阻塞或输出非标准内容**：`capture_login_shell_env` 必须绑定独立进程组并在严格超时（如 `2s`）后强杀整个进程组，按平台分派（Linux `/usr/bin/env -0`、macOS `/usr/bin/awk`）配合哨兵标记无损解析，且脱敏错误输出。
- **Windows Runner 命名管道权限与 SID 获取差异**：通过 `OpenProcessToken` 动态读取当前用户 SID 并构造 SDDL 安全描述符，避免硬编码测试账号。
- **`cargo-deny` 传递依赖首次审计冲突**：先对齐 `docs/dependencies.md` 第 3 节宽松许可证白名单并在 WP4 针对真实 `Cargo.lock` 实测，优先收敛特性集而不放宽安全/许可证红线。
- **跨平台三平台实测环境限制**：本地开发环境为 Windows，macOS 与 Linux 原生分支需结合规范静态检查与 CI（或对应平台环境）实测结果如实记账，缺环境运行项严禁凭推断代签。

## Handoff

- **功能分支**：`feat/m1-platform-and-contract`（基线自 `main`）。
- **权威输入**：`AGENTS.md`、`openspec/config.yaml`、`docs/architecture/{modules,platform,protocol,security}.md`、`docs/dependencies.md`、`openspec/changes/m1-platform-and-contract/{proposal,design,tests,plan,tasks}.md` 及 `specs/`。
- **交接要求**：`coder` 完成 `WP1`~`WP4` 并勾选对应开发任务后，提交干净的受测集成 `commit SHA`（保持 `5.1 WP5` 为 `- [ ]`），不附带未提交或忽略产物；随即将该 `commit SHA` 与可写/只读边界交接给不继承开发对话的独立 `tester` 与 `reviewer` 并行验收/检视。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| REV-001 | 独立 reviewer（编码前门禁） | blocker | pre-code | `design.md` 带标签枚举缺 `rename_all_fields = "camelCase"`、无参指令二义性及 `CommandEnvelope` 展平歧义 | pre-code（修订 `design.md`） | closed | 独立 reviewer（`16067ef3`）增量复审通过 |
| REV-002 | 独立 reviewer（编码前门禁） | blocker | pre-code | Windows `std::process::Command` 无法 `ResumeThread`，Unix `kill(-pgid, 0)` 受僵尸组长干扰误判超时 | pre-code（修订 `design.md`） | closed | 独立 reviewer（`16067ef3`）增量复审通过 |
| REV-003 | 独立 reviewer（编码前门禁） | blocker | pre-code | `WP2` 与 `WP3` 在 `ts_bindings` 漂移检测测试与 `contract.ts` 写范围间互相阻塞 | pre-code（修订 `plan.md` / `tasks.md`） | closed | 独立 reviewer（`16067ef3`）增量复审通过 |
| REV-004 | 独立 reviewer（编码前门禁） | major | pre-code | Unix `$XDG_RUNTIME_DIR` 超长回退、`umask` 竞态、Windows 首实例标志与登录 Shell 非 TTY 哨兵过滤缺失 | pre-code（修订 `design.md`） | closed | 独立 reviewer（`16067ef3`）增量复审通过 |
| REV-005 | 独立 reviewer（编码前门禁） | minor | pre-code | Windows 需补齐 `S-1-5-19`/`S-1-5-20`、明确 `WatchFrame<S>` 移除与 `PROT-007` `@ts-expect-error` 负向断言 | pre-code（修订 `design.md` / `tests.md` / `tasks.md`） | closed | 独立 reviewer（`16067ef3`）增量复审通过 |
| REV-006 | 独立 reviewer（`cfa51a29` 冷启动重审） | blocker | pre-code | macOS 原生 `/usr/bin/env` 不支持 `-0` 参数，`capture_login_shell_env` 与 `PLAT-008` 在 macOS CI 必然失败 | pre-code（修订 `design.md` / `tests.md` / `tasks.md` / `plan.md`） | closed | 独立 reviewer（`cfa51a29`）增量复审关闭 |
| REV-007 | 独立 reviewer（`cfa51a29` 冷启动重审） | major | pre-code | `WP3` 写范围缺 `clients/tsconfig.json`，`PROT-007` 负向类型检查 `.ts` 文件无合规 `tsc --build` 落点 | pre-code（修订 `design.md` / `plan.md` / `tasks.md` / `tests.md`） | closed | 独立 reviewer（`cfa51a29`）增量复审关闭 |
| REV-008 | 独立 reviewer（`cfa51a29` 冷启动重审） | minor | pre-code | 移除 `WatchFrame<S>` 后未同步明确 `SessionTransportPort.subscribeWatch` 的前端替代强类型签名 | pre-code（修订 `design.md` / `tasks.md` / `tests.md`） | closed | 独立 reviewer（`cfa51a29`）增量复审关闭 |
| REV-009 | 独立 reviewer（`cfa51a29` 冷启动重审） | minor | pre-code | `workspace_dependency_rules.rs` 当前传入 `--no-deps`，尚无法机器校验“零异步运行时/禁跨包系统调用依赖” | pre-code（修订 `design.md` / `tasks.md` / `tests.md`） | closed | 独立 reviewer（`cfa51a29`）增量复审关闭 |
| REV-010 | 独立 reviewer（`cfa51a29` 冷启动重审） | minor | pre-code | Linux `PR_SET_PDEATHSIG` 绑创建线程语义、存活探测管道并发 `FD_CLOEXEC` 继承与 `SIGKILL` 后有限超时兜底需显式约束 | pre-code（修订 `design.md` / `plan.md` / `tasks.md`） | closed | 独立 reviewer（`cfa51a29`）增量复审关闭 |
| REV-011 | 独立 reviewer（`9dabaa32` 严重问题审计） | major | pre-code | `design.md` 第 27 行 `windows-sys` 最小特性集遗漏 `Win32_System_IO`，导致 `LockFileEx`/`ReadFile`/`WriteFile`/`ConnectNamedPipe`/`OVERLAPPED` 在 Windows 必现编译失败 | pre-code（修订 `design.md`） | closed | 独立 reviewer（`9dabaa32`）增量复审关闭 |
| REV-012 | 独立 reviewer（`9dabaa32` 严重问题审计） | major | pre-code | `design.md` 第 46 行 Windows `CreateProcessW` 传 `STARTUPINFOEXW` 遗漏 `EXTENDED_STARTUPINFO_PRESENT`，导致 `PROC_THREAD_ATTRIBUTE_HANDLE_LIST` 静默失效并泄漏可继承句柄 | pre-code（修订 `design.md`） | closed | 独立 reviewer（`9dabaa32`）增量复审关闭 |
| R1-TS-001 | 独立 R1 Tech/Sec（`d94cb615`） | major | `5c37928` | `crates/platform/src/process.rs` Unix `wait_timeout` 在主进程先于子孙进程退出时未检查探测管道 `EOF` 即提前注销 PGID 并短路后续树回收与 IPC 核验 | `df65cf0` | closed | R1(`d94cb615`) 复核关闭；R2(`f4127c2b`) 冷验 `is_unix_pipe_closed` 与 `#[cfg(unix)]` 回归测试确认关闭 |
| R1-TS-002 | 独立 R1 Tech/Sec（`d94cb615`） | minor | `5c37928` | `crates/platform/src/ipc.rs` `verify_peer_identity` 对 `peer.pid == 0` 未显式失败关闭而绕过受管进程树判断 | `df65cf0` | closed | R1(`d94cb615`) 复核与 `tester`(`6cd9d248`) 复测 `PLAT-011` 单测通过；R2(`f4127c2b`) 确认关闭 |
| R1-TS-003 | 独立 R1 Tech/Sec（`d94cb615`） | minor | `5c37928` | `crates/platform/src/process.rs` `AttrListGuard::buf` 使用 `Vec<u8>` 仅保证 1 字节对齐，且 `CreateProcessW` 后 `drop(stdio)` 先于 `drop(attr_guard)` | `df65cf0` | closed | 已改为 `Vec<usize>` 并先 `drop(attr_guard)`，R1(`d94cb615`) 与 R2(`f4127c2b`) 确认关闭 |
| TEST-001 | 独立 tester（`6cd9d248`） | minor | `5c37928` | `PLAT-004` 缺少持锁子进程异常终止后重抢场景，`PROT-004` 未直接经 `codec::read_frame` 校验 | `df65cf0` | closed | `reacquires_lock_after_holder_process_is_killed` 与 `PROT-004` `read_frame` 断言在 `tester`(`6cd9d248`) 实测全绿关闭 |

## Verification Results

- 受测版本：`df65cf0ae29d48803d3ece25ee6577309b6b289a`（`feat/m1-platform-and-contract` 本地功能分支干净提交 `df65cf0`）
- 执行者与环境：独立 `tester`（`6cd9d248-ce99-4fb6-97c2-7bf4ddc2c713`）；Windows 主机（未设置 `AURIGA_UPDATE_TS_BINDINGS`；未安装 `cargo-deny` CLI）
- 验证命令及退出码（原始输出保存于 `.gitignore` 忽略目录 `testing/runs/m1-platform-and-contract/`）：
  - `npm run check`（含 `check:spec`、`check:web`（`tsc --build`、`tsc --noEmit -p tests/tsconfig.json`、`node --test` 8/8）与 `check:rust`（`fmt --check`、`clippy -D warnings`、workspace 全部单测与 14 项 doc-tests））：退出码 `0`
  - `npm run build:rust`（含 `build:web` + `cargo build --workspace --locked`）：退出码 `0`
  - `cargo test -p auriga-platform --locked -- --nocapture`（18 passed, 0 failed）：退出码 `0`
  - `cargo test -p auriga-contract -p auriga-control-plane -p auriga-remote-gateway -p auriga-host --locked -- --nocapture`（含 `auriga-contract` 14、`control-plane` 11+14 doc-tests、`remote-gateway` 3、`host` 3+3+5 `workspace_dependency_rules`）：退出码 `0`
  - `cargo test -p auriga-contract ts_bindings --locked`（1 passed）：退出码 `0`
  - `clients/packages/contract-client/dist/`（6 文件）与 `clients/apps/desktop-workbench/dist/`（12 文件）产物检查：零测试产物污染（退出码 `0`）
  - `cargo deny --all-features --locked check`：本机未安装 `cargo-deny` CLI（退出码 `101`，记为 `not-run`）

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| PLAT-001 | 独立 tester (`6cd9d248`) | `df65cf0` | partial (Windows passed) | `resolves_default_and_isolated_host_paths` 通过（`control.db`/`transcript.db`/`blobs`/`host.lock` 及 Windows 云同步排除无副作用）；macOS `xattr` 与 Linux XDG 分支因 Windows 主机未执行（待 Unix CI 实测）；未显式断言 `%LOCALAPPDATA%` 前缀 |
| PLAT-002 | 独立 tester (`6cd9d248`) | `df65cf0` | passed (Windows) | `rejects_root_and_windows_service_accounts` 通过（`euid=0` 与 `S-1-5-18`/`19`/`20` 注入拦截返回 `RootUserForbidden`）；未以真实管理员权限跑，未在失败后直接探测磁盘无创建（源码 `HostPaths` 构造首行即阻断） |
| PLAT-003 | 独立 tester (`6cd9d248`) | `df65cf0` | passed (Windows) | `canonicalizes_workspace_paths_across_variants` 与 `normalizes_windows_extended_prefix_helper` 通过（相对段、盘符大小写、`\\?\` 前缀剥离与不存在路径报错）；Unix 符号链接分支待 Unix CI 实测 |
| PLAT-004 | 独立 tester (`6cd9d248`) | `df65cf0` | passed (Windows) | `cross_process_lock_contention_and_reacquire` 与 `reacquires_lock_after_holder_process_is_killed` 通过（含持锁子进程 `LockContention` 退码 `42`、`kill()` 强杀后重抢写入 `"host-recovered"`）；Unix `flock` 分支待 Unix CI 实测 |
| PLAT-005 | 独立 tester (`6cd9d248`) | `df65cf0` | passed (Windows) | `generates_non_zero_unique_boot_ids`（1024 次非零且唯一）与 `retries_when_random_source_returns_zero` 通过；macOS/Linux 运行待 Unix CI |
| PLAT-006 | 独立 tester (`6cd9d248`) | `df65cf0` | passed (Windows) | `strips_local_ipc_env_preserves_shell_metachars_and_tracks_registry` 通过（`"; echo injected"`/`"%PATH%"` 原样接收、`AURIGA_LOCAL_IPC_*`/`AURIGA_OWNER_CHANNEL` 剥离、`is_pid_managed` 准确）；Unix `pre_exec`/`setpgid` 待 Unix CI |
| PLAT-007 | 独立 tester (`6cd9d248`) | `df65cf0` | passed (Windows) | `terminates_managed_process_tree_including_grandchildren` 实测通过（子/孙 PID 登记、`terminate_and_wait` 后清零且存活核验为 `false`）；Unix `-pgid` 与新增 `#[cfg(unix)] unix_wait_timeout_keeps_pgid_until_grandchildren_exit` 待 Linux/macOS CI 实测 |
| PLAT-008 | 独立 tester (`6cd9d248`) | `df65cf0` | passed (Windows) | `parses_sentinel_nul_env_preserving_multiline_and_redacting_debug` 与 `capture_login_env_and_probe_redacts_secrets` 通过；Linux `env -0` 与 macOS `awk` 采样分支待 Unix CI |
| PLAT-009 | 独立 tester (`6cd9d248`) | `df65cf0` | partial (Windows passed; Unix not-run) | Windows `capture_login_shell_env` 有界返回通过；`#[cfg(unix)] unix_blocking_login_shell_times_out_bounded`（200ms 超时与 `<1500ms` 断言）在 Windows 未编译执行，待 Unix CI |
| PLAT-010 | 独立 tester (`6cd9d248`) | `df65cf0` | passed (Windows) | `derives_short_unix_socket_for_deep_data_dir_and_exchanges_bytes` 通过（>120 字节 `data_dir` 绑定 Windows 命名管道双向收发）；未用 Win32 API 读回管道 DACL（源码使用动态用户 SID SDDL）；Unix `<104B` 与 `0700`/`0600` 待 Unix CI |
| PLAT-011 | 独立 tester (`6cd9d248`) | `df65cf0` | passed (Windows) | `rejects_cross_user_and_managed_process_tree_connections` 通过（拦截受管子/孙进程、`verify_peer_identity` 拦截跨用户与 `pid=0`、放行非受管同用户）；Unix `SO_PEERCRED`/`getpeereid`+`LOCAL_PEERPID` 待 Unix CI |
| PLAT-012 | 独立 tester (`6cd9d248`) | `df65cf0` | partial (静态/依赖门禁 passed; cargo-deny not-run) | `workspace_dependency_rules` 5/5（无 `--no-deps`、保 `--offline`）、`clippy -D warnings` 与 `deny.toml`/CI 配置核验通过；本机未安装 `cargo-deny` CLI（`cargo deny check` 为 `not-run`，待 CI `checks` 任务执行） |
| PROT-001 | 独立 tester (`6cd9d248`) | `df65cf0` | passed | `client_and_server_frames_roundtrip_with_snake_case_discriminators_and_camel_case_fields`、`server_frames_roundtrip` 与 `server_watch_update_frames_roundtrip` 通过 |
| PROT-002 | 独立 tester (`6cd9d248`) | `df65cf0` | passed | `encodes_and_decodes_frames_up_to_exact_256_kib_limit` 与 `rejects_zero_and_oversized_length_headers_before_allocating_or_reading_payload`（0 / `262145` / `u32::MAX` 短包先判报错）通过 |
| PROT-003 | 独立 tester (`6cd9d248`) | `df65cf0` | passed | `strongly_typed_commands_cover_all_6_actions_and_reject_unknown_or_invalid`（含 6 类指令与响应、无 `durability`/`controlEpoch`、拒绝未知 action/缺参）通过 |
| PROT-004 | 独立 tester (`6cd9d248`) | `df65cf0` | passed | `forward_compatible_unknown_fields_and_unknown_enum_variants_parse_cleanly` 通过（覆盖 8 个枚举兜底 `Unknown`、嵌套未知字段忽略及 `codec::read_frame` 解码） |
| PROT-005 | 独立 tester (`6cd9d248`) | `df65cf0` | passed | `auriga-contract`、`auriga-control-plane`（`TrustGate::admit_local`/`admit_remote`）与 `auriga-remote-gateway`（`RemoteGateway::admit` 拒绝 `ClientKind::Unknown` 与 `UnknownRoleBackend`）全绿通过 |
| PROT-006 | 独立 tester (`6cd9d248`) | `df65cf0` | passed | `v1_wire_fixture_samples_regress_cleanly` 解析校验 `wire_samples.json` 全量 11 个 `clientFrames` 与 15 个 `serverFrames` 通过 |
| PROT-007 | 独立 tester (`6cd9d248`) | `df65cf0` | passed | `cargo test -p auriga-contract ts_bindings --locked`（未设更新变量）通过、`npm run check:web` 退出码 `0`（含 4 组 `// @ts-expect-error`、`noEmit: true` 与 8/8 边界检查）及 `dist/` 零测试文件污染核验通过 |

- 归档时的 Windows 11 独立验收未运行 Unix 分支和 `cargo-deny`。合并后在 `main` 提交 `e403976c` 补齐了 `PLAT-001` 的 macOS 云同步排除属性、`PLAT-003`～`PLAT-011` 的 Unix 自动化用例和 `PLAT-012` 的 `cargo deny check`。Linux/macOS Rust 测试与全特性 Clippy 均通过。[主线 CI](https://github.com/lindongfang/Auriga/actions/runs/47046058736)
- 同一主线提交的 Windows 补验通过 `PLAT-001` 默认目录断言（数据和日志均符合 `%LOCALAPPDATA%\Auriga` 约定）及 `PLAT-010` 深路径命名管道的实际访问控制列表断言（只有当前用户 SID 获得授权，`status` 往返成功）。证据见 `testing/runs/m1-m2-main-e403976c/windows-platform.log`。
- `PLAT-001` 的新增 Linux 断言通过。Ubuntu CI 在 PR 提交 `5e5d806a` 上调用 `auri doctor --json`，验证两项 XDG 变量分别设置、同时设置及都缺省的四种组合。[补验 CI](https://github.com/lindongfang/Auriga/actions/runs/47051532462)
- 问题关闭依据：`R1-TS-001`（major）、`R1-TS-002`（minor）、`R1-TS-003`（minor）与 `TEST-001`（minor）均已由提交 `df65cf0` 修复关闭，并经原 R1(`d94cb615`)、独立 `tester`(`6cd9d248`) 与 R2 冷启动(`f4127c2b`, 0 findings) 验证放行。
