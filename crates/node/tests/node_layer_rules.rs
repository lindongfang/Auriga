//! 按真实模块声明检查生产源码。所有特性分支都参与，只有显式 cfg(test) 是单测。
use serde_json::Value;
use std::path::{Path, PathBuf};
use syn::{
    Attribute, Item, UseTree,
    visit::{self, Visit},
};

const NETWORK: &[&str] = &[
    "http",
    "der",
    "ring",
    "hyper",
    "hyper_util",
    "http_body_util",
    "rustls",
    "rustls_pki_types",
    "tokio_rustls",
    "rcgen",
    "tokio_tungstenite",
    "tungstenite",
];
const BUSINESS: &[&str] = &["ingress", "app", "domain", "ports"];

fn name(id: &syn::Ident) -> String {
    id.to_string().trim_start_matches("r#").to_owned()
}

fn violation(layer: &str, path: &str) -> Option<&'static str> {
    let layer = layer.strip_prefix("internal::").unwrap_or(layer);
    let root = layer.split("::").next()?;
    let remote = layer == "transport::remote" || layer.starts_with("transport::remote::");
    let transport = remote || root == "transport";
    let business = BUSINESS.contains(&root);
    let parts: Vec<_> = path.split("::").collect();
    let first = parts[0];
    if first == "rusqlite" {
        return Some("sqlite");
    }
    if NETWORK.contains(&first) && !remote {
        return Some("network");
    }
    if first == "hpke" && !matches!(layer, "domain::trust" | "domain::hpke_digest") {
        return Some("hpke");
    }
    if first == "hpke" {
        let public_key = matches!(
            path,
            "hpke::Kem"
                | "hpke::Kem::PublicKey::from_bytes"
                | "hpke::Deserializable"
                | "hpke::kem::DhP256HkdfSha256"
        );
        let sender = layer == "domain::hpke_digest"
            && matches!(
                path,
                "hpke::OpModeS"
                    | "hpke::Serializable"
                    | "hpke::aead::ChaCha20Poly1305"
                    | "hpke::kdf::HkdfSha256"
                    | "hpke::single_shot_seal"
            );
        if !(public_key || sender) {
            return Some("hpke-scope");
        }
    }
    if let Some(rule) = direction(layer, &parts) {
        return Some(rule);
    }
    if let Some(rule) = gateway_scope(layer, remote, first, &parts) {
        return Some(rule);
    }
    if !(transport || business) {
        return None;
    }
    if matches!(
        first,
        "auriga_control_store"
            | "auriga_transcript_store"
            | "auriga_harness_runtime"
            | "auriga_harness_api"
            | "auriga_harness_protocol"
            | "auriga_workspace"
            | "auriga_extension"
            | "auriga_remote_gateway"
            | "auriga_control_plane"
    ) {
        return Some("implementation");
    }
    if first == "auriga_platform"
        && !(layer == "transport::local" && path == "auriga_platform::ipc::LocalOwnerStream")
    {
        return Some("platform");
    }
    if matches!(first, "std" | "tokio")
        && matches!(parts.get(1).copied(), None | Some("fs" | "*" | "self"))
    {
        return Some("filesystem");
    }
    if path.contains("::")
        && (transport || business)
        && matches!(
            first,
            "adapters"
                | "runtime"
                | "test_support"
                | "control_store"
                | "snapshot_adapter"
                | "keyvault_adapter"
                | "remote_gateway_adapter"
                | "management"
        )
    {
        return Some("adapter");
    }
    None
}

fn gateway_scope(layer: &str, remote: bool, first: &str, parts: &[&str]) -> Option<&'static str> {
    if layer == "adapters::gateway_manager"
        && parts.iter().any(|p| {
            matches!(
                *p,
                "ControlPlaneApp"
                    | "TrustGate"
                    | "ConnectionGrant"
                    | "control_store"
                    | "snapshot_adapter"
                    | "auriga_control_store"
                    | "auriga_transcript_store"
                    | "app"
                    | "domain"
                    | "ingress"
                    | "bind_runtime"
                    | "HostRemoteBackend"
            )
        })
    {
        return Some("manager");
    }
    if remote
        && first.starts_with("auriga_")
        && first != "auriga_protocol"
        && first != "auriga_platform"
    {
        return Some("implementation");
    }
    if remote
        && parts.iter().any(|s| {
            matches!(
                *s,
                "ControlPlaneApp"
                    | "TrustGate"
                    | "ConnectionGrant"
                    | "HeadlessHost"
                    | "RemoteGatewayPort"
                    | "HostRemoteGatewayController"
                    | "gateway_manager"
                    | "RemoteEnableRequest"
                    | "PlatformSigningKey"
            )
        })
    {
        return Some("authority");
    }
    None
}

