//! Harness 管控原则（`ADR-0028` / `docs/architecture/harness.md`）源码级与冷态架构硬护栏。
//!
//! 守卫目标：
//! 1. **最小启动参数与禁私加标志**：所有内置描述符与默认 `DriverPluginRegistry` 注册插件的默认启动参数
//!    必须严格限于协议通信最小入口白名单，且生产驱动源码剥离注释与 `#[cfg(test)]` 后禁止出现私加调优/覆写标志；
//! 2. **纯冷态零静态假模型名单**：在隔离空 `LoginEnvSnapshot`（零本机 `config.toml`、零外部握手探测）下，
//!    全部注册后端返回的 `HarnessCapabilities` 必须保持 `models.is_empty() && default_model.is_none()`；
//! 3. **静态绝对二分选路**：已注册原生插件在二进制缺失或返回错误时直接明确失败，绝不静默滑轨回退至 `AcpBackend`。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, RwLock};
use std::time::Duration;

use auriga_contract::{ContractErrorCategory, DriverTrackWire, HarnessCapabilities};
use auriga_control_plane::ports::harness::{
    BoxFuture, ExternalPreviewResult, ExternalSessionPage, HarnessLaunchSpec, HarnessPort,
    OpenedHarnessSession,
};
use auriga_host::harness_adapter::descriptor::builtin_descriptors;
use auriga_host::harness_adapter::drivers::acp_backend::AcpBackend;
use auriga_host::harness_adapter::drivers::codex_app_server_backend::CodexDriverPlugin;
use auriga_host::harness_adapter::spi::{
    DriverPluginRegistry, DriverRuntimeConfig, DriverTrack, HarnessDriverBackend,
};
use auriga_host::harness_adapter::{HarnessCommandSpec, HarnessRegistryConfig, HostHarnessAdapter};
use auriga_platform::env::LoginEnvSnapshot;
use auriga_platform::process::ManagedProcessRegistry;

/// 默认启动参数协议通信最小入口白名单（严禁私加 `-c` / `--config` / `--model` / `--sandbox` 等覆写标志）。
const ALLOWED_DEFAULT_PROTOCOL_ARGS: &[&str] = &["app-server", "--stdio", "acp", "--acp", "stdio"];

/// 禁止出现在默认启动参数或生产驱动源码字符串字面量中的配置覆写/调优标志。
const FORBIDDEN_CONFIG_FLAG_EXACT: &[&str] = &[
    "-c",
    "--config",
    "--model",
    "-m",
    "--sandbox",
    "-s",
    "--approval-policy",
    "--ask-for-approval",
];

const FORBIDDEN_CONFIG_FLAG_PREFIXES: &[&str] = &[
    "-c=",
    "--config=",
    "--model=",
    "-m=",
    "--sandbox=",
    "-s=",
    "--approval-policy=",
    "--ask-for-approval=",
];

/// 校验单个 Harness 的默认启动参数是否严格限于最小协议通信入口白名单。
fn validate_default_args(harness_id: &str, args: &[String]) -> Vec<String> {
    let mut violations = Vec::new();
    for arg in args {
        let trimmed = arg.trim();
        let lower = trimmed.to_ascii_lowercase();
        let is_explicit_forbidden = FORBIDDEN_CONFIG_FLAG_EXACT.contains(&lower.as_str())
            || FORBIDDEN_CONFIG_FLAG_PREFIXES
                .iter()
                .any(|prefix| lower.starts_with(prefix))
            || (lower.starts_with("-c") && lower.contains('='))
            || lower.contains("thread_unload_delay")
            || trimmed.contains('=');

        if is_explicit_forbidden {
            violations.push(format!(
                "{harness_id}: 默认启动参数禁止包含配置覆写或调优标志 {arg:?}"
            ));
            continue;
        }

        if !ALLOWED_DEFAULT_PROTOCOL_ARGS.contains(&trimmed) {
            violations.push(format!(
                "{harness_id}: 默认启动参数 {arg:?} 不在协议最小入口白名单 {ALLOWED_DEFAULT_PROTOCOL_ARGS:?} 中"
            ));
        }
    }
    violations
}

