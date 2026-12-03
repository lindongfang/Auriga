# Plan

## Execution Model

- 执行：主执行者统筹，后续在全新 `coder` 会话中按工作包合并顺序推进并完成各自单元测试、边界检查与文档同步；集成阶段绑定本地功能分支干净 Git `commit SHA`，由不继承开发对话的独立 `tester` 与独立 `reviewer` 并行验收与检视。
- 隔离：编码前门禁与集成交付门禁的 `tester` / `reviewer` 均使用不继承 `coder` 对话的独立子会话；`WP1`~`WP5` 在本地功能分支 `feat/m3-desktop-shell-and-foundation` 上按明确写范围推进，避免多包同时改写 `Cargo.lock` 与 `crates/host`。
- 门禁：收敛为两道独立门禁——① 编码前门禁（`node testing/suites/verify-suite.mjs --change m3-desktop-shell-and-foundation` 与 `npm run check:spec` 通过后，独立 `reviewer` 双视角审阅 6 份产物并达成受控两步收敛后在 `## Code Review` 标为 `passed`）；② 集成交付门禁（绑定受测 `commit SHA`，独立 `tester` 实测验收 + 独立 `reviewer` 双视角交付检视与受控两步收敛）。

## Parallel Assessment

- `WP1`（`crates/platform/`）定义对端可执行文件路径查询、共享删除只读打开并清理 `s1_topology` 模块；
- `WP2`（`crates/control-plane/`）消费 `WP1` 语义，正式化 `TrustGate` 的桌面路径核验准入与移除 `S1VerifiedDesktop`；
- `WP3`（`Cargo.toml` / `Cargo.lock` / `deny.toml` / `patches/` / `crates/host/`）消费 `WP1` 与 `WP2`，完成宿主冷启动异步 `PATH` 预热、`LocalBlobIngressEndpoint`、Tauri v2 `desktop-shell` 桌面壳、`AttachedOwnerPipe`、`auriga-blob` 协议、6 目标依赖隔离门禁与端到端测试；
- `WP4`（`clients/`）在前端工作区引入 SolidJS、Vite、`@kobalte/core`、`@tauri-apps/api`、`eslint-plugin-solid`、Vitest 与 Playwright，落地五道样式防线基础、最小桌面冒烟壳与双内核门禁；由于 `@auriga/desktop-workbench` 构建产物是 `WP3` Tauri `tauri-build` 嵌入资源的输入（且不依赖 `WP1`/`WP2` Rust 源码），`WP4` 在编码前规划冻结接口后可独立于 `WP1`/`WP2` 并行推进，但必须在 `WP3` 最终集成桌面构建与 `DESK-002`~`DESK-005` 联调前合入；
- `WP5`（`spikes/`、`.github/workflows/`、`docs/`）在 `WP1`~`WP4` 就位后清理 S1 残留目录/工作流、升级三平台 CI 流水线并同步 ADR-0019 与依赖/路线图文档，再执行全仓集成自验；
- `WP6`（门禁收尾）锁定干净 `commit SHA`，完成独立 `tester` 与 `reviewer` 门禁收敛。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | 在 `auriga-platform` 正式落地三平台 `resolve_peer_executable_path`、`open_readonly_share_delete` 与受进程树/取消托管的登录环境采样入口，移除 `s1-topology-probe` 特性及 `s1_topology*`；在 `auriga-transcript` 公开两级分片 `blob_file_path` 只读定位辅助函数（`PLAT-010`、`PLAT-011`、`PLAT-014`、`PLAT-015`、`DESK-005`、`SC1`、`SC2`、`SC5`） | none | coder | `crates/platform/`, `crates/transcript/` | 三平台对端路径核验、共享删除只读打开、托管环境采样与统一两级分片 `blob_file_path` 及单测 | `cargo test -p auriga-platform --locked && cargo test -p auriga-transcript --locked` |
| WP2 | 扩展 `auriga-control-plane` `LocalPeerEvidence::VerifiedDesktopPeer`、`TrustGate::admit_local` 桌面白名单精确校验、`ApprovalSourceChannel` 区分与异步 `doctor_probe` 回调，移除 `S1VerifiedDesktop` 与 `s1-topology-probe` 特性，保留 `InProcessHost` 通道与全部 `compile_fail` 边界（`DAEM-013`、`DAEM-014`、`SC1`~`SC3`、`SC5`） | WP1 | coder | `crates/control-plane/` | 桌面路径核验准入逻辑、异步诊断回调、非受托降级/受管拒斥测试与文档测试 | `cargo test -p auriga-control-plane --locked && cargo test -p auriga-control-plane --doc --locked` |
| WP4 | 将 `clients/package.json` `typescript` 迁移至兼容 TS 5.x 稳定版并引入 SolidJS、Vite（固定输出 `dist/web` 隔离 `tsc` 产物）、`@kobalte/core`、`@tauri-apps/api`、`eslint-plugin-solid`、Vitest 与 Playwright（`chromium`+`webkit`）；落地五道样式防线基础、零 `innerHTML` 与分层 ESLint 门禁、`HostPlatformPort` 适配注入、最小桌面冒烟壳与双内核回归测试（`DESK-006`、`SC6`） | none | coder | `clients/` | 前端工具链、五道样式防线、最小 SolidJS 桌面壳、ESLint/边界扫描与 Playwright 双内核测试 | `npm run check:web && npm --prefix clients run build` |
| WP3 | 收口 A 方案供应链（裁剪/正式 `patches/dirs-sys`、`deny.toml`、6 目标运行时零 `MPL-2.0` 断言）并更新根 `package.json` `check:rust` 前置 `build:web`；重构 `HeadlessHost` 优先绑定 `LocalOwnerListener` 并异步预热 `LoginEnvSnapshot`、更新 `crates/host/src/lib.rs` 注释、移除 `s1-topology-probe` 与 `--s1-desktop-exe`；落地 `desktop-shell` 可选特性（`build.rs` 条件隔离）、`auri-desktop`（含 `--data-dir`/`--log-dir`/`--smoke-exit-after-ready`）、`AttachedOwnerPipe`、`auriga-blob`（两级分片+魔数 MIME）、经 `TrustGate` 鉴权的 `LocalBlobIngressEndpoint`、Tauri IPC、严格 CSP/最小 `capabilities` 及集成/基准测试（`PLAT-012`、`PLAT-016`、`DAEM-001`、`DAEM-013`、`DAEM-014`、`DESK-001`~`DESK-005`、`SC1`~`SC5`） | WP1, WP2, WP4 | coder | `package.json`, `Cargo.toml`, `Cargo.lock`, `deny.toml`, `patches/`, `crates/host/` | 无头零 GUI 依赖分离构建、异步冷启动、桌面壳完整安全实现与 `DESK-001`~`DESK-005` 自动化测试 | `cargo test -p auriga-host --locked && cargo test -p auriga-host --features desktop-shell --locked` 与 `PV4`/`PV6` |
| WP5 | 清理 `spikes/s1-tauri-prototype/` 与 `.github/workflows/s1-tauri-probe.yml`；升级 `.github/workflows/ci.yml`（三平台先 `build:web` 再 `--all-features`、`ubuntu` 安装 WebKitGTK + `xvfb-run` 桌面探针、Playwright 双内核门禁）；登记 ADR-0019 并同步更新 `docs/dependencies.md`（清理 L40 S1 链接）、`docs/roadmap.md`、`docs/glossary.md`（按需）与 `README.md`（按需）（`PLAT-016`、`DESK-006`、`SC5`、`SC7`） | WP3, WP4 | coder | `spikes/`, `.github/workflows/`, `docs/`, `README.md` | S1 彻底清理、三平台 CI 流水线、ADR-0019 与治理文档同步 | `npm run check && npm run build:rust && cargo build -p auriga-host --features desktop-shell --bin auri-desktop --locked` |
| WP6 | 固定本地功能分支干净集成 `commit SHA`，交独立 `tester` 与独立 `reviewer` 并行验收与双视角检视，闭环全部发现并回填精简 `Verification Results` 摘要与勾选集成门禁任务（`PLAT-010`~`PLAT-016`、`DAEM-001`、`DAEM-013`~`DAEM-014`、`DESK-001`~`DESK-006`） | WP5 | tester & reviewer | `openspec/changes/m3-desktop-shell-and-foundation/plan.md`, `openspec/changes/m3-desktop-shell-and-foundation/tasks.md` | 绑定单一 `commit SHA` 的验收/审阅闭环证据与纯文档收尾 commit | `npm run check:spec`、`npm run check`、`PV1`~`PV6` |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 首先将对端可执行文件路径查询与共享删除打开原语从实验模块转正并暴露给控制面与宿主 | `cargo test -p auriga-platform --locked` |
| 2 | WP2 | 消费 `WP1` 对端路径语义扩展 `TrustGate::admit_local` 并清除 `S1VerifiedDesktop` 实验变体 | `cargo test -p auriga-control-plane --locked && cargo test -p auriga-control-plane --doc --locked` |
| 3 | WP4 | 构建 `@auriga/desktop-workbench` 前端工程基座、样式防线与双内核测试，为 `WP3` Tauri 嵌入前端产物提供静态资源输入 | `npm run check:web && npm --prefix clients run build` |
| 4 | WP3 | 汇聚 `WP1`、`WP2` 与 `WP4`，收口供应链 A 方案、冷启动异步预热与正式 Tauri v2 `desktop-shell` 宿主实现 | `cargo test -p auriga-host --locked && cargo test -p auriga-host --features desktop-shell --locked` 与 `PV4` |
| 5 | WP5 | 清理 S1 原型目录与临时工作流，升级三平台 CI 与 ADR-0019/依赖/路线图文档，完成全仓构建验证 | `npm run check && npm run build:rust && cargo build -p auriga-host --features desktop-shell --bin auri-desktop --locked` |
| 6 | WP6 | 锁定受测集成 `commit SHA` 后交独立 `tester` 与独立 `reviewer` 完成双视角交付门禁收敛 | `npm run check:spec && npm run check` 与 `PV1`~`PV6` |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `npm run check:spec`（仓库根目录） | OpenSpec 增量结构、四列映射覆盖率、相对链接、`tasks ↔ plan` 双向绑定与 `verify-suite.mjs` 0 错误通过 |
| PV2 | `cargo test -p auriga-platform --locked && cargo test -p auriga-transcript --locked && cargo test -p auriga-control-plane --locked && cargo test -p auriga-control-plane --doc --locked`（仓库根目录） | `PLAT-010`、`PLAT-011`、`PLAT-014`、`PLAT-015`、`DAEM-013`（异步诊断）、`DAEM-014`、内部四层单向与 `compile_fail` doctest 全绿 |
| PV3 | `npm run check:web && npm --prefix clients run build`（仓库根目录） | `DESK-006` 覆盖：`@auriga/contract-client` 零 DOM/零 Tauri、ESLint `eslint-plugin-solid`、`security-boundaries.test.mjs`、`vite build`（`dist/web/`）与 `tsc` 互不冲突、Playwright `chromium` + `webkit` 双内核全部通过 |
| PV4 | `cargo test -p auriga-host --test workspace_dependency_rules --locked && cargo test -p auriga-host --features desktop-shell --test workspace_dependency_rules --locked && cargo deny check --locked`（仓库根目录） | `PLAT-012`、`PLAT-016` 覆盖：无头零 GUI 依赖、6 大桌面目标启用 `desktop-shell` 运行时闭包零 `option-ext`/零构建期 `MPL-2.0`、`cargo-deny` 0 错误 |
| PV5 | `cargo test -p auriga-host --locked && cargo test -p auriga-host --features desktop-shell --locked`（仓库根目录） | `DAEM-001`、`DAEM-013`、`DAEM-014`、`DESK-001`、`DESK-002`、`DESK-004`、`DESK-005`（含冷启动去阻塞、桌面重启持续性、严格 CSP、`auriga-blob` 两级分片+魔数 MIME 与经 `TrustGate` 鉴权上行旁路）全部通过 |
| PV6 | `npm run build:web && cargo build --release -p auriga-host --features desktop-shell --bin auri-desktop --locked && cargo test --release -p auriga-host --features desktop-shell -- --ignored desk_003_ --test-threads=1 --nocapture`（仓库根目录） | `DESK-003` 覆盖：Windows 物理机 Release 串行实测冷启动 `≤ 1.5 s` 与热附着 `≤ 300 ms`（缺乏图形显示环境的 CI 环境按规程记 `not-run`；函数体内缺前置条件时 `panic!`） |
| PV7 | `npm run check && npm run build:rust`（仓库根目录） | 全仓 `check:spec`、`check:web`、`rustfmt`、`clippy -D warnings`、工作区全量单测/文档测试及二进制构建全部通过 |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁（方案与用例靶向审阅） | 独立 reviewer（R1 Tech/Sec `ece6e11b` + Spec/QA `85cb1f11` + R2 冷启动 `d9f01b43`） | `[Lens-Platform]` `[Lens-Security]` `[Lens-Frontend]` `[Lens-Governance]` 三平台路径查询与权限降级、`tauri` 无头零 GUI 隔离、异步 `PATH` 预热竞态、`auriga-blob` `Origin`/安全响应头/降级、`LocalBlobIngressEndpoint` 旁路安全、A 方案 `dirs-sys` 与 6 目标隔离门禁、SolidJS/ESLint/双内核设计及 `tests.md` 覆盖与防假阳性 | `verify-suite.mjs --change m3-desktop-shell-and-foundation` 与 `npm run check:spec` 通过且达成受控两步收敛放行判据 | passed | `R1 -> R2 (clean-pass)`：R1 双视角检出 4 blocker / 2 major / minor 全部修正并经原 R1（`ece6e11b`、`85cb1f11`）核销关闭；冷启动 R2（`d9f01b43`）裁定出口 ① `0 findings / clean-pass` 放行编码 |
| 集成交付门禁（绑定集成 Commit SHA） | 独立 reviewer（R1 Tech/Sec `2f268737` + Spec/QA `4de809b1` + R2 冷启动 `d7c3c4fc`） | `[Lens-Platform]` `[Lens-Security]` `[Lens-Frontend]` `[Lens-Governance]` 受测 `commit SHA` 全量 `git diff`、S1 清理完整性、`deny.toml` 与运行时零 `MPL-2.0` 实证、进程树与锁清理、WebView CSP/零 `innerHTML`/双内核结果、Release 基准与 `Verification Results` 真实性 | 全部有效高危问题在新 commit 达成受控两步收敛闭环 | passed | `R1 -> R2 (clean-pass)` @ `18f8fc3cf91c97b2971b1ca1bc2a016b5a87af76`：R1 基于 `c78c9be4` 检出 1 blocker / 4 major / 1 minor 全部修复（`36070f94` 与 `18f8fc3c`）并由原 R1 与独立 `tester`（`16b3049a`）核销关闭；R2 冷启动（`d7c3c4fc`）裁定出口 ① `0 findings / passed` |

