//! Windows 两阶段可执行发现与受限 npm `.cmd` shim 无 Shell 静态解析器。
//!
//! # 安全边界（Fail-Close）
//!
//! 1. **第一阶段全 `PATH` 原生二进制优先**：对不带已知扩展名的命令名，先扫描全量 `PATH`
//!    中的 `.exe` / `.com`（严格移除空扩展名盲目命中，绝不误命中同目录 `#!/bin/sh` 无扩展名脚本），
//!    确保后序 `PATH` 目录中的原生可执行文件永不被前序 `.cmd` 遮蔽；
//! 2. **第二阶段受限 `.cmd` shim 静态解析**：仅当全量 `PATH` 无原生 `.exe` / `.com` 时扫描 `.cmd`，
//!    遇到首个 `.cmd` 文件立即执行白名单结构匹配（支持标准现代/旧版 `cmd-shim` 模板及白名单静态 Node 运行时标志），
//!    任何格式异常、注入企图、路径逃逸或缺失原生 `node.exe` 一律 Fail-Close 拦截；
//! 3. **双端物理规范化**：对 shim 所在目录与入口 JS 脚本分别执行物理 `canonicalize` 后核验目录包含关系，
//!    兼容 `nvm-windows` / `fnm` Junction 与目录空格，同时阻断软链接/Junction 越界逃逸；
//! 4. **零 Shell 拉起**：始终返回原生 `node.exe`（或原生二进制）与不可被 `customArgs` 覆盖的固定入口前缀。

use std::ffi::OsString;
use std::fs::File;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

use crate::env::LoginEnvSnapshot;
use crate::error::PlatformError;

/// 允许静态解析的 `.cmd` shim 最大字节上限（4 KiB）。
pub const MAX_CMD_SHIM_BYTES: usize = 4096;

/// 单个 shim 允许携带的最大静态安全 Node 运行时标志数。
const MAX_SAFE_NODE_FLAGS: usize = 8;

/// 单个静态安全 Node 运行时标志最大字节长度。
const MAX_SAFE_NODE_FLAG_BYTES: usize = 128;

/// 现代 `cmd-shim` 尾行常见无窗口标题引导前缀（严格 9 个词法单元）。
const MODERN_SHIM_PREFIX_TOKENS: [&str; 9] = [
    "endlocal",
    "&",
    "goto",
    "#_undefined_#",
    "2>nul",
    "||",
    "title",
    "%comspec%",
    "&",
];

/// 静态安全 Node 无参运行时标志白名单（小写精确匹配）。
const SAFE_NODE_EXACT_FLAGS: &[&str] = &[
    "--no-warnings",
    "--no-deprecation",
    "--throw-deprecation",
    "--trace-deprecation",
    "--trace-warnings",
    "--enable-source-maps",
    "--preserve-symlinks",
    "--preserve-symlinks-main",
    "--experimental-sqlite",
    "--no-experimental-sqlite",
    "--experimental-strip-types",
    "--no-experimental-strip-types",
    "--experimental-vm-modules",
    "--experimental-wasm-modules",
    "--experimental-detect-module",
    "--no-experimental-detect-module",
    "--dns-result-order=ipv4first",
    "--dns-result-order=verbatim",
    "--use-system-ca",
];

/// 带正整数参数的静态安全 Node 运行时标志前缀。
const SAFE_NODE_INT_FLAG_PREFIXES: &[&str] = &[
    "--max-old-space-size=",
    "--max-semi-space-size=",
    "--stack-size=",
];

/// 解析后的无 Shell 可执行目标（支持原生二进制与静态解包后的 `node.exe` + 固定入口前缀）。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ResolvedExecutable {
    /// 实际直接无 Shell 拉起的原生可执行路径（命中 `.cmd` shim 时为规范化 `node.exe`）。
    pub executable: PathBuf,
    /// 不可被 `customArgs` 覆盖的固定入口前缀（命中 `.cmd` shim 时为安全 Node 标志 + 规范化 JS 入口路径）。
    pub fixed_prefix_args: Vec<OsString>,
    /// 面向界面、配置与 `doctor` 展示的原始命中路径（命中 `.cmd` shim 时为原始 `.cmd` 路径；原生直连为 `None`）。
    pub display_program: Option<PathBuf>,
}

impl ResolvedExecutable {
    /// 构造直连原生可执行文件的解析结果（无固定前缀与额外展示路径覆盖）。
    #[must_use]
    pub const fn direct(executable: PathBuf) -> Self {
        Self {
            executable,
            fixed_prefix_args: Vec::new(),
            display_program: None,
        }
    }

    /// 返回面向展示与诊断的原始命令路径（优先返回原始 `.cmd` shim 路径）。
    #[must_use]
    pub fn display_path(&self) -> &Path {
        self.display_program.as_deref().unwrap_or(&self.executable)
    }
}

/// 判断路径扩展名是否为 `.cmd`（ASCII 大小写不敏感）。
#[must_use]
pub fn is_windows_cmd_extension(path: &Path) -> bool {
    has_ascii_extension(path, &["cmd"])
}

/// 判断路径扩展名是否属于始终禁止的 Windows 脚本类型（`.bat` / `.ps1`，ASCII 大小写不敏感）。
#[must_use]
pub fn is_windows_forbidden_script_extension(path: &Path) -> bool {
    has_ascii_extension(path, &["bat", "ps1"])
}

/// 判断路径是否属于 Windows 批处理包装脚本（`.cmd` / `.bat`，ASCII 大小写不敏感）。
#[must_use]
pub fn is_windows_batch_extension(path: &Path) -> bool {
    has_ascii_extension(path, &["cmd", "bat"])
}

/// 检测 Windows 路径字符串是否存在引号绕过、尾随点号或 NTFS 备用数据流（ADS `:`）等可疑语法。
#[must_use]
pub fn has_suspicious_windows_path_syntax(raw: &str) -> bool {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_control) {
        return true;
    }

    let unquoted = trimmed.trim_matches(|ch| ch == '"' || ch == '\'').trim();
    if unquoted != trimmed {
        let cleaned = unquoted.trim_end_matches(|ch: char| ch == '.' || ch.is_ascii_whitespace());
        let cleaned_path = Path::new(cleaned);
        if is_windows_batch_extension(cleaned_path)
            || is_windows_forbidden_script_extension(cleaned_path)
        {
            return true;
        }
    }

    if Path::new(trimmed)
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.ends_with('.'))
    {
        return true;
    }

    for comp in Path::new(trimmed).components() {
        if let Component::Normal(seg) = comp
            && seg.to_string_lossy().contains(':')
        {
            return true;
        }
    }

    false
}

/// 在给定 [`LoginEnvSnapshot`] 的 `PATH` 中按两阶段优先级探测无 Shell 可执行目标。
#[must_use]
pub fn discover_executable_in_env(
    bin: &str,
    login_env: &LoginEnvSnapshot,
) -> Option<ResolvedExecutable> {
    let path_entries = login_env.path_entries();
    discover_executable_in_paths(bin, &path_entries)
}