fn is_ident_continue(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || ch == '_'
}

/// 若 `chars[idx..]` 是 Rust 原始字符串起点（`r"..."`、`r#"..."#`、`br#"..."#`、`cr#"..."#`），
/// 返回 `(前缀长度, 井号数量)`。
fn match_raw_string_start(chars: &[char], idx: usize) -> Option<(usize, usize)> {
    if idx > 0 && is_ident_continue(chars[idx - 1]) {
        return None;
    }
    let mut pos = idx;
    if chars.get(pos).copied() == Some('b') || chars.get(pos).copied() == Some('c') {
        pos += 1;
    }
    if chars.get(pos).copied() != Some('r') {
        return None;
    }
    pos += 1;
    let mut hashes = 0usize;
    while chars.get(pos).copied() == Some('#') {
        hashes += 1;
        pos += 1;
    }
    if chars.get(pos).copied() == Some('"') {
        Some((pos - idx + 1, hashes))
    } else {
        None
    }
}

/// 跳过已确认起点的原始字符串，返回闭合双引号与 `#` 之后的索引以及内部文本。
fn scan_raw_string(
    chars: &[char],
    start: usize,
    prefix_len: usize,
    hashes: usize,
) -> (usize, String) {
    let mut i = start + prefix_len;
    let mut content = String::new();
    while i < chars.len() {
        if chars[i] == '"' {
            let mut matched = 0usize;
            while matched < hashes && chars.get(i + 1 + matched).copied() == Some('#') {
                matched += 1;
            }
            if matched == hashes {
                return (i + 1 + hashes, content);
            }
        }
        content.push(chars[i]);
        i += 1;
    }
    (chars.len(), content)
}

/// 若 `chars[idx..]` 是普通/字节/C 字符串起点（`"..."`、`b"..."`、`c"..."`），返回前缀长度。
fn match_quoted_string_start(chars: &[char], idx: usize) -> Option<usize> {
    if chars[idx] == '"' {
        return Some(1);
    }
    if (idx == 0 || !is_ident_continue(chars[idx - 1]))
        && (chars[idx] == 'b' || chars[idx] == 'c')
        && chars.get(idx + 1).copied() == Some('"')
    {
        return Some(2);
    }
    None
}

/// 跳过普通/字节/C 字符串字面量，返回闭合双引号之后的索引及去转义前的字面内容。
fn scan_quoted_string(chars: &[char], start: usize, prefix_len: usize) -> (usize, String) {
    let mut i = start + prefix_len;
    let mut content = String::new();
    while i < chars.len() {
        let ch = chars[i];
        if ch == '\\' && i + 1 < chars.len() {
            content.push(ch);
            content.push(chars[i + 1]);
            i += 2;
            continue;
        }
        if ch == '"' {
            return (i + 1, content);
        }
        content.push(ch);
        i += 1;
    }
    (chars.len(), content)
}

/// 若 `chars[idx..]` 是字符字面量（或字节字符 `b'x'`）而非生命周期 `'a`，返回结束索引。
fn match_char_literal_end(chars: &[char], idx: usize) -> Option<usize> {
    let quote_pos = if chars[idx] == '\'' {
        idx
    } else if (idx == 0 || !is_ident_continue(chars[idx - 1]))
        && chars[idx] == 'b'
        && chars.get(idx + 1).copied() == Some('\'')
    {
        idx + 1
    } else {
        return None;
    };

    let next = chars.get(quote_pos + 1).copied()?;
    if next == '\n' {
        return None;
    }
    if next == '\\' {
        let mut i = quote_pos + 3;
        while i < chars.len() && chars[i] != '\n' {
            if chars[i] == '\'' {
                return Some(i + 1);
            }
            i += 1;
        }
        return None;
    }
    if next != '\'' && chars.get(quote_pos + 2).copied() == Some('\'') {
        return Some(quote_pos + 3);
    }
    None
}

