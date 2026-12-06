# Plan

## Execution Model

- 执行：独立 `tester` 子会话依据 `proposal`/`specs`/`design` 编写 `tests.md` 后，先过独立 `reviewer` 编码前门禁；随后在独立于 `tests.md` 起草会话的 `coder` 中实施 `WP1`（控制面窄端口 + 宿主沙箱模块 + 装配 + 单元与集成测试）；在 `feat/b07-workspace-fs` 分支锁定干净受测集成 `commit SHA`（保持 `tasks.md` `2.1` 为 `- [ ]`），最后交由独立 `tester` 与独立 `reviewer` 针对同一 `commit SHA` 并行执行集成交付门禁。
- 隔离：在独立隔离 worktree `d:\Project\Auriga\.worktrees\b07-workspace-fs`（分支 `feat/b07-workspace-fs`，基于 `origin/main` `333fd782`）推进，搭配独立构建缓存 `CARGO_TARGET_DIR = d:\Project\Auriga\.target-wt\b07-workspace-fs`，严禁触碰主工作区 `d:\Project\Auriga`，严禁修改 `clients/*`、`Cargo.toml`、`Cargo.lock`、`crates/contract/*`，严禁 `git push`。
- 门禁：两道独立门禁——① 编码前门禁（`verify-suite.mjs --change host-workspace-fs-b07` 与 `npm run check:spec` 通过后，独立 `reviewer` 按 `[Lens-Platform]` `[Lens-Security]` `[Lens-Contract]` 审阅 6 份产物并达成 `passed`）；② 集成交付门禁（锁定受测集成 `commit SHA` 后并行验收与靶向收敛检视）。

## Parallel Assessment

