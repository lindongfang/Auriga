//! 全工作区 Crate 依赖方向与第三方边界门禁（基于 `cargo metadata --offline`，覆盖普通、开发与构建依赖）。
//!
//! 规则：
//! - 每个工作区成员只能直接依赖白名单内的工作区成员；
//! - 远程传输仅在 Node 私有模块中，导入方向由 `node_layer_rules` 守护。
//! - 控制面通过 `node_layer_rules` 隔离，两库互不依赖且不能依赖 Node；
//! - `auriga-platform` 与 `auriga-protocol` 保持零 `tokio`、`rusqlite`、`tracing` 传递依赖；
//! - 除 `auriga-platform` 外，其余工作区成员严禁直接依赖系统调用库 `windows-sys` 或 `libc`。

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::process::Command;
use std::sync::OnceLock;

use serde_json::Value;

/// 工作区成员 → 允许直接依赖的工作区成员（不含自身）。
const RULES: &[(&str, &[&str])] = &[
    ("auriga-protocol", &[]),
    ("auriga-extension", &[]),
    (
        "auriga-desktop",
        &[
            "auriga-protocol",
            "auriga-platform",
            "auriga-client",
            "auriga-node",
        ],
    ),
    (
        "auriga-harness-runtime",
        &[
            "auriga-harness-api",
            "auriga-harness-protocol",
            "auriga-platform",
        ],
    ),
    ("auriga-harness-api", &[]),
    ("auriga-platform", &[]),
    ("auriga-client", &["auriga-protocol", "auriga-platform"]),
    ("auriga-workspace", &["auriga-platform"]),
    ("auriga-harness-protocol", &["auriga-platform"]),
    (
        "auriga-transcript-store",
        &["auriga-protocol", "auriga-platform"],
    ),
    // ADR-0043：控制库不直接依赖平台、宿主或展示库。
    ("auriga-control-store", &["auriga-protocol"]),
    (
        "auriga-node",
        &[
            "auriga-extension",
            "auriga-protocol",
            "auriga-platform",
            "auriga-harness-api",
            "auriga-harness-runtime",
            "auriga-workspace",
            "auriga-control-store",
            "auriga-harness-protocol",
            "auriga-transcript-store",
        ],
    ),
];

/// `auriga-platform` 与 `auriga-protocol` 传递闭包禁止引入的运行时/存储/日志库。
const FORBIDDEN_PURE_CRATE_TRANSITIVE_DEPS: &[&str] = &[
    "tokio",
    "tokio-util",
    "rusqlite",
    "tracing",
    "tracing-subscriber",
];

/// 仅允许 `auriga-platform` 直接依赖的操作系统 FFI 接口库。
const PLATFORM_ONLY_DIRECT_SYS_DEPS: &[&str] = &["windows-sys", "libc"];

struct MetadataGraphs {
    /// 工作区成员名 → 直接依赖的工作区成员名集合。
    workspace_direct: BTreeMap<String, BTreeSet<String>>,
    /// 工作区成员名 → 直接依赖的第三方 Crate 名集合。
    external_direct: BTreeMap<String, BTreeSet<String>>,
    /// 包 ID → 包名。
    id_to_name: BTreeMap<String, String>,
    /// 工作区成员名 → 包 ID。
    member_name_to_id: BTreeMap<String, String>,
    /// 按 `dep_kinds` 过滤后的普通依赖边，同一包同时用于开发和运行时仍计入。
    normal: BTreeMap<String, BTreeSet<String>>,
    /// 含普通、开发与构建依赖的原始图。
    resolve_edges: BTreeMap<String, BTreeSet<String>>,
}

