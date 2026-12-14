use std::path::PathBuf;

use super::*;

const UPDATE_ENV: &str = "AURIGA_UPDATE_JSON_SCHEMA";

impl schemars::JsonSchema for TimelineGeneration {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "TimelineGeneration".into()
    }

    fn json_schema(_generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "type": "string",
            "description": "宿主启动作用域时间线代际不透明令牌（tg1_<16hex>_<16hex>）。",
            "pattern": "^tg1_[0-9a-f]{16}_[0-9a-f]{16}$"
        })
    }
}

macro_rules! impl_open_enum_json_schema {
    ($ty:ty, $name:literal, [$($variant:literal),+ $(,)?]) => {
        impl schemars::JsonSchema for $ty {
            fn schema_name() -> std::borrow::Cow<'static, str> {
                $name.into()
            }

            fn json_schema(_generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
                schemars::json_schema!({
                    "anyOf": [
                        { "type": "string", "enum": [$($variant),+] },
                        { "type": "string" }
                    ]
                })
            }
        }
    };
}

impl_open_enum_json_schema!(
    ExtensionKind,
    "ExtensionKind",
    [
        "turn_completed",
        "turn_failed",
        "approval_pending",
        "unknown"
    ]
);
impl_open_enum_json_schema!(
    ExtensionOp,
    "ExtensionOp",
    ["status", "enable", "disable", "grant", "revoke", "unknown"]
);
impl_open_enum_json_schema!(
    PrimitiveKind,
    "PrimitiveKind",
    ["command", "watch", "cursor_stream"]
);
impl_open_enum_json_schema!(
    AccessScope,
    "AccessScope",
    [
        "local_owner",
        "local_admin",
        "remote_client",
        "remote_notifier"
    ]
);
impl_open_enum_json_schema!(
    ClientKind,
    "ClientKind",
    [
        "local_workbench",
        "local_admin_cli",
        "remote_session_client",
        "remote_notifier_relay"
    ]
);
impl_open_enum_json_schema!(RemotePeerRole, "RemotePeerRole", ["client", "notifier"]);
impl_open_enum_json_schema!(
    KeyProtectionLevel,
    "KeyProtectionLevel",
    [
        "hardware_non_exportable",
        "os_protected_user_store",
        "degraded_key_file"
    ]
);
impl_open_enum_json_schema!(
    HostLogLevel,
    "HostLogLevel",
    ["off", "error", "warn", "info", "debug", "trace"]
);
impl_open_enum_json_schema!(
    RemoteTlsProvisioningModeWire,
    "RemoteTlsProvisioningModeWire",
    ["self_signed_spki_pinned", "custom_certificate"]
);
impl_open_enum_json_schema!(
    PairingRequestStatusWire,
    "PairingRequestStatusWire",
    ["pending", "approved", "rejected", "expired"]
);
impl_open_enum_json_schema!(DeltaMergeMode, "DeltaMergeMode", ["append", "replace"]);
impl_open_enum_json_schema!(AttentionUrgency, "AttentionUrgency", ["alert", "silent"]);
impl_open_enum_json_schema!(
    ContractErrorCategory,
    "ContractErrorCategory",
    [
        "protocol_incompatible",
        "unauthorized",
        "invalid_request",
        "capability_unsupported",
        "internal_unavailable",
        "receipt_unavailable",
        "harness_auth_required",
        "harness_tos_restricted",
        "harness_quota_exhausted"
    ]
);
impl_open_enum_json_schema!(
    DisconnectReason,
    "DisconnectReason",
    [
        "host_shutdown",
        "device_revoked",
        "repairing_invalidated",
        "protocol_incompatible",
        "unauthorized",
        "heartbeat_timeout"
    ]
);
impl_open_enum_json_schema!(
    SubscriptionCloseReason,
    "SubscriptionCloseReason",
    ["unsubscribed", "session_deleted", "lagged", "stream_ended"]
);
impl_open_enum_json_schema!(
    WatchTopic,
    "WatchTopic",
    [
        "host_status",
        "paired_devices",
        "sessions_summary",
        "attention_digest"
    ]
);
impl_open_enum_json_schema!(
    ApprovalCardStatus,
    "ApprovalCardStatus",
    ["pending", "approved", "cancelled"]
);
impl_open_enum_json_schema!(
    SubagentStatus,
    "SubagentStatus",
    ["running", "completed", "failed", "cancelled"]
);
impl_open_enum_json_schema!(
    TurnPageDirectionWire,
    "TurnPageDirectionWire",
    ["backward_from_latest", "forward_from_first"]
);
impl_open_enum_json_schema!(
    StorageSoftWarningKind,
    "StorageSoftWarningKind",
    ["snapshot_exceeds_soft_limit", "disk_low_space"]
);
impl_open_enum_json_schema!(
    TimelineItemKind,
    "TimelineItemKind",
    [
        "user_prompt",
        "assistant_message",
        "reasoning_block",
        "tool_call",
        "subagent_delegation",
        "approval_card",
        "file_diff",
        "turn_usage",
        "plan_checklist",
        "elicitation_card",
        "diagnostic_notice"
    ]
);
impl_open_enum_json_schema!(
    PlanChecklistItemStatus,
    "PlanChecklistItemStatus",
    ["pending", "in_progress", "completed"]
);
impl_open_enum_json_schema!(ElicitationMode, "ElicitationMode", ["form", "url"]);
impl_open_enum_json_schema!(
    DiagnosticNoticeKind,
    "DiagnosticNoticeKind",
    ["unsupported_reverse_request", "blocked_external_url_auth"]
);
impl_open_enum_json_schema!(
    ElicitationCardStatus,
    "ElicitationCardStatus",
    ["pending", "submitted", "cancelled"]
);
impl_open_enum_json_schema!(
    WorkspaceFileChangeKind,
    "WorkspaceFileChangeKind",
    ["added", "modified", "deleted"]
);
impl_open_enum_json_schema!(
    DriverTrackWire,
    "DriverTrackWire",
    ["auto", "standard_acp", "native"]
);
impl_open_enum_json_schema!(
    HarnessIntegrationSource,
    "HarnessIntegrationSource",
    ["builtin_plugin", "declarative_acp"]
);
impl_open_enum_json_schema!(
    FileDiffChangeKind,
    "FileDiffChangeKind",
    ["add", "delete", "update"]
);
impl_open_enum_json_schema!(UserPromptStatus, "UserPromptStatus", ["cancelled_queued"]);
impl_open_enum_json_schema!(
    SessionOptionScopeWire,
    "SessionOptionScopeWire",
    ["session", "turn"]
);

