//! Frozen manifest, native backup specification, and restore report contracts.
use serde::{Deserialize, Serialize};

pub const MANIFEST_VERSION: u32 = 1;

pub const FIXED_EXCLUSIONS: [&str; 7] = [
    "transcript-cache.sqlite3",
    "identity.key",
    ".node.lock",
    "tls_key_content",
    "session_control_state",
    "in_memory_input_queue",
    "ephemeral_uploads",
];

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CompletionState {
    Complete,
    Incomplete,
    Failed,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SourceNodeInfo {
    pub node_id: String,
    pub control_plane_schema_version: i64,
    pub acp_remote_version: String,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(clippy::struct_excessive_bools)]
pub struct RecoveryPromise {
    pub platform_management_included: bool,
    pub native_sessions_included: bool,
    pub transcript_cache_excluded: bool,
    pub ephemeral_control_state_excluded: bool,
    pub identity_private_key_excluded: bool,
    pub restores_chat_history_or_model_context: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlatformConfigComponent {
    pub status: String,
    pub relative_path: String,
    pub sha256: String,
    pub size_bytes: u64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlatformManagementComponent {
    pub status: String,
    pub relative_path: String,
    pub schema_version: i64,
    pub sha256: String,
    pub size_bytes: u64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NativeFileManifestEntry {
    pub relative_path: String,
    pub sha256: String,
    pub size_bytes: u64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NativeScopeManifestEntry {
    pub scope_id: String,
    pub source_kind: String,
    pub consistency_mode: String,
    pub quiescence_attested: bool,
    pub relative_root: String,
    pub files: Vec<NativeFileManifestEntry>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum NativeComponentManifest {
    NotIncluded {
        reason: String,
        scopes: Vec<NativeScopeManifestEntry>,
    },
    Included {
        consistency_mode: String,
        scopes: Vec<NativeScopeManifestEntry>,
    },
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ManifestComponents {
    pub platform_config: PlatformConfigComponent,
    pub platform_management: PlatformManagementComponent,
    pub native: NativeComponentManifest,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BackupManifest {
    pub manifest_version: u32,
    pub backup_id: String,
    pub created_at_ms: i64,
    pub completion_state: CompletionState,
    pub source_node: SourceNodeInfo,
    pub recovery_promise: RecoveryPromise,
    pub components: ManifestComponents,
    pub exclusions: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TranscriptCachePolicySnapshot {
    pub retention_days: u64,
    pub max_bytes: u64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlatformConfigSnapshot {
    pub canonical_origin: String,
    pub listen: String,
    pub transcript_cache: TranscriptCachePolicySnapshot,
    pub tls_cert_configured: bool,
    pub tls_key_excluded: bool,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NativeScopeSpec {
    pub scope_id: String,
    pub source_kind: String,
    pub source_path: String,
    pub consistency_mode: String,
    pub quiescence_attested: bool,
    #[serde(default)]
    pub source_lock_dir: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NativeBackupSpec {
    pub scopes: Vec<NativeScopeSpec>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ComponentVerifyStatus {
    Verified,
    NotIncluded,
    Failed,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RestoreOverallStatus {
    PlatformOnlyVerified,
    FullVerified,
    Failed,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(clippy::struct_excessive_bools)]
pub struct RestoreVerificationReport {
    pub backup_id: String,
    pub backup_dir: String,
    pub target_dir: String,
    pub source_node_id: String,
    pub schema_version: i64,
    pub platform_config: ComponentVerifyStatus,
    pub platform_management: ComponentVerifyStatus,
    pub native: ComponentVerifyStatus,
    pub overall_status: RestoreOverallStatus,
    pub activatable: bool,
    pub restores_chat_history_or_model_context: bool,
    pub session_control_state_reset: bool,
    pub unresolved_native_references_retained_as_metadata: bool,
    pub notice: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure_reason: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BackupVerificationReport {
    pub backup_id: String,
    pub backup_dir: String,
    pub completion_state: CompletionState,
    pub source_node_id: String,
    pub schema_version: i64,
    pub platform_config: ComponentVerifyStatus,
    pub platform_management: ComponentVerifyStatus,
    pub native: ComponentVerifyStatus,
    pub valid: bool,
    pub restores_chat_history_or_model_context: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure_reason: Option<String>,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RestoreActivationReport {
    pub target_dir: String,
    pub previous_node_id: String,
    pub new_node_id: String,
    pub new_request_epoch: String,
    pub revoked_client_count: u64,
    pub retired_input_count: u64,
    pub expired_command_count: u64,
    pub invalidated_approval_count: u64,
    pub session_control_state_reset: bool,
    pub launch_profiles_require_republish: bool,
    pub activated_at_ms: i64,
}