/// 解析当前 Rust 工具链宿主目标三元组，用于离线过滤平台特定条件依赖（其余平台由三平台 CI 并行叠加校验）。
fn host_target_triple() -> String {
    let rustc = option_env!("RUSTC").unwrap_or("rustc");
    let output = Command::new(rustc)
        .arg("-vV")
        .output()
        .unwrap_or_else(|err| panic!("无法执行 rustc -vV 获取宿主目标三元组：{err}"));
    assert!(
        output.status.success(),
        "rustc -vV 执行失败：{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    stdout
        .lines()
        .find_map(|line| line.strip_prefix("host: ").map(str::trim))
        .filter(|s| !s.is_empty())
        .map_or_else(
            || panic!("rustc -vV 输出缺少 host 字段：{stdout}"),
            str::to_owned,
        )
}

/// 读取当前平台完整离线 `cargo metadata`（解析第三方传递图并复用进程内缓存避免锁争用）。
fn load_metadata_graphs() -> &'static MetadataGraphs {
    static CACHE: OnceLock<MetadataGraphs> = OnceLock::new();
    CACHE.get_or_init(compute_metadata_graphs)
}

fn compute_metadata_graphs() -> MetadataGraphs {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.toml");
    let host_triple = host_target_triple();
    let output = Command::new(env!("CARGO"))
        .args([
            "metadata",
            "--all-features",
            "--format-version",
            "1",
            "--locked",
            "--offline",
            "--filter-platform",
            &host_triple,
        ])
        .arg("--manifest-path")
        .arg(&manifest)
        .output()
        .unwrap_or_else(|err| panic!("无法执行 cargo metadata：{err}"));
    assert!(
        output.status.success(),
        "cargo metadata 失败：{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let metadata: Value = serde_json::from_slice(&output.stdout)
        .unwrap_or_else(|err| panic!("cargo metadata 输出不是合法 JSON：{err}"));

    let workspace_member_ids: BTreeSet<String> = metadata["workspace_members"]
        .as_array()
        .unwrap_or_else(|| panic!("cargo metadata 缺少 workspace_members 字段"))
        .iter()
        .filter_map(|v| v.as_str().map(str::to_owned))
        .collect();

    let packages = metadata["packages"]
        .as_array()
        .unwrap_or_else(|| panic!("cargo metadata 缺少 packages 字段"));

    let mut id_to_name = BTreeMap::new();
    let mut member_name_to_id = BTreeMap::new();
    let mut workspace_member_names = BTreeSet::new();

    for pkg in packages {
        let Some(id) = pkg["id"].as_str() else {
            continue;
        };
        let Some(name) = pkg["name"].as_str() else {
            continue;
        };
        id_to_name.insert(id.to_owned(), name.to_owned());
        if workspace_member_ids.contains(id) {
            member_name_to_id.insert(name.to_owned(), id.to_owned());
            workspace_member_names.insert(name.to_owned());
        }
    }

    let mut workspace_direct = BTreeMap::new();
    let mut external_direct = BTreeMap::new();
    for pkg in packages {
        let Some(id) = pkg["id"].as_str() else {
            continue;
        };
        if !workspace_member_ids.contains(id) {
            continue;
        }
        let Some(name) = pkg["name"].as_str() else {
            continue;
        };
        let mut ws_deps = BTreeSet::new();
        let mut ext_deps = BTreeSet::new();
        for dep in pkg["dependencies"].as_array().into_iter().flatten() {
            let Some(dep_name) = dep["name"].as_str() else {
                continue;
            };
            if name == "auriga-node" && dep_name == "auriga-client" {
                assert_eq!(dep["kind"], "dev", "auri 和节点库只允许测试依赖 Client");
                continue;
            }
            check_desktop_transport(name, dep_name, dep);
            if name == "auriga-node" && dep_name == "rusqlite" {
                assert_eq!(dep["kind"], "dev", "SQLite only in tests");
            }
            if dep_name == name && dep["kind"] == "dev" {
                assert_eq!(name, "auriga-node");
                assert_eq!(dep["features"], serde_json::json!(["test-support"]));
                continue;
            }
            if workspace_member_names.contains(dep_name) {
                ws_deps.insert(dep_name.to_owned());
            } else {
                ext_deps.insert(dep_name.to_owned());
            }
        }
        workspace_direct.insert(name.to_owned(), ws_deps);
        external_direct.insert(name.to_owned(), ext_deps);
    }

    let resolve_edges = extract_resolve_edges(&metadata);

    MetadataGraphs {
        workspace_direct,
        external_direct,
        id_to_name,
        member_name_to_id,
        normal: normal_edges(&metadata),
        resolve_edges,
    }
}

fn extract_resolve_edges(metadata: &Value) -> BTreeMap<String, BTreeSet<String>> {
    let mut resolve_edges = BTreeMap::new();
    let nodes = metadata["resolve"]["nodes"]
        .as_array()
        .unwrap_or_else(|| panic!("cargo metadata 缺少 resolve.nodes 字段"));
    for node in nodes {
        let Some(id) = node["id"].as_str() else {
            continue;
        };
        let mut targets = BTreeSet::new();
        for dep in node["deps"].as_array().into_iter().flatten() {
            if let Some(target_id) = dep["pkg"].as_str() {
                targets.insert(target_id.to_owned());
            }
        }
        for dep in node["dependencies"].as_array().into_iter().flatten() {
            if let Some(target_id) = dep.as_str() {
                targets.insert(target_id.to_owned());
            }
        }
        resolve_edges.insert(id.to_owned(), targets);
    }
    resolve_edges
}

/// 计算有向图从 `root` 出发的传递依赖闭包（不含自身）。
fn closure(graph: &BTreeMap<String, BTreeSet<String>>, root: &str) -> BTreeSet<String> {
    let mut seen = BTreeSet::new();
    let mut stack: Vec<&str> = graph
        .get(root)
        .into_iter()
        .flatten()
        .map(String::as_str)
        .collect();
    while let Some(next) = stack.pop() {
        if seen.insert(next.to_owned()) {
            stack.extend(graph.get(next).into_iter().flatten().map(String::as_str));
        }
    }
    seen
}

fn workspace_violations(direct: &BTreeMap<String, BTreeSet<String>>) -> Vec<String> {
    let rules: BTreeMap<&str, BTreeSet<&str>> = RULES
        .iter()
        .map(|(name, allowed)| (*name, allowed.iter().copied().collect()))
        .collect();

    let mut violations = Vec::new();
    for (member, deps) in direct {
        let Some(allowed) = rules.get(member.as_str()) else {
            violations.push(format!(
                "工作区成员 {member} 未在依赖方向规则中登记，请先在 RULES 中声明其允许的依赖"
            ));
            continue;
        };
        for dep in deps {
            if !allowed.contains(dep.as_str()) {
                violations.push(format!("{member} 不得依赖工作区成员 {dep}"));
            }
        }
    }
    for name in rules.keys() {
        if !direct.contains_key(*name) {
            violations.push(format!("规则中的 {name} 已不是工作区成员，请清理过期规则"));
        }
    }
    violations
}

#[test]
fn nsa_001_control_store_rejects_platform() {
    let mut direct = load_metadata_graphs().workspace_direct.clone();
    let deps = direct
        .get_mut("auriga-control-store")
        .expect("控制库工作区成员");
    assert_eq!(deps, &BTreeSet::from([String::from("auriga-protocol")]));
    deps.insert("auriga-platform".to_owned());
    assert_eq!(
        workspace_violations(&direct),
        ["auriga-control-store 不得依赖工作区成员 auriga-platform"]
    );
}

#[test]
fn every_workspace_member_follows_declared_dependency_direction() {
    let violations = workspace_violations(&load_metadata_graphs().workspace_direct);
    assert!(
        violations.is_empty(),
        "工作区依赖方向违规：\n{}",
        violations.join("\n")
    );
}

#[test]
fn control_store_is_independent_of_business_and_transcript_storage() {
    let graphs = load_metadata_graphs();
    for (store, other) in [
        ("auriga-control-store", "auriga-transcript-store"),
        ("auriga-transcript-store", "auriga-control-store"),
    ] {
        let deps = closure(&graphs.workspace_direct, store);
        assert!(!deps.contains(other));
        assert!(!deps.contains("auriga-node"));
    }
}

#[test]
fn client_only_depends_on_protocol_and_platform() {
    assert_eq!(
        closure(&load_metadata_graphs().workspace_direct, "auriga-client"),
        BTreeSet::from(["auriga-platform".to_owned(), "auriga-protocol".to_owned()])
    );
}

#[test]
fn workspace_operations_only_depend_on_platform() {
    let graphs = load_metadata_graphs();
    assert_eq!(
        closure(&graphs.workspace_direct, "auriga-workspace"),
        BTreeSet::from(["auriga-platform".to_owned()])
    );
}

#[test]
fn remote_gateway_is_private_to_node() {
    let graphs = load_metadata_graphs();
    assert!(
        !graphs
            .workspace_direct
            .contains_key("auriga-remote-gateway")
    );
    assert!(!include_str!("../../../Cargo.lock").contains("name = \"auriga-remote-gateway\""));
}

#[test]
fn node_owns_control_layers_without_a_legacy_package() {
    let graphs = load_metadata_graphs();
    assert!(!graphs.workspace_direct.contains_key("auriga-control-plane"));

    assert!(graphs.external_direct["auriga-node"].contains("hpke"));
}

#[test]
fn harness_protocol_depends_only_on_platform_and_never_on_protocol() {
    let graphs = load_metadata_graphs();
    let reachable = closure(&graphs.workspace_direct, "auriga-harness-protocol");
    assert_eq!(
        reachable,
        BTreeSet::from(["auriga-platform".to_owned()]),
        "auriga-harness-protocol 的工作区传递依赖只能是 auriga-platform（严禁依赖 auriga-protocol）"
    );
}

#[test]
fn pure_crates_forbid_async_storage_and_logging_transitive_deps() {
    let graphs = load_metadata_graphs();
    for crate_name in ["auriga-platform", "auriga-protocol"] {
        let pkg_id = graphs
            .member_name_to_id
            .get(crate_name)
            .unwrap_or_else(|| panic!("未找到工作区成员 {crate_name}"));
        let reachable_ids = closure(&graphs.resolve_edges, pkg_id);
        let reachable_names: BTreeSet<&str> = reachable_ids
            .iter()
            .filter_map(|id| graphs.id_to_name.get(id).map(String::as_str))
            .collect();
        for forbidden in FORBIDDEN_PURE_CRATE_TRANSITIVE_DEPS {
            assert!(
                !reachable_names.contains(forbidden),
                "{crate_name} 的传递依赖中禁止出现 {forbidden}"
            );
        }
    }
}

#[test]
fn only_platform_crate_directly_depends_on_os_syscall_crates() {
    let graphs = load_metadata_graphs();
    for (member, ext_deps) in &graphs.external_direct {
        if member == "auriga-platform" {
            continue;
        }
        for forbidden in PLATFORM_ONLY_DIRECT_SYS_DEPS {
            assert!(
                !ext_deps.contains(*forbidden),
                "除 auriga-platform 外，工作区成员 {member} 不得直接依赖系统调用库 {forbidden}"
            );
        }
    }
}

#[test]
fn default_headless_auri_has_zero_gui_dependencies() {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.toml");
    let output = Command::new(env!("CARGO"))
        .args([
            "tree",
            "--locked",
            "--offline",
            "-p",
            "auriga-node",
            "--no-default-features",
            "--edges",
            "normal",
            "--prefix",
            "none",
            "--format",
            "{p}",
        ])
        .arg("--manifest-path")
        .arg(&manifest)
        .output()
        .unwrap_or_else(|err| panic!("无法执行 cargo tree 检查无头 auri 依赖：{err}"));
    assert!(
        output.status.success(),
        "cargo tree 检查 auri 失败：{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    let packages: BTreeSet<&str> = stdout
        .lines()
        .filter_map(|line| line.split_whitespace().next())
        .collect();
    for forbidden in ["tauri", "wry", "tao", "webkit2gtk", "gtk", "gtk-sys"] {
        assert!(
            !packages.contains(forbidden),
            "默认无头 auri 二进制严禁传递依赖桌面图形库 {forbidden}"
        );
    }
}

#[test]
fn desktop_shell_runtime_closure_forbids_option_ext_and_build_only_mpl_across_all_six_targets() {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.toml");
    let targets = [
        "x86_64-pc-windows-msvc",
        "aarch64-pc-windows-msvc",
        "x86_64-unknown-linux-gnu",
        "aarch64-unknown-linux-gnu",
        "x86_64-apple-darwin",
        "aarch64-apple-darwin",
    ];
    let forbidden = [
        "option-ext",
        "cssparser",
        "cssparser-macros",
        "dtoa-short",
        "selectors",
    ];

    for target in targets {
        let output = Command::new(env!("CARGO"))
            .args([
                "tree",
                "--locked",
                "--offline",
                "-p",
                "auriga-desktop",
                "--target",
                target,
                "--edges",
                "normal,no-proc-macro",
                "--prefix",
                "none",
                "--format",
                "{p}",
            ])
            .arg("--manifest-path")
            .arg(&manifest)
            .output()
            .unwrap_or_else(|err| panic!("无法为目标 {target} 执行 cargo tree：{err}"));
        assert!(
            output.status.success(),
            "目标 {target} 执行 cargo tree 失败：{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let stdout = String::from_utf8_lossy(&output.stdout);
        let runtime_packages: BTreeSet<&str> = stdout
            .lines()
            .filter_map(|line| line.split_whitespace().next())
            .collect();
        for pkg in forbidden {
            assert!(
                !runtime_packages.contains(pkg),
                "桌面目标 {target} 的运行时正常非宏闭包严禁包含 {pkg}"
            );
        }
    }
}

#[test]
fn independent_driver_api_shares_host_types() {
    use auriga_node::test_support::harness_adapter::{
        descriptor::NativeLifecycle, spi::DriverTrack,
    };
    let track: DriverTrack = auriga_harness_api::DriverTrack::default();
    let lifecycle: NativeLifecycle = auriga_harness_api::NativeLifecycle::default();
    assert_eq!(track, DriverTrack::StandardAcp);
    assert_eq!(lifecycle, NativeLifecycle::SessionProcess);
    assert!(
        closure(
            &load_metadata_graphs().workspace_direct,
            "auriga-harness-api"
        )
        .is_empty()
    );
}

fn verify_transcript_features(tree: &str, expected: bool) {
    let rows: Vec<_> = tree
        .lines()
        .filter(|line| line.starts_with("auriga-transcript-store "))
        .collect();
    assert_eq!(!rows.is_empty(), expected);
    assert!(rows.iter().all(|row| !row.contains("test-support")));
}

#[test]
fn production_node_excludes_transcript_test_controls() {
    let output = Command::new("cargo")
        .args([
            "tree",
            "--locked",
            "--offline",
            "-p",
            "auriga-node",
            "--edges",
            "normal",
            "--prefix",
            "none",
            "--format",
            "{p} {f}",
        ])
        .output()
        .expect("cargo tree");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    verify_transcript_features(&String::from_utf8_lossy(&output.stdout), true);
}

#[test]
fn desktop_only_embeds_a_node_when_requested() {
    for embedded in [false, true] {
        let mut cmd = Command::new("cargo");
        cmd.args([
            "tree",
            "--locked",
            "--offline",
            "-p",
            "auriga-desktop",
            "--edges",
            "normal",
            "--prefix",
            "none",
            "--format",
            "{p} {f}",
        ]);
        if embedded {
            cmd.args(["--features", "in-process"]);
        }
        let output = cmd.output().expect("cargo tree");
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let text = String::from_utf8_lossy(&output.stdout);
        let nodes: Vec<_> = text
            .lines()
            .filter(|line| line.starts_with("auriga-node "))
            .collect();
        assert_eq!(!nodes.is_empty(), embedded);
        assert!(nodes.iter().all(|line| !line.contains("test-support")));
        verify_transcript_features(&text, embedded);
        if !embedded {
            for line in text.lines().filter(|l| l.starts_with("auriga-")) {
                assert!(
                    matches!(
                        line.split_whitespace().next(),
                        Some(
                            "auriga-desktop"
                                | "auriga-platform"
                                | "auriga-protocol"
                                | "auriga-client"
                        )
                    ),
                    "{line}"
                );
            }
        }
    }
}

#[test]
fn extension_sdk_has_no_runtime_or_host_dependencies() {
    let output = Command::new("cargo")
        .args([
            "tree",
            "--offline",
            "--locked",
            "-p",
            "auriga-extension",
            "--edges",
            "normal,build",
            "--prefix",
            "none",
        ])
        .output()
        .expect("cargo tree");
    assert!(output.status.success());
    let tree = String::from_utf8(output.stdout).unwrap();
    assert!(tree.starts_with("auriga-extension "));
    assert_eq!(tree.lines().count(), 1, "{tree}");
}

#[test]
fn platform_sources_keep_host_and_protocol_policy_out() {
    let mut dirs = vec![PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../platform/src")];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(dir).expect("platform source") {
            let path = entry.expect("entry").path();
            if path.is_dir() {
                dirs.push(path);
                continue;
            }
            if path.extension().is_none_or(|ext| ext != "rs") {
                continue;
            }
            let source = std::fs::read_to_string(&path).expect("read platform source");
            for marker in [
                "HostPaths",
                "control.db",
                "transcript.db",
                "join(\"blobs\")",
                "sign_jws_es256",
                "auriga-device+jwt",
                "format_fingerprint_grouped",
                "ExternalAuthUrl",
                "validate_external_auth_url",
                "display_origin",
                "probe_git_repo",
                "create_git_worktree",
                "GIT_TERMINAL_PROMPT",
                "\"worktree\"",
            ] {
                assert!(
                    !source.contains(marker),
                    "{} contains upper-layer marker {marker}",
                    path.display()
                );
            }
        }
    }
}

fn normal_edges(metadata: &Value) -> BTreeMap<String, BTreeSet<String>> {
    metadata["resolve"]["nodes"]
        .as_array()
        .expect("resolved packages")
        .iter()
        .map(|node| {
            let id = node["id"].as_str().expect("package ID");
            let edges = node["deps"]
                .as_array()
                .expect("resolved edges")
                .iter()
                .filter(|dep| {
                    dep["dep_kinds"]
                        .as_array()
                        .expect("edge kinds")
                        .iter()
                        .any(|k| k["kind"].is_null())
                })
                .map(|dep| dep["pkg"].as_str().expect("target ID").to_owned())
                .collect();
            (id.to_owned(), edges)
        })
        .collect()
}

#[test]
fn production_client_and_node_are_independent() {
    let g = load_metadata_graphs();
    for (from, deny) in [
        ("auriga-node", &["auriga-client"][..]),
        (
            "auriga-client",
            &[
                "auriga-node",
                "auriga-control-store",
                "auriga-transcript-store",
            ][..],
        ),
    ] {
        let reachable = closure(&g.normal, &g.member_name_to_id[from]);
        for target in deny {
            assert!(
                !reachable.contains(&g.member_name_to_id[*target]),
                "{from} → {target} via normal dependencies"
            );
        }
    }
}

#[test]
fn production_graph_keeps_normal_edges_under_aliases_and_feature_unification() {
    for (from, to) in [
        ("auriga-node", "auriga-client"),
        ("auriga-client", "auriga-node"),
        ("auriga-client", "auriga-control-store"),
        ("auriga-client", "auriga-transcript-store"),
    ] {
        for direct in [false, true] {
            let first = if direct { to } else { "intermediate" };
            let graph = normal_edges(&serde_json::json!({"resolve":{"nodes":[
                {"id":from,"deps":[
                  {"name":"renamed","pkg":first,"dep_kinds":[{"kind":"dev"},{"kind":null,"target":"cfg(windows)"}]},
                  {"name":"fixture","pkg":"dev-only","dep_kinds":[{"kind":"dev"}]},
                  {"name":"build","pkg":"build-only","dep_kinds":[{"kind":"build"}]}
                ]},
                {"id":"intermediate","deps":[{"pkg":to,"dep_kinds":[{"kind":null}]}]}
            ]}}));
            let reachable = closure(&graph, from);
            assert!(reachable.contains(to));
            assert!(!reachable.contains("dev-only") && !reachable.contains("build-only"));
        }
    }
}

fn check_desktop_transport(name: &str, dep_name: &str, dep: &Value) {
    if name == "auriga-desktop"
        && matches!(
            dep_name,
            "hyper"
                | "hyper-util"
                | "http-body-util"
                | "rustls"
                | "tokio-rustls"
                | "tokio-tungstenite"
                | "tungstenite"
                | "rustls-pki-types"
                | "ring"
        )
    {
        assert_eq!(dep["kind"], "dev", "桌面须经 Client 访问远程传输");
    }
}
