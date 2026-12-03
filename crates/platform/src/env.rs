//! 跨平台登录环境 `PATH` 安全快照采集与脱敏探测摘要。

use std::collections::BTreeMap;
#[cfg(unix)]
use std::ffi::OsString;
use std::fmt;
#[cfg(unix)]
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
#[cfg(unix)]
use std::time::Instant;

use crate::error::PlatformError;
use crate::process::{ManagedProcessRegistry, is_local_ipc_env_key};
#[cfg(unix)]
use crate::process::{ManagedProcessSpec, ProcessStdio};

/// 哨兵标记：位于非拼接登录 Shell 输出最前端，用于过滤 `.zshrc`/`.bashrc` 额外问候文本。
#[cfg(any(unix, test))]
const ENV_CAPTURE_SENTINEL: &[u8] = b"__AURIGA_ENV_START__\0";

/// 已脱敏的登录环境快照（内部保存环境变量映射，严禁在 `Debug` 中打印任意变量值）。
#[derive(Clone, Eq, PartialEq)]
pub struct LoginEnvSnapshot {
    vars: BTreeMap<String, String>,
}

impl fmt::Debug for LoginEnvSnapshot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LoginEnvSnapshot")
            .field("var_count", &self.vars.len())
            .finish_non_exhaustive()
    }
}

impl LoginEnvSnapshot {
    /// 从内部环境变量映射构建快照，自动剔除任何本机通道线索变量与 Windows `cmd.exe` 内部 `=` 前缀变量。
    #[must_use]
    pub fn from_filtered_map(raw: BTreeMap<String, String>) -> Self {
        let vars = raw
            .into_iter()
            .filter(|(k, _)| !k.is_empty() && !k.contains('=') && !is_local_ipc_env_key(k))
            .collect();
        Self { vars }
    }

    /// 返回内部已剥离本机通道线索的只读环境变量引用（供受管进程 `base_env` 注入）。
    #[must_use]
    pub const fn as_env_map(&self) -> &BTreeMap<String, String> {
        &self.vars
    }

    /// 返回生效 `PATH`（Windows 下兼容 `Path` 大小写）条目列表。
    #[must_use]
    pub fn path_entries(&self) -> Vec<PathBuf> {
        let path_val = self
            .vars
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case("PATH"))
            .map_or("", |(_, v)| v.as_str());
        std::env::split_paths(path_val)
            .filter(|p| !p.as_os_str().is_empty())
            .collect()
    }

    /// 根据当前快照的 `PATH` 探测指定可执行文件名是否存在并返回脱敏探测摘要。
    #[must_use]
    pub fn probe_paths(&self, bins: &[&str]) -> PathProbeSummary {
        let path_entries = self.path_entries();
        let mut binaries = BTreeMap::new();
        for &bin in bins {
            if bin.trim().is_empty() {
                continue;
            }
            binaries.insert(bin.to_owned(), find_binary_in_paths(bin, &path_entries));
        }
        PathProbeSummary {
            path_entries,
            binaries,
        }
    }
}

/// 仅含公开检索路径与可执行文件探测状态的脱敏环境摘要（绝对不含任意环境变量值）。
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PathProbeSummary {
    /// 生效的检索目录列表。
    pub path_entries: Vec<PathBuf>,
    /// 目标可执行文件名 → 探测到的首个可用路径（未找到为 `None`）。
    pub binaries: BTreeMap<String, Option<PathBuf>>,
}

/// 采集当前用户基础环境快照并自动剥离本机通道线索变量。
///
/// - **Linux / macOS**：校验 `$SHELL` 为已存在可执行绝对路径（否则回退 `/bin/sh`），
///   以非拼接参数安全调用一次登录 Shell 并使用哨兵标记 + NUL 分隔无损读取全部环境变量；
/// - **Windows**：安全采集并过滤当前进程环境。
///
/// # Errors
///
/// - 登录 Shell 采集超出 `timeout` 时返回 [`PlatformError::EnvCaptureTimeout`]；
/// - 采样进程失败或输出缺少有效哨兵格式时返回 [`PlatformError::EnvCaptureFailed`]。
pub fn capture_login_shell_env(timeout: Duration) -> Result<LoginEnvSnapshot, PlatformError> {
    let registry = ManagedProcessRegistry::new();
    let cancel = AtomicBool::new(false);
    capture_login_shell_env_managed(timeout, &registry, &cancel)
}

