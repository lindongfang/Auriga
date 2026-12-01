//! 远程网关与控制面/本机 Owner 权限面的编译期物理隔离门禁。
//!
//! 为从编译器依赖图根源杜绝远程同源 Web 网关触碰任何本机 Owner 令牌、控制面内部状态或数据库句柄，
//! `remote-gateway` 在 Cargo 依赖层级上**仅允许依赖纯契约包 `contract`**，
//! 严禁直接或间接依赖 `control-plane`、`host`、`harness-driver` 或 `transcript`。
//! 远程连接通道由顶层宿主在装配期通过窄端口注入，且连接范围固定为 `AccessScope::RemoteClient`。

use std::fs;
use std::path::PathBuf;

/// 本 Crate 在 `[dependencies]` 中唯一允许引入的工作区内部 Crate。
const ALLOWED_WORKSPACE_DEPENDENCIES: &[&str] = &["contract"];

/// 任何依赖段（含 `dependencies`、`dev-dependencies`、`build-dependencies` 及 target 专属段）
/// 都严禁引入的工作区内部 Crate。
const FORBIDDEN_WORKSPACE_DEPENDENCIES: &[&str] =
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
///
/// 工作区 Crate 名不再携带统一前缀，因此以根清单中的 `path` 依赖声明作为“工作区内部依赖”的唯一识别依据。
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
host = { path = "crates/host" }
serde = "1"

[workspace.lints.rust]
unsafe_op_in_unsafe_fn = "deny"
"#;
    assert_eq!(
        workspace_path_dependencies(sample),
        vec!["contract".to_owned(), "host".to_owned()]
    );
}

#[test]
fn manifest_parser_self_check_detects_control_plane_dependency() {
    let sample = r#"
[package]
name = "remote-gateway"

[dependencies]
contract.workspace = true
control-plane.workspace = true

[target.'cfg(windows)'.dev-dependencies]
host = { workspace = true }
"#;
    let entries = dependency_entries(sample);
    assert_eq!(
        entries,
        vec![
            ("dependencies".to_owned(), "contract".to_owned()),
            ("dependencies".to_owned(), "control-plane".to_owned()),
            (
                "target.'cfg(windows)'.dev-dependencies".to_owned(),
                "host".to_owned()
            ),
        ]
    );
}

#[test]
fn remote_gateway_manifest_physically_isolates_control_plane_and_host() {
    let manifest = fs::read_to_string(manifest_dir().join("Cargo.toml"))
        .unwrap_or_else(|err| panic!("读取 Cargo.toml 失败：{err}"));
    let entries = dependency_entries(&manifest);
    let root_manifest = fs::read_to_string(manifest_dir().join("../../Cargo.toml"))
        .unwrap_or_else(|err| panic!("读取工作区根 Cargo.toml 失败：{err}"));
    let workspace_members = workspace_path_dependencies(&root_manifest);
    for forbidden in FORBIDDEN_WORKSPACE_DEPENDENCIES {
        assert!(
            workspace_members.iter().any(|m| m == forbidden),
            "禁用名单中的 {forbidden} 未在工作区根 Cargo.toml 中声明，门禁名单可能已过期：{workspace_members:?}"
        );
    }
    assert!(
        entries.iter().any(|(_, dep)| dep == "contract"),
        "remote-gateway 应依赖契约包 contract，实际解析：{entries:?}"
    );

    let mut violations = Vec::new();
    for (section, dep) in &entries {
        if FORBIDDEN_WORKSPACE_DEPENDENCIES.contains(&dep.as_str()) {
            violations.push(format!(
                "[{section}] 严禁依赖 {dep}（破坏远程网关编译期物理隔离）"
            ));
        } else if workspace_members.contains(dep)
            && !ALLOWED_WORKSPACE_DEPENDENCIES.contains(&dep.as_str())
        {
            violations.push(format!("[{section}] 未准入的工作区内部依赖 {dep}"));
        }
    }
    assert!(
        violations.is_empty(),
        "远程网关 Cargo 依赖图违反编译期物理隔离：\n{}",
        violations.join("\n")
    );
}