fn direction(layer: &str, parts: &[&str]) -> Option<&'static str> {
    let first = parts[0];
    let root = layer.split("::").next()?;
    if BUSINESS.contains(&first)
        && (root == "transport"
            || BUSINESS.iter().position(|l| *l == first) < BUSINESS.iter().position(|l| *l == root))
    {
        return Some("direction");
    }
    if matches!(first, "crate" | "super" | "self" | "internal") {
        let mut target: Vec<_> = layer.split("::").collect();
        let mut iter = parts.iter().copied().peekable();
        while let Some(seg) = iter.peek() {
            match *seg {
                "crate" | "internal" => target.clear(),
                "super" => {
                    target.pop();
                }
                "self" => {}
                _ => break,
            }
            iter.next();
        }
        target.extend(iter);
        let to = target.first().copied().unwrap_or("");
        if root == "transport"
            && (to != "transport" || target.get(1).copied() != layer.split("::").nth(1))
        {
            return Some("transport");
        }
        if BUSINESS.contains(&root)
            && (BUSINESS.iter().position(|l| *l == to) < BUSINESS.iter().position(|l| *l == root))
        {
            return Some("direction");
        }
    }

    None
}

#[derive(Default)]
struct Audit {
    node: bool,
    exporting: bool,
    layer: String,
    dir: PathBuf,
    path_base: PathBuf,
    failures: Vec<String>,
    visited: Vec<String>,
}

impl Audit {
    fn scan(&mut self, file: &Path, dir: PathBuf) {
        let source =
            std::fs::read_to_string(file).unwrap_or_else(|e| panic!("{}: {e}", file.display()));
        let old = std::mem::replace(&mut self.dir, dir);
        let old_base = std::mem::replace(
            &mut self.path_base,
            file.parent().expect("parent").to_owned(),
        );
        self.visited.push(self.layer.clone());
        self.visit_file(
            &syn::parse_file(&source).unwrap_or_else(|e| panic!("{}: {e}", file.display())),
        );
        self.dir = old;
        self.path_base = old_base;
    }

    fn check(&mut self, path: &str) {
        if self.layer == "test_support"
            && path.split("::").any(|p| {
                matches!(
                    p,
                    "*" | "TrustGate"
                        | "ControlPlaneApp"
                        | "mint_verified_tokens_for_test"
                        | "adapters"
                        | "transport"
                )
            })
        {
            self.failures.push(format!("test export: {path}"));
        }
        let first = path.split("::").next().unwrap_or("");
        if self.exporting && (NETWORK.contains(&first) || matches!(first, "hpke" | "rusqlite")) {
            self.failures
                .push(format!("export: {} -> {path}", self.layer));
        }
        if self.node
            && first == "hpke"
            && (path == "hpke"
                || path.split("::").any(|s| {
                    matches!(
                        s,
                        "*" | "self"
                            | "single_shot_open"
                            | "single_shot_open_in_place_detached"
                            | "setup_receiver"
                            | "OpModeR"
                    )
                }))
        {
            self.failures
                .push(format!("decrypt: {} -> {path}", self.layer));
        }
        if let Some(rule) = violation(&self.layer, path) {
            self.failures
                .push(format!("{rule}: {} -> {path}", self.layer));
        }
    }

    // 在别名引入处检查原目标，同样处理 pub use 和分组中的 self。
    fn imports(&mut self, prefix: &str, tree: &UseTree) {
        match tree {
            UseTree::Group(g) => {
                for item in &g.items {
                    self.imports(prefix, item);
                }
            }
            UseTree::Path(p) => self.imports(&format!("{prefix}{}::", name(&p.ident)), &p.tree),
            UseTree::Name(n) => self.check(&format!("{prefix}{}", name(&n.ident))),
            UseTree::Rename(r) => self.check(&format!("{prefix}{}", name(&r.ident))),
            UseTree::Glob(_) => self.check(&format!("{prefix}*")),
        }
    }
}

