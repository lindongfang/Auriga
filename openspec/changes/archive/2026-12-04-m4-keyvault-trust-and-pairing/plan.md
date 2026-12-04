# Plan

## Execution Model

- 执行：主执行者统筹，后续在独立于起草 `tests.md` 的全新 `coder` 会话中按工作包合并顺序推进并完成各自单元测试、边界检查与文档同步；集成阶段绑定本地功能分支干净 Git `commit SHA`，由不继承开发对话的独立 `tester` 与独立 `reviewer` 并行验收与检视。
- 隔离：编码前门禁与集成交付门禁的 `tester` / `reviewer` 均使用不继承 `coder` 对话的独立子会话；`WP1`~`WP5` 在本地功能分支 `feat/m4-keyvault-trust-and-pairing` 上按明确写范围推进，避免多包同时改写 `Cargo.lock` 与根 `Cargo.toml`。
- 门禁：收敛为两道独立门禁——① 编码前门禁（`node testing/suites/verify-suite.mjs --change m4-keyvault-trust-and-pairing` 与 `npm run check:spec` 通过后，独立双视角 `reviewer` 按绑定 `[Lens-*]` 靶点审阅方案与用例并完成受控两步收敛后在 `## Code Review` 标为 `passed`）；② 集成交付门禁（绑定受测 `commit SHA`，独立 `tester` 实测验收 + 独立 `reviewer` 双视角交付检视与受控两步收敛）。

## Parallel Assessment

- `WP1`（`Cargo.toml`, `Cargo.lock`, `deny.toml`, `crates/platform/`）引入 `p256 0.14` / `zeroize 1.9` / `base64 0.23.1`（并启用 `windows-sys` `Win32_Security_Cryptography`），落地三平台 P-256 密钥保管与确定性 `nodeId`/指纹派生；
- `WP2`（`crates/contract/`, `clients/packages/contract-client/`, `clients/tests/`, `clients/apps/desktop-workbench/src/workbench/{mock-transport,ops-helpers}.ts`）新增设备管理指令（请求与响应同名）、`WatchTopic::PairedDevices`、诊断/状态扩展字段、`DeviceAssertion` 脱敏包装、`contract.ts` 前端类型同步及选项 A 最小字段/测试白名单同步；写范围与 `WP1` 互不重叠；
- `WP3`（`Cargo.lock`, `crates/control-plane/`）依赖 `WP1` 公钥/签名边界语义与 `WP2` 协议类型，落地 `ControlStore` 对象安全持久化信任账本端口（`TrustRecordSignFn`）与 `InMemoryControlStore`、`NodeKeySigner` 窄端口、定界规范化账本签名/启动验签、防重放 `P256DeviceSignatureVerifier`、设备管理用例与 `trust_write_lock` 串行化及 `ingress/session.rs` `WatchTopic::PairedDevices` 推送循环；
- `WP4`（`Cargo.lock`, `crates/host/`）汇聚 `WP1`、`WP2` 与 `WP3`，落地 `SqliteControlStore` 事务实现、`HeadlessHost` 真实密钥与验签接入、`auri device` CLI 强制交互审批（含 Linux 显式降级授权参数/环境变量/配置）、`auri doctor` 诊断及 `auri backup restore` 真实密钥衔接与旧夹具升级；
- `WP5`（`docs/`, `README.md`, `.github/workflows/`）在 `WP4` 就位后登记 ADR-0020（远程认证 ES256 JWS 与配对交互模型），同步更新 `docs/dependencies.md`、`docs/roadmap.md` 及相关架构文档引用，按需为 `.github/workflows/ci.yml` 的 `ubuntu-latest` 无桌面密钥环 CI 步配置显式 `AURIGA_ALLOW_LINUX_KEYFILE_FALLBACK: "1"` 并执行全仓集成检查；
- `WP6`（`openspec/changes/m4-keyvault-trust-and-pairing/{plan.md,tasks.md}`）锁定受测集成 `commit SHA`，交独立 `tester` 与双视角 `reviewer` 完成交付门禁闭环。

## Work Packages