/// 在显式传入的 `PATH` 目录切片中按两阶段优先级探测无 Shell 可执行目标（绝不读取进程环境或回退 CWD）。
#[must_use]
pub fn discover_executable_in_paths(
    bin: &str,
    path_entries: &[PathBuf],
) -> Option<ResolvedExecutable> {
    let trimmed = bin.trim();
    if trimmed.is_empty() || trimmed.chars().any(char::is_control) {
        return None;
    }

    let clean_dirs: Vec<PathBuf> = path_entries
        .iter()
        .filter(|dir| !dir.as_os_str().is_empty())
        .cloned()
        .collect();

    #[cfg(not(windows))]
    {
        let candidate = Path::new(trimmed);
        if candidate.components().count() > 1 {
            return executable_file_if_valid(candidate).map(ResolvedExecutable::direct);
        }
        for dir in &clean_dirs {
            let full = dir.join(trimmed);
            if let Some(hit) = executable_file_if_valid(&full) {
                return Some(ResolvedExecutable::direct(hit));
            }
        }
        None
    }

    #[cfg(windows)]
    {
        if trimmed == "." || trimmed == ".." || has_suspicious_windows_path_syntax(trimmed) {
            return None;
        }
        let candidate = Path::new(trimmed);
        if is_windows_forbidden_script_extension(candidate) {
            return None;
        }

        if candidate.components().count() > 1 {
            if is_windows_cmd_extension(candidate) {
                return resolve_windows_npm_cmd_shim_in_paths(candidate, &clean_dirs).ok();
            }
            if is_windows_native_exe_or_com(candidate) {
                return executable_file_if_valid(candidate).map(ResolvedExecutable::direct);
            }
            return None;
        }

        if is_windows_native_exe_or_com(candidate) {
            for dir in &clean_dirs {
                let full = dir.join(trimmed);
                if let Some(hit) = executable_file_if_valid(&full) {
                    return Some(ResolvedExecutable::direct(hit));
                }
            }
            return None;
        }

        if is_windows_cmd_extension(candidate) {
            for dir in &clean_dirs {
                let full = dir.join(trimmed);
                if std::fs::metadata(&full).is_ok_and(|meta| meta.is_file()) {
                    return resolve_windows_npm_cmd_shim_in_paths(&full, &clean_dirs).ok();
                }
            }
            return None;
        }

        // 第一轮：全量 PATH 仅扫描原生 .exe / .com，严禁无扩展名文本脚本与前序 .cmd 遮蔽后序原生可执行文件。
        for dir in &clean_dirs {
            for ext in [".exe", ".com"] {
                let full = dir.join(format!("{trimmed}{ext}"));
                if let Some(hit) = executable_file_if_valid(&full) {
                    return Some(ResolvedExecutable::direct(hit));
                }
            }
        }

        // 第二轮：全量 PATH 无原生 .exe/.com 时，扫描首个 .cmd 文件并执行受限静态解析（Fail-Close）。
        for dir in &clean_dirs {
            let full = dir.join(format!("{trimmed}.cmd"));
            if std::fs::metadata(&full).is_ok_and(|meta| meta.is_file()) {
                return resolve_windows_npm_cmd_shim_in_paths(&full, &clean_dirs).ok();
            }
        }

        None
    }
}

/// 在给定 [`LoginEnvSnapshot`] 中对显式 `.cmd` 程序路径执行受限 npm shim 静态解析。
///
/// # Errors
///
/// 路径非 `.cmd`、存在可疑语法、在 `PATH` 中缺失、结构不符合白名单模板、入口越界或缺失原生 `node.exe`
/// 时返回 [`PlatformError::InvalidPath`] 或 [`PlatformError::Io`]。
pub fn resolve_windows_cmd_program_in_env(
    path: &Path,
    login_env: &LoginEnvSnapshot,
) -> Result<ResolvedExecutable, PlatformError> {
    if path
        .to_str()
        .is_some_and(has_suspicious_windows_path_syntax)
        || !is_windows_cmd_extension(path)
    {
        return Err(PlatformError::InvalidPath {
            context: "仅允许静态解析合法的 Windows .cmd shim 路径",
        });
    }

    let path_entries = login_env.path_entries();
    if path.components().count() > 1 {
        return resolve_windows_npm_cmd_shim_in_paths(path, &path_entries);
    }

    for dir in &path_entries {
        let full = dir.join(path);
        if std::fs::metadata(&full).is_ok_and(|meta| meta.is_file()) {
            return resolve_windows_npm_cmd_shim_in_paths(&full, &path_entries);
        }
    }

    Err(PlatformError::InvalidPath {
        context: "在生效登录环境 PATH 中未找到指定的 .cmd 脚本",
    })
}