fn only_test(attrs: &[Attribute]) -> bool {
    attrs.iter().any(|a| {
        a.path().is_ident("cfg") && a.parse_args::<syn::Ident>().is_ok_and(|id| id == "test")
    })
}

impl<'ast> Visit<'ast> for Audit {
    // pub(in ...) 声明可见范围，并不引用该层的能力。
    fn visit_visibility(&mut self, _: &'ast syn::Visibility) {}
    fn visit_item(&mut self, item: &'ast Item) {
        let attrs = match item {
            Item::Mod(m) => &m.attrs,
            Item::Use(u) => &u.attrs,
            Item::Fn(f) => &f.attrs,
            Item::Impl(i) => &i.attrs,
            Item::ExternCrate(e) => &e.attrs,
            _ => return visit::visit_item(self, item),
        };
        if !only_test(attrs) {
            visit::visit_item(self, item);
        }
    }
    fn visit_item_mod(&mut self, m: &'ast syn::ItemMod) {
        assert!(
            !m.attrs.iter().any(|a| a.path().is_ident("cfg_attr")
                && a.parse_args_with(
                    syn::punctuated::Punctuated::<syn::Meta, syn::Token![,]>::parse_terminated
                )
                .is_ok_and(|args| args.iter().any(|attr| attr.path().is_ident("path")))),
            "cfg_attr(path) requires explicit review"
        );
        let id = name(&m.ident);
        let old = self.layer.clone();
        self.layer = if old.is_empty() {
            id.clone()
        } else {
            format!("{old}::{id}")
        };
        let dir = self.dir.join(&id);
        if let Some((_, items)) = &m.content {
            let previous = std::mem::replace(&mut self.path_base, dir.clone());
            let saved = std::mem::replace(&mut self.dir, dir);
            for i in items {
                self.visit_item(i);
            }
            self.dir = saved;
            self.path_base = previous;
        } else if let Some(attr) = m.attrs.iter().find(|a| a.path().is_ident("path")) {
            let syn::Meta::NameValue(meta) = &attr.meta else {
                panic!("invalid path")
            };
            let syn::Expr::Lit(lit) = &meta.value else {
                panic!("nonliteral path")
            };
            let syn::Lit::Str(path) = &lit.lit else {
                panic!("nonstring path")
            };
            let file = self.path_base.join(path.value());
            self.scan(&file, file.parent().expect("parent").to_owned());
        } else {
            let file = self.dir.join(format!("{id}.rs"));
            self.scan(
                &if file.is_file() {
                    file
                } else {
                    dir.join("mod.rs")
                },
                dir,
            );
        }
        self.layer = old;
    }
    fn visit_item_use(&mut self, u: &'ast syn::ItemUse) {
        self.exporting = !matches!(u.vis, syn::Visibility::Inherited);
        self.imports("", &u.tree);
        self.exporting = false;
    }
    fn visit_item_extern_crate(&mut self, e: &'ast syn::ItemExternCrate) {
        self.check(&name(&e.ident));
    }
    fn visit_path(&mut self, p: &'ast syn::Path) {
        self.check(
            &p.segments
                .iter()
                .map(|s| name(&s.ident))
                .collect::<Vec<_>>()
                .join("::"),
        );
        visit::visit_path(self, p);
    }
}

#[test]
fn production_modules_follow_layers() {
    let crates = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates");
    for (entry, base, required) in [
        (
            "node/src/lib.rs",
            "",
            &[
                "ingress",
                "app",
                "domain",
                "ports",
                "internal::runtime",
                "internal::adapters",
                "internal::transport::embedded",
                "internal::transport::local",
                "internal::transport::remote::tls",
                "internal::transport::remote::server",
                "internal::adapters::gateway_manager",
            ][..],
        ),
        (
            "node/src/bin/auri.rs",
            "",
            &[
                "ingress",
                "app",
                "domain",
                "ports",
                "internal::runtime",
                "internal::adapters",
                "internal::transport::embedded",
                "internal::transport::local",
                "internal::transport::remote::tls",
                "internal::transport::remote::server",
                "internal::adapters::gateway_manager",
            ],
        ),
    ] {
        let mut audit = Audit {
            node: entry.starts_with("node/"),
            layer: base.into(),
            ..Audit::default()
        };
        let file = crates.join(entry);
        audit.scan(&file, file.parent().expect("root").to_owned());
        for layer in required {
            assert!(
                audit.visited.iter().any(|v| v == layer),
                "{entry}: missing {layer}"
            );
        }
        assert!(audit.failures.is_empty(), "{entry}: {:?}", audit.failures);
    }
}

// 使用 Cargo 的真实包名；受管包的生产边禁止改名，防止另一个拼写绕开源码检查。
fn dependency_error(package: &str, dep: &Value) -> Option<&'static str> {
    if !dep["kind"].is_null() {
        return None;
    }
    let name = dep["name"]
        .as_str()
        .expect("dependency name")
        .replace('-', "_");
    if dep["rename"].is_string() {
        return Some("rename");
    }
    if name == "rusqlite"
        || (name == "hpke" && package != "auriga-node")
        || (NETWORK.contains(&name.as_str()) && package != "auriga-node")
    {
        return Some("scope");
    }
    if dep["features"]
        .as_array()
        .expect("features")
        .iter()
        .any(|f| {
            f == "test-support"
                || (NETWORK.contains(&name.as_str())
                    && matches!(f.as_str(), Some("client" | "connect" | "full")))
        })
    {
        return Some("feature");
    }
    None
}