- `WP1` 涉及控制面新端口（`crates/control-plane/src/ports/workspace.rs`、`app/mod.rs`）及宿主适配器与装配（`crates/host/src/workspace_fs.rs`、`runtime.rs`、`workspace_fs_sandbox.rs`），端口契约与宿主实现存在直接接口耦合且集中在单一后端开发者上下文中快速闭环，采用单一 `WP1` 串行推进避免来回改接口。
- `WP2` 依赖 `WP1` 提交干净受测集成 `commit SHA` 后，由独立 `tester` 与独立 `reviewer` 并行执行验收与代码检视。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | 实现 `WorkspaceFsPort` 控制面端口与编排、`LoginEnvProvider::cached_snapshot`、`HostWorkspaceFsAdapter` 沙箱/Git 变更统计/有界列表/`ws-*` 自适应旁路与 `HeadlessHost` 装配，并完成单元与端到端沙箱集成测试（覆盖 `DAEM-030`、`DAEM-031`、`DAEM-032`） | none | coder | `crates/control-plane/src/ports/mod.rs`, `crates/control-plane/src/ports/workspace.rs`, `crates/control-plane/src/app/mod.rs`, `crates/control-plane/src/tests.rs`, `crates/host/src/lib.rs`, `crates/host/src/login_env.rs`, `crates/host/src/workspace_fs.rs`, `crates/host/src/runtime.rs`, `crates/host/tests/workspace_fs_sandbox.rs` | `WorkspaceFsPort`、`LoginEnvProvider::cached_snapshot`、`HostWorkspaceFsAdapter`、中文文档注释、Red Check 证据及完整沙箱/Git/Blob 旁路/GC/零日志泄露测试 | `cargo test -p auriga-control-plane --locked`、`cargo test -p auriga-host --test workspace_fs_sandbox --locked`、`cargo test -p auriga-host --test workspace_dependency_rules --locked` 与 `npm run check:rust` |
| WP2 | 锁定干净受测集成 `commit SHA`，完成独立 `tester` 验收与独立 `reviewer` 交付检视收敛，随后执行纯文档收尾与原子四步归档 | WP1 | tester / reviewer | `openspec/changes/host-workspace-fs-b07/plan.md`, `openspec/changes/host-workspace-fs-b07/tasks.md`, `openspec/specs/host-daemon/spec.md`, `openspec/specs/client-protocol/spec.md`, `testing/suites/host-daemon/tests.md`, `testing/suites/client-protocol/tests.md` | 门禁验收证据回填、原子四步归档与零 `clients/*` 改动核验 | `npm run check:spec` 与 `npm run check:rust` |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 完成控制面端口与宿主工作区沙箱实现、测试及 `HeadlessHost` 装配并生成干净受测 `commit SHA` | `cargo test -p auriga-control-plane --locked`、`cargo test -p auriga-host --test workspace_fs_sandbox --locked`、`cargo test -p auriga-host --test workspace_dependency_rules --locked`、`npm run check:rust`、`npm run check:spec` |
| 2 | WP2 | 基于 `WP1` 受测 `commit SHA` 完成独立门禁并通过纯文档原子归档收尾 | `npm run check:spec` 与 `git diff <tested-sha>..HEAD` 零代码改动核验 |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `node testing/suites/verify-suite.mjs --change host-workspace-fs-b07` 与 `npm run check:spec`（工作区 `d:\Project\Auriga\.worktrees\b07-workspace-fs`） | 6 份产物结构、双向绑定、相对链接与增量需求场景覆盖率 100% 通过（退出码 `0`） |
| PV2 | `cargo test -p auriga-control-plane --locked` 与 `cargo test -p auriga-host --test workspace_fs_sandbox --locked`（工作区 `d:\Project\Auriga\.worktrees\b07-workspace-fs`） | 覆盖 `DAEM-030`、`DAEM-031`、`DAEM-032`、控制面 `C-02` 兼容与沙箱/Git/Blob GC 全部通过（退出码 `0`） |
| PV3 | `npm run check:rust`（工作区 `d:\Project\Auriga\.worktrees\b07-workspace-fs`） | `build:web`、`cargo fmt --check`、`clippy -D warnings`、`workspace_dependency_rules` 与全工作区 Rust 测试/文档测试通过（退出码 `0`） |
| PV4 | `git diff --name-only origin/main..HEAD`（工作区 `d:\Project\Auriga\.worktrees\b07-workspace-fs`） | 严禁出现任何 `clients/*`、`Cargo.toml`、`Cargo.lock`、`crates/contract/*` 变更，`git diff --check` 零空白/格式问题 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁（`proposal.md`、`specs/`、`design.md`、`tests.md`、`plan.md`、`tasks.md`） | 独立 `reviewer`（不继承开发/用例起草对话） | `[Lens-Platform]` `[Lens-Security]` `[Lens-Contract]`：三平台路径规范化与 Junction/软链逃逸拦截、Windows `CreateProcessW` 显式解析 `git.exe` 与管道死锁防护、受管进程超时强杀、控制帧 `256 KiB` 预算封顶、`ws-*` 内部保留所有者防越权、零日志泄露与用例防假阳性 | `verify-suite.mjs --change host-workspace-fs-b07` 与 `npm run check:spec` 通过，且 R1/R2 无未闭环 `blocker`/`major` | passed | `R1 -> R2 (clean-pass)`：R1 发现 F1–F5 已修订并经 R1 核验关闭；R2 冷启动收敛审 `0 findings / passed`（`verify-suite.mjs` 与 `npm run check:spec` 全绿） |
| 集成交付门禁（受测集成 `commit SHA`） | 独立 `reviewer`（不继承开发对话） | `[Lens-Platform]` `[Lens-Security]` `[Lens-Contract]`：核查 `origin/main..<tested-sha>` 实际 diff、零 `clients/*` 改动、无 `unwrap`/`expect`、Red Check 实证、测试断言真实性、脱敏保护与资源回收 | 全部有效高危问题达成受控两步收敛闭环 | passed | `R1 (clean-pass on ccec65a0)`：独立 `reviewer` 针对 `333fd782..ccec65a0a14c55ba6c728ca864fb2afac35fa098` 全量改动只读检视给出 `0 findings / passed`；结合独立 `tester` 全量实测验收闭环放行 |

## Main E2E

```yaml
mode: required
```

- 真实入口与边界：在 `crates/host/tests/workspace_fs_sandbox.rs` 装配真实 `SqliteControlStore`、`TranscriptStore`、`ManagedProcessRegistry`、`ControlPlaneApp`、`ingress::open_in_process_channel` / `serve_connection`、`HeadlessHost` 周期清理任务及共享 `blob_read::read_blob_range_from_dir`，结合真实临时 `git` 仓库、`cmd /c mklink /J`（Windows）/`symlink`（Unix）与内存 `tracing` 捕获验证端到端闭环，零修改 `clients/*`。
- 数据隔离与清理：所有测试使用独立临时目录（`TempDir` 退出自动销毁）、独立无头数据目录与独立端口/内存通道，受管 Git 进程超时自动整树强杀，绝不触碰用户真实目录与配置。

## Risks

