//! 远程网关与控制面/本机 Owner 权限面的编译期物理隔离门禁。
//!
//! 为从编译器依赖图根源杜绝远程同源 Web 网关触碰任何本机 Owner 令牌、控制面内部状态或数据库句柄，
//! `auriga-remote-gateway` 在 Cargo 依赖层级上**仅允许依赖纯契约包 `auriga-contract`**，
//! 严禁直接或间接依赖 `auriga-control-plane`、`auriga-host`、`auriga-harness-driver` 或 `auriga-transcript`。
//! 远程连接通道由顶层宿主在装配期通过窄端口注入，且连接范围固定为 `AccessScope::RemoteClient`。

use std::fs;
use std::path::PathBuf;

/// 本 Crate 在 `[dependencies]` 中唯一允许引入的工作区内部 Crate。
const ALLOWED_WORKSPACE_DEPENDENCIES: &[&str] = &["auriga-contract"];

/// 任何依赖段（含 `dependencies`、`dev-dependencies`、`build-dependencies` 及 target 专属段）
/// 都严禁引入的工作区内部 Crate。
const FORBIDDEN_WORKSPACE_DEPENDENCIES: &[&str] = &[
    "auriga-control-plane",
    "auriga-host",
    "auriga-harness-driver",
    "auriga-transcript",
];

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

#[test]
fn manifest_parser_self_check_detects_control_plane_dependency() {
    let sample = r#"
[package]
name = "auriga-remote-gateway"

[dependencies]
auriga-contract.workspace = true
auriga-control-plane.workspace = true

[target.'cfg(windows)'.dev-dependencies]
auriga-host = { workspace = true }
"#;
    let entries = dependency_entries(sample);
    assert_eq!(
        entries,
        vec![
            ("dependencies".to_owned(), "auriga-contract".to_owned()),
            ("dependencies".to_owned(), "auriga-control-plane".to_owned()),
            (
                "target.'cfg(windows)'.dev-dependencies".to_owned(),
                "auriga-host".to_owned()
            ),
        ]
    );
}

#[test]
fn remote_gateway_manifest_physically_isolates_control_plane_and_host() {
    let manifest = fs::read_to_string(manifest_dir().join("Cargo.toml"))
        .unwrap_or_else(|err| panic!("读取 Cargo.toml 失败：{err}"));
    let entries = dependency_entries(&manifest);
    assert!(
        entries.iter().any(|(_, dep)| dep == "auriga-contract"),
        "auriga-remote-gateway 应依赖契约包 auriga-contract，实际解析：{entries:?}"
    );

    let mut violations = Vec::new();
    for (section, dep) in &entries {
        if FORBIDDEN_WORKSPACE_DEPENDENCIES.contains(&dep.as_str()) {
            violations.push(format!(
                "[{section}] 严禁依赖 {dep}（破坏远程网关编译期物理隔离）"
            ));
        } else if dep.starts_with("auriga-")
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