#[derive(schemars::JsonSchema)]
#[serde(untagged)]
#[allow(dead_code, clippy::large_enum_variant)]
enum AurigaProtocolV1 {
    ClientFrame(ClientFrame),
    ServerFrame(Box<ServerFrame>),
    WatchState(WatchState),
    AttentionDigestPlaintext(AttentionDigestPlaintext),
    CommandPayload(CommandPayload),
    CommandResponse(CommandResponse),
}

fn schema_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../schemas/protocol/v1/auriga-protocol.v1.schema.json")
}

fn render_schema_value() -> serde_json::Value {
    let mut generator = schemars::generate::SchemaSettings::draft2020_12().into_generator();
    // 确保未直接挂在消息联合入口上的共享基础类型也进入 $defs。
    let _ = generator.subschema_for::<PrimitiveKind>();
    let root = generator.into_root_schema_for::<AurigaProtocolV1>();
    serde_json::to_value(&root)
        .unwrap_or_else(|err| panic!("序列化 AurigaProtocolV1 JSON Schema 失败：{err}"))
}

fn render_schema_pretty() -> String {
    let value = render_schema_value();
    let mut formatted = serde_json::to_string_pretty(&value)
        .unwrap_or_else(|err| panic!("格式化 JSON Schema 失败：{err}"));
    formatted.push('\n');
    formatted
}

