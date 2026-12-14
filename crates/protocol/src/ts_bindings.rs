//! TypeScript 契约生成与漂移门禁。
//!
//! `cargo test` 会把本 Crate 的公开协议类型渲染为 TypeScript 并与已提交的
//! `clients/packages/contract-client/src/generated/contract.ts` 逐字比对；修改契约后执行
//! `AURIGA_UPDATE_TS_BINDINGS=1 cargo test -p auriga-protocol` 重新生成并提交。
use std::fmt::Write as _;
use std::path::PathBuf;

use ts_rs::{Config, TS};

use super::*;

const UPDATE_ENV: &str = "AURIGA_UPDATE_TS_BINDINGS";

fn bindings_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../clients/packages/contract-client/src/generated/contract.ts")
}

fn push_decl<T: TS + ?Sized>(cfg: &Config, out: &mut String) {
    if let Some(docs) = T::docs() {
        out.push_str(&docs);
    }
    out.push_str("export ");
    out.push_str(&T::decl(cfg));
    out.push_str("\n\n");
}

// ts-rs 不识别 serde(other)。仅跳过该变体的派生解析，按实际线上拼写补回兜底。
fn push_open_enum<T: TS + serde::Serialize>(cfg: &Config, out: &mut String, unknown: T) {
    if let Some(docs) = T::docs() {
        out.push_str(&docs);
    }
    let fallback = serde_json::to_string(&unknown).expect("序列化开放枚举兜底");
    let known = T::inline(cfg);
    assert!(
        !known.contains(&fallback),
        "开放枚举兜底重复：{}",
        T::ident(cfg)
    );
    writeln!(
        out,
        "export type {} = {known} | {fallback};\n",
        T::ident(cfg)
    )
    .unwrap();
}

fn push_ts_header_constants(out: &mut String) {
    out.push_str(
        "// 本文件由 `crates/protocol` 自动生成，请勿手工修改。\n\
         // 重新生成：AURIGA_UPDATE_TS_BINDINGS=1 cargo test -p auriga-protocol\n\n",
    );
    let _ = writeln!(
        out,
        "/** 客户端—宿主共享通信协议主版本号（首帧 Hello 强校验）。 */\n\
         export const PROTOCOL_VERSION = {PROTOCOL_VERSION} as const;\n"
    );
    let _ = writeln!(
        out,
        "/** 跨语言安全时间线序号上限（2^53 - 1）。 */\n\
         export const MAX_SAFE_TIMELINE_SEQ = {MAX_SAFE_TIMELINE_SEQ} as const;\n"
    );
    let _ = writeln!(
        out,
        "/** 控制通道单条协议帧的最大字节硬上限（256 KiB）。 */\n\
         export const MAX_CONTROL_FRAME_BYTES = {MAX_CONTROL_FRAME_BYTES} as const;\n"
    );
    let _ = writeln!(
        out,
        "/** 桌面端大载荷旁路只读协议 Scheme。 */\n\
         export const BLOB_URI_SCHEME = \"{BLOB_URI_SCHEME}\" as const;\n"
    );
    let _ = writeln!(
        out,
        "/** 外部原生客户端大载荷旁路只读路径前缀。 */\n\
         export const BLOB_HTTP_PREFIX = \"{BLOB_HTTP_PREFIX}\" as const;\n"
    );
    let _ = writeln!(
        out,
        "/** 首帧协商能力标识：定长 256B RFC 9180 HPKE 加密提醒摘要流。 */\n\
         export const FEATURE_ATTENTION_DIGEST_HPKE_V1 = \"{FEATURE_ATTENTION_DIGEST_HPKE_V1}\" as const;\n"
    );
    let _ = writeln!(
        out,
        "export const FEATURE_READ_ONLY_EXTENSIONS_V1 = \"{FEATURE_READ_ONLY_EXTENSIONS_V1}\" as const;\n\
         /** 首帧协商能力标识：移动客户端自助推送目标绑定指令。 */\n\
         export const FEATURE_PUSH_TARGET_BINDING_V1 = \"{FEATURE_PUSH_TARGET_BINDING_V1}\" as const;\n"
    );
    let _ = writeln!(
        out,
        "/** 工作区源码只读查询允许的单个文件最大逻辑字节上限（512 KiB）。 */\n\
         export const WORKSPACE_READ_FILE_MAX_BYTES = {WORKSPACE_READ_FILE_MAX_BYTES} as const;\n"
    );
    let _ = writeln!(
        out,
        "/** 工作区源码只读查询内联直返的总 UTF-8 字节阈值（128 KiB）。 */\n\
         export const WORKSPACE_READ_FILE_INLINE_MAX_BYTES = {WORKSPACE_READ_FILE_INLINE_MAX_BYTES} as const;\n"
    );
    out.push_str(
        "/**\n * 会话时间线代际（`generation`）的线上不透明令牌。\n \
         * 客户端续接时只判断是否与本地游标代际相等，不得解析、排序或比较大小。\n */\n\
         export type TimelineGenerationToken = string & { readonly __brand: \"TimelineGenerationToken\" };\n\n",
    );
}