fn push_masked(out: &mut String, chars: &[char], from: usize, to: usize) {
    for &ch in &chars[from..to] {
        out.push(if ch == '\n' { '\n' } else { ' ' });
    }
}

/// 剥离 Rust 源码中的行注释与嵌套块注释，保留字符串字面量与换行符以便精确定位行号。
fn strip_rust_comments(source: &str) -> String {
    let chars: Vec<char> = source.chars().collect();
    let mut out = String::with_capacity(source.len());
    let mut i = 0usize;

    while i < chars.len() {
        if chars[i] == '/' && chars.get(i + 1).copied() == Some('/') {
            while i < chars.len() && chars[i] != '\n' {
                out.push(' ');
                i += 1;
            }
            continue;
        }
        if chars[i] == '/' && chars.get(i + 1).copied() == Some('*') {
            out.push(' ');
            out.push(' ');
            i += 2;
            let mut depth = 1usize;
            while i < chars.len() && depth > 0 {
                if chars[i] == '/' && chars.get(i + 1).copied() == Some('*') {
                    depth += 1;
                    out.push(' ');
                    out.push(' ');
                    i += 2;
                } else if chars[i] == '*' && chars.get(i + 1).copied() == Some('/') {
                    depth -= 1;
                    out.push(' ');
                    out.push(' ');
                    i += 2;
                } else {
                    out.push(if chars[i] == '\n' { '\n' } else { ' ' });
                    i += 1;
                }
            }
            continue;
        }
        if let Some((prefix_len, hashes)) = match_raw_string_start(&chars, i) {
            let (end, _) = scan_raw_string(&chars, i, prefix_len, hashes);
            out.extend(&chars[i..end]);
            i = end;
            continue;
        }
        if let Some(prefix_len) = match_quoted_string_start(&chars, i) {
            let (end, _) = scan_quoted_string(&chars, i, prefix_len);
            out.extend(&chars[i..end]);
            i = end;
            continue;
        }
        if let Some(end) = match_char_literal_end(&chars, i) {
            out.extend(&chars[i..end]);
            i = end;
            continue;
        }
        out.push(chars[i]);
        i += 1;
    }

    out
}

/// 跳过从 `#[` 开始的一个外属性，返回闭合 `]` 之后的索引与属性内部文本。
fn scan_outer_attribute(chars: &[char], idx: usize) -> Option<(usize, String)> {
    if chars.get(idx).copied() != Some('#') || chars.get(idx + 1).copied() != Some('[') {
        return None;
    }
    let mut i = idx + 2;
    let mut depth = 1usize;
    let mut inner = String::new();
    while i < chars.len() && depth > 0 {
        if let Some((prefix_len, hashes)) = match_raw_string_start(chars, i) {
            let (end, _) = scan_raw_string(chars, i, prefix_len, hashes);
            inner.extend(&chars[i..end]);
            i = end;
            continue;
        }
        if let Some(prefix_len) = match_quoted_string_start(chars, i) {
            let (end, _) = scan_quoted_string(chars, i, prefix_len);
            inner.extend(&chars[i..end]);
            i = end;
            continue;
        }
        if chars[i] == '[' {
            depth += 1;
        } else if chars[i] == ']' {
            depth -= 1;
            if depth == 0 {
                return Some((i + 1, inner));
            }
        }
        inner.push(chars[i]);
        i += 1;
    }
    None
}

fn is_cfg_test_attribute(attr_inner: &str) -> bool {
    let compact: String = attr_inner.chars().filter(|c| !c.is_whitespace()).collect();
    compact == "cfg(test)"
}