/// 对给定 `.cmd` 文件路径执行受限 npm `cmd-shim` 只读静态解析并定位原生 `node.exe`。
///
/// # Errors
///
/// 文件不可读/超限、非白名单标准模板、包含危险 Node 标志或注入元字符、入口越界逃逸或缺少原生 `node.exe`
/// 时返回 [`PlatformError`]。
pub fn resolve_windows_npm_cmd_shim_in_paths(
    shim_path: &Path,
    path_entries: &[PathBuf],
) -> Result<ResolvedExecutable, PlatformError> {
    if shim_path
        .to_str()
        .is_some_and(has_suspicious_windows_path_syntax)
        || !is_windows_cmd_extension(shim_path)
    {
        return Err(PlatformError::InvalidPath {
            context: "受限静态解析仅支持合法 .cmd 脚本路径",
        });
    }

    let Some(shim_dir) = shim_path.parent().filter(|p| !p.as_os_str().is_empty()) else {
        return Err(PlatformError::InvalidPath {
            context: ".cmd shim 路径必须包含父目录（禁止隐式相对工作目录）",
        });
    };

    let raw_text = read_bounded_cmd_shim_text(shim_path)?;
    let parsed = parse_cmd_shim_text(&raw_text)?;

    let canon_shim_dir = canonicalize_normalized(shim_dir)?;
    let canon_entry = resolve_contained_js_entry(&canon_shim_dir, &parsed.rel_entry)?;
    let node_exe = find_native_node_exe(shim_dir, &canon_shim_dir, path_entries)?;

    let mut fixed_prefix_args: Vec<OsString> =
        parsed.node_flags.into_iter().map(OsString::from).collect();
    fixed_prefix_args.push(canon_entry.into_os_string());

    Ok(ResolvedExecutable {
        executable: node_exe,
        fixed_prefix_args,
        display_program: Some(shim_path.to_path_buf()),
    })
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct ParsedShimInvocation {
    node_flags: Vec<String>,
    rel_entry: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct LexicalToken {
    value: String,
    quoted: bool,
}

fn read_bounded_cmd_shim_text(shim_path: &Path) -> Result<String, PlatformError> {
    let file =
        File::open(shim_path).map_err(|err| PlatformError::io("打开 .cmd shim 文件", err))?;
    let meta = file
        .metadata()
        .map_err(|err| PlatformError::io("读取 .cmd shim 文件元数据", err))?;
    if !meta.is_file() {
        return Err(PlatformError::InvalidPath {
            context: ".cmd shim 目标必须是普通文件",
        });
    }

    let mut bytes = Vec::new();
    let max_read = u64::try_from(MAX_CMD_SHIM_BYTES + 1).unwrap_or(4097);
    file.take(max_read)
        .read_to_end(&mut bytes)
        .map_err(|err| PlatformError::io("读取 .cmd shim 文件内容", err))?;
    if bytes.len() > MAX_CMD_SHIM_BYTES {
        return Err(PlatformError::InvalidPath {
            context: ".cmd shim 文件体积超出安全解析上限",
        });
    }
    if bytes.contains(&0) {
        return Err(PlatformError::InvalidPath {
            context: ".cmd shim 包含非法 NUL 字节",
        });
    }

    let utf8 = std::str::from_utf8(&bytes).map_err(|_| PlatformError::InvalidPath {
        context: ".cmd shim 必须是合法 UTF-8 文本",
    })?;
    let stripped = utf8.strip_prefix('\u{FEFF}').unwrap_or(utf8);
    if stripped
        .chars()
        .any(|ch| ch.is_control() && !matches!(ch, '\r' | '\n' | '\t'))
    {
        return Err(PlatformError::InvalidPath {
            context: ".cmd shim 包含非法控制字符",
        });
    }
    Ok(stripped.to_owned())
}

fn parse_cmd_shim_text(text: &str) -> Result<ParsedShimInvocation, PlatformError> {
    let lines: Vec<&str> = text
        .lines()
        .map(|line| line.trim_matches([' ', '\t']))
        .filter(|line| !line.is_empty())
        .collect();
    if lines.is_empty() {
        return Err(PlatformError::InvalidPath {
            context: ".cmd shim 内容为空",
        });
    }

    if collapse_ascii_ws_lower(lines[0]) == "@echo off" {
        return parse_modern_cmd_shim(&lines[1..]);
    }
    parse_legacy_cmd_shim(&lines)
}

fn parse_modern_cmd_shim(lines: &[&str]) -> Result<ParsedShimInvocation, PlatformError> {
    let mut cursor = match_modern_shim_header(lines).ok_or(PlatformError::InvalidPath {
        context: ".cmd shim 头部不符合标准 npm cmd-shim 模板",
    })?;

    if lines.len().saturating_sub(cursor) < 7 {
        return Err(PlatformError::InvalidPath {
            context: ".cmd shim 缺少完整的条件调用主体",
        });
    }

    let l_if = collapse_ascii_ws_lower(lines[cursor]);
    let l_set_dp0_node = collapse_ascii_ws_lower(lines[cursor + 1]);
    let l_else = collapse_ascii_ws_lower(lines[cursor + 2]);
    let l_set_node = collapse_ascii_ws_lower(lines[cursor + 3]);
    let l_pathext = collapse_ascii_ws_lower(lines[cursor + 4]);
    let l_end_if = collapse_ascii_ws_lower(lines[cursor + 5]);

    let if_ok = l_if == r#"if exist "%dp0%\node.exe" ("# || l_if == r#"if exist "%dp0%node.exe" ("#;
    let set_dp0_ok = l_set_dp0_node == r#"set "_prog=%dp0%\node.exe""#
        || l_set_dp0_node == r#"set "_prog=%dp0%node.exe""#;
    let else_ok = l_else == ") else (";
    let set_node_ok = l_set_node == r#"set "_prog=node""#;
    let pathext_ok = l_pathext == "set pathext=%pathext:;.js;=;%";
    let end_if_ok = l_end_if == ")";

    if !(if_ok && set_dp0_ok && else_ok && set_node_ok && pathext_ok && end_if_ok) {
        return Err(PlatformError::InvalidPath {
            context: ".cmd shim 条件分支不符合标准 npm cmd-shim 模板",
        });
    }
    cursor += 6;

    let tail = &lines[cursor..];
    if let Some(rest) = strip_modern_shim_prefix(tail[0]) {
        if tail.len() != 1 {
            return Err(PlatformError::InvalidPath {
                context: ".cmd shim 调用行后存在未授权额外语句",
            });
        }
        return parse_node_invocation(rest, "\"%_prog%\"", true);
    }

    let valid_tail_count =
        tail.len() == 1 || (tail.len() == 2 && collapse_ascii_ws_lower(tail[1]) == "endlocal");
    if !valid_tail_count {
        return Err(PlatformError::InvalidPath {
            context: ".cmd shim 尾行结构不符合标准 npm cmd-shim 模板",
        });
    }
    parse_node_invocation(tail[0], "\"%_prog%\"", true)
}

fn match_modern_shim_header(lines: &[&str]) -> Option<usize> {
    if lines.len() >= 7 {
        let a1_ok = collapse_ascii_ws_lower(lines[0]) == "goto start"
            && collapse_ascii_ws_lower(lines[1]) == ":find_dp0"
            && is_set_dp0_line(lines[2])
            && collapse_ascii_ws_lower(lines[3]) == "exit /b"
            && collapse_ascii_ws_lower(lines[4]) == ":start"
            && collapse_ascii_ws_lower(lines[5]) == "setlocal"
            && collapse_ascii_ws_lower(lines[6]) == "call :find_dp0";
        if a1_ok {
            return Some(7);
        }
    }

    if lines.len() >= 2 {
        let a2_ok = collapse_ascii_ws_lower(lines[0]) == "setlocal" && is_set_dp0_line(lines[1]);
        if a2_ok {
            return Some(2);
        }
    }

    None
}

fn is_set_dp0_line(line: &str) -> bool {
    let collapsed = collapse_ascii_ws_lower(line);
    collapsed == "set dp0=%~dp0" || collapsed == r#"set "dp0=%~dp0""#
}

fn parse_legacy_cmd_shim(lines: &[&str]) -> Result<ParsedShimInvocation, PlatformError> {
    if lines.len() != 7 {
        return Err(PlatformError::InvalidPath {
            context: ".cmd shim 不符合标准旧版或现代 npm cmd-shim 结构",
        });
    }

    let l_if = collapse_ascii_ws_lower(strip_optional_at(lines[0]));
    let if_ok = l_if == r#"if exist "%~dp0\node.exe" ("# || l_if == r#"if exist "%~dp0node.exe" ("#;
    let else_ok = collapse_ascii_ws_lower(lines[2]) == ") else (";
    let setlocal_ok = collapse_ascii_ws_lower(strip_optional_at(lines[3])) == "setlocal";
    let pathext_ok =
        collapse_ascii_ws_lower(strip_optional_at(lines[4])) == "set pathext=%pathext:;.js;=;%";
    let end_if_ok = collapse_ascii_ws_lower(lines[6]) == ")";

    if !(if_ok && else_ok && setlocal_ok && pathext_ok && end_if_ok) {
        return Err(PlatformError::InvalidPath {
            context: "旧版 .cmd shim 条件分支不符合白名单模板",
        });
    }

    let branch1 = parse_node_invocation(lines[1], r#""%~dp0\node.exe""#, false)
        .or_else(|_| parse_node_invocation(lines[1], r#""%~dp0node.exe""#, false))?;
    let branch2 = parse_node_invocation(lines[5], "node", false)
        .or_else(|_| parse_node_invocation(lines[5], "\"node\"", false))?;

    if branch1 != branch2 {
        return Err(PlatformError::InvalidPath {
            context: "旧版 .cmd shim 双分支调用参数不一致",
        });
    }
    Ok(branch1)
}

fn strip_optional_at(line: &str) -> &str {
    line.strip_prefix('@').unwrap_or(line).trim_start()
}

fn strip_modern_shim_prefix(line: &str) -> Option<&str> {
    let mut pos = 0usize;
    let bytes = line.as_bytes();
    for expected in MODERN_SHIM_PREFIX_TOKENS {
        while pos < bytes.len() && bytes[pos].is_ascii_whitespace() {
            pos += 1;
        }
        let start = pos;
        while pos < bytes.len() && !bytes[pos].is_ascii_whitespace() {
            pos += 1;
        }
        let token = &line[start..pos];
        if !token.eq_ignore_ascii_case(expected) {
            return None;
        }
    }
    Some(&line[pos..])
}

fn parse_node_invocation(
    raw: &str,
    expected_prog: &str,
    allow_dp0_var: bool,
) -> Result<ParsedShimInvocation, PlatformError> {
    let trimmed = raw.trim_matches([' ', '\t']);
    let after_prog =
        strip_prefix_ascii_ci(trimmed, expected_prog).ok_or(PlatformError::InvalidPath {
            context: ".cmd shim 调用行未以受信任 Node 变量开头",
        })?;
    if !after_prog.starts_with([' ', '\t']) {
        return Err(PlatformError::InvalidPath {
            context: ".cmd shim Node 可执行后缺少空白分隔",
        });
    }

    let without_tail = after_prog.trim_end_matches([' ', '\t']);
    let before_args_tail = without_tail
        .strip_suffix("%*")
        .ok_or(PlatformError::InvalidPath {
            context: ".cmd shim 调用行未以 %* 参数透传结尾",
        })?;
    if !before_args_tail.ends_with([' ', '\t']) {
        return Err(PlatformError::InvalidPath {
            context: ".cmd shim 入口路径与 %* 之间缺少空白分隔",
        });
    }

    let middle = before_args_tail.trim_matches([' ', '\t']);
    let tokens = tokenize_invocation_middle(middle)?;
    if tokens.is_empty() {
        return Err(PlatformError::InvalidPath {
            context: ".cmd shim 缺少 JS 入口路径",
        });
    }

    let flag_count = tokens.len() - 1;
    if flag_count > MAX_SAFE_NODE_FLAGS {
        return Err(PlatformError::InvalidPath {
            context: ".cmd shim 附带的静态 Node 标志数量超限",
        });
    }

    let mut node_flags = Vec::with_capacity(flag_count);
    for tok in &tokens[..flag_count] {
        validate_safe_node_flag(&tok.value)?;
        node_flags.push(tok.value.clone());
    }

    let entry_tok = &tokens[flag_count];
    if !entry_tok.quoted {
        return Err(PlatformError::InvalidPath {
            context: ".cmd shim 入口 JS 路径必须由双引号完整包裹",
        });
    }
    let rel_entry = extract_dp0_relative_entry(&entry_tok.value, allow_dp0_var)?;

    Ok(ParsedShimInvocation {
        node_flags,
        rel_entry,
    })
}

fn tokenize_invocation_middle(mid: &str) -> Result<Vec<LexicalToken>, PlatformError> {
    let mut tokens = Vec::new();
    let bytes = mid.as_bytes();
    let mut pos = 0usize;

    while pos < bytes.len() {
        while pos < bytes.len() && matches!(bytes[pos], b' ' | b'\t') {
            pos += 1;
        }
        if pos >= bytes.len() {
            break;
        }

        if bytes[pos] == b'"' {
            pos += 1;
            let start = pos;
            while pos < bytes.len() && bytes[pos] != b'"' {
                pos += 1;
            }
            if pos >= bytes.len() {
                return Err(PlatformError::InvalidPath {
                    context: ".cmd shim 存在未闭合的双引号",
                });
            }
            let value = &mid[start..pos];
            pos += 1;
            if pos < bytes.len() && !matches!(bytes[pos], b' ' | b'\t') {
                return Err(PlatformError::InvalidPath {
                    context: ".cmd shim 引号闭合后必须紧跟空白分隔",
                });
            }
            validate_clean_lexical_token(value)?;
            tokens.push(LexicalToken {
                value: value.to_owned(),
                quoted: true,
            });
        } else {
            let start = pos;
            while pos < bytes.len() && !matches!(bytes[pos], b' ' | b'\t') {
                if bytes[pos] == b'"' {
                    return Err(PlatformError::InvalidPath {
                        context: ".cmd shim 参数禁止半截引号拼接",
                    });
                }
                pos += 1;
            }
            let value = &mid[start..pos];
            validate_clean_lexical_token(value)?;
            tokens.push(LexicalToken {
                value: value.to_owned(),
                quoted: false,
            });
        }
    }

    Ok(tokens)
}

fn validate_clean_lexical_token(value: &str) -> Result<(), PlatformError> {
    if value.is_empty() || value.chars().any(char::is_control) {
        return Err(PlatformError::InvalidPath {
            context: ".cmd shim 参数不能为空或包含控制字符",
        });
    }
    let has_shell_meta = value.chars().any(|ch| {
        matches!(
            ch,
            '&' | '|'
                | '>'
                | '<'
                | '^'
                | ';'
                | '`'
                | '$'
                | '('
                | ')'
                | '!'
                | '"'
                | '\''
                | '*'
                | '?'
        )
    });
    if has_shell_meta {
        return Err(PlatformError::InvalidPath {
            context: ".cmd shim 参数包含被禁止的 Shell 元字符",
        });
    }
    Ok(())
}

fn validate_safe_node_flag(flag: &str) -> Result<(), PlatformError> {
    if flag.len() > MAX_SAFE_NODE_FLAG_BYTES || flag.contains('%') {
        return Err(PlatformError::InvalidPath {
            context: ".cmd shim Node 标志超长或包含环境变量展开字符",
        });
    }
    let lower = flag.to_ascii_lowercase();
    if SAFE_NODE_EXACT_FLAGS.contains(&lower.as_str()) {
        return Ok(());
    }
    for prefix in SAFE_NODE_INT_FLAG_PREFIXES {
        if let Some(num) = lower.strip_prefix(prefix) {
            if !num.is_empty() && num.len() <= 6 && num.bytes().all(|b| b.is_ascii_digit()) {
                return Ok(());
            }
            return Err(PlatformError::InvalidPath {
                context: ".cmd shim Node 数值标志参数不合法",
            });
        }
    }
    if let Some(warning_name) = lower.strip_prefix("--disable-warning=") {
        let valid_name = !warning_name.is_empty()
            && warning_name.len() <= 64
            && warning_name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
        if valid_name {
            return Ok(());
        }
        return Err(PlatformError::InvalidPath {
            context: ".cmd shim --disable-warning 参数格式非法",
        });
    }

    Err(PlatformError::InvalidPath {
        context: ".cmd shim 包含不在静态安全白名单内的 Node 标志",
    })
}

fn extract_dp0_relative_entry(
    raw_entry: &str,
    allow_dp0_var: bool,
) -> Result<String, PlatformError> {
    let after_var = if allow_dp0_var {
        strip_prefix_ascii_ci(raw_entry, "%dp0%")
            .or_else(|| strip_prefix_ascii_ci(raw_entry, "%~dp0"))
    } else {
        strip_prefix_ascii_ci(raw_entry, "%~dp0")
    }
    .ok_or(PlatformError::InvalidPath {
        context: ".cmd shim 入口脚本必须以受控目录变量 %dp0% 或 %~dp0 起始",
    })?;

    let rel = after_var
        .strip_prefix('\\')
        .or_else(|| after_var.strip_prefix('/'))
        .unwrap_or(after_var);

    if rel.is_empty()
        || rel.starts_with(['\\', '/'])
        || rel.contains('%')
        || rel.contains(':')
        || rel.ends_with('.')
        || rel
            .chars()
            .last()
            .is_some_and(|ch| ch.is_ascii_whitespace())
    {
        return Err(PlatformError::InvalidPath {
            context: ".cmd shim 入口相对路径包含非法前缀或禁止字符",
        });
    }

    Ok(rel.to_owned())
}

fn resolve_contained_js_entry(
    canon_shim_dir: &Path,
    rel_entry: &str,
) -> Result<PathBuf, PlatformError> {
    let dot_bin_nm_root = canon_shim_dir
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.eq_ignore_ascii_case(".bin"))
        .then(|| canon_shim_dir.parent())
        .flatten()
        .filter(|parent| {
            parent
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.eq_ignore_ascii_case("node_modules"))
        });

    let is_node_modules_bin = dot_bin_nm_root.is_some();
    let allowed_root = dot_bin_nm_root.unwrap_or(canon_shim_dir);

    let segs: Vec<&str> = rel_entry.split(['/', '\\']).collect();
    if segs.is_empty() {
        return Err(PlatformError::InvalidPath {
            context: ".cmd shim 入口相对路径不能为空",
        });
    }

    for (idx, &seg) in segs.iter().enumerate() {
        if seg.is_empty() || seg == "." || seg.chars().any(char::is_control) || seg.contains(':') {
            return Err(PlatformError::InvalidPath {
                context: ".cmd shim 入口路径包含空段或非法路径段",
            });
        }
        if seg == ".." && !(is_node_modules_bin && idx == 0 && segs.len() >= 2) {
            return Err(PlatformError::InvalidPath {
                context: ".cmd shim 入口路径试图向上穿越受控包目录边界",
            });
        }
    }

    let Some(last_seg) = segs.last() else {
        return Err(PlatformError::InvalidPath {
            context: ".cmd shim 入口路径缺少文件名",
        });
    };
    if !is_allowed_js_extension(Path::new(last_seg)) {
        return Err(PlatformError::InvalidPath {
            context: ".cmd shim 入口脚本扩展名必须为 .js、.mjs 或 .cjs",
        });
    }

    let mut raw_entry = if segs[0] == ".." {
        allowed_root.to_path_buf()
    } else {
        canon_shim_dir.to_path_buf()
    };
    let start_idx = usize::from(segs[0] == "..");
    for seg in &segs[start_idx..] {
        raw_entry.push(seg);
    }

    let canon_entry = canonicalize_normalized(&raw_entry)?;
    let meta = std::fs::metadata(&canon_entry)
        .map_err(|err| PlatformError::io("检查 .cmd shim 入口脚本元数据", err))?;
    if !meta.is_file() {
        return Err(PlatformError::InvalidPath {
            context: ".cmd shim 入口脚本必须指向普通文件",
        });
    }
    if !is_allowed_js_extension(&canon_entry) {
        return Err(PlatformError::InvalidPath {
            context: ".cmd shim 入口规范化后不再是合法 JS/MJS/CJS 文件",
        });
    }
    if !is_strict_descendant(&canon_entry, allowed_root) {
        return Err(PlatformError::InvalidPath {
            context: ".cmd shim 入口脚本物理路径逃逸出受控目录边界",
        });
    }

    Ok(canon_entry)
}

fn find_native_node_exe(
    shim_dir: &Path,
    canon_shim_dir: &Path,
    path_entries: &[PathBuf],
) -> Result<PathBuf, PlatformError> {
    let mut candidates = Vec::with_capacity(path_entries.len() + 2);
    candidates.push(canon_shim_dir.join("node.exe"));
    candidates.push(shim_dir.join("node.exe"));
    for dir in path_entries {
        if !dir.as_os_str().is_empty() {
            candidates.push(dir.join("node.exe"));
        }
    }

    for candidate in candidates {
        if let Some(verified) = verify_native_node_exe(&candidate) {
            return Ok(verified);
        }
    }

    Err(PlatformError::InvalidPath {
        context: "未在 shim 同目录或登录环境 PATH 中找到原生 node.exe",
    })
}

fn verify_native_node_exe(candidate: &Path) -> Option<PathBuf> {
    let direct_meta = std::fs::metadata(candidate).ok()?;
    if !direct_meta.is_file() {
        return None;
    }
    let canon = canonicalize_normalized(candidate).ok()?;
    let canon_meta = std::fs::metadata(&canon).ok()?;
    if !canon_meta.is_file() || !has_ascii_extension(&canon, &["exe"]) {
        return None;
    }
    Some(canon)
}

fn canonicalize_normalized(path: &Path) -> Result<PathBuf, PlatformError> {
    let canon = std::fs::canonicalize(path)
        .map_err(|err| PlatformError::io("规范化 shim 相关物理路径", err))?;
    #[cfg(windows)]
    {
        Ok(crate::paths::normalize_windows_canonical_path(&canon))
    }
    #[cfg(not(windows))]
    {
        Ok(canon)
    }
}

fn is_strict_descendant(candidate: &Path, root: &Path) -> bool {
    let root_comps: Vec<Component<'_>> = root.components().collect();
    let cand_comps: Vec<Component<'_>> = candidate.components().collect();
    if cand_comps.len() <= root_comps.len() {
        return false;
    }
    root_comps
        .iter()
        .zip(cand_comps.iter())
        .all(|(r, c)| components_match(*r, *c))
}

fn components_match(lhs: Component<'_>, rhs: Component<'_>) -> bool {
    #[cfg(windows)]
    {
        match (lhs, rhs) {
            (Component::Normal(a), Component::Normal(b)) => a
                .to_string_lossy()
                .eq_ignore_ascii_case(&b.to_string_lossy()),
            (Component::Prefix(a), Component::Prefix(b)) => a
                .as_os_str()
                .to_string_lossy()
                .eq_ignore_ascii_case(&b.as_os_str().to_string_lossy()),
            _ => lhs == rhs,
        }
    }
    #[cfg(not(windows))]
    {
        lhs == rhs
    }
}

fn is_allowed_js_extension(path: &Path) -> bool {
    has_ascii_extension(path, &["js", "mjs", "cjs"])
}

#[cfg(windows)]
fn is_windows_native_exe_or_com(path: &Path) -> bool {
    has_ascii_extension(path, &["exe", "com"])
}

fn has_ascii_extension(path: &Path, allowed: &[&str]) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| allowed.iter().any(|item| ext.eq_ignore_ascii_case(item)))
}

fn executable_file_if_valid(path: &Path) -> Option<PathBuf> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() {
        return None;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if (meta.permissions().mode() & 0o111) == 0 {
            return None;
        }
    }
    Some(path.to_path_buf())
}