fn resolve_ref<'a>(
    root: &'a serde_json::Value,
    ref_str: &str,
) -> Result<&'a serde_json::Value, String> {
    let pointer = ref_str
        .strip_prefix('#')
        .ok_or_else(|| format!("不支持非本地 $ref: {ref_str}"))?;
    if pointer.is_empty() {
        return Ok(root);
    }
    root.pointer(pointer)
        .ok_or_else(|| format!("无法解析 $ref: {ref_str}"))
}

fn matches_json_type(instance: &serde_json::Value, expected_type: &str) -> bool {
    match expected_type {
        "string" => instance.is_string(),
        "boolean" => instance.is_boolean(),
        "null" => instance.is_null(),
        "array" => instance.is_array(),
        "object" => instance.is_object(),
        "number" => instance.is_number(),
        "integer" => {
            if let Some(u) = instance.as_u64() {
                let _ = u;
                true
            } else if let Some(i) = instance.as_i64() {
                let _ = i;
                true
            } else {
                false
            }
        }
        other => panic!("测试校验器遇到未知 JSON Schema type: {other}"),
    }
}

fn validate_pattern(s: &str, pattern: &str, path: &str) -> Result<(), String> {
    if pattern == "^tg1_[0-9a-f]{16}_[0-9a-f]{16}$" {
        if TimelineGeneration::decode_token(s).is_some() {
            return Ok(());
        }
        return Err(format!("{path}: `{s}` 不匹配模式 `{pattern}`"));
    }
    Err(format!("{path}: 校验器不支持正则模式 `{pattern}`"))
}

fn validate_schema_combinators(
    root: &serde_json::Value,
    obj: &serde_json::Map<String, serde_json::Value>,
    instance: &serde_json::Value,
    path: &str,
) -> Result<(), String> {
    if let Some(ref_str) = obj.get("$ref").and_then(serde_json::Value::as_str) {
        let target = resolve_ref(root, ref_str)?;
        validate_schema_node(root, target, instance, path)?;
    }

    if let Some(all_of) = obj.get("allOf").and_then(serde_json::Value::as_array) {
        for sub in all_of {
            validate_schema_node(root, sub, instance, path)?;
        }
    }

    if let Some(any_of) = obj.get("anyOf").and_then(serde_json::Value::as_array) {
        let mut errors = Vec::new();
        let mut matched = false;
        for sub in any_of {
            match validate_schema_node(root, sub, instance, path) {
                Ok(()) => {
                    matched = true;
                    break;
                }
                Err(e) => errors.push(e),
            }
        }
        if !matched {
            return Err(format!(
                "{path}: 未命中 anyOf 任何分支（{} 个分支失败，首个：{:?}）",
                errors.len(),
                errors.first()
            ));
        }
    }

    if let Some(one_of) = obj.get("oneOf").and_then(serde_json::Value::as_array) {
        let mut hits = 0usize;
        let mut errors = Vec::new();
        for sub in one_of {
            match validate_schema_node(root, sub, instance, path) {
                Ok(()) => hits += 1,
                Err(e) => errors.push(e),
            }
        }
        if hits != 1 {
            return Err(format!(
                "{path}: oneOf 命中次数为 {hits}（期望恰好 1 次，错误样本：{:?}）",
                errors.first()
            ));
        }
    }
    Ok(())
}