## Main E2E

```yaml
mode: required
```

- **真实入口**：经正式编译的 `auri` 与 `auri-desktop` 二进制在隔离临时数据目录下执行自动拉起、退避附着 `AttachedOwnerPipe`（验证 `LocalOwner` vs `LocalAdmin` vs 受管拒绝）、桌面退出重启不中断活跃模拟 ACP 会话、`auriga-blob` 三平台 `Origin`/`Range`/降级、`LocalBlobIngressEndpoint` 上行旁路与 `BlobLeaseRelease` 释放，以及 Playwright `chromium` + `webkit` 双内核验证构建后的 SolidJS 桌面壳交互与样式防线。
- **数据隔离与物理硬件边界**：所有测试均在随机临时 `--data-dir`、`--log-dir` 与临时工作区执行并验证进程组归零与 `host.lock` 释放；当前仅拥有 Windows 物理设备，Linux（`xvfb-run`）与 macOS 编译/原生/探针通过 GitHub Actions CI 矩阵自动实测，缺乏物理显示屏幕目视与商业签名链的场景严格记录实测边界与 `not-run`，绝不虚报。

## Risks

- **仅 Windows 物理机导致 macOS / Linux 真机视觉与商业签名链缺口**：依靠 Windows 本地 Playwright `webkit` + `chromium` 与 GitHub Actions `ubuntu-latest` / `macos-latest` 自动化矩阵最大化覆盖；物理屏幕观感及正式代码签名验收按规程记 `not-run` 并在交付说明透明披露。
- **最小 Tauri 特性下 `dirs-sys -> option-ext` 残留风险**：优先尝试特性裁剪；如不可避免则保留工作区受控 `patches/dirs-sys/` 补丁（完整保留 MIT/Apache-2.0 许可声明）并经 `workspace_dependency_rules.rs` 对 6 目标做强断言阻断。
- **异步 `LoginEnvSnapshot` 预热与 `HostDoctor` / `HarnessPort` 交互边界**：首帧握手不再阻塞于登录 Shell 采集，但需确保首次 `HarnessPort` 异步启动/外部会话入口与异步 `doctor_probe` 正确等待单次 `OnceCell` 收敛并在超时后平滑降级。
- **S1 原型清理导致隐藏引用或断链**：清理 `spikes/s1-tauri-prototype/` 与 `.github/workflows/s1-tauri-probe.yml` 后，检查全仓文档链接并确保 `docs/s1-tauri-topology-evidence.md` 仍通过永久 Commit SHA 链接保持自洽。

