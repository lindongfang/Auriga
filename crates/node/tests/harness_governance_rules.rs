//! Harness 管控原则（`ADR-0028` / `docs/architecture/backend/harness.md`）源码级与冷态架构硬护栏。
//!
//! 守卫目标：
//! 1. **最小启动参数与禁私加标志**：所有内置描述符与默认 `DriverPluginRegistry` 注册插件的默认启动参数
//!    必须严格限于协议通信最小入口白名单，且生产驱动源码剥离注释与 `#[cfg(test)]` 后禁止出现私加调优/覆写标志；
//! 2. **纯冷态零静态假模型名单**：在隔离空 `LoginEnvSnapshot`（零本机 `config.toml`、零外部握手探测）下，
//!    全部注册后端返回的 `HarnessCapabilities` 必须保持 `models.is_empty() && default_model.is_none()`；
//! 3. **静态绝对二分选路**：已注册原生插件在二进制缺失或返回错误时直接明确失败，绝不静默滑轨回退至 `AcpBackend`。
//! 4. **方言隔离**：仅原生描述符生成专属目录规则。共享代码和通用 ACP 代码均受检查，驱动之间不得横向导入。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, RwLock};
use std::time::Duration;

use auriga_node::test_support::harness::{BoxFuture, HarnessLaunchSpec, HarnessPort};
use auriga_node::test_support::harness_adapter::descriptor::{
    GenericAcpDescriptor, HarnessDescriptor,
};
use auriga_node::test_support::harness_adapter::drivers::{
    acp::AcpBackend, builtin_catalog_descriptors, builtin_plugin_registry, codex::CodexDriverPlugin,
};
use auriga_node::test_support::harness_adapter::spi::{
    DriverRuntimeConfig, DriverTrack, HarnessDriverBackend, HarnessDriverPlugin, StaticDriverPlugin,
};
use auriga_node::test_support::harness_adapter::{
    DriverPluginRegistry, HarnessCommandSpec, HarnessRegistryConfig, HostHarnessAdapter,
};
use auriga_platform::env::LoginEnvSnapshot;
use auriga_platform::process::ManagedProcessRegistry;
use auriga_protocol::{ContractErrorCategory, DriverTrackWire, HarnessCapabilities};

#[path = "harness_governance_rules/native_codecs.rs"]
mod native_codecs;

/// 无需附加取值的协议通信最小入口开关白名单。
const ALLOWED_STANDALONE_PROTOCOL_ARGS: &[&str] =
    &["app-server", "--stdio", "acp", "--acp", "stdio"];

/// 需精确配对取值的纯协议通信格式开关白名单（绝不宽泛放行任意 `--key=value`）。
const ALLOWED_PROTOCOL_FLAG_VALUES: &[(&str, &[&str])] = &[
    ("--input-format", &["stream-json"]),
    ("--output-format", &["stream-json"]),
    ("--mode", &["rpc"]),
];

/// 禁止出现在默认启动参数或生产驱动源码字符串字面量中的配置/提示词/权限覆写标志（全小写匹配）。
const FORBIDDEN_CONFIG_FLAG_EXACT: &[&str] = &[
    "-c",
    "--config",
    "--model",
    "-m",
    "--sandbox",
    "-s",
    "--approval-policy",
    "--ask-for-approval",
    "--system-prompt",
    "--append-system-prompt",
    "--permission-mode",
    "--dangerously-skip-permissions",
    "--allowedtools",
    "--disallowedtools",
    "--allowed-tools",
    "--disallowed-tools",
    "--mcp-config",
    "--approval-mode",
    "--yolo",
];

fn is_forbidden_config_flag(lower: &str) -> bool {
    FORBIDDEN_CONFIG_FLAG_EXACT.iter().any(|flag| {
        lower == *flag
            || (lower.starts_with(flag) && lower.as_bytes().get(flag.len()) == Some(&b'='))
    }) || (lower.starts_with("-c") && lower.contains('='))
        || lower.contains("thread_unload_delay")
}