fn push_ts_domain_decls(cfg: &Config, out: &mut String) {
    push_open_enum(cfg, out, PrimitiveKind::Unknown);
    push_open_enum(cfg, out, AccessScope::Unknown);
    push_open_enum(cfg, out, ClientKind::Unknown);
    push_open_enum(cfg, out, RemotePeerRole::Unknown);
    push_open_enum(cfg, out, KeyProtectionLevel::Unknown);
    push_open_enum(cfg, out, HostLogLevel::Unknown);
    push_open_enum(cfg, out, RemoteTlsProvisioningModeWire::Unknown);
    push_open_enum(cfg, out, PairingRequestStatusWire::Unknown);
    push_open_enum(cfg, out, DeltaMergeMode::Unknown);
    push_open_enum(cfg, out, AttentionUrgency::Unknown);
    push_open_enum(cfg, out, ContractErrorCategory::Unknown);
    push_open_enum(cfg, out, DriverTrackWire::Unknown);
    push_open_enum(cfg, out, HarnessIntegrationSource::Unknown);
    push_decl::<HarnessPermissionModeWire>(cfg, out);
    push_decl::<HarnessCapabilities>(cfg, out);
    push_open_enum(cfg, out, SessionOptionScopeWire::Unknown);
    push_decl::<SessionOptionChoiceWire>(cfg, out);
    push_decl::<SessionOptionDescriptorWire>(cfg, out);
    push_open_enum(cfg, out, DisconnectReason::Unknown);
    push_open_enum(cfg, out, SubscriptionCloseReason::Unknown);
    push_open_enum(cfg, out, WatchTopic::Unknown);
    push_decl::<HelloFrame>(cfg, out);
    push_decl::<WelcomeFrame>(cfg, out);
    push_decl::<DeviceAssertion>(cfg, out);
    push_decl::<TimelineEventStamp>(cfg, out);
    push_open_enum(cfg, out, TimelineItemKind::Unknown);
    push_open_enum(cfg, out, UserPromptStatus::Unknown);
    push_open_enum(cfg, out, ApprovalCardStatus::Unknown);
    push_decl::<PermissionOptionWire>(cfg, out);
    push_decl::<ApprovalCardPayload>(cfg, out);
    push_open_enum(cfg, out, PlanChecklistItemStatus::Unknown);
    push_decl::<PlanChecklistItem>(cfg, out);
    push_decl::<PlanChecklistPayload>(cfg, out);
    push_open_enum(cfg, out, ElicitationMode::Unknown);
    push_decl::<ElicitationUrlAuthWire>(cfg, out);
    push_open_enum(cfg, out, ElicitationCardStatus::Unknown);
    push_decl::<ElicitationOptionWire>(cfg, out);
    push_decl::<ElicitationQuestionWire>(cfg, out);
    push_decl::<ElicitationQuestionAnswerWire>(cfg, out);
    push_decl::<ElicitationAnswerSnapshot>(cfg, out);
    push_decl::<ElicitationCardPayload>(cfg, out);
    push_open_enum(cfg, out, DiagnosticNoticeKind::Unknown);
    push_decl::<DiagnosticNoticePayload>(cfg, out);
    push_open_enum(cfg, out, FileDiffChangeKind::Unknown);
    push_decl::<FileDiffEntry>(cfg, out);
    push_decl::<FileDiffPayload>(cfg, out);
    push_decl::<TokenUsageBreakdownWire>(cfg, out);
    push_decl::<TurnUsagePayload>(cfg, out);
    push_open_enum(cfg, out, SubagentStatus::Unknown);
    push_open_enum(cfg, out, TurnPageDirectionWire::Unknown);
    push_decl::<SubagentDelegationPayload>(cfg, out);
    push_decl::<SubagentIndexEntry>(cfg, out);
    push_open_enum::<ReasoningSource>(cfg, out, ReasoningSource::Unknown);
    push_decl::<DisplayFacts>(cfg, out);
    push_decl::<HistoryField>(cfg, out);
    push_open_enum::<HistoryStatus>(cfg, out, HistoryStatus::Unknown);
    push_decl::<HistoryScopeRange>(cfg, out);
    push_decl::<HistoryFieldRef>(cfg, out);
    push_decl::<HistoryDetailParams>(cfg, out);
    push_decl::<HistoryDetailResult>(cfg, out);
    push_decl::<TimelineHistoryItem>(cfg, out);
    push_decl::<TimelineItemModel>(cfg, out);
    push_decl::<TimelineDelta>(cfg, out);
    push_decl::<StreamLaggedNotice>(cfg, out);
    push_decl::<AttentionDigestEnvelope>(cfg, out);
    push_decl::<AttentionDigestPlaintext>(cfg, out);
}