/// 跳过受 `#[cfg(test)]` 修饰的整个 Rust 项（含后续叠加外属性与 `{ ... }` 或 `;` 结尾）。
fn skip_cfg_test_guarded_item(chars: &[char], after_attr: usize) -> usize {
    let mut i = after_attr;
    loop {
        while i < chars.len() && chars[i].is_whitespace() {
            i += 1;
        }
        if let Some((next_idx, _)) = scan_outer_attribute(chars, i) {
            i = next_idx;
            continue;
        }
        break;
    }

    let mut brace_depth = 0usize;
    let mut saw_open_brace = false;
    while i < chars.len() {
        if let Some((prefix_len, hashes)) = match_raw_string_start(chars, i) {
            let (end, _) = scan_raw_string(chars, i, prefix_len, hashes);
            i = end;
            continue;
        }
        if let Some(prefix_len) = match_quoted_string_start(chars, i) {
            let (end, _) = scan_quoted_string(chars, i, prefix_len);
            i = end;
            continue;
        }
        if let Some(end) = match_char_literal_end(chars, i) {
            i = end;
            continue;
        }
        match chars[i] {
            '{' => {
                brace_depth += 1;
                saw_open_brace = true;
            }
            '}' if brace_depth > 0 => {
                brace_depth -= 1;
                if brace_depth == 0 && saw_open_brace {
                    return i + 1;
                }
            }
            ';' if brace_depth == 0 => {
                return i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    chars.len()
}

/// 将已去注释源码中的 `#[cfg(test)]` 修饰项整体遮蔽为空格，仅保留生产代码与原行号。
fn strip_cfg_test_items(no_comments: &str) -> String {
    let chars: Vec<char> = no_comments.chars().collect();
    let mut out = String::with_capacity(no_comments.len());
    let mut i = 0usize;

    while i < chars.len() {
        if let Some((prefix_len, hashes)) = match_raw_string_start(&chars, i) {
            let (end, _) = scan_raw_string(&chars, i, prefix_len, hashes);
            out.extend(&chars[i..end]);
            i = end;
            continue;
        }
        if let Some(prefix_len) = match_quoted_string_start(&chars, i) {
            let (end, _) = scan_quoted_string(&chars, i, prefix_len);
            out.extend(&chars[i..end]);
            i = end;
            continue;
        }
        if let Some(end) = match_char_literal_end(&chars, i) {
            out.extend(&chars[i..end]);
            i = end;
            continue;
        }
        if let Some((after_attr, inner)) = scan_outer_attribute(&chars, i)
            && is_cfg_test_attribute(&inner)
        {
            let item_end = skip_cfg_test_guarded_item(&chars, after_attr);
            push_masked(&mut out, &chars, i, item_end);
            i = item_end;
            continue;
        }
        out.push(chars[i]);
        i += 1;
    }

    out
}

/// 从剥离注释与测试块后的生产代码中提取 `(起始行号, 字面量内容)`。
fn extract_rust_string_literals(prod_code: &str) -> Vec<(usize, String)> {
    let chars: Vec<char> = prod_code.chars().collect();
    let mut literals = Vec::new();
    let mut i = 0usize;
    let mut line = 1usize;

    while i < chars.len() {
        if let Some((prefix_len, hashes)) = match_raw_string_start(&chars, i) {
            let start_line = line;
            let (end, content) = scan_raw_string(&chars, i, prefix_len, hashes);
            line += chars[i..end].iter().filter(|&&c| c == '\n').count();
            literals.push((start_line, content));
            i = end;
            continue;
        }
        if let Some(prefix_len) = match_quoted_string_start(&chars, i) {
            let start_line = line;
            let (end, content) = scan_quoted_string(&chars, i, prefix_len);
            line += chars[i..end].iter().filter(|&&c| c == '\n').count();
            literals.push((start_line, content));
            i = end;
            continue;
        }
        if let Some(end) = match_char_literal_end(&chars, i) {
            line += chars[i..end].iter().filter(|&&c| c == '\n').count();
            i = end;
            continue;
        }
        if chars[i] == '\n' {
            line += 1;
        }
        i += 1;
    }

    literals
}

/// 扫描单个 Rust 生产源码文件，拦截私加调优/配置覆写参数字面量（忽略注释与 `#[cfg(test)]`）。
fn scan_production_rust_source(rel_path: &str, source: &str) -> Vec<String> {
    let no_comments = strip_rust_comments(source);
    let prod_only = strip_cfg_test_items(&no_comments);
    let mut violations = Vec::new();

    for (line, lit) in extract_rust_string_literals(&prod_only) {
        let trimmed = lit.trim();
        let lower = trimmed.to_ascii_lowercase();
        if lower.contains("thread_unload_delay") {
            violations.push(format!(
                "{rel_path}:{line}: 生产代码禁止出现私有调优键 {trimmed:?}"
            ));
            continue;
        }
        let has_forbidden_flag = FORBIDDEN_CONFIG_FLAG_EXACT.contains(&lower.as_str())
            || FORBIDDEN_CONFIG_FLAG_PREFIXES
                .iter()
                .any(|prefix| lower.starts_with(prefix))
            || (lower.starts_with("-c") && lower.contains('='));
        if has_forbidden_flag {
            violations.push(format!(
                "{rel_path}:{line}: 生产代码禁止硬编码 CLI 配置覆写标志 {trimmed:?}"
            ));
        }
    }

    violations
}

fn collect_rust_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let entries = std::fs::read_dir(dir)
        .unwrap_or_else(|err| panic!("无法读取源码目录 {}: {err}", dir.display()));
    let mut sorted: Vec<_> = entries
        .map(|entry| entry.unwrap_or_else(|err| panic!("读取目录项失败: {err}")))
        .collect();
    sorted.sort_by_key(std::fs::DirEntry::file_name);

    for entry in sorted {
        let path = entry.path();
        if path.is_dir() {
            if path.file_name().is_some_and(|name| name == "tests") {
                continue;
            }
            collect_rust_files(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "rs")
            && path.file_name().is_none_or(|name| name != "tests.rs")
        {
            out.push(path);
        }
    }
}

/// 校验纯冷态下的 `HarnessCapabilities` 不得返回任何静态假模型兜底名单。
fn check_cold_capabilities(harness_id: &str, caps: &HarnessCapabilities) -> Result<(), String> {
    if !caps.models.is_empty() || caps.default_model.is_some() {
        return Err(format!(
            "{harness_id}: 纯冷态禁止返回静态假模型名单或默认模型（models={:?}, default_model={:?}）",
            caps.models, caps.default_model
        ));
    }
    Ok(())
}

/// 静态绝对二分选路验证用原生插件替身：记录调用次数并固定返回 `CapabilityUnsupported`。
struct MissingBinaryNativeBackend {
    start_calls: AtomicUsize,
}

impl MissingBinaryNativeBackend {
    const fn new() -> Self {
        Self {
            start_calls: AtomicUsize::new(0),
        }
    }

    fn calls(&self) -> usize {
        self.start_calls.load(Ordering::SeqCst)
    }
}

impl HarnessDriverBackend for MissingBinaryNativeBackend {
    fn track(&self) -> DriverTrack {
        DriverTrack::Native
    }

    fn start_session(
        &self,
        _spec: HarnessLaunchSpec,
        _runtime: DriverRuntimeConfig,
    ) -> BoxFuture<'_, Result<OpenedHarnessSession, ContractErrorCategory>> {
        self.start_calls.fetch_add(1, Ordering::SeqCst);
        Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) })
    }

    fn resume_session(
        &self,
        _spec: HarnessLaunchSpec,
        _native_session_id: String,
        _runtime: DriverRuntimeConfig,
    ) -> BoxFuture<'_, Result<OpenedHarnessSession, ContractErrorCategory>> {
        Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) })
    }

    fn list_external_sessions(
        &self,
        _spec: HarnessLaunchSpec,
        _cursor: Option<String>,
        _runtime: DriverRuntimeConfig,
    ) -> BoxFuture<'_, Result<ExternalSessionPage, ContractErrorCategory>> {
        Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) })
    }

    fn preview_external_session(
        &self,
        _spec: HarnessLaunchSpec,
        _native_session_id: String,
        _runtime: DriverRuntimeConfig,
    ) -> BoxFuture<'_, Result<ExternalPreviewResult, ContractErrorCategory>> {
        Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) })
    }

    fn delete_native_session(
        &self,
        _spec: HarnessLaunchSpec,
        _native_session_id: String,
        _runtime: DriverRuntimeConfig,
    ) -> BoxFuture<'_, Result<bool, ContractErrorCategory>> {
        Box::pin(async { Err(ContractErrorCategory::CapabilityUnsupported) })
    }
}

