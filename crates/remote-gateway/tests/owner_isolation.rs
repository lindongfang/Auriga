//! 远程协议网关与控制面/本机 Owner 权限面的编译期物理隔离门禁。
//!
//! 为从编译器依赖图根源杜绝免配证书远程网关触碰任何本机 Owner 令牌、控制面内部状态、底层平台原语或数据库句柄，
//! `remote-gateway` 在 Cargo 依赖层级上**仅允许依赖纯契约包 `contract`**，
//! 严禁直接或间接依赖 `control-plane`、`host`、`platform`、`harness-driver` 或 `transcript`。

use std::fs;
use std::path::PathBuf;

/// 本 Crate 在任何依赖段中唯一允许引入的工作区内部 Crate。
const ALLOWED_WORKSPACE_DEPENDENCIES: &[&str] = &["contract"];

/// 当前工作区已存在且严禁引入的内部 Crate（Milestone 1 新增 `platform` 等新成员后亦由全量工作区闭包自动拦截）。
const CORE_FORBIDDEN_WORKSPACE_DEPENDENCIES: &[&str] =
    &["control-plane", "host", "harness-driver", "transcript"];

fn manifest_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

/// 解析 `Cargo.toml` 中所有依赖段的依赖名，返回 `(段名, 依赖名)` 列表。
fn dependency_entries(manifest: &str) -> Vec<(String, String)> {
    let mut entries = Vec::new();
    let mut section = String::new();
    for raw in manifest.lines() {
        let line = raw.split('#').next().unwrap_or_default().trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') {
            line.trim_matches(|c| c == '[' || c == ']')
                .trim()
                .clone_into(&mut section);
            continue;
        }
        if !section.ends_with("dependencies") {
            continue;
        }
        let key = line
            .split(['=', '.'])
            .next()
            .unwrap_or_default()
            .trim()
            .trim_matches('"');
        if !key.is_empty() {
            entries.push((section.clone(), key.to_owned()));
        }
    }
    entries
}

/// 解析工作区根 `Cargo.toml` 的 `[workspace.dependencies]` 段，返回以本地 `path` 引入的工作区内部 Crate 名。
fn workspace_path_dependencies(root_manifest: &str) -> Vec<String> {
    let mut members = Vec::new();
    let mut in_section = false;
    for raw in root_manifest.lines() {
        let line = raw.split('#').next().unwrap_or_default().trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with('[') {
            in_section = line == "[workspace.dependencies]";
            continue;
        }
        if !in_section || !line.contains("path") {
            continue;
        }
        let key = line
            .split(['=', '.'])
            .next()
            .unwrap_or_default()
            .trim()
            .trim_matches('"');
        if !key.is_empty() {
            members.push(key.to_owned());
        }
    }
    members
}

#[test]
fn workspace_parser_self_check_collects_path_dependencies() {
    let sample = r#"
[workspace.dependencies]
contract = { path = "crates/contract" }
platform = { path = "crates/platform" }
host = { path = "crates/host" }
serde = "1"

[workspace.lints.rust]
unsafe_op_in_unsafe_fn = "deny"
"#;
    assert_eq!(
        workspace_path_dependencies(sample),
        vec![
            "contract".to_owned(),
            "platform".to_owned(),
            "host".to_owned()
        ]
    );
}

#[test]
fn manifest_parser_self_check_detects_control_plane_and_platform_dependencies() {
    let sample = r#"
[package]
name = "remote-gateway"

[dependencies]
contract.workspace = true
control-plane.workspace = true
platform.workspace = true

[target.'cfg(windows)'.dev-dependencies]
host = { workspace = true }
"#;
    let entries = dependency_entries(sample);
    assert_eq!(
        entries,
        vec![
            ("dependencies".to_owned(), "contract".to_owned()),
            ("dependencies".to_owned(), "control-plane".to_owned()),
            ("dependencies".to_owned(), "platform".to_owned()),
            (
                "target.'cfg(windows)'.dev-dependencies".to_owned(),
                "host".to_owned()
            ),
        ]
    );
}

#[test]
fn remote_gateway_manifest_physically_isolates_all_non_contract_workspace_crates() {
    let manifest = fs::read_to_string(manifest_dir().join("Cargo.toml"))
        .unwrap_or_else(|err| panic!("读取 Cargo.toml 失败：{err}"));
    let entries = dependency_entries(&manifest);
    let root_manifest = fs::read_to_string(manifest_dir().join("../../Cargo.toml"))
        .unwrap_or_else(|err| panic!("读取工作区根 Cargo.toml 失败：{err}"));
    let workspace_members = workspace_path_dependencies(&root_manifest);
    for forbidden in CORE_FORBIDDEN_WORKSPACE_DEPENDENCIES {
        assert!(
            workspace_members.iter().any(|m| m == forbidden),
            "核心禁用名单中的 {forbidden} 未在工作区根 Cargo.toml 中声明，门禁名单可能已过期：{workspace_members:?}"
        );
    }
    assert!(
        entries.iter().any(|(_, dep)| dep == "contract"),
        "remote-gateway 应依赖契约包 contract，实际解析：{entries:?}"
    );

    let mut violations = Vec::new();
    for (section, dep) in &entries {
        if workspace_members.contains(dep)
            && !ALLOWED_WORKSPACE_DEPENDENCIES.contains(&dep.as_str())
        {
            violations.push(format!(
                "[{section}] 严禁依赖工作区内部包 {dep}（破坏远程协议网关编译期物理隔离）"
            ));
        }
    }
    assert!(
        violations.is_empty(),
        "远程网关 Cargo 依赖图违反编译期物理隔离：\n{}",
        violations.join("\n")
    );
}