- [Windows 非管理员环境下 `std::os::windows::fs::symlink_file` 需要开发者模式] → 测试在 Windows 上采用不需要管理员权限的 `cmd /c mklink /J` 构造目录 Junction 逃逸用例，并补充纯相对路径穿越与 `.git` 内部拦截用例；传统 POSIX `symlink` 在 Unix CI 实测。
- [极端仓库中单单变更文件清单本身逼近 `200 KiB` 帧预算] → 装填变更文件同样受帧字节预算保护，防止超出 `256 KiB` 控制帧硬上限。
- [既有 `C-02` 控制面测试 `prot_034_035_c02_control_plane_stubs_durability_and_auth` 断言未注册会话返回 `CapabilityUnsupported`] → 在 `WP1` 中同步修正为先验会话存在再验默认 `NoopWorkspaceFsPort` 返回 `CapabilityUnsupported`，保持规格、测试与实现三方一致。

## Handoff

- 分支与隔离工作区：`feat/b07-workspace-fs`（隔离 worktree `d:\Project\Auriga\.worktrees\b07-workspace-fs`，`CARGO_TARGET_DIR = d:\Project\Auriga\.target-wt\b07-workspace-fs`，基于 `origin/main` `333fd782`，禁止修改主工作区、禁止触碰 `clients/*`、禁止 `git push`）。
- 交接流程：编码前门禁 `passed` 后由 `coder` 实施 `WP1`；完成开发与自测后仅勾选 `tasks.md` `1.x`（保持 `2.1` 为 `- [ ]`）提交干净 `commit SHA`，交独立 `tester` 与 `reviewer` 并行验收与检视；运行日志写入被忽略的 `testing/runs/host-workspace-fs-b07/`。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| F1 | R1 (pre-code) | major | working-tree | `LoginEnvProvider` 缺少同步非阻塞读取缓存接口，且 `crates/host/src/login_env.rs` 未列入 `WP1` Write Scope | working-tree (pre-code) | closed | 已在 `proposal.md`、`design.md`、`plan.md`、`tasks.md` 补充 `LoginEnvProvider::cached_snapshot()` 及 `Write Scope`，经 R1 核验关闭 |
| F2 | R1 (pre-code) | major | working-tree | Git 子目录工作区下 `git diff --numstat` 输出相对仓库根而非 `cwd`，未说明按 `repo_prefix` 裁剪会导致变更统计丢失 | working-tree (pre-code) | closed | 已在 `design.md` 与 `tests.md` 补充 `diff --numstat` 按 `repo_prefix` 裁剪与过滤，经 R1 核验关闭 |
| F3 | R1 (pre-code) | major | working-tree | `workspace_read_file` 仅按原始 UTF-8 字节 `<= 128 KiB` 内联未防范 JSON 转义膨胀击穿 `256 KiB` 控制帧硬上限 | working-tree (pre-code) | closed | 已在 `design.md` 补充内联响应 JSON 序列化长度校验与超 `200 KiB` 安全预算自动降级 `ws-*` Blob 旁路，并在 `tests.md` 覆盖验证，经 R1 核验关闭 |
| F4 | R1 (pre-code) | minor | working-tree | `workspace_files_list` 的 `pathPrefix` 过滤未明确按路径段边界匹配，易误命中同前缀兄弟目录 | working-tree (pre-code) | closed | 已在 `design.md` 与 `tests.md` 明确路径段边界匹配规则，经 R1 核验关闭 |
| F5 | R1 (pre-code) | minor | working-tree | Windows 下 `git.exe` 解析需避开无扩展名 `git` 脚本误命中，且 `diff --numstat` 二进制 `-` 占位需安全跳过 | working-tree (pre-code) | closed | 已在 `design.md` 与 `tests.md` 明确 Windows 显式匹配 `git.exe` 及跳过 `-` 占位，经 R1 核验关闭 |

## Verification Results

