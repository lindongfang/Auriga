//! 驱动事件在节点边界逐字段转换，保留原生标识、应答回执和已生效的选项。
use crate::ports::harness as cp;
use auriga_harness_api as api;
use auriga_harness_runtime::external as ext;
use auriga_protocol as wire;
use std::sync::Arc;
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinSet;
pub(super) trait IntoHost {
    type Host;
    fn into_host(self) -> Self::Host;
}
pub(super) trait IntoDriver {
    type Driver;
    fn into_driver(self) -> Self::Driver;
}
impl IntoDriver for cp::HarnessLaunchSpec {
    type Driver = api::HarnessLaunchSpec;
    fn into_driver(self) -> api::HarnessLaunchSpec {
        api::HarnessLaunchSpec {
            harness_id: self.harness_id,
            workspace_path: self.workspace_path,
            root_session_id: self.root_session_id,
        }
    }
}
impl IntoDriver for cp::SessionOptionPatch {
    type Driver = api::SessionOptionPatch;
    fn into_driver(self) -> api::SessionOptionPatch {
        api::SessionOptionPatch {
            model: self.model,
            permission_mode: self.permission_mode,
            session_options: self.session_options,
        }
    }
}
impl IntoDriver for cp::TurnPromptOptions {
    type Driver = api::TurnPromptOptions;
    fn into_driver(self) -> api::TurnPromptOptions {
        api::TurnPromptOptions {
            effort: self.effort,
            turn_options: self.turn_options,
        }
    }
}
impl IntoDriver for wire::ReviewTargetWire {
    type Driver = api::ReviewTarget;
    fn into_driver(self) -> api::ReviewTarget {
        match self {
            wire::ReviewTargetWire::UncommittedChanges => api::ReviewTarget::UncommittedChanges,
            wire::ReviewTargetWire::BaseBranch { branch } => {
                api::ReviewTarget::BaseBranch { branch }
            }
            wire::ReviewTargetWire::Commit { sha, title } => {
                api::ReviewTarget::Commit { sha, title }
            }
            wire::ReviewTargetWire::Custom { instructions } => {
                api::ReviewTarget::Custom { instructions }
            }
        }
    }
}
impl IntoDriver for wire::ElicitationQuestionAnswerWire {
    type Driver = api::ElicitationQuestionAnswer;
    fn into_driver(self) -> api::ElicitationQuestionAnswer {
        api::ElicitationQuestionAnswer {
            question_id: self.question_id,
            selected_option_ids: self.selected_option_ids,
        }
    }
}
impl IntoDriver for cp::HarnessElicitationDecision {
    type Driver = api::HarnessElicitationDecision;
    fn into_driver(self) -> api::HarnessElicitationDecision {
        match self {
            cp::HarnessElicitationDecision::Submit {
                answers,
                custom_note,
            } => api::HarnessElicitationDecision::Submit {
                answers: answers.into_iter().map(IntoDriver::into_driver).collect(),
                custom_note,
            },
            cp::HarnessElicitationDecision::UrlAuthCompleted => {
                api::HarnessElicitationDecision::UrlAuthCompleted
            }
            cp::HarnessElicitationDecision::Cancelled => api::HarnessElicitationDecision::Cancelled,
        }
    }
}
impl IntoDriver for cp::HarnessPermissionDecision {
    type Driver = api::HarnessPermissionDecision;
    fn into_driver(self) -> api::HarnessPermissionDecision {
        match self {
            cp::HarnessPermissionDecision::Selected { option_id_raw_json } => {
                api::HarnessPermissionDecision::Selected { option_id_raw_json }
            }
            cp::HarnessPermissionDecision::Cancelled => api::HarnessPermissionDecision::Cancelled,
        }
    }
}
impl IntoHost for api::DriverError {
    type Host = wire::ContractErrorCategory;
    fn into_host(self) -> wire::ContractErrorCategory {
        match self {
            api::DriverError::ProtocolIncompatible => {
                wire::ContractErrorCategory::ProtocolIncompatible
            }
            api::DriverError::Unauthorized => wire::ContractErrorCategory::Unauthorized,
            api::DriverError::InvalidRequest => wire::ContractErrorCategory::InvalidRequest,
            api::DriverError::CapabilityUnsupported => {
                wire::ContractErrorCategory::CapabilityUnsupported
            }
            api::DriverError::Launch(_) | api::DriverError::Staging(_) => {
                tracing::warn!(category=?self,"受控启动或暂存失败");
                wire::ContractErrorCategory::InternalUnavailable
            }
            api::DriverError::InternalUnavailable => {
                wire::ContractErrorCategory::InternalUnavailable
            }
            api::DriverError::HarnessAuthRequired => {
                wire::ContractErrorCategory::HarnessAuthRequired
            }
            api::DriverError::HarnessTosRestricted => {
                wire::ContractErrorCategory::HarnessTosRestricted
            }
            api::DriverError::HarnessQuotaExhausted => {
                wire::ContractErrorCategory::HarnessQuotaExhausted
            }
            api::DriverError::Unknown => wire::ContractErrorCategory::Unknown,
        }
    }
}
impl IntoHost for api::SessionOptionPatch {
    type Host = cp::SessionOptionPatch;
    fn into_host(self) -> cp::SessionOptionPatch {
        cp::SessionOptionPatch {
            model: self.model,
            permission_mode: self.permission_mode,
            session_options: self.session_options,
        }
    }
}
impl IntoHost for api::SessionConfigApplyError {
    type Host = cp::SessionConfigApplyError;
    fn into_host(self) -> cp::SessionConfigApplyError {
        cp::SessionConfigApplyError {
            category: self.category.into_host(),
            applied_patch: self.applied_patch.into_host(),
        }
    }
}
impl IntoHost for api::HarnessConnectionHealth {
    type Host = cp::HarnessConnectionHealth;
    fn into_host(self) -> cp::HarnessConnectionHealth {
        match self {
            api::HarnessConnectionHealth::Ready => cp::HarnessConnectionHealth::Ready,
            api::HarnessConnectionHealth::Disconnected => cp::HarnessConnectionHealth::Disconnected,
        }
    }
}
impl IntoHost for api::TimelineItemKind {
    type Host = wire::TimelineItemKind;
    fn into_host(self) -> wire::TimelineItemKind {
        match self {
            api::TimelineItemKind::UserPrompt => wire::TimelineItemKind::UserPrompt,
            api::TimelineItemKind::AssistantMessage => wire::TimelineItemKind::AssistantMessage,
            api::TimelineItemKind::ReasoningBlock => wire::TimelineItemKind::ReasoningBlock,
            api::TimelineItemKind::ToolCall => wire::TimelineItemKind::ToolCall,
            api::TimelineItemKind::SubagentDelegation => wire::TimelineItemKind::SubagentDelegation,
            api::TimelineItemKind::ApprovalCard => wire::TimelineItemKind::ApprovalCard,
            api::TimelineItemKind::FileDiff => wire::TimelineItemKind::FileDiff,
            api::TimelineItemKind::TurnUsage => wire::TimelineItemKind::TurnUsage,
            api::TimelineItemKind::PlanChecklist => wire::TimelineItemKind::PlanChecklist,
            api::TimelineItemKind::ElicitationCard => wire::TimelineItemKind::ElicitationCard,
            api::TimelineItemKind::DiagnosticNotice => wire::TimelineItemKind::DiagnosticNotice,
            api::TimelineItemKind::Unknown => wire::TimelineItemKind::Unknown,
        }
    }
}
impl IntoHost for api::DeltaMergeMode {
    type Host = wire::DeltaMergeMode;
    fn into_host(self) -> wire::DeltaMergeMode {
        match self {
            api::DeltaMergeMode::Append => wire::DeltaMergeMode::Append,
            api::DeltaMergeMode::Replace => wire::DeltaMergeMode::Replace,
            api::DeltaMergeMode::Unknown => wire::DeltaMergeMode::Unknown,
        }
    }
}
impl IntoHost for api::SubagentStatus {
    type Host = wire::SubagentStatus;
    fn into_host(self) -> wire::SubagentStatus {
        match self {
            api::SubagentStatus::Running => wire::SubagentStatus::Running,
            api::SubagentStatus::Completed => wire::SubagentStatus::Completed,
            api::SubagentStatus::Failed => wire::SubagentStatus::Failed,
            api::SubagentStatus::Cancelled => wire::SubagentStatus::Cancelled,
            api::SubagentStatus::Unknown => wire::SubagentStatus::Unknown,
        }
    }
}
impl IntoHost for api::HarnessPermissionOption {
    type Host = cp::HarnessPermissionOption;
    fn into_host(self) -> cp::HarnessPermissionOption {
        cp::HarnessPermissionOption {
            option_id: self.option_id,
            option_id_raw_json: self.option_id_raw_json,
            label: self.label,
            kind: self.kind,
            raw_json: self.raw_json,
        }
    }
}
fn map_permissionrequest(
    value: api::HarnessPermissionRequest,
    jobs: &mut JoinSet<()>,
) -> cp::HarnessPermissionRequest {
    cp::HarnessPermissionRequest {
        approval_id: value.approval_id,
        subagent_session_id: value.subagent_session_id,
        tool_call_id: value.tool_call_id,
        tool_name: value.tool_name,
        options: value.options.into_iter().map(IntoHost::into_host).collect(),
        responder: relay(value.responder, jobs),
        response_committed: value.response_committed,
    }
}
impl IntoHost for api::ElicitationOption {
    type Host = wire::ElicitationOptionWire;
    fn into_host(self) -> wire::ElicitationOptionWire {
        wire::ElicitationOptionWire {
            id: self.id,
            label: self.label,
            description: self.description,
            recommended: self.recommended,
        }
    }
}
impl IntoHost for api::ElicitationQuestion {
    type Host = wire::ElicitationQuestionWire;
    fn into_host(self) -> wire::ElicitationQuestionWire {
        wire::ElicitationQuestionWire {
            id: self.id,
            short_stem: self.short_stem,
            prompt: self.prompt,
            multi_select: self.multi_select,
            options: self.options.into_iter().map(IntoHost::into_host).collect(),
        }
    }
}
impl IntoHost for api::ElicitationUrlAuth {
    type Host = wire::ElicitationUrlAuthWire;
    fn into_host(self) -> wire::ElicitationUrlAuthWire {
        wire::ElicitationUrlAuthWire {
            scheme: self.scheme,
            display_origin: self.display_origin,
            display_host: self.display_host,
            display_path: self.display_path,
            has_query_params: self.has_query_params,
            message: self.message,
            browser_opened: self.browser_opened,
        }
    }
}
impl IntoHost for api::HarnessElicitationUrlAuth {
    type Host = cp::HarnessElicitationUrlAuth;
    fn into_host(self) -> cp::HarnessElicitationUrlAuth {
        cp::HarnessElicitationUrlAuth {
            wire: self.wire.into_host(),
            raw_url: self.raw_url,
        }
    }
}
fn map_elicitationrequest(
    value: api::HarnessElicitationRequest,
    jobs: &mut JoinSet<()>,
) -> cp::HarnessElicitationRequest {
    cp::HarnessElicitationRequest {
        elicitation_id: value.elicitation_id,
        subagent_session_id: value.subagent_session_id,
        questions: value
            .questions
            .into_iter()
            .map(IntoHost::into_host)
            .collect(),
        allow_custom_input: value.allow_custom_input,
        url_auth: value.url_auth.map(IntoHost::into_host),
        responder: relay(value.responder, jobs),
        response_committed: value.response_committed,
    }
}
impl IntoHost for api::FileDiffChangeKind {
    type Host = wire::FileDiffChangeKind;
    fn into_host(self) -> wire::FileDiffChangeKind {
        match self {
            api::FileDiffChangeKind::Add => wire::FileDiffChangeKind::Add,
            api::FileDiffChangeKind::Delete => wire::FileDiffChangeKind::Delete,
            api::FileDiffChangeKind::Update => wire::FileDiffChangeKind::Update,
            api::FileDiffChangeKind::Unknown => wire::FileDiffChangeKind::Unknown,
        }
    }
}
impl IntoHost for api::HarnessFileDiffItem {
    type Host = cp::HarnessFileDiffItem;
    fn into_host(self) -> cp::HarnessFileDiffItem {
        cp::HarnessFileDiffItem {
            path: self.path,
            kind: self.kind.into_host(),
            move_path: self.move_path,
            diff: self.diff,
        }
    }
}
impl IntoHost for api::TokenUsageBreakdown {
    type Host = wire::TokenUsageBreakdownWire;
    fn into_host(self) -> wire::TokenUsageBreakdownWire {
        wire::TokenUsageBreakdownWire {
            input_tokens: self.input_tokens,
            cached_input_tokens: self.cached_input_tokens,
            cache_write_input_tokens: self.cache_write_input_tokens,
            output_tokens: self.output_tokens,
            reasoning_output_tokens: self.reasoning_output_tokens,
            total_tokens: self.total_tokens,
        }
    }
}
impl IntoHost for api::TurnUsagePayload {
    type Host = wire::TurnUsagePayload;
    fn into_host(self) -> wire::TurnUsagePayload {
        wire::TurnUsagePayload {
            last: self.last.into_host(),
            total: self.total.into_host(),
            model_context_window: self.model_context_window,
        }
    }
}
impl IntoHost for api::PlanChecklistItemStatus {
    type Host = wire::PlanChecklistItemStatus;
    fn into_host(self) -> wire::PlanChecklistItemStatus {
        match self {
            api::PlanChecklistItemStatus::Pending => wire::PlanChecklistItemStatus::Pending,
            api::PlanChecklistItemStatus::InProgress => wire::PlanChecklistItemStatus::InProgress,
            api::PlanChecklistItemStatus::Completed => wire::PlanChecklistItemStatus::Completed,
            api::PlanChecklistItemStatus::Unknown => wire::PlanChecklistItemStatus::Unknown,
        }
    }
}
impl IntoHost for api::PlanChecklistItem {
    type Host = wire::PlanChecklistItem;
    fn into_host(self) -> wire::PlanChecklistItem {
        wire::PlanChecklistItem {
            id: self.id,
            text: self.text,
            status: self.status.into_host(),
        }
    }
}
impl IntoHost for api::PlanChecklistPayload {
    type Host = wire::PlanChecklistPayload;
    fn into_host(self) -> wire::PlanChecklistPayload {
        wire::PlanChecklistPayload {
            title: self.title,
            items: self.items.into_iter().map(IntoHost::into_host).collect(),
        }
    }
}
impl IntoHost for api::TurnIdleWarningPayload {
    type Host = wire::TurnIdleWarningPayload;
    fn into_host(self) -> wire::TurnIdleWarningPayload {
        wire::TurnIdleWarningPayload {
            idle_secs: self.idle_secs,
            triggered_at_ms: self.triggered_at_ms,
        }
    }
}
#[allow(
    clippy::too_many_lines,
    reason = "同一处穷尽匹配全部驱动事件，避免遗漏新增变体"
)]
fn map_streamevent(
    value: api::HarnessStreamEvent,
    jobs: &mut JoinSet<()>,
) -> cp::HarnessStreamEvent {
    match value {
        api::HarnessStreamEvent::TurnStarted { native_turn_id } => {
            cp::HarnessStreamEvent::TurnStarted { native_turn_id }
        }
        api::HarnessStreamEvent::Delta {
            background,
            display,
            item_key,
            subagent_session_id,
            kind,
            is_complete,
            merge_mode,
            text_delta,
        } => cp::HarnessStreamEvent::Delta {
            background,
            display: display.map(|d| {
                Box::new(auriga_protocol::DisplayFacts {
                    reasoning_source: d.reasoning_source.map(|v| match v {
                        api::ReasoningSource::Text => auriga_protocol::ReasoningSource::Text,
                        api::ReasoningSource::Summary => auriga_protocol::ReasoningSource::Summary,
                        api::ReasoningSource::Unknown => auriga_protocol::ReasoningSource::Unknown,
                    }),
                    block_index: d.block_index,
                    format: d.format,
                    call_id: d.call_id,
                    category: d.category,
                    target: d.target,
                    status: d.status,
                    exit_code: d.exit_code,
                    input: d.input,
                    output: d.output,
                    started_at_ms: d.started_at_ms,
                    ended_at_ms: d.ended_at_ms,
                    first_output_at_ms: d.first_output_at_ms,
                    size_decimal: d.size_decimal,
                    fingerprint: d.fingerprint,
                    model: d.model,
                    effort: d.effort,
                    failure_names: d.failure_names,
                    test_count: d.test_count,
                    files: d.files,
                    input_loss: None,
                    output_loss: None,
                })
            }),
            item_key,
            subagent_session_id,
            kind: kind.into_host(),
            is_complete,
            merge_mode: merge_mode.into_host(),
            text_delta,
        },
        api::HarnessStreamEvent::SubagentDelegated {
            delegation_id,
            subagent_session_id,
            parent_session_id,
            parent_tool_call_id,
            title,
            status,
        } => cp::HarnessStreamEvent::SubagentDelegated {
            delegation_id,
            subagent_session_id,
            parent_session_id,
            parent_tool_call_id,
            title,
            status: status.into_host(),
        },
        api::HarnessStreamEvent::SubagentTurnFinished {
            subagent_session_id,
            stop_reason,
        } => cp::HarnessStreamEvent::SubagentTurnFinished {
            subagent_session_id,
            stop_reason,
        },
        api::HarnessStreamEvent::PermissionRequested(v) => {
            cp::HarnessStreamEvent::PermissionRequested(map_permissionrequest(v, jobs))
        }
        api::HarnessStreamEvent::PermissionCancelled { approval_id } => {
            cp::HarnessStreamEvent::PermissionCancelled { approval_id }
        }
        api::HarnessStreamEvent::ElicitationRequested(v) => {
            cp::HarnessStreamEvent::ElicitationRequested(map_elicitationrequest(v, jobs))
        }
        api::HarnessStreamEvent::ElicitationCancelled { elicitation_id } => {
            cp::HarnessStreamEvent::ElicitationCancelled { elicitation_id }
        }
        api::HarnessStreamEvent::UnsupportedReverseRequest {
            subagent_session_id,
            method,
        } => cp::HarnessStreamEvent::UnsupportedReverseRequest {
            subagent_session_id,
            method,
        },
        api::HarnessStreamEvent::BlockedExternalUrlAuth {
            subagent_session_id,
            summary,
        } => cp::HarnessStreamEvent::BlockedExternalUrlAuth {
            subagent_session_id,
            summary,
        },
        api::HarnessStreamEvent::FileDiff {
            item_key,
            item_id,
            files,
            is_complete,
        } => cp::HarnessStreamEvent::FileDiff {
            item_key,
            item_id,
            files: files.into_iter().map(IntoHost::into_host).collect(),
            is_complete,
        },
        api::HarnessStreamEvent::TurnUsage { usage } => cp::HarnessStreamEvent::TurnUsage {
            usage: usage.into_host(),
        },
        api::HarnessStreamEvent::PlanChecklist {
            subagent_session_id,
            payload,
        } => cp::HarnessStreamEvent::PlanChecklist {
            subagent_session_id,
            payload: payload.into_host(),
        },
        api::HarnessStreamEvent::TurnIdleWarning { warning } => {
            cp::HarnessStreamEvent::TurnIdleWarning {
                warning: warning.into_host(),
            }
        }
        api::HarnessStreamEvent::TurnIdleWarningCleared => {
            cp::HarnessStreamEvent::TurnIdleWarningCleared
        }
        api::HarnessStreamEvent::TurnFinished { stop_reason } => {
            cp::HarnessStreamEvent::TurnFinished { stop_reason }
        }
        api::HarnessStreamEvent::Failed { category, message } => cp::HarnessStreamEvent::Failed {
            category: category.into_host(),
            message,
        },
    }
}
impl IntoHost for api::DriverTrack {
    type Host = wire::DriverTrackWire;
    fn into_host(self) -> wire::DriverTrackWire {
        match self {
            api::DriverTrack::StandardAcp => wire::DriverTrackWire::StandardAcp,
            api::DriverTrack::Native => wire::DriverTrackWire::Native,
        }
    }
}
impl IntoHost for api::HarnessPermissionMode {
    type Host = wire::HarnessPermissionModeWire;
    fn into_host(self) -> wire::HarnessPermissionModeWire {
        wire::HarnessPermissionModeWire {
            id: self.id,
            label: self.label,
            description: self.description,
            dangerous: self.dangerous,
        }
    }
}
impl IntoHost for api::SessionOptionScope {
    type Host = wire::SessionOptionScopeWire;
    fn into_host(self) -> wire::SessionOptionScopeWire {
        match self {
            api::SessionOptionScope::Session => wire::SessionOptionScopeWire::Session,
            api::SessionOptionScope::Turn => wire::SessionOptionScopeWire::Turn,
            api::SessionOptionScope::Unknown => wire::SessionOptionScopeWire::Unknown,
        }
    }
}
impl IntoHost for api::SessionOptionChoice {
    type Host = wire::SessionOptionChoiceWire;
    fn into_host(self) -> wire::SessionOptionChoiceWire {
        wire::SessionOptionChoiceWire {
            value: self.value,
            label: self.label,
            description: self.description,
        }
    }
}
impl IntoHost for api::SessionOptionDescriptor {
    type Host = wire::SessionOptionDescriptorWire;
    fn into_host(self) -> wire::SessionOptionDescriptorWire {
        wire::SessionOptionDescriptorWire {
            key: self.key,
            label: self.label,
            scope: self.scope.into_host(),
            description: self.description,
            choices: self.choices.into_iter().map(IntoHost::into_host).collect(),
            default_value: self.default_value,
        }
    }
}
impl IntoHost for api::HarnessCapabilities {
    type Host = wire::HarnessCapabilities;
    fn into_host(self) -> wire::HarnessCapabilities {
        wire::HarnessCapabilities {
            driver_track: self.driver_track.into_host(),
            supports_effort: self.supports_effort,
            supported_efforts: self.supported_efforts,
            supports_steer: self.supports_steer,
            supports_fork: self.supports_fork,
            supports_revert: self.supports_revert,
            supports_review: self.supports_review,
            supports_structured_diff: self.supports_structured_diff,
            supports_usage_telemetry: self.supports_usage_telemetry,
            models: self.models,
            default_model: self.default_model,
            permission_modes: self
                .permission_modes
                .into_iter()
                .map(IntoHost::into_host)
                .collect(),
            default_permission_mode: self.default_permission_mode,
            supports_interactive_approval: self.supports_interactive_approval,
            supports_elicitation: self.supports_elicitation,
            supports_native_resume: self.supports_native_resume,
            supports_external_sessions: self.supports_external_sessions,
            supports_external_preview: self.supports_external_preview,
            supports_image_attachments: self.supports_image_attachments,
            option_descriptors: self
                .option_descriptors
                .into_iter()
                .map(IntoHost::into_host)
                .collect(),
        }
    }
}
impl IntoHost for ext::PermissionModeSource {
    type Host = cp::PermissionModeSource;
    fn into_host(self) -> cp::PermissionModeSource {
        match self {
            ext::PermissionModeSource::Static => cp::PermissionModeSource::Static,
            ext::PermissionModeSource::Pending => cp::PermissionModeSource::Pending,
            ext::PermissionModeSource::Confirmed => cp::PermissionModeSource::Confirmed,
        }
    }
}
impl IntoHost for ext::SessionCapabilities {
    type Host = cp::SessionCapabilities;
    fn into_host(self) -> cp::SessionCapabilities {
        cp::SessionCapabilities {
            capabilities: self.capabilities.into_host(),
            permission_source: self.permission_source.into_host(),
        }
    }
}
impl IntoHost for ext::RecoveryError {
    type Host = cp::RecoveryError;
    fn into_host(self) -> cp::RecoveryError {
        match self {
            ext::RecoveryError::MethodsUnavailable => cp::RecoveryError::MethodsUnavailable,
            ext::RecoveryError::Failed(v) => cp::RecoveryError::Failed(v.into_host()),
        }
    }
}
impl IntoHost for ext::ExternalSessionEntry {
    type Host = cp::ExternalSessionEntry;
    fn into_host(self) -> cp::ExternalSessionEntry {
        cp::ExternalSessionEntry {
            native_session_id: self.native_session_id,
            workspace_path: self.workspace_path,
            title: self.title,
            updated_at: self.updated_at,
        }
    }
}
impl IntoHost for ext::ExternalSessionPage {
    type Host = cp::ExternalSessionPage;
    fn into_host(self) -> cp::ExternalSessionPage {
        cp::ExternalSessionPage {
            sessions: self.sessions.into_iter().map(IntoHost::into_host).collect(),
            next_cursor: self.next_cursor,
        }
    }
}
impl IntoHost for ext::ExternalPreviewEntry {
    type Host = cp::ExternalPreviewEntry;
    fn into_host(self) -> cp::ExternalPreviewEntry {
        cp::ExternalPreviewEntry {
            kind: self.kind.into_host(),
            text: self.text,
            is_complete: self.is_complete,
            subagent_session_id: self.subagent_session_id,
        }
    }
}
impl IntoHost for ext::ExternalPreviewResult {
    type Host = cp::ExternalPreviewResult;
    fn into_host(self) -> cp::ExternalPreviewResult {
        cp::ExternalPreviewResult {
            items: self.items.into_iter().map(IntoHost::into_host).collect(),
            truncated: self.truncated,
        }
    }
}
struct SessionHandle {
    inner: Arc<dyn api::HarnessSessionHandle>,
    checks_inputs: bool,
}