#[test]
fn manifests_keep_development_edges_out_of_production() {
    let output = std::process::Command::new(env!("CARGO"))
        .args(["metadata", "--locked", "--no-deps", "--format-version=1"])
        .output()
        .expect("cargo metadata");
    assert!(output.status.success());
    let metadata: Value = serde_json::from_slice(&output.stdout).expect("metadata");
    let mut hpke_owners = Vec::new();
    for package in metadata["packages"].as_array().expect("packages") {
        for dep in package["dependencies"].as_array().expect("deps") {
            if dep["name"] == "hpke" && dep["kind"].is_null() {
                hpke_owners.push(package["name"].as_str().expect("package name"));
                assert_eq!(dep["uses_default_features"], false);
                let mut features: Vec<_> = dep["features"]
                    .as_array()
                    .expect("hpke features")
                    .iter()
                    .map(|v| v.as_str().expect("feature"))
                    .collect();
                features.sort_unstable();
                assert_eq!(features, ["alloc", "chacha", "getrandom", "nistp"]);
            }
        }
    }
    assert_eq!(hpke_owners, ["auriga-node"]);
    {
        let package = "auriga-node";
        let p = metadata["packages"]
            .as_array()
            .expect("packages")
            .iter()
            .find(|p| p["name"] == package)
            .expect("package");
        for dep in p["dependencies"].as_array().expect("deps") {
            assert_eq!(dependency_error(package, dep), None, "{package}: {dep}");
        }
    }
    for (json, expected) in [
        (
            serde_json::json!({"name":"auriga-platform","rename":"bridge","features":[]}),
            Some("rename"),
        ),
        (
            serde_json::json!({"name":"rusqlite","features":[]}),
            Some("scope"),
        ),
        (serde_json::json!({"name":"hpke","features":[]}), None),
        (
            serde_json::json!({"name":"auriga-node","features":["test-support"]}),
            Some("feature"),
        ),
        (
            serde_json::json!({"name":"hyper","kind":"dev","features":["client"]}),
            None,
        ),
    ] {
        assert_eq!(dependency_error("auriga-node", &json), expected);
    }
    assert_eq!(
        dependency_error(
            "auriga-node",
            &serde_json::json!({"name":"hyper","features":["client"]})
        ),
        Some("feature")
    );
}

fn check_source(layer: &str, source: &str, expected: Option<&str>) {
    let mut audit = Audit {
        node: true,
        layer: layer.into(),
        ..Audit::default()
    };
    audit.visit_file(&syn::parse_file(source).expect("Rust fixture"));
    assert_eq!(
        audit
            .failures
            .first()
            .and_then(|s| s.split_once(':'))
            .map(|p| p.0),
        expected,
        "{layer} {source}: {:?}",
        audit.failures
    );
}