- 受测版本：`ccec65a0a14c55ba6c728ca864fb2afac35fa098`（分支 `feat/b07-workspace-fs`，相对基线 `333fd782`，隔离 worktree `d:\Project\Auriga\.worktrees\b07-workspace-fs`）
- 执行者与环境：独立 `tester` 与独立 `reviewer`（Windows 本地环境）
- 验证命令及退出码：
  - `cargo test -p auriga-contract --all-targets --all-features --locked`（未设 `AURIGA_UPDATE_*`）→ 退出码 `0`（33 passed, 0 failed）
  - `cargo test -p auriga-control-plane --locked` → 退出码 `0`（71 passed + doctests 14 passed）
  - `cargo test -p auriga-host --lib workspace_fs --locked` → 退出码 `0`（6 passed）
  - `cargo test -p auriga-host --test workspace_fs_sandbox --locked` → 退出码 `0`（3 passed：`daem_030`、`daem_031`、`daem_032`）
  - `cargo test -p auriga-host --test workspace_dependency_rules --locked` → 退出码 `0`（8 passed）
  - `npm run check:rust` → 退出码 `0`（`build:web` + `cargo fmt --check` + `clippy -D warnings` + 全工作区 41 个测试集 364 passed / 0 failed / 16 ignored）
  - `npm run check:web` → 默认 `16 workers` 下遭遇现有本机 `vite preview` 并发压测连接抖动/WebKit 视口超时（退出码 `1`）；降并发 `npm --prefix clients run test:e2e -- --workers=4` 复测 Chromium + WebKit **38 passed / 0 failed**（退出码 `0`），且本单零 `clients/*` 修改
  - `npm run check:spec` → 退出码 `0`（13 active/specs passed, 28 archived passed, 12 durable suites / 236 cases / 188/188 scenarios mapped）
  - `git diff --name-only 333fd782..ccec65a0a14c55ba6c728ca864fb2afac35fa098` → 仅 17 个预计文件，零 `clients/*`、`Cargo.toml`、`Cargo.lock`、`crates/contract/*` 改动
  - Red Check 实证（开发阶段）：撤掉 `workspace_fs.rs` 中 `canonical_target.starts_with(&canonical_root)` 后执行 `daem_030`，确定性拦截 `"ext_junction/leak.txt"` 失败退出码 `1`，恢复后转绿
  - 原始日志路径：`testing/runs/host-workspace-fs-b07/`（`01-auriga-contract.log`–`08-check-spec.log`）

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| DAEM-030 | 独立 `tester` (Windows) | `ccec65a0a14c55ba6c728ca864fb2afac35fa098` | passed | 覆盖控制面双态装配、`Ephemeral`、四角色鉴权、删除守卫并发拦截、Debug 脱敏、相对路径/ADS/`.git` 拦截、Windows Junction 逃逸拦截/内部放行、`524_288`/`524_289`/`1 MiB` 零分配超限及双侧二进制嗅探（Unix `#[cfg(unix)]` 软链/悬空软链路径在 Windows 本机记 `not-run`） |
| DAEM-031 | 独立 `tester` (Windows) | `ccec65a0a14c55ba6c728ca864fb2afac35fa098` | passed | 覆盖真实 Git 仓库（`Added` 中文空格、`Modified` 增删行、`Deleted`、Rename、二进制 `-` 跳过）、子目录 `repo_prefix` 同步裁剪、无 `HEAD` 空库、非 Git/`>16` 层深度降级、`pathPrefix` 段边界、2,600+ 文件变更优先截断及帧 `< 256 KiB`、`fake_git_hang`/`fake_git_flood` 无 Shell 环境注入与超时/4 MiB 强杀降级 |
| DAEM-032 | 独立 `tester` (Windows) | `ccec65a0a14c55ba6c728ca864fb2afac35fa098` | passed | 覆盖 `<= 128 KiB` 内联与 `131_073`/高 JSON 转义膨胀 `120 KiB`/双份 `220 KiB` `ws-*` 旁路、已删除大小文本 `includeBase: true`、`FailSecondStageBlobPort` 原子回滚、`read_blob_range_from_dir` 200 & Range 206 及 `tz-*` 隔离、防客户端认领/释放与断连保活、TTL 自动 GC、全目录轮转日志与错误零泄漏扫描及跨端契约/依赖门禁 |
| Linux / macOS 跨平台实测 | — | `ccec65a0a14c55ba6c728ca864fb2afac35fa098` | not-run | 当前物理环境为 Windows，未在 Linux/macOS 实机执行（POSIX symlink、悬空软链与可执行权限位由 GitHub Actions CI 覆盖） |

- 未执行项与已知限制：Windows 本地未执行 macOS/Linux 实机验证；workspace 测试中 16 项默认 `#[ignore]` 外部真实 CLI / Release 性能 / TPM 探针未执行；本单零 `clients/*` 改动。
- 问题关闭依据：编码前门禁 `F1`–`F5` 已在编码前收敛关闭并过 R2 复核；集成交付门禁 `tester` 与 `reviewer` R1 均为 `0 findings / passed`。