#[allow(clippy::too_many_lines)]
fn push_ts_rpc_and_frame_decls(cfg: &Config, out: &mut String) {
    push_decl::<EmptyCommandParams>(cfg, out);
    push_decl::<SessionCreateParams>(cfg, out);
    push_decl::<SessionRenameParams>(cfg, out);
    push_decl::<SessionConfigUpdateParams>(cfg, out);
    push_decl::<SessionPromptParams>(cfg, out);
    push_decl::<SessionSteerParams>(cfg, out);
    push_decl::<SessionForkParams>(cfg, out);
    push_decl::<SessionRevertParams>(cfg, out);
    push_decl::<ReviewTargetWire>(cfg, out);
    push_decl::<SessionReviewParams>(cfg, out);
    push_decl::<SessionCancelParams>(cfg, out);
    push_decl::<PermissionDecisionInput>(cfg, out);
    push_decl::<ApprovalDecideParams>(cfg, out);
    push_decl::<ElicitationDecisionInput>(cfg, out);
    push_decl::<ElicitationRespondParams>(cfg, out);
    push_decl::<ElicitationOpenUrlParams>(cfg, out);
    push_decl::<BlobLeaseReleaseParams>(cfg, out);
    push_open_enum(cfg, out, WorkspaceFileChangeKind::Unknown);
    push_decl::<WorkspaceFilesListParams>(cfg, out);
    push_decl::<WorkspaceReadFileParams>(cfg, out);
    push_decl::<HostListDirectoriesParams>(cfg, out);
    push_decl::<HostCreateDirectoryParams>(cfg, out);
    push_decl::<SessionHistoryPageParams>(cfg, out);
    push_decl::<SessionSubagentsListParams>(cfg, out);
    push_decl::<SessionListParams>(cfg, out);
    push_decl::<SessionArchiveParams>(cfg, out);
    push_decl::<SessionDeleteHardParams>(cfg, out);
    push_decl::<ExternalSessionsListParams>(cfg, out);
    push_decl::<ExternalSessionPreviewParams>(cfg, out);
    push_decl::<ExternalSessionPromptParams>(cfg, out);
    push_decl::<HostBackupCreateParams>(cfg, out);
    push_decl::<DeviceApproveParams>(cfg, out);
    push_decl::<DeviceRevokeParams>(cfg, out);
    push_decl::<RemoteEnableParams>(cfg, out);
    push_decl::<RemotePairingCodeParams>(cfg, out);
    push_decl::<PairingRequestDecideParams>(cfg, out);
    push_decl::<PushTargetRegisterParams>(cfg, out);
    push_decl::<HarnessConfigUpdateParams>(cfg, out);
    push_decl::<HarnessConfigRemoveParams>(cfg, out);
    push_decl::<HarnessReloadEnvParams>(cfg, out);
    push_decl::<StorageCompactColdParams>(cfg, out);
    push_open_enum(cfg, out, StorageSoftWarningKind::Unknown);
    push_decl::<StorageSoftWarning>(cfg, out);
    push_decl::<NativeHarnessStorageRef>(cfg, out);
    push_decl::<CommandPayload>(cfg, out);
    push_open_enum(cfg, out, ExtensionKind::Unknown);
    push_open_enum(cfg, out, ExtensionOp::Unknown);
    push_decl::<ExtensionCommand>(cfg, out);
    push_decl::<ExtensionStatus>(cfg, out);
    push_decl::<HostStatusSnapshot>(cfg, out);
    push_decl::<EmptyCommandAck>(cfg, out);
    push_decl::<HarnessDoctorEntry>(cfg, out);
    push_decl::<HarnessCatalogEntry>(cfg, out);
    push_decl::<HarnessRuntimeConfigItem>(cfg, out);
    push_decl::<HarnessConfigListResult>(cfg, out);
    push_decl::<HarnessConfigRemoveResult>(cfg, out);
    push_decl::<HarnessReloadEnvResult>(cfg, out);
    push_decl::<HostDoctorSummary>(cfg, out);
    push_decl::<DeviceListResult>(cfg, out);
    push_decl::<DeviceRevokeResult>(cfg, out);
    push_decl::<RemoteGatewayStatusResult>(cfg, out);
    push_decl::<RemotePairingCodeResult>(cfg, out);
    push_decl::<PendingPairingRequestSummary>(cfg, out);
    push_decl::<PairingRequestsListResult>(cfg, out);
    push_decl::<PairingRequestDecidedResult>(cfg, out);
    push_decl::<PushTargetRegisteredResult>(cfg, out);
    push_decl::<PushTargetUnregisteredResult>(cfg, out);
    push_decl::<StorageStatsResult>(cfg, out);
    push_decl::<StorageCompactColdResult>(cfg, out);
    push_decl::<SessionCreatedResult>(cfg, out);
    push_decl::<SessionMutationAck>(cfg, out);
    push_decl::<SessionPromptAcceptedResult>(cfg, out);
    push_decl::<SessionSteeredResult>(cfg, out);
    push_decl::<SessionForkedResult>(cfg, out);
    push_decl::<SessionRevertedResult>(cfg, out);
    push_decl::<SessionReviewStartedResult>(cfg, out);
    push_decl::<ApprovalDecidedResult>(cfg, out);
    push_decl::<ElicitationRespondedResult>(cfg, out);
    push_decl::<ElicitationOpenUrlResult>(cfg, out);
    push_decl::<WorkspaceFileEntryWire>(cfg, out);
    push_decl::<WorkspaceFilesListResult>(cfg, out);
    push_decl::<WorkspaceReadFileResult>(cfg, out);
    push_decl::<HostDirectoryEntryWire>(cfg, out);
    push_decl::<HostListDirectoriesResult>(cfg, out);
    push_decl::<HostCreateDirectoryResult>(cfg, out);
    push_decl::<SessionHistoryPageResult>(cfg, out);
    push_decl::<SessionSubagentsListResult>(cfg, out);
    push_decl::<TurnIdleWarningPayload>(cfg, out);
    push_decl::<SessionSummary>(cfg, out);
    push_decl::<SessionListResult>(cfg, out);
    push_decl::<SessionArchivedResult>(cfg, out);
    push_decl::<SessionDeletedResult>(cfg, out);
    push_decl::<ExternalNativeSessionSummary>(cfg, out);
    push_decl::<ExternalSessionsListResult>(cfg, out);
    push_decl::<ExternalPreviewItem>(cfg, out);
    push_decl::<ExternalSessionPreviewResult>(cfg, out);
    push_decl::<ExternalSessionPromptResult>(cfg, out);
    push_decl::<HostBackupCreatedResult>(cfg, out);
    push_decl::<CommandResponse>(cfg, out);
    push_decl::<CommandOutcome>(cfg, out);
    push_decl::<StreamResumeCursor>(cfg, out);
    push_decl::<SubscriptionTarget>(cfg, out);
    push_decl::<PairedDeviceSummary>(cfg, out);
    push_decl::<DeviceApprovedResult>(cfg, out);
    push_decl::<WatchState>(cfg, out);
    push_decl::<CursorStreamFrame<TimelineDelta>>(cfg, out);
    push_decl::<ClientFrame>(cfg, out);
    push_decl::<ServerFrame>(cfg, out);
}