#[tokio::test]
async fn builtin_descriptors_and_default_registry_only_use_minimal_protocol_args() {
    let mut violations = Vec::new();

    for desc in builtin_descriptors() {
        let args: Vec<String> = desc
            .default_args()
            .into_iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        violations.extend(validate_default_args(desc.harness_id(), &args));
    }

    let commands = Arc::new(RwLock::new(HarnessRegistryConfig::new()));
    let mut plugin_registry = DriverPluginRegistry::new();
    plugin_registry.register(Arc::new(CodexDriverPlugin::new(Arc::clone(&commands))));
    for plugin_id in plugin_registry.plugin_ids() {
        if let Some(plugin) = plugin_registry.get(&plugin_id) {
            let args: Vec<String> = plugin
                .descriptor()
                .default_args()
                .into_iter()
                .map(|a| a.to_string_lossy().into_owned())
                .collect();
            violations.extend(validate_default_args(&plugin_id, &args));
        }
    }

    let empty_env = LoginEnvSnapshot::from_filtered_map(BTreeMap::new());
    let adapter = HostHarnessAdapter::with_env_and_timeout(
        ManagedProcessRegistry::new(),
        HarnessRegistryConfig::new(),
        empty_env,
        Duration::from_secs(2),
    );
    let catalog = adapter.snapshot_harness_catalog().await;
    assert!(
        !catalog.is_empty(),
        "内置 Harness 目录不应为空，防止循环断言退化"
    );
    for entry in catalog {
        violations.extend(validate_default_args(
            &entry.harness_id,
            &entry.default_args,
        ));
    }

    assert!(
        violations.is_empty(),
        "默认启动参数违反最小协议入口守卫：\n{}",
        violations.join("\n")
    );
}