impl cp::HarnessSessionHandle for SessionHandle {
    fn dispatch_capabilities(&self) -> Option<wire::HarnessCapabilities> {
        if !self.checks_inputs {
            return None;
        }
        self.inner.effective_capabilities().map(IntoHost::into_host)
    }

    fn current_binding_capabilities(
        &self,
        spec: cp::HarnessLaunchSpec,
        native: Option<&str>,
    ) -> Option<wire::HarnessCapabilities> {
        self.inner
            .current_binding_capabilities(&spec.into_driver(), native)
            .map(IntoHost::into_host)
    }

    fn prompt(
        &self,
        text: &str,
        attachment_blob_ids: &[String],
    ) -> cp::BoxFuture<'_, Result<(), wire::ContractErrorCategory>> {
        let fut = self.inner.prompt(text, attachment_blob_ids);
        Box::pin(async move { fut.await.map_err(IntoHost::into_host) })
    }
    fn prompt_with_effort<'a>(
        &'a self,
        text: &'a str,
        attachment_blob_ids: &'a [String],
        effort: Option<&'a str>,
    ) -> cp::BoxFuture<'a, Result<(), wire::ContractErrorCategory>> {
        Box::pin(async move {
            self.inner
                .prompt_with_effort(text, attachment_blob_ids, effort)
                .await
                .map_err(IntoHost::into_host)
        })
    }
    fn prompt_with_options<'a>(
        &'a self,
        text: &'a str,
        attachment_blob_ids: &'a [String],
        options: &'a cp::TurnPromptOptions,
    ) -> cp::BoxFuture<'a, Result<(), wire::ContractErrorCategory>> {
        Box::pin(async move {
            self.inner
                .prompt_with_options(text, attachment_blob_ids, &options.clone().into_driver())
                .await
                .map_err(IntoHost::into_host)
        })
    }
    fn accepts_retained_model(&self) -> Option<bool> {
        self.inner.accepts_retained_model()
    }
    fn delivered_initial_config(&self) -> Option<cp::SessionOptionPatch> {
        self.inner
            .delivered_initial_config()
            .map(IntoHost::into_host)
    }
    fn reported_health(&self) -> Option<cp::HarnessConnectionHealth> {
        self.inner.reported_health().map(IntoHost::into_host)
    }
    fn connection_health(&self) -> cp::HarnessConnectionHealth {
        self.inner.connection_health().into_host()
    }
    fn steer<'a>(
        &'a self,
        text: &'a str,
        attachment_blob_ids: &'a [String],
        expected_native_turn_id: &'a str,
    ) -> cp::BoxFuture<'a, Result<String, wire::ContractErrorCategory>> {
        Box::pin(async move {
            self.inner
                .steer(text, attachment_blob_ids, expected_native_turn_id)
                .await
                .map_err(IntoHost::into_host)
        })
    }
    fn revert_thread<'a>(
        &'a self,
        before_native_turn_id: &'a str,
    ) -> cp::BoxFuture<'a, Result<(), wire::ContractErrorCategory>> {
        Box::pin(async move {
            self.inner
                .revert_thread(before_native_turn_id)
                .await
                .map_err(IntoHost::into_host)
        })
    }
    fn start_review(
        &self,
        target: wire::ReviewTargetWire,
    ) -> cp::BoxFuture<'_, Result<String, wire::ContractErrorCategory>> {
        Box::pin(async move {
            self.inner
                .start_review(target.into_driver())
                .await
                .map_err(IntoHost::into_host)
        })
    }
    fn set_session_config<'a>(
        &'a self,
        patch: &'a cp::SessionOptionPatch,
    ) -> cp::BoxFuture<'a, Result<(), cp::SessionConfigApplyError>> {
        Box::pin(async move {
            self.inner
                .set_session_config(&patch.clone().into_driver())
                .await
                .map_err(IntoHost::into_host)
        })
    }
    fn requires_runtime_config_reapply_on_resume(&self) -> bool {
        self.inner.requires_runtime_config_reapply_on_resume()
    }

    /// 建连时已消费的显式配置是否仅驻留句柄。原生已持久化的创建参数不重放。
    fn requires_initial_config_reapply_on_resume(&self) -> bool {
        self.inner.requires_initial_config_reapply_on_resume()
    }
    fn cancel(&self) -> cp::BoxFuture<'_, Result<(), wire::ContractErrorCategory>> {
        Box::pin(async move { self.inner.cancel().await.map_err(IntoHost::into_host) })
    }
    fn shutdown(&self) -> cp::BoxFuture<'_, Result<(), wire::ContractErrorCategory>> {
        Box::pin(async move { self.inner.shutdown().await.map_err(IntoHost::into_host) })
    }
}