## Handoff

- **功能分支**：`feat/m3-desktop-shell-and-foundation`（基线自最新 `main` `9c5d7c01`）。
- **权威输入**：`AGENTS.md`、`openspec/config.yaml`、`docs/architecture/{overview,modules,frontend,platform,protocol,security,operations,decisions}.md`、`docs/dependencies.md`、`docs/s1-tauri-topology-evidence.md`、`openspec/changes/m3-desktop-shell-and-foundation/{proposal,design,tests,plan,tasks}.md` 及 `specs/`。
- **交接要求**：编码前门禁在 `## Code Review` 标 `passed` 后，必须在**独立于起草 `tests.md` 的全新 `coder` 会话**按 `WP1`~`WP5` 顺序/并行规则实施；`coder` 勾选 `1.x`~`4.x` 并提交干净受测集成 `commit SHA`（保持 `5.1` 为 `- [ ]`）后，移交独立 `tester` 与独立 `reviewer` 并行验收和检视。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| R1-SQ-01 / R1-TS-B3 | R1 Spec/QA (`85cb1f11`) & Tech/Sec (`ece6e11b`) | blocker | pre-code | `WP3`↔`WP4` 缺少 `frontendDist` 隔离契约，`npm run check:rust` 与 CI `rust-unix` 在 `--all-features` 下缺 WebKitGTK 与前置 `dist/web` 会编译失败 | pre-code（`design.md` §5/§7 固定 Vite 输出 `dist/web`、根 `package.json` `check:rust` 前置 `build:web`、CI `rust-unix` 补 Node+`build:web`+WebKitGTK，同步纳入 `WP3`/`WP5` 写范围） | closed | 原 R1 Tech/Sec(`ece6e11b`) 与 Spec/QA(`85cb1f11`) 核销关闭 |
| R1-TS-B1 / R1-SQ-03 | R1 Tech/Sec (`ece6e11b`) & Spec/QA (`85cb1f11`) | blocker | pre-code | `auriga-blob` 存储两级分片、`validate_blob_id` 禁 `.` 字符与原“扩展名 MIME”设计矛盾 | pre-code（`WP1` 增 `crates/transcript` 导出 `blob_file_path`；`design.md` §4 与 `DESK-005` 改用无扩展名两级分片+魔数头安全位图白名单判定） | closed | 原 R1 Tech/Sec(`ece6e11b`) 与 Spec/QA(`85cb1f11`) 核销关闭 |
| R1-TS-B2 | R1 Tech/Sec (`ece6e11b`) | blocker | pre-code | `clients/package.json` 锁定 `typescript@7.0.2` 无 JS 编译器 API 导致 ESLint/TSX 失效，且 Vite 清空 `dist/` 会踩踏 `tsc` `dist/main.js` | pre-code（`design.md` §6、`WP4` 与 `DESK-006` 明确 `clients/` 切至 TS 5.x 稳定版，Vite 固定输出 `dist/web/` 与 `tsc` 互不覆盖） | closed | 原 R1 Tech/Sec(`ece6e11b`) 核销关闭 |
| R1-TS-B4 | R1 Tech/Sec (`ece6e11b`) | blocker | pre-code | `LocalBlobIngressEndpoint` 采信客户端自报 `ownerClientId` 且绕过 `TrustGate`/`ControlPlaneApp` 能力令牌边界 | pre-code（`design.md` §4 与 `DESK-005` 强制服务端经 `TrustGate::admit_local` 签发 `ConnectionGrant` 并调用 `ControlPlaneApp::stage_ephemeral_blob`，忽略自报 ID 并加分配前限额/超时/停机回收） | closed | 原 R1 Tech/Sec(`ece6e11b`) 核销关闭 |
| R1-SQ-02 / R1-TS-M1 | R1 Spec/QA (`85cb1f11`) & Tech/Sec (`ece6e11b`) | major | pre-code | 引用不存在的 `HostStatusSnapshot.env_path_count`、同步 `doctor_probe` 阻塞 Tokio、后台采集进程逃逸停机及 `DAEM-013` 错用本地 CLI | pre-code（`design.md` §2 与 `DAEM-013` 改用 `HostDoctorSummary.path_entries_count`、异步 `doctor_probe`、托管进程树与 `CommandPayload::HostDoctor` 验证） | closed | 原 R1 Tech/Sec(`ece6e11b`) 与 Spec/QA(`85cb1f11`) 核销关闭 |
| R1-SQ-04 / R1-TS-M2 | R1 Spec/QA (`85cb1f11`) & Tech/Sec (`ece6e11b`) | major | pre-code | `auri-desktop` 缺 `--data-dir`/`--log-dir`/受控退出参数与公共库抽离，`DESK-003` 缺防假阳性 `panic!` 守卫 | pre-code（`design.md` §1 明确 `--data-dir`/`--log-dir`/`--smoke-exit-after-ready` 与 `auriga_host::desktop` 库模块，`DESK-003` 增防假阳性 `panic!`） | closed | 原 R1 Tech/Sec(`ece6e11b`) 与 Spec/QA(`85cb1f11`) 核销关闭 |
| R1-SQ-05 / R1-SQ-06 / R1-SQ-07 / R1-TS-Min1-3 | R1 双视角 | minor | pre-code | `docs/dependencies.md` L40 清理、`crates/host/src/lib.rs` L7 注释更新、`specs/` 细节抽离、`ApprovalSourceChannel` 区分、软链规范化、标签≤24B、`capabilities` 事件权限与 `build.rs` 隔离 | pre-code（已全部吸收至 `specs/`、`design.md`、`plan.md` 与 `tasks.md`） | closed | 原 R1 Tech/Sec(`ece6e11b`) 与 Spec/QA(`85cb1f11`) 核销关闭 |
| R1-TS-01 | WP6 R1 Tech/Sec (`2f268737`) | blocker | `c78c9be4` | `HeadlessHost` 默认装配将监听退出 `stop_flag` 复用为 `LoginEnvProvider` 取消标志，采样超时/失败会误关本机 IPC 监听 | `36070f94`（拆分独立 `env_cancel_flag` 并补充 `runtime.rs` 单测与 `daem_013` 回归） | closed | 原 R1 Tech/Sec (`2f268737`) 核销 + R2 (`d7c3c4fc`) 收敛 |
| R1-TS-02 / R1-SQ-03(2) | WP6 R1 双视角 (`2f268737` / `4de809b1`) | major | `c78c9be4` | 根 `package.json` `check:rust` 测试漏配 `--all-features`，导致 Windows `product` CI 未实跑 `m3_desktop_shell` | `36070f94`（`package.json` `check:rust` 升级 `--all-features`，Windows CI 补无头 `auri` 校验） | closed | 原 R1 双视角与 `tester` (`16b3049a`) 核销 + R2 收敛 |
| R1-TS-03 | WP6 R1 Tech/Sec (`2f268737`) | major | `c78c9be4` | `LocalBlobIngressEndpoint` 连接线程未纳入 `conn_threads` 停机取消，且 `start` 部分监听失败缺局部回滚清理 | `36070f94`（`conn_threads` + `stop_flag` 轮询取消及 `bind_listeners_or_cleanup` / `cleanup_failed_start` 回滚） | closed | 原 R1 Tech/Sec (`2f268737`) 核销 + R2 (`d7c3c4fc`) 收敛 |
| R1-SQ-01 / TEST-01 / TEST-02 | WP6 R1 Spec/QA (`4de809b1`) & tester (`16b3049a`) | major | `c78c9be4` | `DESK-002` 缺失桌面退出重启连续性（守护/ACP PID/`generation` 同一）、审批计数与完结归零及 OS 强杀 EOF 断言；并暴露重启后 `"local:owner"` `request_id` 碰撞 bug | `36070f94`（补全全套连续性/审批/强杀测试，并为 `AttachedOwnerClient` 增加跨实例唯一 `req_prefix`） | closed | 原 R1 Spec/QA (`4de809b1`) 与 `tester` (`16b3049a`) 重测关闭 + R2 收敛 |
| R1-SQ-02 / TEST-03 | WP6 R1 Spec/QA (`4de809b1`) & tester (`16b3049a`) | major | `c78c9be4` | `DESK-005` 缺失非受托/受管连旁路拒绝、5s 慢读超时、停机 `<2s` 取消清理及 `BlobLeaseRelease` 删盘/拒用与响应头断言 | `36070f94`（已在 `desk_002` 与 `desk_005` 全量补全并通过） | closed | 原 R1 Spec/QA (`4de809b1`) 与 `tester` (`16b3049a`) 重测关闭 + R2 收敛 |
| R1-SQ-03(1) / TEST-05 | WP6 R1 Spec/QA (`4de809b1`) & tester (`16b3049a`) | minor | `c78c9be4` | Playwright 缺 `tauri-linux` 安全区切换断言，`desk_004` 缺 `Cargo.toml` 无宽泛插件断言 | `36070f94`（`desktop-smoke.spec.ts` 补 `Linux` 切换；`desk_004` 补无 `tauri-plugin-shell`/`fs` 断言） | closed | 原 R1 Spec/QA (`4de809b1`) 与 `tester` (`16b3049a`) 重测关闭 + R2 收敛 |
| R1-SQ-04 | WP6 R1 Spec/QA (`4de809b1`) | major | `36070f94` | `ci.yml` Ubuntu `rust-unix` 全特性 `cargo test` 步未包裹 `xvfb-run -a`，无 `$DISPLAY` 运行 `auri-desktop` 冒烟会失败 | `18f8fc3c`（`ci.yml` 对 `runner.os == 'Linux'` 全特性测试步补齐 `xvfb-run -a`） | closed | 原 R1 Spec/QA (`4de809b1`) 核销 + R2 (`d7c3c4fc`) 收敛 |
| TEST-04 | WP6 tester (`16b3049a`) | minor | `c78c9be4` | M1 存量测试 `crates/platform/src/process.rs:2227-2249` 中 `AURIGA_TEST_DETACHED_PARENT` `Command` 构造未执行（未修改存量 M1 文件） | 属 M1 存量测试超出 M3-1 范围（`git diff` 零改动；真实 `auri-desktop`→`tauri daemon` 退出后存活已在 `DESK-002`/`003` 实测） | closed (by-design) | 原提出者 `tester` (`16b3049a`) 核实边界后核销关闭 |

