# Tasks

## 1. 2A 待审配对请求最小权限角色降级与越权提级拦截实现

- [x] 1.1 WP1 在 `auriga-control-plane`（`domain/trust.rs`、`app/mod.rs`、`m4_trust_tests.rs`、`tests.rs`）落地 `resolve_pairing_granted_role` 单向降级裁决、更新 `finalize_approved_decision` 写入实际授予角色、移除 `pairing_request_decide` 占位保护并补齐控制面单测与中文文档注释；完成判据：`cargo test -p auriga-control-plane --all-targets --all-features --locked` 与 `cargo test -p auriga-control-plane --doc --locked` 全绿，覆盖 `TRST-009` 控制面单测矩阵与更新后的 `PROT-032` 入口前置校验。
- [x] 1.2 WP2 在 `auriga-host`（`device_cli.rs`、`bin/auri.rs`、`tests/m4_remote_gateway_and_tls.rs`）扩展 `auri device approve --request-id <ID>` 可选 `--role <client|notifier>` 在线降级审批（保持 TTY 强确认与越权拦截），并新增真实宿主 Direct TLS 1.3 WSS 端到端集成测试；完成判据：`cargo test -p auriga-host --test m4_remote_gateway_and_tls --locked`、`cargo test -p auriga-host --bin auri --locked`、`cargo test -p auriga-host --test workspace_dependency_rules --locked`、`npm run check:rust` 与 `npm run check:spec` 全绿，确认零 `clients/*` 改动并完成 Red Check 留证。

## 2. 集成验收与交付检视

- [ ] 2.1 WP1 WP2 锁定本地功能分支 `feat/pairing-role-downgrade-b08` 干净集成 `commit SHA`（保持本条为 `- [ ]` 交接），由独立 `tester` 与独立 `reviewer` 针对同一 `commit SHA` 并行验收与检视；完成判据：`TRST-009` 与 `PROT-032`（及 `TRST-006` 回归）通过、零未闭环阻断问题，且完整摘要写入 `plan.md`。

## Workflow follow-up

- 按 `openspec/config.yaml` 归档原子四步在同一本地提交内完成收尾（严禁裸跑 `openspec archive` CLI）：① 将增量 `specs/device-trust/spec.md` 与 `specs/client-protocol/spec.md` 同步合并至 `openspec/specs/` 对应长期规格 → ② 将变更目录移至 `openspec/changes/archive/2026-12-06-pairing-role-downgrade-b08/` 并补齐相对链接层级 → ③ 将 `TRST-009` 合入 `testing/suites/device-trust/tests.md` 并将修订后 `PROT-032` 同步至 `testing/suites/client-protocol/tests.md`（同步更新 `Stable IDs`、`Source definitions` 与四列 `## 需求关联` 表） → ④ 运行 `npm run check:spec` 校验全绿并核对零代码改动后提交归档 commit（不执行 `git push`）。