fn validate_schema_scalars(
    obj: &serde_json::Map<String, serde_json::Value>,
    instance: &serde_json::Value,
    path: &str,
) -> Result<(), String> {
    if let Some(expected_const) = obj.get("const")
        && instance != expected_const
    {
        return Err(format!(
            "{path}: 值 {instance} 不等于 const {expected_const}"
        ));
    }

    if let Some(enum_vals) = obj.get("enum").and_then(serde_json::Value::as_array)
        && !enum_vals.iter().any(|candidate| candidate == instance)
    {
        return Err(format!("{path}: 值 {instance} 不在 enum 允许列表中"));
    }

    if let Some(type_val) = obj.get("type") {
        let matched = match type_val {
            serde_json::Value::String(s) => matches_json_type(instance, s),
            serde_json::Value::Array(arr) => arr
                .iter()
                .filter_map(serde_json::Value::as_str)
                .any(|s| matches_json_type(instance, s)),
            _ => false,
        };
        if !matched {
            return Err(format!(
                "{path}: 类型不匹配，期望 {type_val}，实际 {instance}"
            ));
        }
    }

    if let Some(pattern) = obj.get("pattern").and_then(serde_json::Value::as_str)
        && let Some(s) = instance.as_str()
    {
        validate_pattern(s, pattern, path)?;
    }

    if let Some(min_val) = obj.get("minimum").and_then(serde_json::Value::as_f64)
        && let Some(num) = instance.as_f64()
        && num < min_val
    {
        return Err(format!("{path}: 数值 {num} 小于 minimum {min_val}"));
    }

    if let Some(max_val) = obj.get("maximum").and_then(serde_json::Value::as_f64)
        && let Some(num) = instance.as_f64()
        && num > max_val
    {
        return Err(format!("{path}: 数值 {num} 大于 maximum {max_val}"));
    }
    Ok(())
}

fn validate_schema_containers(
    root: &serde_json::Value,
    obj: &serde_json::Map<String, serde_json::Value>,
    instance: &serde_json::Value,
    path: &str,
) -> Result<(), String> {
    if let Some(arr) = instance.as_array()
        && let Some(items_schema) = obj.get("items")
    {
        for (idx, item) in arr.iter().enumerate() {
            let sub_path = format!("{path}[{idx}]");
            validate_schema_node(root, items_schema, item, &sub_path)?;
        }
    }

    if let Some(inst_obj) = instance.as_object() {
        if let Some(req) = obj.get("required").and_then(serde_json::Value::as_array) {
            for key_val in req {
                if let Some(key) = key_val.as_str()
                    && !inst_obj.contains_key(key)
                {
                    return Err(format!("{path}: 缺少必填字段 `{key}`"));
                }
            }
        }

        let props = obj.get("properties").and_then(serde_json::Value::as_object);
        let additional = obj.get("additionalProperties");

        for (key, val) in inst_obj {
            let sub_path = format!("{path}.{key}");
            if let Some(prop_schema) = props.and_then(|p| p.get(key)) {
                validate_schema_node(root, prop_schema, val, &sub_path)?;
            } else if let Some(add_schema) = additional {
                if add_schema.as_bool() == Some(false) {
                    return Err(format!("{sub_path}: 不允许额外未定义字段 `{key}`"));
                }
                validate_schema_node(root, add_schema, val, &sub_path)?;
            }
        }
    }
    Ok(())
}

fn validate_schema_node(
    root: &serde_json::Value,
    schema: &serde_json::Value,
    instance: &serde_json::Value,
    path: &str,
) -> Result<(), String> {
    if let Some(b) = schema.as_bool() {
        return if b {
            Ok(())
        } else {
            Err(format!("{path}: false schema 拒绝值"))
        };
    }
    let obj = schema
        .as_object()
        .ok_or_else(|| format!("{path}: 非对象 schema"))?;

    validate_schema_combinators(root, obj, instance, path)?;
    validate_schema_scalars(obj, instance, path)?;
    validate_schema_containers(root, obj, instance, path)
}

#[test]
fn generated_json_schema_is_up_to_date() {
    let expected = render_schema_pretty();
    let path = schema_path();
    if std::env::var_os(UPDATE_ENV).is_some() {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .unwrap_or_else(|err| panic!("创建 JSON Schema 目录失败：{err}"));
        }
        std::fs::write(&path, &expected)
            .unwrap_or_else(|err| panic!("写入 JSON Schema 失败：{err}"));
        return;
    }
    let actual = std::fs::read_to_string(&path)
        .unwrap_or_else(|err| panic!("读取 {} 失败：{err}", path.display()))
        .replace("\r\n", "\n");
    assert!(
        actual == expected,
        "JSON Schema 与 Rust 真源不一致，请执行 `{UPDATE_ENV}=1 cargo test -p auriga-protocol` 重新生成并提交"
    );
}