fn relay<T: IntoDriver + Send + 'static>(
    mut driver: oneshot::Sender<T::Driver>,
    jobs: &mut JoinSet<()>,
) -> oneshot::Sender<T>
where
    T::Driver: Send + 'static,
{
    let (tx, rx) = oneshot::channel::<T>();
    jobs.spawn(async move {
        tokio::select! {
        ()=driver.closed()=>{},
        answer=rx=>if let Ok(value)=answer{let _=driver.send(value.into_driver());}
        }
    });
    tx
}
pub(super) fn started_session(
    started: api::StartedHarnessSession,
    checks_inputs: bool,
) -> cp::StartedHarnessSession {
    cp::StartedHarnessSession {
        session: opened_session(started.session, checks_inputs),
        initial_config_applied: started.initial_config_applied,
    }
}

pub(super) fn opened_session(
    opened: api::OpenedHarnessSession,
    checks_inputs: bool,
) -> cp::OpenedHarnessSession {
    let mut input = opened.events;
    let (tx, events) = mpsc::channel(1);
    tokio::spawn(async move {
        let mut jobs = JoinSet::new();
        loop {
            tokio::select! {
            ()=tx.closed()=>break,
            _=jobs.join_next(),if !jobs.is_empty()=>{},
            event=input.recv()=>{
            let Some(event)=event else{break};
            if tx.send(map_streamevent(event,&mut jobs)).await.is_err(){break}
            }
            }
        }
    });
    cp::OpenedHarnessSession {
        native_session_id: opened.native_session_id,
        handle: Arc::new(SessionHandle {
            inner: opened.handle,
            checks_inputs,
        }),
        events,
        session_capabilities: opened.session_capabilities.map(IntoHost::into_host),
        initial_model: opened.initial_model,
        initial_permission_mode: opened.initial_permission_mode,
        initial_session_options: opened.initial_session_options,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use auriga_harness_protocol::CodexTurnStatus;
    use auriga_harness_protocol::{CodexThreadItem, CodexTurn};
    use auriga_harness_runtime::harness_adapter::drivers::codex::preview::collect_codex_thread_preview;
    use std::collections::BTreeMap;

    #[test]
    fn collect_codex_thread_preview_truncates_oversized_turns_within_frame_budget() {
        use auriga_harness_runtime::external::MAX_EXTERNAL_PREVIEW_ITEM_TEXT_BYTES;
        use auriga_protocol::{
            CommandOutcome, CommandResponse, ExternalPreviewItem, ExternalSessionPreviewResult,
            MAX_CONTROL_FRAME_BYTES, ServerFrame, codec::encode_frame_bytes,
        };

        let turns: Vec<CodexTurn> = (0..100)
            .map(|turn_idx| CodexTurn {
                id: format!("turn-{turn_idx}"),
                items: Some(vec![CodexThreadItem::AgentMessage {
                    id: format!("msg-{turn_idx}"),
                    text: format!("codex-{turn_idx}-{}", "汉".repeat(3000)),
                }]),
                status: CodexTurnStatus::Completed,
                error: None,
                started_at: None,
                completed_at: None,
                extra: BTreeMap::new(),
            })
            .collect();

        let preview = collect_codex_thread_preview(turns);
        assert!(preview.truncated);
        assert!(!preview.items.is_empty());
        assert!(preview.items.len() < 100);
        for item in &preview.items {
            assert!(item.text.len() <= MAX_EXTERNAL_PREVIEW_ITEM_TEXT_BYTES);
        }

        let wire = ServerFrame::CommandResult {
            request_id: "req-codex-trunc".to_owned(),
            outcome: CommandOutcome::Ok {
                response: CommandResponse::ExternalSessionPreview(ExternalSessionPreviewResult {
                    native_session_id: "codex-thread:t-oversized".to_owned(),
                    items: preview
                        .items
                        .into_iter()
                        .map(|i| ExternalPreviewItem {
                            kind: i.kind.into_host(),
                            text: i.text,
                            is_complete: i.is_complete,
                            subagent_session_id: i.subagent_session_id,
                        })
                        .collect(),
                    truncated: preview.truncated,
                }),
            },
        };
        let encoded = encode_frame_bytes(&wire).unwrap_or_else(|e| panic!("{e}"));
        assert!(encoded.len() < MAX_CONTROL_FRAME_BYTES);
    }
}
