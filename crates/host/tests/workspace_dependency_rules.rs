//! 全工作区 Crate 依赖方向门禁（基于 `cargo metadata`，覆盖普通、开发与构建依赖）。
//!
//! 规则：
//! - 每个工作区成员只能直接依赖白名单内的工作区成员；新增成员（如 Milestone 1 的 `auriga-platform`）
//!   必须先在 [`RULES`] 登记方向，否则本测试失败；
//! - `auriga-remote-gateway` 的工作区传递闭包只能是 `auriga-contract`，从依赖图根源杜绝远程网关触碰控制面、
//!   本机 Owner 令牌、平台原语或数据库句柄；
//! - `auriga-control-plane` 与 `auriga-transcript` 互不依赖，二者经 `auriga-host` 适配的端口装配。

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::process::Command;

use serde_json::Value;

/// 工作区成员 → 允许直接依赖的工作区成员（不含自身）。
const RULES: &[(&str, &[&str])] = &[
    ("auriga-contract", &[]),
    // 过渡依赖：Milestone 1 迁入 ACP 协议栈时移除，下行驱动不得反向依赖上行契约。
    ("auriga-harness-driver", &["auriga-contract"]),
    ("auriga-transcript", &["auriga-contract"]),
    ("auriga-control-plane", &["auriga-contract"]),
    ("auriga-remote-gateway", &["auriga-contract"]),
    (
        "auriga-host",
        &[
            "auriga-contract",
            "auriga-harness-driver",
            "auriga-transcript",
            "auriga-control-plane",
            "auriga-remote-gateway",
        ],
    ),
];

/// 读取工作区成员及其直接依赖的工作区成员（不解析第三方依赖，不访问网络）。
fn workspace_graph() -> BTreeMap<String, BTreeSet<String>> {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../Cargo.toml");
    let output = Command::new(env!("CARGO"))
        .args([
            "metadata",
            "--format-version",
            "1",
            "--no-deps",
            "--offline",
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
    let packages = metadata["packages"]
        .as_array()
        .unwrap_or_else(|| panic!("cargo metadata 缺少 packages 字段"));

    let members: BTreeSet<String> = packages
        .iter()
        .filter_map(|pkg| pkg["name"].as_str().map(str::to_owned))
        .collect();
    packages
        .iter()
        .filter_map(|pkg| {
            let name = pkg["name"].as_str()?.to_owned();
            let deps = pkg["dependencies"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|dep| dep["name"].as_str())
                .filter(|dep| members.contains(*dep))
                .map(str::to_owned)
                .collect();
            Some((name, deps))
        })
        .collect()
}

/// 计算成员的工作区传递依赖闭包（不含自身）。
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

#[test]
fn every_workspace_member_follows_declared_dependency_direction() {
    let graph = workspace_graph();
    let rules: BTreeMap<&str, BTreeSet<&str>> = RULES
        .iter()
        .map(|(name, allowed)| (*name, allowed.iter().copied().collect()))
        .collect();

    let mut violations = Vec::new();
    for (member, deps) in &graph {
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
        if !graph.contains_key(*name) {
            violations.push(format!("规则中的 {name} 已不是工作区成员，请清理过期规则"));
        }
    }
    assert!(
        violations.is_empty(),
        "工作区依赖方向违规：\n{}",
        violations.join("\n")
    );
}

#[test]
fn remote_gateway_transitively_depends_only_on_contract() {
    let graph = workspace_graph();
    let reachable = closure(&graph, "auriga-remote-gateway");
    assert_eq!(
        reachable,
        BTreeSet::from(["auriga-contract".to_owned()]),
        "auriga-remote-gateway 的工作区传递依赖只能是 auriga-contract"
    );
}

#[test]
fn control_plane_and_transcript_never_depend_on_each_other() {
    let graph = workspace_graph();
    assert!(!closure(&graph, "auriga-control-plane").contains("auriga-transcript"));
    assert!(!closure(&graph, "auriga-control-plane").contains("auriga-harness-driver"));
    assert!(!closure(&graph, "auriga-transcript").contains("auriga-control-plane"));
    for upper in ["auriga-host", "auriga-remote-gateway"] {
        assert!(
            !closure(&graph, "auriga-control-plane").contains(upper),
            "auriga-control-plane 不得依赖上层 {upper}"
        );
    }
}