/// 在外部 [`ManagedProcessRegistry`] 与取消信号托管下采集当前用户基础环境快照。
///
/// 当宿主停机置位 `cancel` 时，会立即终止并回收尚未退出且可能阻塞的登录 Shell 子进程树。
///
/// # Errors
///
/// - `cancel` 已置位或采集期间收到取消信号时返回 [`PlatformError::EnvCaptureFailed`]；
/// - 登录 Shell 采集超出 `timeout` 时返回 [`PlatformError::EnvCaptureTimeout`]；
/// - 采样进程失败或输出缺少有效哨兵格式时返回 [`PlatformError::EnvCaptureFailed`]。
pub fn capture_login_shell_env_managed(
    timeout: Duration,
    registry: &Arc<ManagedProcessRegistry>,
    cancel: &AtomicBool,
) -> Result<LoginEnvSnapshot, PlatformError> {
    if cancel.load(Ordering::Acquire) {
        return Err(PlatformError::EnvCaptureFailed {
            reason: "登录环境采样已被取消".to_owned(),
        });
    }

    #[cfg(unix)]
    {
        let shell = resolve_unix_login_shell();
        capture_login_shell_env_with_shell_managed(&shell, timeout, registry, cancel)
    }

    #[cfg(windows)]
    {
        let _ = (timeout, registry);
        let map: BTreeMap<String, String> = std::env::vars()
            .filter(|(k, _)| !is_local_ipc_env_key(k))
            .collect();
        Ok(LoginEnvSnapshot::from_filtered_map(map))
    }
}

/// 使用显式指定的 Shell 可执行路径执行登录环境采样（主要用于确定性超时与跨平台测试）。
///
/// # Errors
///
/// 同 [`capture_login_shell_env`]。
#[cfg(unix)]
pub fn capture_login_shell_env_with_shell(
    shell: &Path,
    timeout: Duration,
) -> Result<LoginEnvSnapshot, PlatformError> {
    let registry = ManagedProcessRegistry::new();
    let cancel = AtomicBool::new(false);
    capture_login_shell_env_with_shell_managed(shell, timeout, &registry, &cancel)
}