fn strip_prefix_ascii_ci<'a>(input: &'a str, prefix: &str) -> Option<&'a str> {
    let head = input.get(..prefix.len())?;
    if head.eq_ignore_ascii_case(prefix) {
        Some(&input[prefix.len()..])
    } else {
        None
    }
}

fn collapse_ascii_ws_lower(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for part in input.split_ascii_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(&part.to_ascii_lowercase());
    }
    out
}

#[cfg(test)]
mod tests {
    #[cfg(windows)]
    use std::collections::BTreeMap;

    use super::*;

    fn unique_temp_dir(label: &str) -> PathBuf {
        let id = crate::random::generate_host_boot_id().unwrap_or(1);
        std::env::temp_dir().join(format!(
            "auriga-cmd-shim-{label}-{}-{id:x}",
            std::process::id()
        ))
    }

    fn write_file(path: &Path, content: &[u8]) {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap_or_else(|e| panic!("mkdir failed: {e}"));
        }
        std::fs::write(path, content).unwrap_or_else(|e| panic!("write failed: {e}"));
    }

    fn modern_shim_a1(flags_and_entry: &str) -> String {
        format!(
            "@ECHO off\r\n\
            GOTO start\r\n\
            :find_dp0\r\n\
            SET dp0=%~dp0\r\n\
            EXIT /b\r\n\
            :start\r\n\
            SETLOCAL\r\n\
            CALL :find_dp0\r\n\
            \r\n\
            IF EXIST \"%dp0%\\node.exe\" (\r\n\
              SET \"_prog=%dp0%\\node.exe\"\r\n\
            ) ELSE (\r\n\
              SET \"_prog=node\"\r\n\
              SET PATHEXT=%PATHEXT:;.JS;=;%\r\n\
            )\r\n\
            \r\n\
            endLocal & goto #_undefined_# 2>NUL || title %COMSPEC% & \"%_prog%\"  {flags_and_entry} %*\r\n"
        )
    }

    fn modern_shim_a2(flags_and_entry: &str) -> String {
        format!(
            "@echo off\n\
            setlocal\n\
            set \"dp0=%~dp0\"\n\
            if exist \"%dp0%node.exe\" (\n\
              set \"_prog=%dp0%node.exe\"\n\
            ) else (\n\
              set \"_prog=node\"\n\
              set PATHEXT=%PATHEXT:;.JS;=;%\n\
            )\n\
            \"%_prog%\" {flags_and_entry} %*\n\
            endlocal\n"
        )
    }

    fn legacy_shim(flags_and_entry: &str) -> String {
        format!(
            "@IF EXIST \"%~dp0\\node.exe\" (\r\n\
              \"%~dp0\\node.exe\" {flags_and_entry} %*\r\n\
            ) ELSE (\r\n\
              @SETLOCAL\r\n\
              @SET PATHEXT=%PATHEXT:;.JS;=;%\r\n\
              node {flags_and_entry} %*\r\n\
            )\r\n"
        )
    }

    #[test]
    fn resolves_modern_a1_a2_and_legacy_npm_shims_with_spaces_and_node_precedence() {
        let root = unique_temp_dir("modern-legacy");
        let global_dir = root.join("npm global  with spaces");
        let path_node_dir = root.join("nodejs bin");
        let entry_js = global_dir.join("node_modules/@scope/pkg  dir/bin/cli.js");
        let shim_a1 = global_dir.join("tool-a1.cmd");
        let shim_a2 = global_dir.join("tool-a2.cmd");
        let shim_legacy = global_dir.join("tool-legacy.cmd");
        let local_node = global_dir.join("node.exe");
        let path_node = path_node_dir.join("node.exe");

        write_file(&entry_js, b"console.log('ok');");
        write_file(&path_node, b"path-node");
        write_file(
            &shim_a1,
            modern_shim_a1(r#""%dp0%\node_modules\@scope\pkg  dir\bin\cli.js""#).as_bytes(),
        );
        write_file(
            &shim_a2,
            modern_shim_a2(r#""%dp0%\node_modules\@scope\pkg  dir\bin\cli.js""#).as_bytes(),
        );
        write_file(
            &shim_legacy,
            legacy_shim(r#""%~dp0\node_modules\@scope\pkg  dir\bin\cli.js""#).as_bytes(),
        );

        let canon_entry = canonicalize_normalized(&entry_js).unwrap_or_else(|e| panic!("{e}"));
        let canon_path_node = canonicalize_normalized(&path_node).unwrap_or_else(|e| panic!("{e}"));

        // 1) 无同目录 node.exe 时回退 PATH 中的 node.exe。
        let res_path_node =
            resolve_windows_npm_cmd_shim_in_paths(&shim_a1, std::slice::from_ref(&path_node_dir))
                .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(res_path_node.executable, canon_path_node);
        assert_eq!(
            res_path_node.fixed_prefix_args,
            vec![canon_entry.clone().into_os_string()]
        );
        assert_eq!(res_path_node.display_program, Some(shim_a1.clone()));

        // 2) 同目录存在 node.exe 时优先选择同目录 node.exe（包括 A2 与旧版模板）。
        write_file(&local_node, b"local-node");
        let canon_local_node =
            canonicalize_normalized(&local_node).unwrap_or_else(|e| panic!("{e}"));

        for shim in [&shim_a1, &shim_a2, &shim_legacy] {
            let res =
                resolve_windows_npm_cmd_shim_in_paths(shim, std::slice::from_ref(&path_node_dir))
                    .unwrap_or_else(|e| panic!("{e}"));
            assert_eq!(res.executable, canon_local_node);
            assert_eq!(
                res.fixed_prefix_args,
                vec![canon_entry.clone().into_os_string()]
            );
            assert_eq!(res.display_program, Some(shim.clone()));
        }

        // 3) 旧版模板双分支不一致时 Fail-Close 拒绝。
        let mismatch_shim = global_dir.join("mismatch.cmd");
        write_file(
            &mismatch_shim,
            b"@IF EXIST \"%~dp0\\node.exe\" (\r\n\
              \"%~dp0\\node.exe\" \"%~dp0\\node_modules\\@scope\\pkg  dir\\bin\\cli.js\" %*\r\n\
            ) ELSE (\r\n\
              @SETLOCAL\r\n\
              @SET PATHEXT=%PATHEXT:;.JS;=;%\r\n\
              node --no-warnings \"%~dp0\\node_modules\\@scope\\pkg  dir\\bin\\cli.js\" %*\r\n\
            )\r\n",
        );
        assert!(
            resolve_windows_npm_cmd_shim_in_paths(
                &mismatch_shim,
                std::slice::from_ref(&path_node_dir)
            )
            .is_err()
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn enforces_safe_node_flags_whitelist_and_rejects_dangerous_flags() {
        let root = unique_temp_dir("flags");
        let node_exe = root.join("node.exe");
        let entry_js = root.join("node_modules/cli/index.js");
        write_file(&node_exe, b"node");
        write_file(&entry_js, b"console.log(1);");
        let canon_entry = canonicalize_normalized(&entry_js).unwrap_or_else(|e| panic!("{e}"));

        let safe_shim = root.join("safe.cmd");
        write_file(
            &safe_shim,
            modern_shim_a1(
                r#"--no-warnings --disable-warning=DEP0040 --max-old-space-size=4096 "%dp0%\node_modules\cli\index.js""#,
            )
            .as_bytes(),
        );
        let parsed = resolve_windows_npm_cmd_shim_in_paths(&safe_shim, &[])
            .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            parsed.fixed_prefix_args,
            vec![
                OsString::from("--no-warnings"),
                OsString::from("--disable-warning=DEP0040"),
                OsString::from("--max-old-space-size=4096"),
                canon_entry.into_os_string(),
            ]
        );

        let bad_flags = [
            "-r evil.js",
            "--require ./evil.js",
            "--import ./evil.mjs",
            "-e \"console.log(1)\"",
            "--eval console.log(1)",
            "-p 1",
            "--loader ./evil.mjs",
            "--experimental-loader ./evil.mjs",
            "--inspect",
            "--inspect-brk=9229",
            "--env-file=.env",
            "--max-old-space-size=abc",
            "--disable-warning=bad/name",
            "--unknown-flag",
        ];
        for (idx, flag) in bad_flags.iter().enumerate() {
            let bad_shim = root.join(format!("bad-flag-{idx}.cmd"));
            write_file(
                &bad_shim,
                modern_shim_a1(&format!(r#"{flag} "%dp0%\node_modules\cli\index.js""#)).as_bytes(),
            );
            assert!(
                resolve_windows_npm_cmd_shim_in_paths(&bad_shim, &[]).is_err(),
                "危险或未知 Node 标志必须被拦截：{flag}"
            );
        }

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn enforces_entry_extension_and_injection_fail_close_matrix() {
        let root = unique_temp_dir("matrix");
        let node_exe = root.join("node.exe");
        write_file(&node_exe, b"node");

        for ext in ["js", "mjs", "cjs", "MJS"] {
            let entry = root.join(format!("app.{ext}"));
            write_file(&entry, b"export {};");
            let shim = root.join(format!("ok-{ext}.cmd"));
            write_file(
                &shim,
                modern_shim_a1(&format!(r#""%dp0%\app.{ext}""#)).as_bytes(),
            );
            assert!(
                resolve_windows_npm_cmd_shim_in_paths(&shim, &[]).is_ok(),
                "扩展名 .{ext} 必须放行"
            );
        }

        for ext in ["exe", "bat", "cmd", "ts", "txt"] {
            let entry = root.join(format!("bad.{ext}"));
            write_file(&entry, b"nope");
            let shim = root.join(format!("bad-ext-{ext}.cmd"));
            write_file(
                &shim,
                modern_shim_a1(&format!(r#""%dp0%\bad.{ext}""#)).as_bytes(),
            );
            assert!(
                resolve_windows_npm_cmd_shim_in_paths(&shim, &[]).is_err(),
                "非 JS 扩展名 .{ext} 必须拒绝"
            );
        }
        let no_ext = root.join("noext");
        write_file(&no_ext, b"nope");
        let shim_no_ext = root.join("bad-noext.cmd");
        write_file(&shim_no_ext, modern_shim_a1(r#""%dp0%\noext""#).as_bytes());
        assert!(resolve_windows_npm_cmd_shim_in_paths(&shim_no_ext, &[]).is_err());

        let valid_entry = root.join("valid.js");
        write_file(&valid_entry, b"console.log(1);");

        let malformed_contents: Vec<String> = vec![
            format!(
                "{}\r\necho injected\r\n",
                modern_shim_a1(r#""%dp0%\valid.js""#)
            ),
            modern_shim_a1(r#""%dp0%\valid.js" & calc.exe"#),
            modern_shim_a1(r#""%dp0%\valid.js" | more"#),
            modern_shim_a1(r#""%dp0%\valid.js" > out.txt"#),
            modern_shim_a1(r#""%dp0%\valid.js" || whoami"#),
            modern_shim_a1(r#""%dp0%\valid.js" ^"#),
            modern_shim_a1(r#""%TEMP%\valid.js""#),
            modern_shim_a1(r#""%dp0%\\evil\share\valid.js""#),
            modern_shim_a1(r#""%dp0%\C:\valid.js""#),
            modern_shim_a1(r#""%dp0%\valid.js:stream""#),
            modern_shim_a1(r#""%dp0%\valid.js"#),
            modern_shim_a1(r"%dp0%\valid.js"),
            "@ECHO off\r\nSET NODE_OPTIONS=--require=evil\r\n".to_owned(),
            "@ECHO off\r\n\"%_prog%\" \"%dp0%\\valid.js\"\r\n".to_owned(),
            format!("\u{FEFF}{}\u{0007}", modern_shim_a1(r#""%dp0%\valid.js""#)),
            format!(
                "{}{}",
                modern_shim_a1(r#""%dp0%\valid.js""#),
                " ".repeat(MAX_CMD_SHIM_BYTES + 1)
            ),
        ];

        for (idx, body) in malformed_contents.iter().enumerate() {
            let bad = root.join(format!("malformed-{idx}.cmd"));
            write_file(&bad, body.as_bytes());
            assert!(
                resolve_windows_npm_cmd_shim_in_paths(&bad, &[]).is_err(),
                "注入或畸形模板 #{idx} 必须被 Fail-Close 拦截"
            );
        }

        let nul_shim = root.join("nul.cmd");
        write_file(&nul_shim, b"@ECHO off\0");
        assert!(resolve_windows_npm_cmd_shim_in_paths(&nul_shim, &[]).is_err());

        let bat_file = root.join("valid.bat");
        write_file(&bat_file, modern_shim_a1(r#""%dp0%\valid.js""#).as_bytes());
        assert!(resolve_windows_npm_cmd_shim_in_paths(&bat_file, &[]).is_err());

        let ps1_file = root.join("valid.ps1");
        write_file(&ps1_file, b"node valid.js");
        assert!(resolve_windows_npm_cmd_shim_in_paths(&ps1_file, &[]).is_err());

        assert!(has_suspicious_windows_path_syntax("tool.cmd."));
        assert!(has_suspicious_windows_path_syntax("tool.bat.."));
        assert!(has_suspicious_windows_path_syntax("'pi.cmd'"));
        assert!(has_suspicious_windows_path_syntax("tool.exe:ads"));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn enforces_directory_containment_and_node_exe_validation() {
        let root = unique_temp_dir("containment");
        let outside_js = root.join("escape.js");
        let global_dir = root.join("global");
        let dot_bin_dir = global_dir.join("node_modules/.bin");
        let pkg_cli_js = global_dir.join("node_modules/my-pkg/bin/cli.js");
        let node_exe = global_dir.join("node.exe");

        write_file(&outside_js, b"escape");
        write_file(&pkg_cli_js, b"cli");
        write_file(&node_exe, b"node");

        // 1) 全局目录不允许 .. 越界。
        let global_escape = global_dir.join("global-escape.cmd");
        write_file(
            &global_escape,
            modern_shim_a1(r#""%dp0%\..\escape.js""#).as_bytes(),
        );
        assert!(resolve_windows_npm_cmd_shim_in_paths(&global_escape, &[]).is_err());

        // 2) node_modules/.bin 允许单次 .. 进入同级 node_modules 包目录，但拒绝 ../../ 逃逸。
        let bin_ok = dot_bin_dir.join("ok.cmd");
        write_file(
            &bin_ok,
            modern_shim_a1(r#""%dp0%\..\my-pkg\bin\cli.js""#).as_bytes(),
        );
        let ok_res =
            resolve_windows_npm_cmd_shim_in_paths(&bin_ok, std::slice::from_ref(&global_dir))
                .unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(
            ok_res.fixed_prefix_args,
            vec![
                canonicalize_normalized(&pkg_cli_js)
                    .unwrap_or_else(|e| panic!("{e}"))
                    .into_os_string()
            ]
        );

        let bin_escape = dot_bin_dir.join("escape.cmd");
        write_file(
            &bin_escape,
            modern_shim_a1(r#""%dp0%\..\..\escape.js""#).as_bytes(),
        );
        assert!(
            resolve_windows_npm_cmd_shim_in_paths(&bin_escape, std::slice::from_ref(&global_dir))
                .is_err()
        );

        // 3) 缺失 node.exe 或 PATH 仅含 node.cmd 时拒绝。
        let isolated_dir = root.join("no-node");
        let isolated_entry = isolated_dir.join("app.js");
        let isolated_shim = isolated_dir.join("app.cmd");
        let fake_node_cmd = root.join("fake-node-path/node.cmd");
        write_file(&isolated_entry, b"console.log(1);");
        write_file(&fake_node_cmd, b"@echo off");
        write_file(
            &isolated_shim,
            modern_shim_a1(r#""%dp0%\app.js""#).as_bytes(),
        );
        assert!(
            resolve_windows_npm_cmd_shim_in_paths(
                &isolated_shim,
                &[fake_node_cmd.parent().unwrap_or(&root).to_path_buf()],
            )
            .is_err()
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(windows)]
    #[test]
    fn windows_two_phase_path_discovery_skips_posix_sh_and_preserves_exe_priority() {
        let root = unique_temp_dir("win-two-phase");
        let npm_dir = root.join("npm global");
        let exe_dir = root.join("native bin");
        let node_dir = root.join("nodejs");

        let entry_js = npm_dir.join("node_modules/pi/cli.js");
        let posix_sh = npm_dir.join("pi");
        let ps1_shim = npm_dir.join("pi.ps1");
        let cmd_shim = npm_dir.join("pi.cmd");
        let native_exe = exe_dir.join("pi.exe");
        let node_exe = node_dir.join("node.exe");

        write_file(&entry_js, b"console.log('pi');");
        write_file(&posix_sh, b"#!/bin/sh\necho posix\n");
        write_file(&ps1_shim, b"& node cli.js");
        write_file(
            &cmd_shim,
            modern_shim_a1(r#""%dp0%\node_modules\pi\cli.js""#).as_bytes(),
        );
        write_file(&native_exe, b"dummy");
        write_file(&node_exe, b"dummy-node");

        let npm_only = LoginEnvSnapshot::from_filtered_map(BTreeMap::from([(
            "PATH".to_owned(),
            std::env::join_paths([&npm_dir, &node_dir])
                .unwrap_or_else(|e| panic!("{e}"))
                .to_string_lossy()
                .into_owned(),
        )]));

        let resolved = discover_executable_in_env("pi", &npm_only)
            .unwrap_or_else(|| panic!("应跳过无扩展名 POSIX 脚本并解析 pi.cmd"));
        assert_eq!(
            resolved.executable,
            canonicalize_normalized(&node_exe).unwrap_or_else(|e| panic!("{e}"))
        );
        assert_eq!(
            resolved.fixed_prefix_args,
            vec![
                canonicalize_normalized(&entry_js)
                    .unwrap_or_else(|e| panic!("{e}"))
                    .into_os_string()
            ]
        );
        assert_eq!(resolved.display_program, Some(cmd_shim.clone()));
        assert_eq!(resolved.display_path(), cmd_shim.as_path());

        // 若 PATH 前序目录存在合法 pi.cmd，但后序目录存在原生 pi.exe，第一轮仍优先命中 pi.exe。
        let shadowed = LoginEnvSnapshot::from_filtered_map(BTreeMap::from([(
            "PATH".to_owned(),
            std::env::join_paths([&npm_dir, &exe_dir, &node_dir])
                .unwrap_or_else(|e| panic!("{e}"))
                .to_string_lossy()
                .into_owned(),
        )]));
        let native_hit = discover_executable_in_env("pi", &shadowed)
            .unwrap_or_else(|| panic!("应优先命中后序原生 pi.exe"));
        assert_eq!(native_hit, ResolvedExecutable::direct(native_exe));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(windows)]
    #[test]
    fn windows_junction_supports_valid_npm_root_and_blocks_outside_escape() {
        let root = unique_temp_dir("win-junction");
        let real_npm = root.join("real npm target");
        let junction_npm = root.join("nvm junction bin");
        let outside_dir = root.join("outside");
        let outside_js = outside_dir.join("escape.js");
        let real_entry = real_npm.join("node_modules/tool/index.js");
        let real_node = real_npm.join("node.exe");
        let shim_ok = junction_npm.join("tool.cmd");
        let shim_escape = junction_npm.join("escape-junc.cmd");

        write_file(&real_entry, b"console.log('junction');");
        write_file(&real_node, b"dummy-node");
        write_file(&outside_js, b"console.log('escape');");
        std::fs::create_dir_all(&root).unwrap_or_else(|e| panic!("{e}"));

        let create_ok = std::process::Command::new("cmd")
            .args([
                "/C",
                "mklink",
                "/J",
                &junction_npm.to_string_lossy(),
                &real_npm.to_string_lossy(),
            ])
            .status()
            .unwrap_or_else(|e| panic!("mklink /J failed: {e}"));
        assert!(create_ok.success(), "mklink /J 创建合法 Junction 必须成功");

        write_file(
            &shim_ok,
            modern_shim_a1(r#""%dp0%\node_modules\tool\index.js""#).as_bytes(),
        );
        let ok = resolve_windows_npm_cmd_shim_in_paths(&shim_ok, &[])
            .unwrap_or_else(|e| panic!("合法 Junction 目录下的 shim 必须解析成功：{e}"));
        assert_eq!(
            ok.executable,
            canonicalize_normalized(&real_node).unwrap_or_else(|e| panic!("{e}"))
        );
        assert_eq!(
            ok.fixed_prefix_args,
            vec![
                canonicalize_normalized(&real_entry)
                    .unwrap_or_else(|e| panic!("{e}"))
                    .into_os_string()
            ]
        );

        let escape_link = real_npm.join("node_modules/escape_link");
        let create_escape = std::process::Command::new("cmd")
            .args([
                "/C",
                "mklink",
                "/J",
                &escape_link.to_string_lossy(),
                &outside_dir.to_string_lossy(),
            ])
            .status()
            .unwrap_or_else(|e| panic!("mklink /J escape failed: {e}"));
        assert!(
            create_escape.success(),
            "mklink /J 创建越界测试 Junction 必须成功"
        );

        write_file(
            &shim_escape,
            modern_shim_a1(r#""%dp0%\node_modules\escape_link\escape.js""#).as_bytes(),
        );
        assert!(
            resolve_windows_npm_cmd_shim_in_paths(&shim_escape, &[]).is_err(),
            "指向目录外 JS 的 Junction 必须被双端物理 canonicalize 拦截"
        );

        let _ = std::fs::remove_dir_all(&junction_npm);
        let _ = std::fs::remove_dir_all(&escape_link);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(windows)]
    #[test]
    fn windows_spawns_real_node_exe_from_cmd_shim_without_shell() {
        use std::time::Duration;

        use crate::process::{ManagedProcessRegistry, ManagedProcessSpec, ProcessStdio};

        let host_path = std::env::var_os("PATH").unwrap_or_default();
        let host_path_entries: Vec<PathBuf> = std::env::split_paths(&host_path).collect();
        let real_node = discover_executable_in_paths("node.exe", &host_path_entries)
            .expect("当前 Windows 测试环境 PATH 中必须存在真实 node.exe")
            .executable;

        let root = unique_temp_dir("win-real-node");
        let npm_dir = root.join("npm global dir");
        let entry_js = npm_dir.join("node_modules/real-cli/index.js");
        let shim_cmd = npm_dir.join("real-cli.cmd");

        write_file(
            &entry_js,
            b"process.stdout.write(JSON.stringify({ execPath: process.execPath, script: process.argv[1], args: process.argv.slice(2) }));",
        );
        write_file(
            &shim_cmd,
            modern_shim_a1(r#"--no-warnings "%dp0%\node_modules\real-cli\index.js""#).as_bytes(),
        );

        let mut env_map: BTreeMap<String, String> = std::env::vars().collect();
        env_map.retain(|k, _| !k.eq_ignore_ascii_case("PATH"));
        env_map.insert(
            "PATH".to_owned(),
            std::env::join_paths([
                npm_dir.as_path(),
                real_node.parent().unwrap_or_else(|| Path::new("")),
            ])
            .unwrap_or_else(|e| panic!("{e}"))
            .to_string_lossy()
            .into_owned(),
        );
        let login_env = LoginEnvSnapshot::from_filtered_map(env_map);

        let resolved = discover_executable_in_env("real-cli", &login_env)
            .expect("必须成功解析测试 npm .cmd shim");

        let registry = ManagedProcessRegistry::new();
        let mut proc_spec = ManagedProcessSpec::new(&resolved.executable);
        proc_spec.args.clone_from(&resolved.fixed_prefix_args);
        proc_spec.args.push(OsString::from("& echo INJECTED"));
        proc_spec.base_env = login_env.as_env_map().clone();
        proc_spec.inherit_parent_env = false;
        proc_spec.stdout = ProcessStdio::Piped;
        proc_spec.stderr = ProcessStdio::Piped;

        let mut spawned = registry
            .spawn_captured(&proc_spec)
            .unwrap_or_else(|e| panic!("无 Shell 拉起 node.exe 失败：{e}"));
        let pid = spawned.group.pid();
        assert!(pid > 0);

        let mut stdout_buf = String::new();
        if let Some(mut out) = spawned.stdout.take() {
            out.read_to_string(&mut stdout_buf)
                .unwrap_or_else(|e| panic!("读取 node stdout 失败：{e}"));
        }
        let mut stderr_buf = String::new();
        if let Some(mut err) = spawned.stderr.take() {
            let _ = err.read_to_string(&mut stderr_buf);
        }
        let exit_code = spawned
            .group
            .wait_timeout(Duration::from_secs(5))
            .unwrap_or_else(|e| panic!("wait_timeout failed: {e}"));
        assert_eq!(exit_code, Some(0), "node.exe 异常退出，stderr={stderr_buf}");

        let canon_node = canonicalize_normalized(&real_node).unwrap_or_else(|e| panic!("{e}"));
        let canon_entry = canonicalize_normalized(&entry_js).unwrap_or_else(|e| panic!("{e}"));
        assert!(
            stdout_buf.contains("& echo INJECTED"),
            "Shell 元字符参数必须原样透传而非被执行：{stdout_buf}"
        );
        assert!(
            !stdout_buf.contains("INJECTED\r") && !stdout_buf.contains("INJECTED\n"),
            "绝不能拉起 cmd.exe 执行 echo 注入：{stdout_buf}"
        );
        let expected_script = canon_entry.to_string_lossy().replace('\\', "\\\\");
        assert!(
            stdout_buf.contains(&expected_script),
            "process.argv[1] 必须为规范化入口脚本：{stdout_buf} vs {expected_script}"
        );
        assert!(
            stdout_buf.to_ascii_lowercase().contains(
                &canon_node
                    .to_string_lossy()
                    .replace('\\', "\\\\")
                    .to_ascii_lowercase()
            ),
            "process.execPath 必须匹配真实 node.exe：{stdout_buf}"
        );

        let _ = std::fs::remove_dir_all(&root);
    }
}
