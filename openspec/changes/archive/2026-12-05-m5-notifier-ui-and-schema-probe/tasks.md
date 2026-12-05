# Tasks

## 1. 公开协议 JSON Schema 单一真源导出与合规门禁（WP1）

- [x] 1.1 WP1 在根 `Cargo.toml`、`Cargo.lock`、`deny.toml` 与 `crates/contract/Cargo.toml` 中按最小特性仅于 `[dev-dependencies]` 接入 `schemars = "1.2.3"`（`default-features = false, features = ["derive", "std"]`），保持 `auriga-contract` 生产 `[dependencies]` 与 `auriga-remote-gateway` 零新增外部依赖；完成判据：`workspace_dependency_rules` 与 `cargo deny --locked check -s` 全部通过
- [x] 1.2 WP1 在 `crates/contract/src/lib.rs` 为公开协议顶层入口及共享类型挂载 `#[cfg_attr(test, derive(schemars::JsonSchema))]`，生成 `schemas/protocol/v1/auriga-protocol.v1.schema.json` 与编写 `schemas/protocol/v1/README.md`，并在契约单元测试落地 `AURIGA_UPDATE_JSON_SCHEMA` 双模式逐字零漂移校验及 `v1/wire_samples.json` 覆盖核验；完成判据：`cargo test -p auriga-contract --locked`（默认严格模式及 `ts_bindings`）全绿

## 2. M5-1 加固与本地模拟协议探针宿主 `auri probe`（WP2）

- [x] 2.1 WP2 完成 M5-1 R1 两项加固与对应单元测试：在 `crates/control-plane/src/domain/session_hub.rs` 的排队出队 `dispatch_prompt_now` 失败分支同步清空剩余 `queued_prompts`、调用 `attention.transition_session_failed` 与状态广播并补单测，并在 `crates/control-plane/src/ports/control_store.rs` 为 `PushTargetRecord` 实现自定义脱敏 `Debug`（隐匿 `push_target_id`、`hpke_public_key_b64`、`record_signature`）；完成判据：`cargo test -p auriga-control-plane --locked` 全绿
- [x] 2.2 WP2 新增 `crates/host/src/probe_harness.rs` 并联动 `crates/host/src/{lib.rs,logging.rs,runtime.rs,bin/auri.rs}`，落地进程内零 AI 凭据/零外部二进制确定性 `ProbeHarnessPort`（含 `560` 帧超回放环 `[PROBE_LAG]` 剧本）、`HeadlessHostConfig.probe_harness` 手动脱敏 `Debug` 与空 `LoginEnvProvider` 注入、`RotatingLogWriter::close_and_disable` 句柄释放接口及 `auri probe` 隔离 CLI 子命令（`--listen` 回环防护、`--allow-non-loopback`、自动临时目录建删、硬件开关禁用、`stdout` 脱敏就绪 JSON、5 类剧本与五步停机回收）；完成判据：`cargo test -p auriga-host --lib --bins --locked` 全绿

## 3. 桌面工作台 `RemoteNotifier` 审批治理与推送绑定摘要 UI（WP3）

- [x] 3.1 WP3 在 `clients/apps/desktop-workbench/src/workbench/{pairing-helpers.ts,HostOpsPanel.tsx}`（及按需 `styles/tokens.css`）落地待审 `notifier`/`client` 角色区分与中继受限作用域警示、确认审批弹窗角色提示、已配对设备推送绑定脱敏摘要（`boundPushTargetCount` 与 `pushTargetConfigured`/`pushBindingNotifierId`，零泄露公钥/完整 `pt_*`）、角色统计栏与分级撤销确认弹窗及 `remote_client`/`remote_notifier` 视图隔离；同步在 `clients/tests/` 增补 Vitest 单测与 `WKBN-017` Playwright `chromium` + `webkit` 双内核用例（含 `390×600` 窄视口）；完成判据：`npm run check:web` 全绿（含 `check:static`、`test:unit`、`vite build` 与 100% 双内核 `test:e2e` 含 `desktop-smoke.spec.ts` 零退化）

## 4. 三方跨端联调总验收、架构收官与全仓验证（WP4）

- [x] 4.1 WP4 新增 `crates/host/tests/m5_probe_and_cross_client_e2e.rs`（`DAEM-028`、`DAEM-029`：覆盖 `auri probe` 隔离启动/非回环拒斥/5 剧本/停机清目录，以及 `LocalOwner` + `RemoteClient` + `RemoteNotifier` 三方同连免顶号、并发抢批 `alert -> silent`、真实 HPKE 私钥解密验真、`[PROBE_LAG]` 恢复、`[PROBE_FAIL]` `alert`、设备撤销断连与全目录日志脱敏扫描），在 `docs/architecture/decisions.md` 顺延登记 `ADR-0025` 并同步 `docs/dependencies.md`、`docs/architecture/protocol.md`、`docs/roadmap.md`（标记 Milestone 5 收官）与 `README.md`；完成判据：`npm run check`、`npm run build:rust` 与 `cargo deny --locked check -s` 全部 exit 0 并提交本地受测集成 `commit SHA`

## 5. 集成交付门禁与原子归档收尾（WP5）

- [x] 5.1 WP5 锁定本地功能分支受测集成 `commit SHA`，交独立 `tester` 与独立双视角 `reviewer` 并行完成交付验收与靶向检视，实现阻断问题闭环并将实测结果摘要回填至 `plan.md`；完成判据：`PROT-024`、`DAEM-028`、`DAEM-029`、`WKBN-017` 全部通过且门禁均标 `passed`

## Workflow follow-up

- 按 `openspec/config.yaml` 归档原子四步在同一本地提交内完成收尾（严禁在本节使用 `- [ ]` / `- [x]` 或裸跑 `openspec archive`）：① 将 3 份增量规格合并同步至 `openspec/specs/{client-protocol,host-daemon,desktop-workbench}/spec.md` → ② 将变更目录移至 `openspec/changes/archive/YYYY-MM-DD-m5-notifier-ui-and-schema-probe/` 并修正相对链接层级与外部引用 → ③ 按单一主归属能力将 `PROT-024`、`DAEM-028`、`DAEM-029`、`WKBN-017` 合并至 `testing/suites/{client-protocol,host-daemon,desktop-workbench}/tests.md`，按归档日期升序追加 `Source definitions:` 与更新四列 `## 需求关联` 表 → ④ 运行 `npm run check:spec` 与全仓适用验证确保全绿后推送开 PR 合并。