fn render() -> String {
    // 契约序号已在定序源头收紧到 2^53 - 1，64 位整数统一映射为 JS number。
    let cfg = Config::new().with_large_int("number");
    let mut out = String::new();
    push_ts_header_constants(&mut out);
    push_ts_domain_decls(&cfg, &mut out);
    push_ts_rpc_and_frame_decls(&cfg, &mut out);

    let mut normalized = out
        .lines()
        .map(str::trim_end)
        .collect::<Vec<_>>()
        .join("\n");
    let trimmed_len = normalized.trim_end().len();
    normalized.truncate(trimmed_len);
    normalized.push('\n');
    normalized
}

#[test]
fn generated_typescript_contract_is_up_to_date() {
    let expected = render();
    let path = bindings_path();
    if std::env::var_os(UPDATE_ENV).is_some() {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap_or_else(|err| panic!("创建生成目录失败：{err}"));
        }
        std::fs::write(&path, &expected)
            .unwrap_or_else(|err| panic!("写入 TypeScript 契约失败：{err}"));
        return;
    }
    let actual = std::fs::read_to_string(&path)
        .unwrap_or_else(|err| panic!("读取 {} 失败：{err}", path.display()))
        .replace("\r\n", "\n");
    assert!(
        actual == expected,
        "TypeScript 契约与 Rust 真源不一致，请执行 `{UPDATE_ENV}=1 cargo test -p auriga-protocol` 重新生成并提交"
    );
}