/// 校验单个 Harness 的默认启动参数是否严格限于精确协议通信入口开关与取值白名单。
fn validate_default_args(harness_id: &str, args: &[String]) -> Vec<String> {
    let mut violations = Vec::new();
    let mut i = 0_usize;
    while i < args.len() {
        let arg = &args[i];
        let trimmed = arg.trim();
        let lower = trimmed.to_ascii_lowercase();

        if is_forbidden_config_flag(&lower) {
            violations.push(format!(
                "{harness_id}: 默认启动参数禁止包含配置/提示词/权限覆写或调优标志 {arg:?}"
            ));
            i += 1;
            continue;
        }

        if let Some((flag, value)) = trimmed.split_once('=') {
            let allowed = ALLOWED_PROTOCOL_FLAG_VALUES
                .iter()
                .any(|(k, vals)| *k == flag && vals.contains(&value));
            if !allowed {
                violations.push(format!(
                    "{harness_id}: 默认启动参数禁止包含未授权键值对 {arg:?}"
                ));
            }
            i += 1;
            continue;
        }

        if let Some((_, allowed_vals)) = ALLOWED_PROTOCOL_FLAG_VALUES
            .iter()
            .find(|(k, _)| *k == trimmed)
        {
            match args.get(i + 1).map(|next| next.trim()) {
                Some(next_val) if allowed_vals.contains(&next_val) => {
                    i += 2;
                }
                Some(next_val) => {
                    violations.push(format!(
                        "{harness_id}: 协议开关 {trimmed:?} 后不允许出现取值 {next_val:?}（仅允许 {allowed_vals:?}）"
                    ));
                    i += 2;
                }
                None => {
                    violations.push(format!(
                        "{harness_id}: 协议开关 {trimmed:?} 缺少必需取值（仅允许 {allowed_vals:?}）"
                    ));
                    i += 1;
                }
            }
            continue;
        }

        if !ALLOWED_STANDALONE_PROTOCOL_ARGS.contains(&trimmed) {
            violations.push(format!(
                "{harness_id}: 默认启动参数 {arg:?} 不在协议最小入口白名单 {ALLOWED_STANDALONE_PROTOCOL_ARGS:?} 中"
            ));
        }
        i += 1;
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
        if is_forbidden_config_flag(&lower) {
            violations.push(format!(
                "{rel_path}:{line}: 生产代码禁止硬编码 CLI 配置/提示词/权限覆写标志 {trimmed:?}"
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
fn check_cold_capabilities(
    harness_id: &str,
    models: &[String],
    default_model: Option<&str>,
) -> Result<(), String> {
    if !models.is_empty() || default_model.is_some() {
        return Err(format!(
            "{harness_id}: 纯冷态禁止返回静态假模型名单或默认模型（models={models:?}, default_model={default_model:?}）"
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
        _spec: auriga_harness_api::HarnessLaunchSpec,
        _runtime: DriverRuntimeConfig,
    ) -> BoxFuture<
        '_,
        Result<auriga_harness_api::OpenedHarnessSession, auriga_harness_api::DriverError>,
    > {
        self.start_calls.fetch_add(1, Ordering::SeqCst);
        Box::pin(async { Err(auriga_harness_api::DriverError::CapabilityUnsupported) })
    }

    fn resume_session(
        &self,
        _spec: auriga_harness_api::HarnessLaunchSpec,
        _native_session_id: String,
        _runtime: DriverRuntimeConfig,
    ) -> BoxFuture<
        '_,
        Result<auriga_harness_api::OpenedHarnessSession, auriga_harness_api::DriverError>,
    > {
        Box::pin(async { Err(auriga_harness_api::DriverError::CapabilityUnsupported) })
    }

    fn list_external_sessions(
        &self,
        _spec: auriga_harness_api::HarnessLaunchSpec,
        _cursor: Option<String>,
        _runtime: DriverRuntimeConfig,
    ) -> BoxFuture<
        '_,
        Result<
            auriga_harness_runtime::external::ExternalSessionPage,
            auriga_harness_api::DriverError,
        >,
    > {
        Box::pin(async { Err(auriga_harness_api::DriverError::CapabilityUnsupported) })
    }

    fn preview_external_session(
        &self,
        _spec: auriga_harness_api::HarnessLaunchSpec,
        _native_session_id: String,
        _runtime: DriverRuntimeConfig,
    ) -> BoxFuture<
        '_,
        Result<
            auriga_harness_runtime::external::ExternalPreviewResult,
            auriga_harness_api::DriverError,
        >,
    > {
        Box::pin(async { Err(auriga_harness_api::DriverError::CapabilityUnsupported) })
    }

    fn delete_native_session(
        &self,
        _spec: auriga_harness_api::HarnessLaunchSpec,
        _native_session_id: String,
        _runtime: DriverRuntimeConfig,
    ) -> BoxFuture<'_, Result<bool, auriga_harness_api::DriverError>> {
        Box::pin(async { Err(auriga_harness_api::DriverError::CapabilityUnsupported) })
    }
}

#[tokio::test]
async fn builtin_descriptors_and_default_registry_only_use_minimal_protocol_args() {
    let mut violations = Vec::new();

    for desc in builtin_catalog_descriptors().expect("driver catalog") {
        let args: Vec<String> = desc
            .default_args()
            .into_iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        violations.extend(validate_default_args(desc.harness_id(), &args));
    }

    let commands = Arc::new(RwLock::new(HarnessRegistryConfig::new()));
    let mut plugin_registry = DriverPluginRegistry::new().expect("driver catalog");
    plugin_registry
        .register(Arc::new(CodexDriverPlugin::new(Arc::clone(&commands))))
        .expect("register plugin");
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
    )
    .expect("driver catalog");
    let catalog = adapter
        .snapshot_harness_catalog()
        .await
        .expect("inspect catalog");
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
    assert!(
        validate_default_args(
            "claude-stream",
            &[
                "--input-format".to_owned(),
                "stream-json".to_owned(),
                "--output-format".to_owned(),
                "stream-json".to_owned(),
            ]
        )
        .is_empty()
    );
    assert!(
        validate_default_args(
            "claude-stream-eq",
            &[
                "--input-format=stream-json".to_owned(),
                "--output-format=stream-json".to_owned(),
            ]
        )
        .is_empty()
    );
    assert!(validate_default_args("pi-rpc", &["--mode".to_owned(), "rpc".to_owned()]).is_empty());
    assert!(validate_default_args("pi-rpc-eq", &["--mode=rpc".to_owned()]).is_empty());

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
        vec![
            "--input-format=stream-json".to_owned(),
            "--system-prompt".to_owned(),
            "override".to_owned(),
        ],
        vec![
            "--input-format=stream-json".to_owned(),
            "--append-system-prompt=extra".to_owned(),
        ],
        vec![
            "--input-format=stream-json".to_owned(),
            "--permission-mode".to_owned(),
            "bypassPermissions".to_owned(),
        ],
        vec![
            "--input-format=stream-json".to_owned(),
            "--dangerously-skip-permissions".to_owned(),
        ],
        vec!["--allowedTools".to_owned(), "Bash".to_owned()],
        vec!["--allowedTools=Bash".to_owned()],
        vec!["--disallowedTools=Write".to_owned()],
        vec!["--allowed-tools=Bash".to_owned()],
        vec!["--disallowed-tools=Write".to_owned()],
        vec!["--mcp-config=/tmp/mcp.json".to_owned()],
        vec!["--approval-mode=auto_edit".to_owned()],
        vec!["--yolo".to_owned()],
        vec!["--YOLO=true".to_owned()],
        vec!["--foo=bar".to_owned()],
        vec!["--input-format=text".to_owned()],
        vec!["--output-format=json".to_owned()],
        vec!["--mode=interactive".to_owned()],
        vec!["--input-format=rpc".to_owned()],
        vec!["--mode".to_owned(), "stream-json".to_owned()],
        vec!["--input-format".to_owned()],
        vec!["--output-format".to_owned()],
        vec!["--mode".to_owned()],
        vec!["stream-json".to_owned()],
        vec!["rpc".to_owned()],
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
        "crates/node/src/harness_adapter",
        "crates/harness-runtime/src",
        "crates/harness-protocol/src",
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
fn dbnd_009_no_unchecked_instance_access_in_products_or_examples() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut packages = vec![root.join("clients/apps/desktop/src-tauri")];
    packages.extend(
        std::fs::read_dir(root.join("crates"))
            .expect("packages")
            .map(|entry| entry.expect("package").path())
            .filter(|path| path.join("Cargo.toml").is_file()),
    );
    let mut files = Vec::new();
    for package in packages {
        collect_rust_files(&package.join("src"), &mut files);
        if package.join("examples").is_dir() {
            collect_rust_files(&package.join("examples"), &mut files);
        }
        if package.join("build.rs").is_file() {
            files.push(package.join("build.rs"));
        }
    }
    let mut definitions = 0;
    let mut violations = Vec::new();
    for file in files {
        let path = file
            .strip_prefix(&root)
            .unwrap()
            .to_string_lossy()
            .replace('\\', "/");
        let source = std::fs::read_to_string(&file).expect("Rust source");
        let (count, found) = unchecked_instance_access(&path, &source);
        definitions += count;
        violations.extend(found);
    }
    assert!(violations.is_empty(), "裸驱动实例访问：{violations:?}");
    assert_eq!(definitions, 2, "保留原声明与工厂实现");
}

fn unchecked_instance_access(path: &str, source: &str) -> (usize, Vec<String>) {
    let code = mask_rust_literals(&strip_cfg_test_items(&strip_rust_comments(source)));
    let tokens = tokenize_path_tokens(&code);
    let mut definitions = 0;
    let mut violations = Vec::new();
    for (i, token) in tokens.iter().enumerate() {
        if token.text != "independent_driver" {
            continue;
        }
        if matches!(
            path,
            "crates/harness-runtime/src/harness_adapter/spi.rs"
                | "crates/harness-runtime/src/harness_adapter/factory.rs"
        ) && i > 0
            && tokens[i - 1].text == "fn"
            && definitions == 0
        {
            definitions += 1;
        } else {
            violations.push(format!("{path}:{}", token.line));
        }
    }
    (definitions, violations)
}

#[test]
fn dbnd_009_detects_calls_qualified_paths_and_method_references() {
    let owner = "crates/harness-runtime/src/harness_adapter/spi.rs";
    let definition = "fn independent_driver(&self) {}";
    assert_eq!(unchecked_instance_access(owner, definition), (1, vec![]));
    assert_eq!(
        unchecked_instance_access("examples/a.rs", definition)
            .1
            .len(),
        1
    );
    for source in [
        "x.independent_driver();",
        "x. /* ignore */ r#independent_driver();",
        "<T as HarnessDriverBackend>::independent_driver(x);",
        "let f = HarnessDriverBackend::independent_driver;",
        "let f = T::\nindependent_driver;",
    ] {
        assert_eq!(unchecked_instance_access(owner, source).1.len(), 1);
    }
    let safe = r#"// x.independent_driver()
        fn checked() { let _ = "independent_driver"; }
        #[cfg(test)] fn fixture() { x.independent_driver(); }"#;
    assert_eq!(unchecked_instance_access(owner, safe), (0, vec![]));
}

#[test]
fn rust_source_scanner_self_check_ignores_comments_and_cfg_test_and_catches_injections() {
    let benign_source = r##"
        // 严禁私加 -c thread_unload_delay_secs=5、--config 或 --dangerously-skip-permissions
        /* 外层注释 /* 嵌套块注释 --model --sandbox --system-prompt thread_unload_delay_secs=0 */ */
        pub fn build_args<'a>(hint: &'a str) -> Vec<&'a str> {
            let _label = "config_path";
            let _fmt = "--output-format=stream-json";
            let _mode = "--mode=rpc";
            vec![
                "app-server",
                "--stdio",
                "--input-format",
                "stream-json",
                "--mode",
                "rpc",
                hint,
            ]
        }

        #[cfg(test)]
        #[allow(dead_code)]
        mod tests {
            #[test]
            fn fixture_allows_assertions_with_braces() {
                let raw = r#"{"exec":["-c","thread_unload_delay_secs=5"]}"#;
                let brace = '{';
                assert!(raw.contains(brace));
                assert!(!["--model", "--sandbox", "--yolo"].is_empty());
            }
        }
    "##;
    let benign_hits = scan_production_rust_source("virtual/benign.rs", benign_source);
    assert!(
        benign_hits.is_empty(),
        "正向自检失败：注释、#[cfg(test)] 与纯协议入口开关不应触发误报：{benign_hits:?}"
    );

    let bad_samples = [
        r#"fn bad() { let args = ["-c", "thread_unload_delay_secs=5"]; let _ = args; }"#,
        r#"fn bad() { let s = "--config=model=gpt-5"; let _ = s; }"#,
        r##"fn bad() { let s = r#"thread_unload_delay_secs=0"#; let _ = s; }"##,
        r#"fn bad() { let s = "--model"; let _ = s; }"#,
        r#"fn bad() { let s = "--sandbox=workspace-write"; let _ = s; }"#,
        r#"fn bad() { let s = "-cthread_unload_delay_secs=1"; let _ = s; }"#,
        r#"fn bad() { let s = "--system-prompt"; let _ = s; }"#,
        r#"fn bad() { let s = "--append-system-prompt=foo"; let _ = s; }"#,
        r#"fn bad() { let s = "--permission-mode=bypass"; let _ = s; }"#,
        r#"fn bad() { let s = "--dangerously-skip-permissions"; let _ = s; }"#,
        r#"fn bad() { let s = "--allowedTools"; let _ = s; }"#,
        r#"fn bad() { let s = "--allowedTools=Bash"; let _ = s; }"#,
        r#"fn bad() { let s = "--disallowedTools"; let _ = s; }"#,
        r#"fn bad() { let s = "--allowed-tools=Bash"; let _ = s; }"#,
        r#"fn bad() { let s = "--disallowed-tools"; let _ = s; }"#,
        r#"fn bad() { let s = "--mcp-config"; let _ = s; }"#,
        r#"fn bad() { let s = "--approval-mode=yolo"; let _ = s; }"#,
        r#"fn bad() { let s = "--yolo"; let _ = s; }"#,
        r#"fn bad() { let s = "--YOLO=1"; let _ = s; }"#,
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
        if let Err(err) = check_cold_capabilities(id, &caps.models, caps.default_model.as_deref()) {
            panic!("{err}");
        }
    }

    let mut plugin_registry = DriverPluginRegistry::new().expect("driver catalog");
    plugin_registry
        .register(Arc::new(CodexDriverPlugin::new(Arc::clone(&commands))))
        .expect("register plugin");
    for plugin_id in plugin_registry.plugin_ids() {
        let backend = plugin_registry
            .backend_for(&plugin_id)
            .unwrap_or_else(|| panic!("已注册插件 {plugin_id} 缺少后端实例"));
        let caps = backend.capabilities_with_env(&plugin_id, &empty_env);
        if let Err(err) =
            check_cold_capabilities(&plugin_id, &caps.models, caps.default_model.as_deref())
        {
            panic!("{err}");
        }
    }

    let adapter = HostHarnessAdapter::with_env_and_timeout(
        ManagedProcessRegistry::new(),
        HarnessRegistryConfig::new(),
        empty_env,
        Duration::from_secs(2),
    )
    .expect("driver catalog");
    let doctor_entries = adapter
        .inspect_harness_doctor_entries(false)
        .await
        .expect("inspect harnesses");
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
        if let Err(err) = check_cold_capabilities(
            &entry.harness_id,
            &entry.capabilities.models,
            entry.capabilities.default_model.as_deref(),
        ) {
            panic!("{err}");
        }
    }
}

#[test]
fn cold_capabilities_guard_self_check_rejects_static_model_fallback() {
    assert!(check_cold_capabilities("clean", &[], None).is_ok());

    let with_static_list = HarnessCapabilities {
        models: vec!["gpt-5.4".to_owned()],
        ..HarnessCapabilities::default()
    };
    assert!(
        check_cold_capabilities(
            "bad-list",
            &with_static_list.models,
            with_static_list.default_model.as_deref()
        )
        .is_err()
    );

    let with_default_model = HarnessCapabilities {
        default_model: Some("gpt-5.4".to_owned()),
        ..HarnessCapabilities::default()
    };
    assert!(
        check_cold_capabilities(
            "bad-default",
            &with_default_model.models,
            with_default_model.default_model.as_deref()
        )
        .is_err()
    );
}

#[tokio::test]
async fn native_plugin_missing_binary_errors_without_falling_back_to_acp() {
    let empty_env = LoginEnvSnapshot::from_filtered_map(BTreeMap::new());
    let commands = HarnessRegistryConfig::from_lookup(|key| match key {
        "AURIGA_CODEX_ACP_CMD" => Some("/legacy/fake-codex-acp".to_owned()),
        "AURIGA_CODEX_DRIVER" => Some("acp".to_owned()),
        _ => None,
    })
    .expect("driver catalog");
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
    )
    .expect("driver catalog");

    let catalog = adapter
        .snapshot_harness_catalog()
        .await
        .expect("inspect catalog");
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
    adapter
        .register_native_backend(
            "custom-native-plugin",
            Arc::clone(&mock_backend) as Arc<dyn HarnessDriverBackend>,
        )
        .expect("register plugin");
    adapter.set_command(
        "custom-native-plugin",
        HarnessCommandSpec {
            program: PathBuf::from("fake-acp-binary"),
            args: Vec::new(),
            env_overrides: BTreeMap::new(),
            ..HarnessCommandSpec::default()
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

#[derive(Clone, Debug)]
struct NativePluginLiteralRule {
    id: String,
    session_prefix: Option<String>,
    upper_env_prefix: String,
    storage_env_var: Option<String>,
    storage_dir_name: Option<String>,
}

fn collect_registered_native_plugin_literal_rules() -> Vec<NativePluginLiteralRule> {
    let commands = Arc::new(RwLock::new(HarnessRegistryConfig::new()));
    let registry = builtin_plugin_registry(commands).expect("driver catalog");
    native_plugin_literal_rules(registry.unique_plugins())
}

fn native_plugin_literal_rules(
    plugins: impl IntoIterator<Item = Arc<dyn HarnessDriverPlugin>>,
) -> Vec<NativePluginLiteralRule> {
    plugins
        .into_iter()
        .filter(|plugin| plugin.descriptor().driver_track() == DriverTrack::Native)
        .map(|plugin| {
            let id = plugin.harness_id().trim().to_owned();
            let upper_env_prefix = format!("AURIGA_{}_", id.to_ascii_uppercase());
            let session_prefix = plugin.native_session_prefix().map(|p| p.trim().to_owned());
            let (storage_env_var, storage_dir_name) = plugin
                .descriptor()
                .native_storage_dir_spec()
                .map_or((None, None), |(env_var, dir_name)| {
                    (Some(env_var.to_owned()), Some(dir_name.to_owned()))
                });
            NativePluginLiteralRule {
                id,
                session_prefix,
                upper_env_prefix,
                storage_env_var,
                storage_dir_name,
            }
        })
        .collect()
}

const ALLOW_PROBE_FIXTURES_START: &str = "// harness-governance:allow-probe-fixtures-start";
const ALLOW_PROBE_FIXTURES_END: &str = "// harness-governance:allow-probe-fixtures-end";
const PROBE_HARNESS_REL_PATH: &str = "crates/node/src/probe_harness.rs";

/// 在剥离注释前处理 `probe_harness.rs` 成对夹具豁免标记并校验非法/未闭合/跨文件伪造标记。
fn preprocess_probe_fixture_markers(rel_path: &str, source: &str) -> (String, Vec<String>) {
    let is_probe_harness = rel_path == PROBE_HARNESS_REL_PATH;
    let mut violations = Vec::new();
    let mut masked_lines = Vec::new();
    let mut in_block = false;

    for (idx, line) in source.split('\n').enumerate() {
        let line_no = idx + 1;
        let trimmed = line.trim();
        let has_cr = line.ends_with('\r');
        let push_blank = |out: &mut Vec<String>| {
            out.push(if has_cr {
                "\r".to_owned()
            } else {
                String::new()
            });
        };

        if trimmed == ALLOW_PROBE_FIXTURES_START {
            if !is_probe_harness {
                violations.push(format!(
                    "{rel_path}:{line_no}: 仅 {PROBE_HARNESS_REL_PATH} 允许声明 {ALLOW_PROBE_FIXTURES_START}"
                ));
            } else if in_block {
                violations.push(format!(
                    "{rel_path}:{line_no}: 禁止嵌套重复声明 {ALLOW_PROBE_FIXTURES_START}"
                ));
            } else {
                in_block = true;
            }
            push_blank(&mut masked_lines);
            continue;
        }
        if trimmed == ALLOW_PROBE_FIXTURES_END {
            if !is_probe_harness {
                violations.push(format!(
                    "{rel_path}:{line_no}: 仅 {PROBE_HARNESS_REL_PATH} 允许声明 {ALLOW_PROBE_FIXTURES_END}"
                ));
            } else if !in_block {
                violations.push(format!(
                    "{rel_path}:{line_no}: 发现未配对的孤立 {ALLOW_PROBE_FIXTURES_END}"
                ));
            } else {
                in_block = false;
            }
            push_blank(&mut masked_lines);
            continue;
        }
        if trimmed.starts_with("//") && trimmed.contains("allow-probe-fixtures") {
            violations.push(format!(
                "{rel_path}:{line_no}: 发现非法或变体的 allow-probe-fixtures 豁免注释标记"
            ));
        }

        if in_block && is_probe_harness {
            push_blank(&mut masked_lines);
        } else {
            masked_lines.push(line.to_owned());
        }
    }

    if in_block {
        violations.push(format!(
            "{rel_path}: {ALLOW_PROBE_FIXTURES_START} 缺少配对的闭合标记 {ALLOW_PROBE_FIXTURES_END}"
        ));
    }

    (masked_lines.join("\n"), violations)
}

fn contains_storage_dir_literal(trimmed: &str, dir_name: &str) -> bool {
    trimmed == dir_name
        || trimmed.contains(&format!("/{dir_name}"))
        || trimmed.contains(&format!("\\{dir_name}"))
        || trimmed.contains(&format!("{dir_name}/"))
        || trimmed.contains(&format!("{dir_name}\\"))
}

/// 同一起点只归最长前缀所有。字面量中其他位置仍逐次检查，避免漏掉独立的短前缀。
fn contains_plugin_prefix(literal: &str, prefix: &str, rules: &[NativePluginLiteralRule]) -> bool {
    literal.match_indices(prefix).any(|(offset, _)| {
        !rules
            .iter()
            .filter_map(|rule| rule.session_prefix.as_deref())
            .any(|other| other.len() > prefix.len() && literal[offset..].starts_with(other))
    })
}

fn scan_native_plugin_literals_source(
    rel_path: &str,
    source: &str,
    rules: &[NativePluginLiteralRule],
) -> Vec<String> {
    let (masked_source, mut violations) = preprocess_probe_fixture_markers(rel_path, source);
    let no_comments = strip_rust_comments(&masked_source);
    let prod_only = strip_cfg_test_items(&no_comments);

    for (line, lit) in extract_rust_string_literals(&prod_only) {
        let trimmed = lit.trim();
        if trimmed.is_empty() {
            continue;
        }
        for rule in rules {
            let owned_dir_prefix = format!(
                "crates/harness-runtime/src/harness_adapter/drivers/{}/",
                rule.id
            );
            if rel_path.starts_with(&owned_dir_prefix) {
                continue;
            }
            if trimmed.eq_ignore_ascii_case(&rule.id) {
                violations.push(format!(
                    "{rel_path}:{line}: 非插件所属模块禁止硬编码已注册原生插件 ID 字面量 {trimmed:?}"
                ));
            }
            if let Some(ref prefix) = rule.session_prefix
                && contains_plugin_prefix(trimmed, prefix, rules)
            {
                violations.push(format!(
                    "{rel_path}:{line}: 非插件所属模块禁止硬编码原生会话前缀字面量 {trimmed:?}"
                ));
            }
            if trimmed.contains(&rule.upper_env_prefix) {
                violations.push(format!(
                    "{rel_path}:{line}: 非插件所属模块禁止硬编码原生插件环境变量前缀 {trimmed:?}"
                ));
            }
            if let Some(ref env_var) = rule.storage_env_var
                && trimmed.contains(env_var)
            {
                violations.push(format!(
                    "{rel_path}:{line}: 非插件所属模块禁止硬编码原生存储环境变量 {trimmed:?}"
                ));
            }
            if let Some(ref dir_name) = rule.storage_dir_name
                && contains_storage_dir_literal(trimmed, dir_name)
            {
                violations.push(format!(
                    "{rel_path}:{line}: 非插件所属模块禁止硬编码原生存储目录 {trimmed:?}"
                ));
            }
        }
    }

    violations
}

#[test]
fn host_sources_isolate_registered_native_plugin_literals() {
    let rules = collect_registered_native_plugin_literal_rules();
    assert!(
        !rules.is_empty(),
        "builtin_plugin_registry 不应为空，确保原生插件字面量隔离规则不退化"
    );
    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut files = Vec::new();
    collect_rust_files(&repo_root.join("crates/node/src"), &mut files);
    collect_rust_files(&repo_root.join("crates/harness-runtime/src"), &mut files);
    assert!(
        files.len() >= 15,
        "预期扫描 crates/node/src/ 生产源码数 >= 15，实际为 {}",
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
        violations.extend(scan_native_plugin_literals_source(
            &rel_path, &source, &rules,
        ));
    }

    assert!(
        violations.is_empty(),
        "发现违反原生插件字面量隔离红线（零业务模块白名单）的生产源码：\n{}",
        violations.join("\n")
    );
}

struct FixtureNativeDescriptor(&'static str);

impl HarnessDescriptor for FixtureNativeDescriptor {
    fn harness_id(&self) -> &str {
        self.0
    }

    fn driver_track(&self) -> DriverTrack {
        DriverTrack::Native
    }
}

fn mixed_catalog_rules() -> Vec<NativePluginLiteralRule> {
    let commands = Arc::new(RwLock::new(HarnessRegistryConfig::new()));
    let mut plugins: Vec<Arc<dyn HarnessDriverPlugin>> = vec![
        Arc::new(StaticDriverPlugin::new(
            Arc::new(GenericAcpDescriptor::new("shared")),
            Arc::new(AcpBackend::new(Arc::clone(&commands))),
        )),
        Arc::new(CodexDriverPlugin::new(commands)),
    ];
    for (id, prefix) in [
        ("first", "pi-rpc:"),
        ("nested", " pi-rpc:ext: "),
        ("second", "claude-stream:"),
    ] {
        plugins.push(Arc::new(
            StaticDriverPlugin::new(
                Arc::new(FixtureNativeDescriptor(id)),
                Arc::new(MissingBinaryNativeBackend::new()),
            )
            .with_native_session_prefix(Some(prefix)),
        ));
    }
    native_plugin_literal_rules(plugins)
}

#[test]
fn native_prefix_ownership_leaves_no_vendor_literals_in_spi() {
    let rules = mixed_catalog_rules();
    assert_eq!(
        rules
            .iter()
            .map(|rule| rule.id.as_str())
            .collect::<Vec<_>>(),
        ["codex", "first", "nested", "second"]
    );
    let hits = scan_native_plugin_literals_source(
        "crates/harness-runtime/src/harness_adapter/spi.rs",
        include_str!("../../harness-runtime/src/harness_adapter/spi.rs"),
        &rules,
    );
    assert!(hits.is_empty(), "{hits:?}");
}

#[test]
fn mixed_catalog_checks_shared_and_acp_sources_against_native_rules_only() {
    let rules = mixed_catalog_rules();
    for path in [
        "crates/harness-runtime/src/harness_adapter/spi.rs",
        "crates/harness-runtime/src/harness_adapter/drivers/mod.rs",
        "crates/harness-runtime/src/harness_adapter/drivers/acp/backend.rs",
    ] {
        let scan = |source: &str| scan_native_plugin_literals_source(path, source, &rules);
        assert!(scan(r#"let _ = ("shared", "AURIGA_SHARED_ACP_CMD", "acp:session");"#).is_empty());
        for literal in [
            "first",
            "pi-rpc:1",
            "claude-stream:1",
            "AURIGA_FIRST_CMD",
            "CODEX_HOME",
            ".codex",
        ] {
            assert!(
                !scan(&format!("let _ = {literal:?};")).is_empty(),
                "{path} 漏报 {literal}"
            );
        }
    }
}

#[test]
fn nested_prefix_ownership_does_not_mask_a_separate_short_prefix() {
    let rules = mixed_catalog_rules();
    let scan = |driver, source| {
        scan_native_plugin_literals_source(
            &format!("crates/harness-runtime/src/harness_adapter/drivers/{driver}/plugin.rs"),
            source,
            &rules,
        )
    };
    let nested = r#"let _ = "pi-rpc:ext:1";"#;
    assert!(scan("nested", nested).is_empty());
    assert_eq!(scan("first", nested).len(), 1);
    assert_eq!(
        scan("nested", r#"let _ = "pi-rpc:ext:1 pi-rpc:2";"#).len(),
        1
    );
}

#[test]
fn native_plugin_literal_guard_self_check_enforces_rules_and_markers() {
    let rules = collect_registered_native_plugin_literal_rules();

    let benign_generic = r#"
        // 注释里的 "codex" / "codex-thread:" / CODEX_HOME 不应报警
        pub fn helper() -> &'static str {
            "standard-acp"
        }
        #[cfg(test)]
        mod tests {
            fn test_helper() {
                let _ = ("codex", "codex-thread:1", "AURIGA_CODEX_APP_SERVER_CMD", "CODEX_HOME", ".codex");
            }
        }
    "#;
    assert!(
        scan_native_plugin_literals_source("crates/node/src/runtime.rs", benign_generic, &rules)
            .is_empty()
    );

    let benign_probe_block = r#"
        // harness-governance:allow-probe-fixtures-start
        const FIXTURE: &str = "codex";
        const FIXTURE_ENV: &str = "CODEX_HOME";
        // harness-governance:allow-probe-fixtures-end
        pub fn ok() -> &'static str { "probe" }
    "#;
    assert!(
        scan_native_plugin_literals_source(PROBE_HARNESS_REL_PATH, benign_probe_block, &rules)
            .is_empty()
    );

    let benign_owned_driver = r#"
        pub const PREFIX: &str = "codex-thread:";
        pub const DIR: &str = ".codex";
    "#;
    assert!(
        scan_native_plugin_literals_source(
            "crates/harness-runtime/src/harness_adapter/drivers/codex/plugin.rs",
            benign_owned_driver,
            &rules,
        )
        .is_empty()
    );

    for bad_code in [
        r#"fn bad() { let _ = "codex"; }"#,
        r#"fn bad() { let _ = "codex-thread:abc"; }"#,
        r#"fn bad() { let _ = "AURIGA_CODEX_APP_SERVER_CMD"; }"#,
        r#"fn bad() { let _ = "CODEX_HOME"; }"#,
        r#"fn bad() { let _ = ".codex"; }"#,
    ] {
        let hits =
            scan_native_plugin_literals_source("crates/node/src/runtime.rs", bad_code, &rules);
        assert!(
            !hits.is_empty(),
            "负向自检失败：应当拦截业务模块注入的原生字面量 -> {bad_code}"
        );
    }

    // 伪造/未闭合/孤立/嵌套/跨文件豁免标记均须拦截
    assert!(
        !scan_native_plugin_literals_source(
            "crates/node/src/runtime.rs",
            "// harness-governance:allow-probe-fixtures-start\nlet _ = \"codex\";\n// harness-governance:allow-probe-fixtures-end",
            &rules,
        )
        .is_empty(),
        "非 probe_harness.rs 文件严禁使用 allow-probe-fixtures 标记"
    );
    assert!(
        !scan_native_plugin_literals_source(
            PROBE_HARNESS_REL_PATH,
            "// harness-governance:allow-probe-fixtures-start\nconst X: &str = \"x\";",
            &rules,
        )
        .is_empty(),
        "未闭合 allow-probe-fixtures-start 必须报错"
    );
    assert!(
        !scan_native_plugin_literals_source(
            PROBE_HARNESS_REL_PATH,
            "// harness-governance:allow-probe-fixtures-end\nfn x() {}",
            &rules,
        )
        .is_empty(),
        "孤立 allow-probe-fixtures-end 必须报错"
    );
    assert!(
        !scan_native_plugin_literals_source(
            PROBE_HARNESS_REL_PATH,
            "// harness-governance:allow-probe-fixtures-start\n// harness-governance:allow-probe-fixtures-start\n// harness-governance:allow-probe-fixtures-end",
            &rules,
        )
        .is_empty(),
        "嵌套 allow-probe-fixtures-start 必须报错"
    );
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum CrossImportLayer {
    Drivers,
    Engines,
}

impl CrossImportLayer {
    fn root_rel(self) -> &'static str {
        match self {
            Self::Drivers => "crates/harness-runtime/src/harness_adapter/drivers",
            Self::Engines => "crates/harness-protocol/src/engines",
        }
    }

    fn layer_ident(self) -> &'static str {
        match self {
            Self::Drivers => "drivers",
            Self::Engines => "engines",
        }
    }

    fn crate_prefix(self) -> &'static [&'static str] {
        match self {
            Self::Drivers => &["crate", "harness_adapter", "drivers"],
            Self::Engines => &["crate", "engines"],
        }
    }
}

/// 遮蔽生产源码中的字符串与字符字面量（保留 `\n` 行号），避免字符串内伪路径误触发静态导入扫描。
fn mask_rust_literals(prod_code: &str) -> String {
    let chars: Vec<char> = prod_code.chars().collect();
    let mut out = String::with_capacity(prod_code.len());
    let mut i = 0usize;
    while i < chars.len() {
        if let Some((prefix_len, hashes)) = match_raw_string_start(&chars, i) {
            let (end, _) = scan_raw_string(&chars, i, prefix_len, hashes);
            push_masked(&mut out, &chars, i, end);
            i = end;
            continue;
        }
        if let Some(prefix_len) = match_quoted_string_start(&chars, i) {
            let (end, _) = scan_quoted_string(&chars, i, prefix_len);
            push_masked(&mut out, &chars, i, end);
            i = end;
            continue;
        }
        if let Some(end) = match_char_literal_end(&chars, i) {
            push_masked(&mut out, &chars, i, end);
            i = end;
            continue;
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

#[derive(Clone, Debug)]
struct PathToken {
    line: usize,
    text: String,
}

fn tokenize_path_tokens(masked_code: &str) -> Vec<PathToken> {
    let chars: Vec<char> = masked_code.chars().collect();
    let mut tokens = Vec::new();
    let mut i = 0usize;
    let mut line = 1usize;

    while i < chars.len() {
        let ch = chars[i];
        if ch == '\n' {
            line += 1;
            i += 1;
            continue;
        }
        if ch.is_whitespace() {
            i += 1;
            continue;
        }
        if ch == ':' && chars.get(i + 1).copied() == Some(':') {
            tokens.push(PathToken {
                line,
                text: "::".to_owned(),
            });
            i += 2;
            continue;
        }
        if matches!(ch, '{' | '}' | ',' | ';' | '(' | ')' | '[' | ']') {
            tokens.push(PathToken {
                line,
                text: ch.to_string(),
            });
            i += 1;
            continue;
        }
        if is_ident_continue(ch) {
            let start = i;
            i += 1;
            while i < chars.len() && is_ident_continue(chars[i]) {
                i += 1;
            }
            let ident: String = chars[start..i].iter().collect();
            tokens.push(PathToken { line, text: ident });
            continue;
        }
        tokens.push(PathToken {
            line,
            text: ch.to_string(),
        });
        i += 1;
    }
    tokens
}

/// 从 `tokens[pos..]` 递归展开形如 `a::b::{c, d::e}` 的路径组合并交由 `visit` 检查每条完整路径。
fn visit_expanded_path_group<F>(
    tokens: &[PathToken],
    mut pos: usize,
    prefix: &[String],
    visit: &mut F,
) -> usize
where
    F: FnMut(usize, &[String]),
{
    loop {
        while pos < tokens.len() && tokens[pos].text == "," {
            pos += 1;
        }
        if pos >= tokens.len() || tokens[pos].text == "}" {
            break;
        }
        let mut branch = prefix.to_vec();
        let mut start_line = tokens[pos].line;
        loop {
            if pos >= tokens.len() {
                break;
            }
            let tok = &tokens[pos];
            if tok.text == "{" {
                pos = visit_expanded_path_group(tokens, pos + 1, &branch, visit);
                if pos < tokens.len() && tokens[pos].text == "}" {
                    pos += 1;
                }
                branch.clear();
                break;
            }
            if matches!(tok.text.as_str(), "," | "}" | ";") {
                break;
            }
            if tok.text == "::" {
                pos += 1;
                continue;
            }
            if tok.text == "*" {
                branch.push("*".to_owned());
                pos += 1;
                break;
            }
            if tok.text.chars().all(is_ident_continue) {
                if branch.len() == prefix.len() {
                    start_line = tok.line;
                }
                branch.push(tok.text.clone());
                pos += 1;
                if pos < tokens.len() && tokens[pos].text == "::" {
                    pos += 1;
                    continue;
                }
                if pos + 1 < tokens.len() && tokens[pos].text == "as" {
                    pos += 2;
                    if pos < tokens.len() && tokens[pos].text.chars().all(is_ident_continue) {
                        pos += 1;
                    }
                }
                break;
            }
            break;
        }
        if branch.len() > prefix.len() {
            visit(start_line, &branch);
        }
        if pos < tokens.len() && tokens[pos].text == "," {
            pos += 1;
        } else {
            break;
        }
    }
    pos
}

/// 抽取源码中全部带 `::` 或 `{}` 的路径组并校验跨目录引用。
fn scan_cross_import_source(
    rel_in_layer: &str,
    owner: &str,
    layer: CrossImportLayer,
    peers: &[String],
    source: &str,
) -> Vec<String> {
    let no_comments = strip_rust_comments(source);
    let prod_only = strip_cfg_test_items(&no_comments);
    let masked = mask_rust_literals(&prod_only);
    let tokens = tokenize_path_tokens(&masked);

    // 计算当前文件相对层根所需的 `super::` 个数（owner/mod.rs=1, owner/x.rs=2, owner/sub/x.rs=3）
    let parts: Vec<&str> = rel_in_layer.split('/').collect();
    let supers_to_root = if parts.last() == Some(&"mod.rs") {
        parts.len().saturating_sub(1).max(1)
    } else {
        parts.len()
    };

    let mut violations = Vec::new();
    let mut check_path = |line: usize, segs: &[String]| {
        if segs.is_empty() {
            return;
        }
        let target_peer: Option<&str> = if segs.len() > layer.crate_prefix().len()
            && segs
                .iter()
                .take(layer.crate_prefix().len())
                .map(String::as_str)
                .eq(layer.crate_prefix().iter().copied())
        {
            Some(segs[layer.crate_prefix().len()].as_str())
        } else if segs.len() >= 2 && segs[0] == layer.layer_ident() {
            Some(segs[1].as_str())
        } else if segs.len() > supers_to_root
            && segs.iter().take(supers_to_root).all(|s| s == "super")
        {
            Some(segs[supers_to_root].as_str())
        } else {
            None
        };

        if let Some(target) = target_peer
            && target != owner
            && peers.iter().any(|p| p == target)
        {
            violations.push(format!(
                "{}/{rel_in_layer}:{line}: 禁止 `{owner}` 跨目录引用同层 `{target}`（路径：{}）",
                layer.root_rel(),
                segs.join("::")
            ));
        }
    };

    let mut i = 0usize;
    while i < tokens.len() {
        let is_path_head = tokens[i].text.chars().all(is_ident_continue)
            && tokens.get(i + 1).is_some_and(|t| t.text == "::");
        if is_path_head {
            let next_i = visit_expanded_path_group(&tokens, i, &[], &mut check_path);
            i = next_i.max(i + 1);
            continue;
        }
        i += 1;
    }

    violations
}

fn scan_layer_no_cross_imports(repo_root: &Path, layer: CrossImportLayer) -> Vec<String> {
    let layer_dir = repo_root.join(layer.root_rel());
    let entries = std::fs::read_dir(&layer_dir)
        .unwrap_or_else(|err| panic!("无法读取层目录 {}: {err}", layer_dir.display()));
    let mut peers = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir()
            && let Some(name) = path.file_name().and_then(|s| s.to_str())
            && name != "tests"
        {
            peers.push(name.to_owned());
        }
    }
    peers.sort();
    assert!(
        peers.len() >= 2,
        "预期 {} 至少包含 2 个驱动/引擎子目录，实际为 {peers:?}",
        layer.root_rel()
    );

    let mut violations = Vec::new();
    for owner in &peers {
        let mut files = Vec::new();
        collect_rust_files(&layer_dir.join(owner), &mut files);
        assert!(
            !files.is_empty(),
            "驱动/引擎子目录 {}/{owner} 不应为空",
            layer.root_rel()
        );
        for path in files {
            let rel_in_layer = path
                .strip_prefix(&layer_dir)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            let source = std::fs::read_to_string(&path)
                .unwrap_or_else(|err| panic!("无法读取 {rel_in_layer}: {err}"));
            violations.extend(scan_cross_import_source(
                &rel_in_layer,
                owner,
                layer,
                &peers,
                &source,
            ));
        }
    }
    violations
}

#[test]
fn drivers_and_engines_never_cross_import() {
    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let mut violations = scan_layer_no_cross_imports(&repo_root, CrossImportLayer::Drivers);
    violations.extend(scan_layer_no_cross_imports(
        &repo_root,
        CrossImportLayer::Engines,
    ));
    assert!(
        violations.is_empty(),
        "发现驱动/引擎同层跨目录横向互引违例：\n{}",
        violations.join("\n")
    );
}

#[test]
fn cross_import_guard_self_check_detects_all_forms() {
    let driver_peers = vec!["acp".to_owned(), "codex".to_owned()];
    let engine_peers = vec!["acp".to_owned(), "codex_app_server".to_owned()];

    // 正向：同目录内 super:: / 跨注释与字符串中的路径均放行
    let benign_driver = r#"
        // use super::super::acp::AcpBackend;
        use super::session::NativeThreadRoute;
        use crate::harness_adapter::drivers::codex::CodexDescriptor;
        pub fn note() -> &'static str { "super::super::acp::AcpBackend" }
        #[cfg(test)]
        mod tests { use super::super::super::acp::AcpBackend; }
    "#;
    assert!(
        scan_cross_import_source(
            "codex/daemon.rs",
            "codex",
            CrossImportLayer::Drivers,
            &driver_peers,
            benign_driver,
        )
        .is_empty()
    );

    // 负向 1：mod.rs 单层 super::<y>
    assert!(
        !scan_cross_import_source(
            "codex/mod.rs",
            "codex",
            CrossImportLayer::Drivers,
            &driver_peers,
            "use super::acp::AcpBackend;",
        )
        .is_empty(),
        "mod.rs 单层 super::<y> 必须拦截"
    );

    // 负向 2：子文件 super::super::<y>（含花括号分组 use）
    assert!(
        !scan_cross_import_source(
            "codex/daemon.rs",
            "codex",
            CrossImportLayer::Drivers,
            &driver_peers,
            "use super::super::{codex::CodexDescriptor, acp::AcpBackend};",
        )
        .is_empty(),
        "子文件 super::super::{{..., <y>}} 分组必须拦截"
    );

    // 负向 3：drivers::<y> 与 engines::<y>
    assert!(
        !scan_cross_import_source(
            "acp/backend.rs",
            "acp",
            CrossImportLayer::Drivers,
            &driver_peers,
            "let _ = drivers::codex::CODEX_NATIVE_SESSION_PREFIX;",
        )
        .is_empty()
    );
    assert!(
        !scan_cross_import_source(
            "acp/mod.rs",
            "acp",
            CrossImportLayer::Engines,
            &engine_peers,
            "use super::codex_app_server::CodexMultiplexClient;",
        )
        .is_empty()
    );

    // 负向 4：完整 crate:: 路径（drivers 与 engines 两层）
    assert!(
        !scan_cross_import_source(
            "acp/session.rs",
            "acp",
            CrossImportLayer::Drivers,
            &driver_peers,
            "use crate::harness_adapter::drivers::codex::CodexDriverPlugin;",
        )
        .is_empty()
    );
    assert!(
        !scan_cross_import_source(
            "codex_app_server/connection.rs",
            "codex_app_server",
            CrossImportLayer::Engines,
            &engine_peers,
            "use crate::engines::acp::AcpConnection;",
        )
        .is_empty()
    );
}