| ID | Goal / Scenarios | Dependencies | Agent | Write Scope | Deliverable | Verify |
| --- | --- | --- | --- | --- | --- | --- |
| WP1 | 在根工程对齐引入 `p256 0.14`、`zeroize 1.9`、`base64 0.23.1` 与 `Win32_Security_Cryptography`；在 `auriga-platform` 落地三平台节点/设备 P-256 密钥保管（Windows TPM/CNG 优先 + DPAPI 隔离存储与 `pbData` 清零、macOS Security.framework/Keychain 与隔离存储、Linux `secret-tool` 无 Shell `stdin`/`EOF` 3s 超时与默认拒启及显式 `O_NOFOLLOW` + `0600` 文件校验）、统一 `DegradedKeyFile` 级别、确定性指纹与 `nodeId` 派生、`rotate_node_key` 及 `zeroize` 清零测试（`PLAT-017`、`PLAT-018`、`PLAT-019`、`SC1`、`SC7`） | none | coder | `Cargo.toml`, `Cargo.lock`, `deny.toml`, `crates/platform/` | 根依赖锁定、三平台密钥保管原语、零异步/零数据库传递依赖保持与平台单测 | `cargo test -p auriga-platform --locked` 与 `PV2` |
| WP2 | 在 `auriga-contract` 新增 `device_list`、`device_approve`、`device_revoke` 指令与同名响应（`CommandResponse::DeviceList` / `DeviceApprove` / `DeviceRevoke`）、`WatchTopic::PairedDevices`、`KeyProtectionLevel`（`DegradedKeyFile` + `Unknown` 兜底）、向后兼容的 `HostStatusSnapshot` / `HostDoctorSummary` 扩展字段及 `PairedDeviceSummary.public_key_fingerprint`，实现 `DeviceAssertion` 脱敏 `Debug` 包装与 `wire_samples` 回归；执行 `AURIGA_UPDATE_TS_BINDINGS=1` 同步 `contract.ts` 并更新 `@auriga/contract-client` 映射及 `clients/tests/contract-types.test.ts` 正反双向类型断言与 `desktop-workbench` 最小字段/诊断键白名单同步（`PROT-014`、`PROT-015`、`SC4`） | WP1 | coder | `crates/contract/`, `clients/packages/contract-client/`, `clients/tests/`, `clients/apps/desktop-workbench/src/workbench/{mock-transport,ops-helpers}.ts` | 强类型协议扩展、v1 兼容样本回归、脱敏断言包装、TypeScript 契约生成与前端类型端口测试 | `cargo test -p auriga-contract --locked`、`npm run check:web` |
| WP3 | 扩展 `auriga-control-plane` `ControlStore` 对象安全原子签名事务端口（`TrustRecordSignFn`、`approve_or_repair_device_record`、`revoke_paired_device_record`）与 `InMemoryControlStore` 对等实现；落地 `NodeKeySigner` 窄端口、定界规范化账本签名与启动验签/篡改告警计数、`P256DeviceSignatureVerifier`（ES256 + `iss`/`aud`/64-hex `spki` + 防溢出 ±60s 时间窗 + 后置有界 `(deviceId, jti)` 滑窗防重放）、`device_*` 编排与 `trust_write_lock` 串行化、`TrustGate::apply_persisted_device_record` 单调代际守卫、`ingress/session.rs` `PairedDevices` 推送及 `Goodbye` 断连联动，保持全部 `compile_fail` 边界（`TRST-001`~`TRST-004`、`CSTR-008`、`SC2`、`SC3`、`SC5`） | WP1, WP2 | coder | `Cargo.lock`, `crates/control-plane/` | 持久化信任账本域逻辑、ES256 JWS 验签防重放器、内存存储与控制面单测/文档测试 | `cargo test -p auriga-control-plane --locked && cargo test -p auriga-control-plane --doc --locked` |
| WP4 | 在 `auriga-host` 实现 `SqliteControlStore` 信任账本事务端口；将 `HeadlessHost` 默认接入平台节点密钥保管、确定性 `nodeId` 派生与 `P256DeviceSignatureVerifier`（外部端口仍保持 `LocalOnlyDisabled`）；落地 Linux 显式降级授权接口（`auriga.toml` / `AURIGA_ALLOW_LINUX_KEYFILE_FALLBACK` / `--allow-linux-keyfile-fallback`）、交付 `auri device`（`list` / `approve` / `revoke`）CLI 强制交互审批（在线 IPC / 离线 `host.lock` 双路径及回显指纹输入 `"APPROVE"` 确认）、完善 `auri doctor` 密钥保护/篡改诊断、将 `auri backup restore` 衔接带策略参数的真实节点密钥指纹同机/跨机轮转并保护 `keys/`，同步更新既有集成测试夹具与补全端到端脱敏测试（`TRST-001`~`TRST-004`、`CSTR-008`、`DAEM-015`、`DAEM-016`、`SC2`、`SC3`、`SC5`、`SC6`） | WP1, WP2, WP3 | coder | `Cargo.lock`, `crates/host/` | 真实 SQLite 信任账本、宿主密钥接入、`auri device` CLI、真实密钥备份衔接、诊断扩充与端到端集成测试 | `cargo test -p auriga-host --all-features --locked` 与 `PV2`~`PV5` |
| WP5 | 在 `docs/architecture/decisions.md` 登记 ADR-0020（远程认证 ES256 JWS 与短期配对窗口+本机指纹审批），同步更新 `docs/dependencies.md`（登记 `p256`/`zeroize`/`base64` 边界）、`docs/roadmap.md`（更新 M4-1 状态），按需在 `.github/workflows/ci.yml` 的 `ubuntu-latest` 无桌面密钥环 CI 步配置显式 `AURIGA_ALLOW_LINUX_KEYFILE_FALLBACK: "1"`，并运行全仓检查与依赖门禁校验（`PLAT-019`、`SC7`） | WP4 | coder | `docs/`, `README.md`, `.github/workflows/` | ADR-0020、依赖/路线图同步、CI 无头 Linux 显式授权与全仓构建门禁验证 | `npm run check && npm run build:rust` 与 `PV2` |
| WP6 | 固定本地功能分支干净集成 `commit SHA`，交独立 `tester` 与独立双视角 `reviewer` 并行验收与检视，闭环全部发现并将精简结果写入 `plan.md` `Verification Results` 及在纯文档收尾 commit 勾选集成门禁任务（`TRST-001`~`TRST-004`、`PLAT-017`~`PLAT-019`、`PROT-014`~`PROT-015`、`CSTR-008`、`DAEM-015`~`DAEM-016`） | WP5 | tester & reviewer | `openspec/changes/m4-keyvault-trust-and-pairing/plan.md`, `openspec/changes/m4-keyvault-trust-and-pairing/tasks.md` | 绑定单一 `commit SHA` 的验收/审阅闭环证据与纯文档收尾 commit | `npm run check:spec`、`npm run check`、`PV1`~`PV5` |