fn assert_wire_samples_match(root: &serde_json::Value, fixtures: &serde_json::Value) {
    let client_schema = serde_json::json!({ "$ref": "#/$defs/ClientFrame" });
    let server_schema = serde_json::json!({ "$ref": "#/$defs/ServerFrame" });

    let client_frames = fixtures
        .get("clientFrames")
        .and_then(serde_json::Value::as_array)
        .expect("clientFrames 数组");
    assert!(!client_frames.is_empty());
    for (idx, frame) in client_frames.iter().enumerate() {
        validate_schema_node(
            root,
            &client_schema,
            frame,
            &format!("$.clientFrames[{idx}]"),
        )
        .unwrap_or_else(|err| panic!("clientFrames[{idx}] 未通过 Schema 校验：{err}"));
        validate_schema_node(root, root, frame, &format!("$.root.clientFrames[{idx}]"))
            .unwrap_or_else(|err| panic!("根 Schema 未通过 clientFrames[{idx}]：{err}"));
    }

    let server_frames = fixtures
        .get("serverFrames")
        .and_then(serde_json::Value::as_array)
        .expect("serverFrames 数组");
    assert!(!server_frames.is_empty());
    for (idx, frame) in server_frames.iter().enumerate() {
        validate_schema_node(
            root,
            &server_schema,
            frame,
            &format!("$.serverFrames[{idx}]"),
        )
        .unwrap_or_else(|err| panic!("serverFrames[{idx}] 未通过 Schema 校验：{err}"));
        validate_schema_node(root, root, frame, &format!("$.root.serverFrames[{idx}]"))
            .unwrap_or_else(|err| panic!("根 Schema 未通过 serverFrames[{idx}]：{err}"));
    }
}

fn assert_schema_definitions_complete(root: &serde_json::Value) {
    let defs = root
        .get("$defs")
        .and_then(serde_json::Value::as_object)
        .expect("根 Schema 必须包含 $defs");
    let cmd_payload_schema = defs
        .get("CommandPayload")
        .expect("必须导出 CommandPayload schema");
    let cmd_branches = cmd_payload_schema
        .get("oneOf")
        .or_else(|| cmd_payload_schema.get("anyOf"))
        .and_then(serde_json::Value::as_array)
        .expect("CommandPayload 必须为 oneOf/anyOf 判别联合");
    assert_eq!(
        cmd_branches.len(),
        48,
        "CommandPayload 必须覆盖全部 48 个指令变体"
    );
    let cmd_resp_schema = defs
        .get("CommandResponse")
        .expect("必须导出 CommandResponse schema");
    let resp_branches = cmd_resp_schema
        .get("oneOf")
        .or_else(|| cmd_resp_schema.get("anyOf"))
        .and_then(serde_json::Value::as_array)
        .expect("CommandResponse 必须为 oneOf/anyOf 判别联合");
    assert_eq!(
        resp_branches.len(),
        48,
        "CommandResponse 必须覆盖全部 48 个响应变体"
    );
    let actions = |branches: &[serde_json::Value]| {
        branches
            .iter()
            .map(|b| {
                b["properties"]["action"]["const"]
                    .as_str()
                    .expect("action")
                    .to_owned()
            })
            .collect::<std::collections::BTreeSet<_>>()
    };
    let requests = actions(cmd_branches);
    assert_eq!(requests.len(), 48);
    assert!(requests.contains("history_detail"));
    assert_eq!(requests, actions(resp_branches));
    for required_def in [
        "HelloFrame",
        "WelcomeFrame",
        "ClientFrame",
        "ServerFrame",
        "WatchState",
        "AttentionDigestPlaintext",
        "CommandPayload",
        "CommandResponse",
        "PrimitiveKind",
        "TimelineGeneration",
    ] {
        assert!(
            defs.contains_key(required_def),
            "$defs 缺少关键契约定义 `{required_def}`"
        );
    }
}