#[test]
fn control_layers_enforce_direction_and_crypto_scope() {
    for (layer, src, rule) in [
        ("domain", "use crate::app as a;", "direction"),
        ("ports", "use super::domain::trust;", "direction"),
        (
            "app",
            "pub use crate::{adapters::{control_store as db}};",
            "direction",
        ),
        (
            "ingress",
            "fn f(){::auriga_transcript_store::open();}",
            "implementation",
        ),
        (
            "internal::domain",
            "pub use auriga_control_store as db;",
            "implementation",
        ),
        ("runtime", "mod other { use hpke::Kem; }", "hpke"),
        (
            "domain::trust",
            "use hpke::single_shot_seal as seal;",
            "hpke-scope",
        ),
        ("domain::trust", "use hpke::kem as any_kem;", "hpke-scope"),
        ("domain", "use rustls::ServerConfig;", "network"),
        (
            "app",
            "#[cfg(feature=\"test-support\")] use rusqlite as db;",
            "sqlite",
        ),
    ] {
        check_source(layer, src, Some(rule));
    }
    check_source(
        "domain",
        "use crate::ports::blob::BlobLeasePort; // auriga_control_store",
        None,
    );
    check_source(
        "internal::domain",
        "mod trust {use hpke::Kem;} mod hpke_digest {use hpke::Kem;}",
        None,
    );
    check_source(
        "runtime",
        "#[cfg(test)] mod tests { use rusqlite; use hpke; use hyper; }",
        None,
    );
}

#[test]
fn remote_denies_host_authority_and_file_access() {
    let remote = "internal::transport::remote";
    for (src, rule) in [
        (
            "pub use crate::internal::runtime::HeadlessHost;",
            "transport",
        ),
        ("use super::super::adapters as x;", "transport"),
        ("extern crate auriga_platform as p;", "platform"),
        ("use std::{io,fs::{self as files}};", "filesystem"),
        (
            "mod nested {fn f(){::tokio::fs::read(path);}}",
            "filesystem",
        ),
        ("use std as s;", "filesystem"),
        (
            "#[cfg(windows)] use auriga_workspace as w;",
            "implementation",
        ),
        (
            "#[cfg(feature=\"test-support\")] pub use auriga_harness_runtime::*;",
            "implementation",
        ),
        ("pub use crate::domain::trust::TrustGate;", "transport"),
        ("pub use crate::app::ControlPlaneApp;", "transport"),
        ("use crate::test_support::*;", "transport"),
        ("use hpke::Kem;", "hpke"),
    ] {
        check_source(remote, src, Some(rule));
    }
    check_source(
        "domain::hpke_digest",
        "use hpke::single_shot_open as decode;",
        Some("decrypt"),
    );
    check_source(remote, "pub use hyper as h;", Some("export"));
    for item in [
        "use crate::app::ControlPlaneApp as App;",
        "struct Bad{app:Weak<ControlPlaneApp>}",
        "use auriga_control_store::Store;",
    ] {
        check_source("internal::adapters::gateway_manager", item, Some("manager"));
    }
    check_source(
        remote,
        "struct Bad{app:Weak<ControlPlaneApp>}",
        Some("authority"),
    );
    check_source(
        remote,
        "use RemoteGatewayPort as Control;",
        Some("authority"),
    );
    for dep in NETWORK {
        check_source("domain", &format!("use {dep} as x;"), Some("network"));
        check_source("runtime", &format!("pub use {dep} as x;"), Some("export"));
    }
    check_source(
        "transport::remote::tls",
        "use std::fs::File;",
        Some("filesystem"),
    );
    check_source(
        "transport::local",
        "use auriga_control_store::Store;",
        Some("implementation"),
    );
    check_source(remote, "use hyper::server; use rustls::ServerConfig;", None);
}
#[test]
fn trust_minting_is_not_crate_visible() {
    let file = syn::parse_file(include_str!("../src/domain/trust.rs")).expect("trust source");
    let mut found = 0;
    for item in file.items {
        let Item::Impl(block) = item else { continue };
        for member in block.items {
            let syn::ImplItem::Fn(method) = member else {
                continue;
            };
            if !matches!(
                name(&method.sig.ident).as_str(),
                "mint"
                    | "mint_verified"
                    | "local_owner"
                    | "local_owner_ipc"
                    | "local_admin"
                    | "remote_client"
                    | "remote_notifier"
            ) {
                continue;
            }
            found += 1;
            match method.vis {
                syn::Visibility::Inherited => {}
                syn::Visibility::Restricted(v)
                    if v.path
                        .segments
                        .iter()
                        .map(|s| name(&s.ident))
                        .eq(["crate", "domain", "trust"])
                        || v.path.is_ident("self") => {}
                _ => panic!("{} must stay private to domain::trust", method.sig.ident),
            }
        }
    }
    assert_eq!(found, 10, "review the set of grant and token constructors");
}