## Verification Results

- **受测基准**：分支 `feat/m3-desktop-shell-and-foundation` 最终集成快照 `18f8fc3cf91c97b2971b1ca1bc2a016b5a87af76`（代码与测试集在 `36070f9453d907ad26d9d1aa65f9266d72ecf407` 由独立 `tester` `16b3049a` 于 Windows `x86_64` 物理机完整实测通过；`18f8fc3c` 仅追加 `.github/workflows/ci.yml` Ubuntu CI `xvfb-run -a` 包裹并通过 `npm run check:spec`，零业务/测试代码变更直接继承 `36070f94` 实测结论；原始基准 JSON 见 `testing/runs/m3-desktop-shell-and-foundation/desk-003-baseline.json`）。
- **PV1（`npm run check:spec`）**：PASS — 9/9 specs & changes、7/7 archived、`spec-driven` schema 有效、1 change (15 cases)、8 durable suites (100 cases, 68/68 scenarios mapped)。
- **PV2（`auriga-platform` / `auriga-transcript` / `auriga-control-plane`）**：PASS — `auriga-platform` 23 passed（M1 存量测试观测项 `TEST-04` 已由原提出者核实超出 M3-1 范围标为 `closed (by-design)`）、`auriga-transcript` 13 passed (2 unit + 11 integration)、`auriga-control-plane` 39 passed + 14 doctests passed（含 13 `compile_fail`）。
- **PV3（`npm run check:web && npm --prefix clients run build`）**：PASS — `DESK-006` 全绿：`tsc` 与 `vite build`（`dist/web/`）互不覆盖、`eslint .` 0 错（含 `eslint-plugin-solid`）、边界扫描 10 passed、Vitest 2 passed、Playwright `chromium` + `webkit` 双内核 2 passed（覆盖 Windows/macOS/Linux 三平台安全区变量、Kobalte 选择器、`.scroll-region` 防溢出与焦点稳定性）。
- **PV4（`workspace_dependency_rules` 与供应链检查）**：PARTIAL（本机缺 `cargo-deny` CLI）— `workspace_dependency_rules` 默认与 `--features desktop-shell` 各 8 passed（6 大桌面目标运行时零 `option-ext`/零 4 个构建期 `MPL-2.0` 包，无头 `auri` 零 GUI 依赖，S1 实验残留源码/CI 归零）；`cargo deny check --locked` 记 **`not-run`**（交 CI `checks` 任务执行）。
- **PV5（`auriga-host` 无头与 `desktop-shell` 全量测试）**：PASS — 默认特性 65 passed / 7 ignored、`--features desktop-shell` 68 passed / 8 ignored，全面通过 `DAEM-001`、`DAEM-013`（含 `env_cancel_flag` 隔离回归）、`DAEM-014`、`DESK-001`、`DESK-002`（跨客户端重启连续性、`[PERM_ASK]` 守卫与归零、OS `kill` EOF 不删锁）、`DESK-004`（含无插件断言）与 `DESK-005`（含慢连接超时、非受托/受管旁路拒绝、`BlobLeaseRelease` 删盘与响应头完整断言）。
- **PV6（Release `DESK-003` 串行基准）**：PASS — 重建 Release `auri` 与 `auri-desktop` 后串行实测 `desk_003_` 1 passed（防假阳性守卫有效）：Windows `x86_64` 冷启动首屏可交互就绪中位数 `647.35 ms`（总退出 `720.05 ms`，`≤ 1500 ms`），守护就绪热附着握手中位数 `22.02 ms`（`≤ 300 ms`；首屏 `396.62 ms`）。
- **PV7（`npm run check` 全工作区门禁）**：PASS — `check:spec` + `check:web` + `rustfmt --check` + `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings`（0 警告）+ 全工作区 `--all-targets --all-features`（176 passed, 0 failed, 8 ignored）+ 全工作区 `--doc`（14 passed, 0 failed）全部通过。
- **环境受限 `not-run` 汇总**：① `cargo deny check --locked`（本机未安装 `cargo-deny` CLI）；② Linux / macOS 原生分支测试（Unix 短路径 `<104B` 与权限位、`/proc/{pid}/exe` 与 `proc_pidpath`、Unix 登录 Shell 超时、`ldd` 与 `xvfb-run` 探针，交 CI `rust-unix` 矩阵覆盖）；③ Linux / macOS 物理屏幕人工视觉观感及商业代码签名链（无物理硬件/签名凭据）。