fn assert_invalid_samples_rejected(root: &serde_json::Value) {
    let client_schema = serde_json::json!({ "$ref": "#/$defs/ClientFrame" });
    let invalid_missing_req = serde_json::json!({
        "type": "hello",
        "hello": {
            "protocolVersion": 1,
            "productVersion": "0.1.0"
        }
    });
    assert!(
        validate_schema_node(
            root,
            &client_schema,
            &invalid_missing_req,
            "$.invalidMissing"
        )
        .is_err(),
        "缺少 HelloFrame.clientKind 必填字段时必须校验失败"
    );

    let invalid_command = serde_json::json!({
        "type": "command",
        "requestId": "req-invalid",
        "command": {
            "action": "nonexistent_action_v99",
            "payload": {}
        }
    });
    assert!(
        validate_schema_node(root, &client_schema, &invalid_command, "$.invalidCommand").is_err(),
        "未知 CommandPayload action 必须被闭合 ClientFrame Schema 拒绝"
    );

    let command_schema = serde_json::json!({ "$ref": "#/$defs/CommandPayload" });
    let invalid_payload = serde_json::json!({
        "action": "nonexistent_action_v99",
        "payload": {}
    });
    assert!(
        validate_schema_node(root, &command_schema, &invalid_payload, "$.invalidPayload").is_err(),
        "未知 action 必须被闭合 CommandPayload Schema 直接拒绝"
    );
}

#[test]
fn schema_validates_wire_samples_and_rejects_invalid_samples() {
    let root: serde_json::Value =
        serde_json::from_str(&render_schema_pretty()).expect("解析生成的 JSON Schema");
    assert_eq!(
        root.get("$schema").and_then(serde_json::Value::as_str),
        Some("https://json-schema.org/draft/2020-12/schema")
    );

    let fixture_path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/v1/wire_samples.json");
    let fixture_raw = std::fs::read_to_string(&fixture_path)
        .unwrap_or_else(|err| panic!("读取 {} 失败：{err}", fixture_path.display()));
    let fixtures: serde_json::Value =
        serde_json::from_str(&fixture_raw).expect("解析 wire_samples.json");

    assert_wire_samples_match(&root, &fixtures);

    let digest_plaintext = serde_json::to_value(AttentionDigestPlaintext {
        schema_version: 1,
        pending_approval_count: 2,
        failed_run_count: 1,
        pending_approval_ids: vec!["apr-1".to_owned()],
        session_ids: vec!["s-schema-test".to_owned()],
        generated_at_ms: 1_760_000_000_000,
    })
    .expect("序列化 AttentionDigestPlaintext");
    let digest_schema = serde_json::json!({ "$ref": "#/$defs/AttentionDigestPlaintext" });
    validate_schema_node(&root, &digest_schema, &digest_plaintext, "$.digest")
        .expect("AttentionDigestPlaintext 应通过校验");

    let gen_token =
        serde_json::to_value(TimelineGeneration::new(42, 7)).expect("序列化 TimelineGeneration");
    let gen_schema = serde_json::json!({ "$ref": "#/$defs/TimelineGeneration" });
    validate_schema_node(&root, &gen_schema, &gen_token, "$.generation")
        .expect("TimelineGeneration 应通过模式校验");

    let future_scope = serde_json::json!("future_custom_scope");
    let scope_schema = serde_json::json!({ "$ref": "#/$defs/AccessScope" });
    validate_schema_node(&root, &scope_schema, &future_scope, "$.futureScope")
        .expect("开放枚举应接受前向兼容字符串");

    assert_schema_definitions_complete(&root);
    assert_invalid_samples_rejected(&root);
}