#[test]
fn sdk_keeps_implementation_private() {
    let file = syn::parse_file(include_str!("../src/lib.rs")).expect("node SDK");
    let mut checked = false;
    for item in file.items {
        match item {
            Item::Mod(m) if m.ident == "test_support" => {
                assert!(m.attrs.iter().any(|a|a.path().is_ident("cfg") && matches!(a.parse_args::<syn::Meta>(),Ok(syn::Meta::NameValue(n)) if n.path.is_ident("feature") && matches!(&n.value,syn::Expr::Lit(syn::ExprLit{lit:syn::Lit::Str(s),..}) if s.value()=="test-support"))));
                let mut audit = Audit {
                    layer: "test_support".into(),
                    ..Audit::default()
                };
                for item in m.content.expect("inline support module").1 {
                    let Item::Use(import) = item else {
                        panic!("test support must use explicit exports")
                    };
                    audit.visit_item_use(&import);
                }
                assert!(audit.failures.is_empty(), "{:?}", audit.failures);
                checked = true;
            }
            Item::Use(u) => assert!(
                !matches!(u.vis, syn::Visibility::Public(_)),
                "review SDK re-export"
            ),
            Item::Mod(m) => assert!(
                !matches!(m.vis, syn::Visibility::Public(_)),
                "review SDK module"
            ),
            _ => {}
        }
    }
    assert!(checked);
}

// 清单只说明每条边直接请求的特性。通过 normal 图核对转发和统一后的实际生产特性。
fn production_feature_errors(tree: &str) -> Vec<String> {
    let mut errors = Vec::new();
    for line in tree.lines() {
        let (features, package) = line.split_once('|').expect("cargo tree format");
        let name = package.split_whitespace().next().expect("package name");
        let network = NETWORK.contains(&name.replace('-', "_").as_str());
        for feature in features.split(',') {
            if (name.starts_with("auriga-") && feature == "test-support")
                || (network && matches!(feature, "client" | "connect" | "full"))
            {
                errors.push(format!("{name}/{feature}"));
            }
        }
    }
    errors
}

#[test]
fn forwarded_features_stay_out_of_the_production_graph() {
    let output = std::process::Command::new(env!("CARGO"))
        .args([
            "tree",
            "--locked",
            "-p",
            "auriga-node",
            "-e",
            "normal",
            "--prefix",
            "none",
            "--format",
            "{f}|{p}",
        ])
        .output()
        .expect("cargo tree");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let tree = String::from_utf8(output.stdout).expect("UTF-8 cargo tree");
    for required in ["auriga-node", "rustls", "hyper", "tokio-tungstenite"] {
        assert!(
            tree.contains(&format!("|{required} v")),
            "missing {required}"
        );
    }
    let errors = production_feature_errors(&tree);
    assert!(errors.is_empty(), "{errors:?}");
    // 即使由上游 default 转发，实际图也会列出 client。
    let forwarded = "client,http1,server|hyper v1.0.0\nconnect,handshake|tokio-tungstenite v0.30.0\ntest-support|auriga-node v0.1.0 (path with spaces)";
    assert_eq!(
        production_feature_errors(forwarded),
        [
            "hyper/client",
            "tokio-tungstenite/connect",
            "auriga-node/test-support"
        ]
    );
}