#[test]
fn default_args_guard_self_check_accepts_minimal_and_rejects_unsolicited_flags() {
    assert!(validate_default_args("pi", &[]).is_empty());
    assert!(validate_default_args("agy", &["acp".to_owned()]).is_empty());
    assert!(
        validate_default_args("codex", &["app-server".to_owned(), "--stdio".to_owned()]).is_empty()
    );

    let rejected_cases = [
        vec![
            "app-server".to_owned(),
            "--stdio".to_owned(),
            "-c".to_owned(),
            "thread_unload_delay_secs=5".to_owned(),
        ],
        vec![
            "app-server".to_owned(),
            "-cthread_unload_delay_secs=5".to_owned(),
        ],
        vec!["app-server".to_owned(), "--config=model=gpt-5".to_owned()],
        vec!["acp".to_owned(), "--model".to_owned(), "gpt-5".to_owned()],
        vec!["acp".to_owned(), "--sandbox=danger-full-access".to_owned()],
    ];

    for bad_args in rejected_cases {
        let hits = validate_default_args("bad-driver", &bad_args);
        assert!(
            !hits.is_empty(),
            "负向自检失败：应当拦截私加启动参数 {bad_args:?}"
        );
    }
}

#[test]
fn production_driver_sources_contain_no_unsolicited_tuning_flags() {
    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let scan_roots = [
        "crates/host/src/harness_adapter",
        "crates/harness-driver/src",
    ];
    let mut files = Vec::new();
    for rel_root in scan_roots {
        collect_rust_files(&repo_root.join(rel_root), &mut files);
    }
    assert!(
        files.len() >= 10,
        "预期扫描驱动源码文件数 >= 10，实际仅找到 {} 个，请检查扫描路径",
        files.len()
    );

    let mut violations = Vec::new();
    for path in files {
        let rel_path = path
            .strip_prefix(&repo_root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        let source = std::fs::read_to_string(&path)
            .unwrap_or_else(|err| panic!("无法读取源码文件 {rel_path}: {err}"));
        violations.extend(scan_production_rust_source(&rel_path, &source));
    }

    assert!(
        violations.is_empty(),
        "发现违反 Harness 零私加参数原则的生产源码：\n{}",
        violations.join("\n")
    );
}

#[test]
fn rust_source_scanner_self_check_ignores_comments_and_cfg_test_and_catches_injections() {
    let benign_source = r##"
        // 严禁私加 -c thread_unload_delay_secs=5 或 --config
        /* 外层注释 /* 嵌套块注释 --model --sandbox thread_unload_delay_secs=0 */ */
        pub fn build_args<'a>(hint: &'a str) -> Vec<&'a str> {
            let _label = "config_path";
            vec!["app-server", "--stdio", hint]
        }

        #[cfg(test)]
        #[allow(dead_code)]
        mod tests {
            #[test]
            fn fixture_allows_assertions_with_braces() {
                let raw = r#"{"exec":["-c","thread_unload_delay_secs=5"]}"#;
                let brace = '{';
                assert!(raw.contains(brace));
                assert!(!["--model", "--sandbox"].is_empty());
            }
        }
    "##;
    let benign_hits = scan_production_rust_source("virtual/benign.rs", benign_source);
    assert!(
        benign_hits.is_empty(),
        "正向自检失败：注释与 #[cfg(test)] 不应触发误报：{benign_hits:?}"
    );

    let bad_samples = [
        r#"fn bad() { let args = ["-c", "thread_unload_delay_secs=5"]; let _ = args; }"#,
        r#"fn bad() { let s = "--config=model=gpt-5"; let _ = s; }"#,
        r##"fn bad() { let s = r#"thread_unload_delay_secs=0"#; let _ = s; }"##,
        r#"fn bad() { let s = "--model"; let _ = s; }"#,
        r#"fn bad() { let s = "--sandbox=workspace-write"; let _ = s; }"#,
        r#"fn bad() { let s = "-cthread_unload_delay_secs=1"; let _ = s; }"#,
    ];
    for sample in bad_samples {
        let hits = scan_production_rust_source("virtual/bad.rs", sample);
        assert!(
            !hits.is_empty(),
            "负向自检失败：生产源码注入未被拦截 -> {sample}"
        );
    }
}