## Merge Order

| Order | Work Package | Reason | Re-verify After Merge |
| --- | --- | --- | --- |
| 1 | WP1 | 首先锁定密码学依赖并落地三平台同步密钥保管原语及隔离约束，供后续契约与控制面引用 | `cargo test -p auriga-platform --locked` 与 `PV2` |
| 2 | WP2 | 冻结并生成新增协议契约、脱敏 `DeviceAssertion` 包装与前端 `contract.ts` 类型映射 | `cargo test -p auriga-contract --locked && npm run check:web` |
| 3 | WP3 | 消费 `WP1`/`WP2` 落地信任账本签名校验、`P256DeviceSignatureVerifier` 防重放与设备管理编排并同步 `Cargo.lock` | `cargo test -p auriga-control-plane --locked && cargo test -p auriga-control-plane --doc --locked` |
| 4 | WP4 | 汇聚实现 `SqliteControlStore`、真实密钥接入、`auri device` CLI、`auri doctor`/`backup` 衔接与集成测试并同步 `Cargo.lock` | `cargo test -p auriga-host --all-features --locked` |
| 5 | WP5 | 登记 ADR-0020 与同步依赖/路线图文档、CI 无头 Linux 显式授权，完成全仓 `npm run check` 与 `npm run build:rust` | `npm run check && npm run build:rust` |
| 6 | WP6 | 锁定受测集成 `commit SHA` 后交独立 `tester` 与独立双视角 `reviewer` 完成交付门禁闭环 | `npm run check:spec && npm run check` 与 `PV1`~`PV5` |

## Project Verify

| Check ID | Command / Working Directory | Scope / Pass Criteria |
| --- | --- | --- |
| PV1 | `npm run check:spec` 与 `node testing/suites/verify-suite.mjs --change m4-keyvault-trust-and-pairing`（仓库根目录） | OpenSpec 增量结构、四列映射 100% 覆盖、相对链接、`WP ↔ tasks` 双向绑定与校验器 0 错误通过 |
| PV2 | `cargo test -p auriga-host --test workspace_dependency_rules --locked && cargo test -p auriga-host --features desktop-shell --test workspace_dependency_rules --locked && cargo tree --locked --offline --duplicates && cargo deny check --locked`（仓库根目录） | `PLAT-019` 覆盖：零新增多版本冲突、`auriga-platform` 零 `tokio`/`rusqlite`/`tracing` 依赖、`auriga-remote-gateway` 仅依赖 `auriga-contract`、无头 `auri` 零 GUI 依赖、`cargo-deny` 0 错误 |
| PV3 | `cargo test -p auriga-platform --locked && cargo test -p auriga-contract --locked && npm run check:web`（仓库根目录） | `PLAT-017`、`PLAT-018`、`PROT-014`、`PROT-015` 覆盖：三平台隔离软件密钥保管（含 Linux 默认拒启、无 Shell 模拟 `secret-tool` 与 `O_NOFOLLOW`/`0600` 校验）、v1 样本兼容、脱敏 `Debug`、`ts-rs` 零漂移与前端类型测试全绿 |
| PV4 | `cargo test -p auriga-control-plane --locked && cargo test -p auriga-control-plane --doc --locked`（仓库根目录） | `TRST-001`~`TRST-004`、`CSTR-008` 控制面单测全绿：定界账本签名/离线篡改告警、ES256 JWS 防重放/防降级矩阵、`InMemoryControlStore` 事务一致性、撤销广播 `Goodbye` 及全部 `compile_fail` doctest 通过 |
| PV5 | `cargo test -p auriga-host --all-features --locked` 与 `npm run check && npm run build:rust`（仓库根目录） | `CSTR-008`、`DAEM-015`、`DAEM-016` 及全仓集成门禁通过（含 `auri device` 在线/离线与非交互拒批、真实密钥 `auri doctor`/`backup restore` 衔接、零外部端口绑定、日志/诊断全链路脱敏）；物理 TPM / Secure Enclave `#[ignore]` 探针在有对应物理硬件时单独执行、无硬件时按规程记 `not-run` |

## Code Review

