//! 桌面壳安全守卫：封闭 CSP、最小 `capabilities` 校验与外部导航/新窗阻断。

use serde_json::Value;

/// 判断给定 URL 是否属于允许在主窗口内加载的本地应用源。
///
/// 仅放行与 `main_origin` 精确同协议、同主机、同端口、无认证信息且路径为根入口的 URL；
/// 外部 HTTP(S)、`file:`、`javascript:`、`data:` 等一律拦截。
#[must_use]
pub fn is_allowed_navigation_url(main_origin: &str, candidate: &str) -> bool {
    let Ok(expected) = tauri::Url::parse(main_origin) else {
        return false;
    };
    let Ok(url) = tauri::Url::parse(candidate) else {
        return false;
    };
    url.scheme() == expected.scheme()
        && url.host_str() == expected.host_str()
        && url.port() == expected.port()
        && url.username().is_empty()
        && url.password().is_none()
        && matches!(url.path(), "" | "/" | "/index.html")
}

/// 校验桌面窗口内容安全策略（CSP）是否满足封闭基线（供测试与构建自检复用）。
///
/// # Errors
///
/// 策略缺少必需封闭指令或出现 `unsafe-inline`/`unsafe-eval`/通配符/外部源时返回原因描述。
pub fn validate_csp_policy(csp: &str) -> Result<(), String> {
    let lower = csp.to_ascii_lowercase();
    for forbidden in ["unsafe-inline", "unsafe-eval", "*"] {
        if lower.contains(forbidden) {
            return Err(format!("CSP 禁止包含 `{forbidden}`：{csp}"));
        }
    }

    let directives: std::collections::BTreeMap<String, Vec<String>> = csp
        .split(';')
        .filter_map(|part| {
            let mut tokens = part.split_whitespace();
            let name = tokens.next()?.to_ascii_lowercase();
            let values = tokens.map(ToOwned::to_owned).collect::<Vec<_>>();
            Some((name, values))
        })
        .collect();

    for (key, required) in [
        ("default-src", "'self'"),
        ("script-src", "'self'"),
        ("style-src", "'self'"),
        ("object-src", "'none'"),
        ("frame-ancestors", "'none'"),
        ("base-uri", "'self'"),
    ] {
        let Some(vals) = directives.get(key) else {
            return Err(format!("CSP 缺少必填指令 `{key}`"));
        };
        if !vals.iter().any(|v| v == required) {
            return Err(format!("CSP 指令 `{key}` 必须包含 `{required}`：{vals:?}"));
        }
    }

    for (directive, vals) in &directives {
        for val in vals {
            if val.starts_with("http://") || val.starts_with("https://") {
                let allowed_local = val == "http://ipc.localhost"
                    || val == "http://auriga-blob.localhost"
                    || val == "http://tauri.localhost";
                if !allowed_local {
                    return Err(format!("CSP 指令 `{directive}` 禁止包含外部源 `{val}`"));
                }
            }
        }
    }
    Ok(())
}

/// 校验 `capabilities/main.json` 最小白名单（仅 `"main"` 窗口、禁宽泛 Shell/FS 插件）。
///
/// # Errors
///
/// 窗口范围、命令白名单或插件授权不满足最小基线时返回错误说明。
pub fn validate_capabilities_json(raw: &str) -> Result<(), String> {
    let parsed: Value =
        serde_json::from_str(raw).map_err(|err| format!("解析 capabilities JSON 失败：{err}"))?;
    let windows = parsed
        .get("windows")
        .and_then(Value::as_array)
        .ok_or_else(|| "capabilities 缺少 windows 数组".to_owned())?;
    let window_names: Vec<&str> = windows.iter().filter_map(Value::as_str).collect();
    if window_names != ["main"] {
        return Err(format!(
            "capabilities windows 必须严格仅包含 [\"main\"]，实际：{window_names:?}"
        ));
    }

    let perms = parsed
        .get("permissions")
        .and_then(Value::as_array)
        .ok_or_else(|| "capabilities 缺少 permissions 数组".to_owned())?;
    let perm_names: Vec<&str> = perms.iter().filter_map(Value::as_str).collect();
    for perm in &perm_names {
        if perm.contains("shell:")
            || perm.contains("fs:")
            || perm.contains("dialog:")
            || perm.contains("clipboard-manager:")
            || perm.contains("read-clipboard")
            || perm.contains("clipboard:allow-read")
        {
            return Err(format!(
                "capabilities 禁止授权宽泛或剪贴板读取插件权限 `{perm}`"
            ));
        }
        if *perm == "allow-desktop-select-startup-mode"
            || *perm == "allow-desktop-enable-local-host"
        {
            return Err(format!(
                "capabilities 禁止回流已移除的启动模式权限 `{perm}`"
            ));
        }
        if *perm == "core:window:allow-destroy" {
            return Err(format!("capabilities 禁止绕过关窗守卫的销毁权限 `{perm}`"));
        }
    }

    for required in [
        "core:event:allow-listen",
        "core:event:allow-unlisten",
        "core:window:allow-start-dragging",
        "core:window:allow-internal-toggle-maximize",
        "core:window:allow-is-maximized",
        "core:window:allow-minimize",
        "core:window:allow-toggle-maximize",
        "core:window:allow-close",
        "allow-desktop-bootstrap-state",
        "allow-desktop-send-frame",
        "allow-desktop-stage-ephemeral-blob",
        "allow-desktop-query-close-guard",
        "allow-desktop-pick-directory",
        "allow-desktop-write-clipboard-text",
        "allow-desktop-confirm-close-window",
        "allow-desktop-reconnect-host",
        "allow-desktop-remote-send-frame",
        "allow-desktop-remote-nodes-list",
        "allow-desktop-preview-pairing-code",
        "allow-desktop-submit-pairing",
        "allow-desktop-poll-pairing",
        "allow-desktop-connect-remote-node",
        "allow-desktop-disconnect-remote-node",
        "allow-desktop-remove-remote-node",
        "allow-desktop-probe-remote-connections",
        "allow-desktop-inspect-tls-cert",
    ] {
        if !perm_names.contains(&required) {
            return Err(format!("capabilities 缺少必需最小权限 `{required}`"));
        }
    }

    Ok(())
}