/// 使用显式 Shell、外部 [`ManagedProcessRegistry`] 与取消信号执行登录环境采样。
///
/// # Errors
///
/// 同 [`capture_login_shell_env_managed`]。
#[cfg(unix)]
pub fn capture_login_shell_env_with_shell_managed(
    shell: &Path,
    timeout: Duration,
    registry: &Arc<ManagedProcessRegistry>,
    cancel: &AtomicBool,
) -> Result<LoginEnvSnapshot, PlatformError> {
    if cancel.load(Ordering::Acquire) {
        return Err(PlatformError::EnvCaptureFailed {
            reason: "登录环境采样已被取消".to_owned(),
        });
    }

    let resolved_shell = if is_valid_executable_file(shell) {
        shell.to_path_buf()
    } else {
        PathBuf::from("/bin/sh")
    };

    #[cfg(target_os = "linux")]
    let probe_cmd = "printf '__AURIGA_ENV_START__\\0'; /usr/bin/env -0";
    #[cfg(target_os = "macos")]
    let probe_cmd = "printf '__AURIGA_ENV_START__\\0'; /usr/bin/awk 'BEGIN { for (k in ENVIRON) printf \"%s=%s%c\", k, ENVIRON[k], 0 }'";
    #[cfg(all(unix, not(any(target_os = "linux", target_os = "macos"))))]
    let probe_cmd = "printf '__AURIGA_ENV_START__\\0'; /usr/bin/env -0";

    let mut spec = ManagedProcessSpec::new(&resolved_shell);
    spec.args = vec![OsString::from("-ilc"), OsString::from(probe_cmd)];
    spec.stdin = ProcessStdio::Null;
    spec.stdout = ProcessStdio::Piped;
    spec.stderr = ProcessStdio::Null;

    let mut spawned = registry.spawn_captured(&spec)?;
    let Some(mut stdout) = spawned.stdout.take() else {
        let _ = spawned.group.terminate_and_wait(Duration::from_millis(500));
        return Err(PlatformError::EnvCaptureFailed {
            reason: "未获得采样输出管道".to_owned(),
        });
    };

    let (tx, rx) = std::sync::mpsc::channel();
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let res = stdout.read_to_end(&mut buf).map(|_| buf);
        let _ = tx.send(res);
    });

    let deadline = Instant::now() + timeout;
    let raw_bytes = loop {
        if cancel.load(Ordering::Acquire) {
            let _ = spawned.group.terminate_and_wait(Duration::from_millis(500));
            let _ = reader.join();
            return Err(PlatformError::EnvCaptureFailed {
                reason: "登录环境采样已被取消".to_owned(),
            });
        }
        match rx.try_recv() {
            Ok(Ok(bytes)) => break bytes,
            Ok(Err(err)) => {
                let _ = spawned.group.terminate_and_wait(Duration::from_millis(500));
                let _ = reader.join();
                return Err(PlatformError::io("读取登录 Shell 采样输出", err));
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                let _ = spawned.group.terminate_and_wait(Duration::from_millis(500));
                let _ = reader.join();
                return Err(PlatformError::EnvCaptureFailed {
                    reason: "采样读取线程提前断开".to_owned(),
                });
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                if Instant::now() >= deadline {
                    let _ = spawned.group.terminate_and_wait(Duration::from_millis(500));
                    let _ = reader.join();
                    return Err(PlatformError::EnvCaptureTimeout);
                }
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    };

    let status = spawned
        .group
        .wait_timeout(Duration::from_millis(500))?
        .unwrap_or(-1);
    let _ = reader.join();

    if status != 0 {
        return Err(PlatformError::EnvCaptureFailed {
            reason: format!("登录 Shell 采样退出码异常 ({status})"),
        });
    }

    parse_sentinel_nul_env(&raw_bytes)
}

#[cfg(unix)]
fn resolve_unix_login_shell() -> PathBuf {
    std::env::var_os("SHELL")
        .map(PathBuf::from)
        .filter(|p| is_valid_executable_file(p))
        .unwrap_or_else(|| PathBuf::from("/bin/sh"))
}

#[cfg(unix)]
fn is_valid_executable_file(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    if !path.is_absolute() {
        return false;
    }
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    meta.is_file() && (meta.permissions().mode() & 0o111) != 0
}

/// 解析带有 `__AURIGA_ENV_START__\0` 哨兵前缀与 `\0` 分隔的 `KEY=VALUE` 字节流（无损保留换行符）。
#[cfg(any(unix, test))]
pub(crate) fn parse_sentinel_nul_env(raw: &[u8]) -> Result<LoginEnvSnapshot, PlatformError> {
    let Some(pos) = raw
        .windows(ENV_CAPTURE_SENTINEL.len())
        .position(|w| w == ENV_CAPTURE_SENTINEL)
    else {
        return Err(PlatformError::EnvCaptureFailed {
            reason: "采样输出缺少边界哨兵标记".to_owned(),
        });
    };
    let payload = &raw[pos + ENV_CAPTURE_SENTINEL.len()..];
    let mut vars = BTreeMap::new();
    for entry in payload.split(|&b| b == 0) {
        if entry.is_empty() {
            continue;
        }
        let Ok(text) = std::str::from_utf8(entry) else {
            continue;
        };
        let Some((key, value)) = text.split_once('=') else {
            continue;
        };
        if !key.is_empty() && !is_local_ipc_env_key(key) {
            vars.insert(key.to_owned(), value.to_owned());
        }
    }
    Ok(LoginEnvSnapshot::from_filtered_map(vars))
}

fn find_binary_in_paths(bin: &str, path_entries: &[PathBuf]) -> Option<PathBuf> {
    let candidate_path = Path::new(bin);
    if candidate_path.components().count() > 1 {
        return executable_file_if_valid(candidate_path);
    }

    #[cfg(windows)]
    let exts: Vec<String> = {
        let pathext = std::env::var("PATHEXT").unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".to_owned());
        let mut list = vec![String::new()];
        for ext in pathext.split(';').filter(|e| !e.trim().is_empty()) {
            list.push(ext.trim().to_owned());
        }
        list
    };

    #[cfg(not(windows))]
    let exts = [""];

    for dir in path_entries {
        for ext in &exts {
            let file_name = if ext.is_empty()
                || bin
                    .to_ascii_lowercase()
                    .ends_with(&ext.to_ascii_lowercase())
            {
                bin.to_owned()
            } else {
                format!("{bin}{ext}")
            };
            let full = dir.join(file_name);
            if let Some(hit) = executable_file_if_valid(&full) {
                return Some(hit);
            }
        }
    }
    None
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_sentinel_nul_env_preserving_multiline_and_redacting_debug() {
        let raw = b"Welcome to shell!\n__AURIGA_ENV_START__\0\
            PATH=/usr/local/bin:/usr/bin\0\
            AURIGA_TEST_API_KEY=secret-do-not-leak\0\
            AURIGA_LOCAL_IPC_ENDPOINT=should-strip\0\
            MULTILINE_VAR=line1\nline2\0";
        let Ok(snap) = parse_sentinel_nul_env(raw) else {
            unreachable!("有效哨兵与 NUL 流必须解析成功");
        };

        assert_eq!(
            snap.as_env_map().get("MULTILINE_VAR").map(String::as_str),
            Some("line1\nline2")
        );
        assert!(!snap.as_env_map().contains_key("AURIGA_LOCAL_IPC_ENDPOINT"));

        let dbg = format!("{snap:?}");
        assert!(!dbg.contains("secret-do-not-leak"));
        assert!(!dbg.contains("line1"));

        let summary = snap.probe_paths(&["auri-missing-test-bin"]);
        let summary_dbg = format!("{summary:?}");
        assert!(!summary_dbg.contains("secret-do-not-leak"));
        assert_eq!(summary.binaries.get("auri-missing-test-bin"), Some(&None));
    }

    #[test]
    fn capture_login_env_and_probe_redacts_secrets() {
        let Ok(exe) = std::env::current_exe() else {
            unreachable!("无法获取当前测试可执行路径");
        };
        let Some(exe_dir) = exe.parent() else {
            unreachable!("可执行文件必须有父目录");
        };
        let Some(exe_name) = exe.file_name().and_then(|n| n.to_str()) else {
            unreachable!("可执行文件名应当合法");
        };

        let mut env_map = BTreeMap::new();
        env_map.insert("PATH".to_owned(), exe_dir.to_string_lossy().into_owned());
        env_map.insert(
            "AURIGA_TEST_API_KEY".to_owned(),
            "secret-do-not-leak".to_owned(),
        );
        env_map.insert(
            "AURIGA_LOCAL_IPC_ENDPOINT".to_owned(),
            "local-secret".to_owned(),
        );
        let snap = LoginEnvSnapshot::from_filtered_map(env_map);
        let summary = snap.probe_paths(&[exe_name, "auri-missing-test-bin"]);
        assert!(summary.binaries.get(exe_name).is_some_and(Option::is_some));
        assert_eq!(summary.binaries.get("auri-missing-test-bin"), Some(&None));

        let dbg = format!("{snap:?} {summary:?}");
        assert!(!dbg.contains("secret-do-not-leak"));
        assert!(!dbg.contains("local-secret"));

        // 真实采样入口在全平台有界返回。
        let captured = capture_login_shell_env(Duration::from_secs(5));
        assert!(captured.is_ok(), "真实登录环境采样应当成功：{captured:?}");

        // 取消信号置位后应立即返回失败而不阻塞。
        let registry = ManagedProcessRegistry::new();
        let cancel = AtomicBool::new(true);
        let cancelled = capture_login_shell_env_managed(Duration::from_secs(5), &registry, &cancel);
        assert!(matches!(
            cancelled,
            Err(PlatformError::EnvCaptureFailed { .. })
        ));
    }

    #[cfg(unix)]
    #[test]
    fn unix_blocking_login_shell_times_out_bounded() {
        use std::os::unix::fs::PermissionsExt;

        let id = crate::random::generate_host_boot_id().unwrap_or(1);
        let dir = std::env::temp_dir().join(format!("auriga-env-timeout-{id:x}"));
        assert!(std::fs::create_dir_all(&dir).is_ok());
        let script = dir.join("hang-shell.sh");
        assert!(std::fs::write(&script, "#!/bin/sh\nsleep 30 &\nsleep 30\n").is_ok());
        assert!(std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).is_ok());

        let start = Instant::now();
        let res = capture_login_shell_env_with_shell(&script, Duration::from_millis(200));
        let elapsed = start.elapsed();

        let _ = std::fs::remove_dir_all(&dir);
        assert!(
            matches!(res, Err(PlatformError::EnvCaptureTimeout)),
            "阻塞登录 Shell 必须触发超时错误，实际：{res:?}"
        );
        assert!(
            elapsed < Duration::from_millis(1500),
            "超时返回耗时过长：{elapsed:?}"
        );
    }
}