| Gate / Scope | Reviewer Agent | Review Focus | Pass Condition | Status | Reviewed Snapshot / Notes |
| --- | --- | --- | --- | --- | --- |
| 编码前门禁（方案与用例靶向审阅） | 独立双视角 reviewer（R1 Tech/Sec `b57a6914` + Spec/QA `427a59c9` + R2 冷启动 `fb811ee0`） | `[Lens-Platform] [Lens-Contract] [Lens-Security] [Lens-Governance]` 三平台密钥 API 与零异步依赖边界、Windows CNG/DPAPI 与 Linux `secret-tool`/`O_NOFOLLOW` `0600` 细节、ES256 JWS 1A 线格式与有界 `jti` 防重放、定界账本签名防注入、事务内同步签名防 TOCTOU、`compile_fail` 边界、`tests.md` 覆盖与防假阳性 | `verify-suite.mjs --change m4-keyvault-trust-and-pairing` 与 `npm run check:spec` 通过且达成受控两步收敛放行判据 | passed | `R1 -> R2 (clean-pass)`：R1 双视角检出 4 blocker / 4 major / 4 minor 全部修订并经原 R1（`b57a6914`、`427a59c9`）核销关闭；R2 冷启动（`fb811ee0`）裁定出口 ① `0 new blocker/major findings — passed` 放行编码 |
| 集成交付门禁（绑定集成 Commit SHA） | 独立双视角 reviewer（R1 Tech/Sec `6470bc40` + Spec/QA `fa43ec24` + R2 冷启动 `9069a113`） | `[Lens-Platform] [Lens-Contract] [Lens-Security] [Lens-Governance]` 受测 `commit SHA` 全量 `git diff`、三平台密钥安全边界与资源/句柄清理、`cargo-deny` 与零异步传递闭包实证、账本验签与防重放单测/集成断言真实性、脱敏零泄漏与 `Verification Results` 证据真实性 | 全部有效高危问题达成受控两步收敛闭环 | passed | `R1 -> R2 (passed)`：基于基准 `fe3a88b8` 经 R1 双视角检出 5 major / 5 minor（另 `tester` `e576c6e7` 报告 `F-TEST-01`~`04`）；修复快照 `d3a5acce` 后原 R1（`6470bc40`、`fa43ec24`）核销全数 10 项、`tester` 核销 4 项且可运行检查全绿；冷启动 R2（`9069a113`，只读实读）裁决出口 ① `passed`（0 blocker, 0 major，附 4 条非阻塞 observation 登记于 `## Findings`） |

## Main E2E

```yaml
mode: required
```

- **真实入口**：经正式编译的 `auri` CLI 二进制与装配真实 `SqliteControlStore` 及平台密钥保管的 `HeadlessHost` 在隔离临时 `--data-dir`、`--log-dir` 下运行，验证 `auri device approve`（真实/模拟交互终端指纹回显 `"APPROVE"` 与非交互拒绝）、`auri device list --json`、`auri device revoke`（在线驱动控制面广播 `Goodbye` 断连）、`auri doctor --json` 密钥与篡改状态诊断、以及 `auri backup restore` 同机保活与跨机轮转清空旧设备。
- **数据隔离与物理硬件边界**：所有测试均在随机临时目录运行且结束后回收进程树与锁文件，绝不触碰用户默认数据目录或本机系统钥匙串生产数据（隔离测试路径使用 `prefer_hardware = false` 走独立目录 DPAPI/隔离存储）；物理 TPM 2.0 / Apple Secure Enclave 不可导出探针与真实 GNOME Keyring / macOS Keychain 环境在缺乏对应物理硬件或系统服务时严格按规程记 `not-run`，绝不以模拟替身冒充硬件或跨系统通过。

## Risks

- **Windows / macOS / Linux Runner 缺乏物理安全硬件或桌面密钥环**：GitHub Actions Runner 无法覆盖物理 TPM 2.0、macOS Secure Enclave 或图形化 Secret Service。→ 隔离软件保护路径（DPAPI、macOS 隔离 `0600` 文件、Linux 无 Shell `secret-tool` 桩与显式降级授权 `0600` 文件）纳入默认三平台 CI；在无活跃 Secret Service 的 `ubuntu-latest` CI 显式注入 `AURIGA_ALLOW_LINUX_KEYFILE_FALLBACK: "1"` 并保留独立未授权拒启测试；硬件不可导出用例设为 `#[ignore]` 并在物理机或记 `not-run` 处理。
- **`p256 0.14` 与 `deny.toml` 多版本验证**：已实查 `p256 0.14.0` 使用 `const-oid 0.10` / `sha2 0.11` / `digest 0.11` / `hybrid-array 0.4` / `getrandom 0.4`，与 `Cargo.lock` 既有 `tauri-utils` 锁定代次及 `deny.toml` 豁免对齐。→ `WP1` 首先执行 `cargo tree --workspace --duplicates --locked` 与 `cargo deny check --locked` 实证零新增多版本冲突。
- **`auri backup restore` 与旧开发目录过渡兼容**：既有的无签名 `paired_devices` 或纯 `node_key.anchor` 测试夹具可能与真实密钥保管并存。→ 在 `WP4` 同步升级 `backup.rs` 单测与集成测试至真实密钥保管接口，并在启动时对无签名旧记录严格拒载告警而非静默放行。

## Handoff