#[tokio::test]
async fn cold_start_capabilities_never_return_static_fallback_models() {
    let empty_env = LoginEnvSnapshot::from_filtered_map(BTreeMap::new());
    let commands = Arc::new(RwLock::new(HarnessRegistryConfig::new()));

    let acp = AcpBackend::new(Arc::clone(&commands));
    for id in ["pi", "agy", "custom-acp"] {
        let caps = acp.capabilities_with_env(id, &empty_env);
        if let Err(err) = check_cold_capabilities(id, &caps) {
            panic!("{err}");
        }
    }

    let mut plugin_registry = DriverPluginRegistry::new();
    plugin_registry.register(Arc::new(CodexDriverPlugin::new(Arc::clone(&commands))));
    for plugin_id in plugin_registry.plugin_ids() {
        let backend = plugin_registry
            .backend_for(&plugin_id)
            .unwrap_or_else(|| panic!("已注册插件 {plugin_id} 缺少后端实例"));
        let caps = backend.capabilities_with_env(&plugin_id, &empty_env);
        if let Err(err) = check_cold_capabilities(&plugin_id, &caps) {
            panic!("{err}");
        }
    }

    let adapter = HostHarnessAdapter::with_env_and_timeout(
        ManagedProcessRegistry::new(),
        HarnessRegistryConfig::new(),
        empty_env,
        Duration::from_secs(2),
    );
    let doctor_entries = adapter.inspect_harness_doctor_entries(false).await;
    assert!(
        ["codex", "pi", "agy"]
            .iter()
            .all(|expected| doctor_entries.iter().any(|e| e.harness_id == *expected)),
        "诊断列表必须覆盖 codex / pi / agy 全部内置后端"
    );
    for entry in doctor_entries {
        assert!(
            !entry.binary_found,
            "隔离空环境下 {} 不应命中本机可执行文件",
            entry.harness_id
        );
        if let Err(err) = check_cold_capabilities(&entry.harness_id, &entry.capabilities) {
            panic!("{err}");
        }
    }
}