#[test]
fn tsref_001_detail_closed_contract() {
    let root = render_schema_value();
    let fixtures: serde_json::Value =
        serde_json::from_str(include_str!("../tests/fixtures/v1/wire_samples.json"))
            .expect("fixtures");
    let select = |key: &str| {
        fixtures[key]
            .as_array()
            .expect("array")
            .iter()
            .find(|f| f["requestId"] == "req-detail")
            .expect("detail")
            .clone()
    };
    let cmd = select("clientFrames")["command"].clone();
    let res = select("serverFrames")["outcome"]["response"].clone();
    for (name, sample, body, field) in [
        ("CommandPayload", cmd, "payload", "offset"),
        ("CommandResponse", res, "data", "dataBase64"),
    ] {
        let schema = &root["$defs"][name];
        let valid = |val: &serde_json::Value| validate_schema_node(&root, schema, val, "$").is_ok();
        assert!(valid(&sample));
        let mut bad = sample.clone();
        bad[body].as_object_mut().expect("object").remove(field);
        assert!(!valid(&bad));
        bad[body][field] = serde_json::json!(false);
        assert!(!valid(&bad));
        bad = sample.clone();
        bad["action"] = serde_json::json!("unknown_action");
        assert!(!valid(&bad));
        if name == "CommandPayload" {
            for key in ["blobId", "path", "attachment", "media"] {
                bad = sample.clone();
                bad[body][key] = serde_json::json!("forbidden");
                assert!(!valid(&bad));
                assert!(serde_json::from_value::<CommandPayload>(bad).is_err());
            }
            for kind in ["attachment", "media", "blob", "bytes"] {
                bad = sample.clone();
                bad[body]["field"] = serde_json::json!(kind);
                assert!(!valid(&bad));
                assert!(serde_json::from_value::<CommandPayload>(bad).is_err());
            }
        }
    }
}

#[test]
fn rxt_001_002_receivers_ignore_extensions_senders_emit_only_receipt_fields() {
    use serde_json::{Value, json};

    fn check<T: serde::de::DeserializeOwned + serde::Serialize>(
        root: &Value,
        name: &str,
        minimal: &Value,
    ) {
        let schema = &root["$defs"][name];
        let mut extended = minimal.clone();
        extended["revision"] = json!({"future": [12]});
        let decoded: T = serde_json::from_value(extended.clone()).expect("accept extension");
        assert_eq!(serde_json::to_value(decoded).unwrap(), *minimal);
        assert!(
            schema
                .get("additionalProperties")
                .is_none_or(|rule| rule == true)
        );
        validate_schema_node(root, schema, &extended, name).unwrap();
        let fields = minimal.as_object().unwrap();
        assert_eq!(schema["required"].as_array().unwrap().len(), fields.len());
        for key in fields.keys() {
            for value in [None, Some(json!(false))] {
                let mut bad = extended.clone();
                if let Some(value) = value {
                    bad[key] = value;
                } else {
                    bad.as_object_mut().unwrap().remove(key);
                }
                assert!(
                    serde_json::from_value::<T>(bad.clone()).is_err(),
                    "{name}.{key}"
                );
                assert!(
                    validate_schema_node(root, schema, &bad, name).is_err(),
                    "{name}.{key}"
                );
            }
        }
    }

    let root = render_schema_value();
    check::<SessionCreatedResult>(
        &root,
        "SessionCreatedResult",
        &json!({"sessionId":"s","generation":"tg1_00000000000000a1_0000000000000001"}),
    );
    check::<SessionMutationAck>(&root, "SessionMutationAck", &json!({"sessionId":"s"}));
    let mut device = json!({"deviceId":"d","role":"client","authGeneration":2});
    check::<DeviceApprovedResult>(&root, "DeviceApprovedResult", &device);
    device["role"] = json!("unrecognized");
    assert_eq!(
        serde_json::from_value::<DeviceApprovedResult>(device)
            .unwrap()
            .role,
        RemotePeerRole::Unknown
    );
}