- **目标分支**：待开功能分支 `feat/m4-keyvault-trust-and-pairing`（基于当前 `main`）。
- **权威输入**：`AGENTS.md`、`openspec/config.yaml`、`docs/architecture/{overview,modules,platform,protocol,security,operations,decisions}.md`、`docs/dependencies.md`、`openspec/changes/m4-keyvault-trust-and-pairing/{proposal,design,tests,plan,tasks}.md` 及 `specs/`。
- **交接要求**：编码前门禁在 `## Code Review` 已标 `passed`，必须在**独立于起草 `tests.md` 的全新 `coder` 会话**按 `WP1`~`WP5` 推进；`coder` 勾选 `1.1`~`5.1` 并提交干净受测集成 `commit SHA`（保持 `6.1` 为 `- [ ]`）后，移交独立 `tester` 与独立 `reviewer` 并行验收和检视。
- **R2 实施提示**：① `WP2` 同步在 `crates/contract/src/lib.rs` `ts_bindings` 注册新增类型；② `WP3` 同步在 `crates/control-plane/src/domain/ops.rs` `command_durability` 登记 `DeviceList`（`Ephemeral`）与 `DeviceApprove`/`DeviceRevoke`（`Persistent`）；③ `WP4` 注意在 `auri daemon start` 后台分离路径与 `AttachedClientConfig` 透传 `--allow-linux-keyfile-fallback`，并在 `crates/host/tests/` 测试夹具默认配置 `keyvault_prefer_hardware = false`。

## Findings