#[test]
fn cold_capabilities_guard_self_check_rejects_static_model_fallback() {
    assert!(check_cold_capabilities("clean", &HarnessCapabilities::default()).is_ok());

    let with_static_list = HarnessCapabilities {
        models: vec!["gpt-5.4".to_owned()],
        ..HarnessCapabilities::default()
    };
    assert!(check_cold_capabilities("bad-list", &with_static_list).is_err());

    let with_default_model = HarnessCapabilities {
        default_model: Some("gpt-5.4".to_owned()),
        ..HarnessCapabilities::default()
    };
    assert!(check_cold_capabilities("bad-default", &with_default_model).is_err());
}

#[tokio::test]
async fn native_plugin_missing_binary_errors_without_falling_back_to_acp() {
    let empty_env = LoginEnvSnapshot::from_filtered_map(BTreeMap::new());
    let commands = HarnessRegistryConfig::from_lookup(|key| match key {
        "AURIGA_CODEX_ACP_CMD" => Some("/legacy/fake-codex-acp".to_owned()),
        "AURIGA_CODEX_DRIVER" => Some("acp".to_owned()),
        _ => None,
    });
    assert!(
        commands.get("codex").is_none(),
        "历史双轨环境变量绝不能被读取为 codex 启动命令"
    );

    let registry = ManagedProcessRegistry::new();
    let adapter = HostHarnessAdapter::with_env_and_timeout(
        Arc::clone(&registry),
        commands,
        empty_env,
        Duration::from_secs(2),
    );

    let catalog = adapter.snapshot_harness_catalog().await;
    let codex_entry = catalog
        .iter()
        .find(|entry| entry.harness_id == "codex")
        .unwrap_or_else(|| panic!("目录中应存在内置 codex 原生插件"));
    assert_eq!(codex_entry.driver_track, DriverTrackWire::Native);
    assert!(!codex_entry.installed);

    let err = adapter
        .start_session(HarnessLaunchSpec {
            harness_id: "codex".to_owned(),
            workspace_path: ".".to_owned(),
            root_session_id: None,
        })
        .await
        .err();
    assert_eq!(
        err,
        Some(ContractErrorCategory::CapabilityUnsupported),
        "原生插件缺失可执行文件时必须直接报错，严禁回退至 AcpBackend"
    );

    let mock_backend = Arc::new(MissingBinaryNativeBackend::new());
    adapter.register_native_backend(
        "custom-native-plugin",
        Arc::clone(&mock_backend) as Arc<dyn HarnessDriverBackend>,
    );
    adapter.set_command(
        "custom-native-plugin",
        HarnessCommandSpec {
            program: PathBuf::from("fake-acp-binary"),
            args: Vec::new(),
            env_overrides: BTreeMap::new(),
        },
    );
    let custom_err = adapter
        .start_session(HarnessLaunchSpec {
            harness_id: "custom-native-plugin".to_owned(),
            workspace_path: ".".to_owned(),
            root_session_id: None,
        })
        .await
        .err();
    assert_eq!(
        custom_err,
        Some(ContractErrorCategory::CapabilityUnsupported)
    );
    assert_eq!(
        mock_backend.calls(),
        1,
        "已注册原生插件必须 100% 静态直达并透传错误，严禁二次滑轨至 AcpBackend"
    );
}