| ID | Source | Severity | Commit SHA | Finding | Fix Commit | Status | Retest / Re-review |
| --- | --- | --- | --- | --- | --- | --- | --- |
| F-R1-TS-01 | R1 Tech/Sec (`b57a6914`) | blocker | pre-code | `CommandPayload` 与 `CommandResponse` 对 `device_approve`/`device_revoke` 变体命名不一致（`DeviceApproved`/`DeviceRevoked`），将导致 TS 推导坍塌为 `never` 与 `transport.ts` 100% 拒收 | pre-code（`design.md` §5、`tests.md` `PROT-014`、`plan.md` 与 `tasks.md` 已全部统一为 `CommandResponse::DeviceApprove` / `CommandResponse::DeviceRevoke`） | closed | 原 R1 Tech/Sec (`b57a6914`) 核销关闭 |
| F-R1-TS-02 | R1 Tech/Sec (`b57a6914`) | blocker | pre-code | `p256 0.13` 引入 `const-oid 0.9.6` 与 `Cargo.lock` 既有 `const-oid 0.10.3` 冲突导致 `cargo deny` 失败 | pre-code（实证改用 `p256 0.14.0` + `zeroize 1.9` + `base64 0.23.1` 复用既有新代次、`deny.toml` 零新增多版本，已更新 `design.md` §7、`plan.md`、`tasks.md`） | closed | 原 R1 Tech/Sec (`b57a6914`) 核销关闭 |
| REV-M4-01 | R1 Spec/QA (`427a59c9`) | blocker | pre-code | Linux 无 Secret Service 默认拒启但缺失显式降级授权接口契约，将阻断 `ubuntu-latest` CI 与 `auri` 测试 | pre-code（`design.md` §1 冻结 `auriga.toml` `[security].allow_linux_keyfile_fallback`（零依赖轻量解析）、`AURIGA_ALLOW_LINUX_KEYFILE_FALLBACK=1` 与 `--allow-linux-keyfile-fallback`；同步纳入 `WP4`/`WP5` 写范围与 `tests.md` `DAEM-015`/`DAEM-016`） | closed | 原 R1 Spec/QA (`427a59c9`) 核销关闭 |
| REV-M4-02 | R1 Spec/QA (`427a59c9`) | blocker | pre-code | `tests.md` `TRST-003` 使用不存在的 `RemoteDesktopClient` / `RemotePushNotifier` 变体名 | pre-code（已修正为 `ClientKind::RemoteSessionClient` 与 `ClientKind::RemoteNotifierRelay`） | closed | 原 R1 Spec/QA (`427a59c9`) 核销关闭 |
| REV-M4-03 / F-R1-TS-07 | R1 双视角 | major | pre-code | `auriga-platform` 与 `auriga-contract` 的 `DegradedKeyFile0600` vs `DegradedKeyFile` 命名不一致且缺映射说明 | pre-code（统一命名为 `DegradedKeyFile`，在 `design.md` §1/§5 明示宿主映射并更新 `tests.md` `PLAT-018`） | closed | 原 R1 双视角 (`b57a6914` / `427a59c9`) 核销关闭 |
| REV-M4-04 / F-R1-TS-05 | R1 双视角 | major | pre-code | `backup.rs` 缺带 `KeyVaultPolicy` 测试入口与 `keys/` 防覆盖保护，且 `DAEM-015` 离线抢锁测试描述自相矛盾 | pre-code（`design.md` §6 增补 `restore_backup_with_policy_and_terminal`、`approve_device_with_policy_and_terminal` 及 `keys/` 保护；`tests.md` `DAEM-015`/`016` 对齐） | closed | 原 R1 双视角 (`b57a6914` / `427a59c9`) 核销关闭 |
| REV-M4-05 | R1 Spec/QA (`427a59c9`) | major | pre-code | `WP3` / `WP4` 修改成员 `Cargo.toml` 且用 `--locked` 校验，但 Write Scope 漏列 `Cargo.lock` | pre-code（`plan.md` `WP3` 与 `WP4` Write Scope 补齐 `Cargo.lock`） | closed | 原 R1 Spec/QA (`427a59c9`) 核销关闭 |
| REV-M4-06 / F-R1-TS-03 | R1 双视角 | major | pre-code | 缺 `ControlPlaneApp` `NodeKeySigner` 窄端口、对象安全签名回调、异步写与 `TrustGate` 乱序竞态防护及 `ingress/session.rs` `PairedDevices` 推送循环 | pre-code（`design.md` §3/§5/§6 补全 `NodeKeySigner`、`TrustRecordSignFn`、`trust_write_lock`、`TrustGate::apply_persisted_device_record` 单调守卫与 `ingress/session.rs` 推送） | closed | 原 R1 双视角 (`b57a6914` / `427a59c9`) 核销关闭 |
| REV-M4-07 / F-R1-TS-04 | R1 双视角 | minor | pre-code | macOS 隔离文件模式边界、`KeyVaultPolicy::secret_tool_override` 测试桩入口与 `secret-tool` `stdin` `drop`/DPAPI `pbData` 清零细节需显式锁定 | pre-code（已全部补全至 `design.md` §1 与 `tests.md` `PLAT-017`/`PLAT-018`） | closed | 原 R1 双视角 (`b57a6914` / `427a59c9`) 核销关闭 |
| REV-M4-08 / F-R1-TS-06 | R1 双视角 | minor | pre-code | JWS `spki` 双格式歧义、时间窗溢出 panic 风险与 `TRST-002` `revoked=0` 空测风险 | pre-code（`design.md` §4 锁定 `spki` 唯一 64 位小写 hex 与 `checked_*` 校验；`tests.md` `TRST-002` 明确 `revoked=1 -> 0` 篡改） | closed | 原 R1 双视角 (`b57a6914` / `427a59c9`) 核销关闭 |
| F-TEST-01 | tester (`e576c6e7`) | major | `fe3a88b8` | [DAEM-016 fail] 离线 `auri doctor` 仅 `prefer_hardware=false` 查钥匙且写死 `trust_tampered_count=0`，且 `DAEM-016` 未验证真实损坏账本、`auriga.log` `WARN` 与恢复设备真实 ES256 JWS 复验 | `d3a5acce` | closed | `tester` (`e576c6e7`) 重测 `d3a5acce` 全绿闭合（新增 `inspect_offline_trust_tampered_count` 与 `daem_016` 真实守护进程/恢复 JWS 复验） |
| F-TEST-02 | tester (`e576c6e7`) | minor | `fe3a88b8` | [DAEM-015 partial-pass] 缺失在线重配对 `Goodbye(RepairingInvalidated)`、`auri device revoke` 触发 `Goodbye(DeviceRevoked)`、小写 `"approve"` 与非法 SPKI 拒批、`--pubkey-b64` 别名及 `auri_desktop` CLI 参数透传（Linux 实机受限未跑） | `d3a5acce` | closed | `tester` (`e576c6e7`) 重测 `d3a5acce` 核销关闭（Windows 路径全绿，Linux 实机分支仍记受限未跑） |
| F-TEST-03 | tester (`e576c6e7`) | minor | `fe3a88b8` | [TRST-001/002, CSTR-008 partial-pass] `m4_keyvault_trust_and_pairing` 缺 K1->K2 跨重启拒旧钥、Notifier 准入、`revoked=1->0` 篡改及 `HostStatusSnapshot.trust_tampered_count` 断言；`control_store` 缺空输入与多线程并发单调验证 | `d3a5acce` | closed | `tester` (`e576c6e7`) 重测 `d3a5acce` 全绿闭合 |
| F-TEST-04 | tester (`e576c6e7`) | minor | `fe3a88b8` | [PLAT-019 partial-pass] `tests.md` `PLAT-019` 对 `sha2 0.11`/`digest 0.11` 既有白名单描述不准，且本机缺失 `cargo-deny` CLI 无法实跑 `cargo deny check --locked` | `d3a5acce` | closed | `tests.md` 第 76 行预期已对齐；本机缺失 `cargo-deny` 工具限制实录于下方未执行项 |
| F-I1-TS-01 | R1 Tech/Sec (`6470bc40`) | major | `fe3a88b8` | 离线 `auri doctor` 硬编码 `prefer_hardware = false` 与 `trust_tampered_count = 0`，且 macOS `load_key_if_exists` 在 `prefer_hardware = true` 时未回查隔离密钥文件 | `d3a5acce` | closed | 原 R1 Tech/Sec (`6470bc40`) 核销关闭 |
| F-I1-TS-02 | R1 Tech/Sec (`6470bc40`) | major | `fe3a88b8` | macOS CoreFoundation FFI `K_CF_NUMBER_SINT32_TYPE` 与 `CFNumberCreate` 第二参数误用 `i32` 而非 `CFIndex` (`isize`) | `d3a5acce` | closed | 原 R1 Tech/Sec (`6470bc40`) 核销关闭 |
| F-I1-TS-03 | R1 Tech/Sec (`6470bc40`) | minor | `fe3a88b8` | `auri device approve` CLI 参数缺少 `--pubkey-b64` 别名解析 | `d3a5acce` | closed | 原 R1 Tech/Sec (`6470bc40`) 核销关闭 |
| F-I1-TS-04 | R1 Tech/Sec (`6470bc40`) | minor | `fe3a88b8` | `auri_desktop` 启动参数缺少 `--allow-linux-keyfile-fallback` 解析透传与单测 | `d3a5acce` | closed | 原 R1 Tech/Sec (`6470bc40`) 核销关闭 |
| F-I1-SQ-01 | R1 Spec/QA (`fa43ec24`) | major | `fe3a88b8` | 离线 `auri doctor` 未核验 `control.db` 篡改计数且固定 `prefer_hardware = false` | `d3a5acce` | closed | 原 R1 Spec/QA (`fa43ec24`) 核销关闭 |
| F-I1-SQ-02 | R1 Spec/QA (`fa43ec24`) | major | `fe3a88b8` | 集成测试缺少 Linux 无 `DBUS_SESSION_BUS_ADDRESS` 负向/CLI 正向放行及 `TRST`/`DAEM-015`/`016` 关键断面断言 | `d3a5acce` | closed | 原 R1 Spec/QA (`fa43ec24`) 核销关闭 |
| F-I1-SQ-03 | R1 Spec/QA (`fa43ec24`) | major | `fe3a88b8` | 缺少真密钥同机恢复后重启 `admit_remote` 真实 ES256 JWS 复验与跨机恢复轮转端到端测试 | `d3a5acce` | closed | 原 R1 Spec/QA (`fa43ec24`) 核销关闭 |
| F-I1-SQ-04 | R1 Spec/QA (`fa43ec24`) | minor | `fe3a88b8` | `auri_desktop.rs` 未解析并透传 `--allow-linux-keyfile-fallback` 参数 | `d3a5acce` | closed | 原 R1 Spec/QA (`fa43ec24`) 核销关闭 |
| F-I1-SQ-05 | R1 Spec/QA (`fa43ec24`) | minor | `fe3a88b8` | `backup.rs` 在线/离线备份回退密钥探测使用 `prefer_hardware = false`；另关注跨机恢复先行轮转密钥时序 | `d3a5acce` | closed | 原 R1 Spec/QA (`fa43ec24`) 确认 `prefer_hardware = true` 对齐且跨机导出隔离时序合理并关闭 |
| F-I1-SQ-06 | R1 Spec/QA (`fa43ec24`) | minor | `fe3a88b8` | `docs/architecture/decisions.md` `ADR-0020` 未区分 `auri device approve` (`"APPROVE"`) 与 `auri backup restore` (`"RESTORE"`) | `d3a5acce` | closed | 原 R1 Spec/QA (`fa43ec24`) 核销关闭 |

### R2 非阻塞观察项（Observations — 非阻断，保留后续维护追踪）

- `OBS-R2-01`（R2 冷启动 `9069a113`）：`crates/host/src/bin/auri_desktop.rs` 已解析并透传 `--allow-linux-keyfile-fallback` 参数，但 `--help` 打印文案未列出该开关（规划裁决不阻塞交付，留待后续维护）。
- `OBS-R2-02`（R2 冷启动 `9069a113`）：`crates/host/src/device_cli.rs` `classify_offline_records_with_key`（经 `inspect_offline_trust_tampered_count` 确认 `control.db` 存在且非空后调用）内部调用 `get_or_init_node_identity` 而非纯只读查询（前置守卫已保证不会新建空库）。
- `OBS-R2-03`（R2 冷启动 `9069a113`）：`crates/platform/src/keyvault.rs` Windows `load_or_init_key` 先判 `!dpapi_exists` 再开 TPM，而 `load_key_if_exists` 先试只读 TPM 再落到 DPAPI（正常互斥路径不受影响，仅人工混放两套文件时解析顺序微差）。
- `OBS-R2-04`（R2 冷启动 `9069a113`）：`crates/control-plane/src/domain/trust.rs` 若向库强插 `device_id == ""` 的篡改行，`tampered_count` 递增 1 但不加入 `tampered_devices` 集合（主键非空约束与域校验已拦截正常写入）。

## Verification Results

- 受测版本：`d3a5acce02d742853a59c9731e6a28e600b76a62`（分支 `feat/m4-keyvault-trust-and-pairing`）
- 执行者与环境：独立 `tester`（`e576c6e7-6e2d-492c-bb7c-b89e6a109fa4`），Windows 11 `x86_64-pc-windows-msvc` / PowerShell 5.1 / Node `>=22.12.0`（日志汇总：`testing/runs/m4-keyvault-trust-and-pairing/retest-summary.md`）
- 验证命令及退出码：`npm run check`（0）、`npm run build:rust`（0）、`npm run check:spec`（0）、`node testing/suites/verify-suite.mjs --change m4-keyvault-trust-and-pairing`（0）、`cargo fmt --all --check`（0）、`cargo clippy --workspace --all-targets --all-features --locked -- -D warnings`（0）、`cargo test -p auriga-platform --locked`（0：26 passed / 1 ignored / 0 failed）、`cargo test -p auriga-contract --locked`（0：18 passed / 0 failed）、`cargo test -p auriga-control-plane --locked`（0：44 passed + 14 doctest 含 13 `compile_fail` passed）、`cargo test -p auriga-host --all-features --locked`（0：77 passed / 10 ignored / 0 failed）、`workspace_dependency_rules` 默认与 `desktop-shell`（均 0：8+8 passed）、`npm run check:web`（0：10 node + 27 vitest + vite build + 16 playwright Chromium+WebKit passed）、`cargo tree --workspace --locked --offline --duplicates`（0）；`cargo deny check --locked`（`not-run`）

| Case ID | Executor | Commit SHA | Status | Evidence / Limitations |
| --- | --- | --- | --- | --- |
| TRST-001 | tester (Windows) | d3a5acc | pass | `m4_trust_tests::trst_001_*`、`control_store::cstr_008_*` 与 `m4_keyvault_trust_and_pairing::cstr_008_and_trst_001_002_*` 全绿（含 K1→K2 重配对、跨重启旧 K1 拒入、Notifier 准入与撤销保持） |
| TRST-002 | tester (Windows) | d3a5acc | pass | `m4_trust_tests::trst_002_*` 与 `m4_keyvault_trust_and_pairing::cstr_008_and_trst_001_002_*` 全绿（含 `role` 与 `revoked=1->0` 篡改、保留原行、`HostStatus`/`HostDoctor`/`DeviceList` 上报与重批清零） |
| TRST-003 | tester (Windows) | d3a5acc | pass | `m4_trust_tests::trst_003_*` 与 `m4_keyvault_trust_and_pairing::trst_003_004_*` 全绿（正向 Client/Notifier、12 类负向、`jti_poison` 防污染、有界滑窗与 `compact_jws` 脱敏） |
| TRST-004 | tester (Windows) | d3a5acc | pass | `m4_trust_tests::trst_004_*`、`m4_keyvault_trust_and_pairing::trst_003_004_*` 与 13 条 `compile_fail` doctest 全绿（`PairedDevices` Watch、并发竞态、RBAC 拒绝、`Goodbye` 断连） |
| PLAT-017 | tester (Windows) | d3a5acc | partial-pass | Windows DPAPI 熵绑定、跨目录/跨用途隔离、`rotate_node_key` 失败保活、`zeroize` 与 `pbData` 清零（静态核查）全绿；`windows_physical_tpm_non_exportable_probe` (`#[ignore]`) 与 macOS 真机受环境限制记 `not-run` |
| PLAT-018 | tester (Windows) | d3a5acc | not-run | 本机为 Windows，无法编译执行 `#[cfg(all(unix, not(target_os = "macos")))]` Linux 用例；已静态核查 `linux_impl`/`plat_018_*` 并实跑 Windows 下优先级解析与 `auri_desktop` CLI 标志解析单测 |
| PLAT-019 | tester (Windows) | d3a5acc | partial-pass | `workspace_dependency_rules`（默认 + `desktop-shell`）、`clippy`、`fmt` 与 `cargo tree --duplicates`（对齐 `deny.toml` 既有 skip 白名单）全部实跑通过；`cargo deny check --locked` 因本机未安装 `cargo-deny` CLI 记 `not-run` |
| PROT-014 | tester (Windows) | d3a5acc | pass | `auriga-contract` 18 项测试实跑全绿（`device_*` 指令与响应、`PairedDevices`、`KeyProtectionLevel`、v1 兼容、`wire_samples.json`、`DeviceAssertion` 脱敏及零新依赖） |
| PROT-015 | tester (Windows) | d3a5acc | pass | `ts_bindings` 零漂移通过，`npm run check:web` 全绿（`contract-types.test.ts` 正反断言、`contract-client-transport.test.ts`、Playwright Chromium+WebKit 16/16） |
| CSTR-008 | tester (Windows) | d3a5acc | pass | `InMemoryControlStore` 16 线程并发与 `SqliteControlStore` 空输入拒写/8 线程混合并发单调性/签名回滚/轮转测试全部通过 |
| DAEM-015 | tester (Windows) | d3a5acc | partial-pass | 禁 `--yes`/`--force`、非交互拒批、小写 `"approve"` 与非法 SPKI 拒写、离线/在线双路径、`auri device revoke --json` 触发 `Goodbye(DeviceRevoked)`、在线重配触发 `Goodbye(RepairingInvalidated)` 与 `--pubkey-b64` 解析在 Windows 全绿；Linux `daemon start` 无密钥环拒启与 `--allow-linux-keyfile-fallback` 子进程分支受 Windows OS 限制未实跑 |
| DAEM-016 | tester (Windows) | d3a5acc | pass | `daem_016_*` 在 Windows 全绿（离线与真实 `auri daemon` 在线 `auri doctor --json` 上报 `trustTamperedCount=1`、真实 `auriga.log` `WARN`、`keys/` 防覆盖、真实 ES256 签名设备同机恢复后验签通过、跨机轮转清零与全链路零密钥泄漏） |

- 未执行项与已知限制：① 本机为 Windows，无 Linux/macOS 真机，`PLAT-018` 记 `not-run`，`PLAT-017` macOS 部分及 `DAEM-015` Linux 无密钥环分支未实跑；② 物理 TPM 2.0 `windows_physical_tpm_non_exportable_probe` (`#[ignore]`) 未实跑；③ 本机未安装 `cargo-deny` CLI，`cargo deny check --locked` 记 `not-run`；④ 独立冷启动 R2（`9069a113`）仅配备只读文件工具，未直接运行命令行，运行期实测以独立 `tester`（`e576c6e7`）与全仓宿主实跑为准。
- 问题关闭依据：原 R1 双视角 `6470bc40`/`fa43ec24` 与独立 `tester` `e576c6e7` 在修复快照 `d3a5acce` 上核销全部 14 项发现为 `closed`；独立冷启动 R2 `9069a113` 裁决出口 ① `passed`（0 blocker, 0 major）。
