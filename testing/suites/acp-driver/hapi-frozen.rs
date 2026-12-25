// 外部调用方只依赖 auriga-harness-api。保留旧字面量和穷举，不从受测版本生成字段。
use auriga_harness_api::{
    HarnessLaunchSpec, HarnessStreamEvent, OpenedHarnessSession, TurnPromptOptions,
};

pub fn construct(
    old: OpenedHarnessSession,
) -> (TurnPromptOptions, HarnessLaunchSpec, OpenedHarnessSession) {
    let options = TurnPromptOptions {
        effort: None,
        turn_options: Default::default(),
    };
    let launch = HarnessLaunchSpec {
        harness_id: "manual".into(),
        workspace_path: "synthetic".into(),
        root_session_id: None,
    };
    let session = OpenedHarnessSession {
        native_session_id: old.native_session_id,
        handle: old.handle,
        events: old.events,
        session_capabilities: None,
        initial_model: None,
        initial_permission_mode: None,
        initial_session_options: Default::default(),
    };
    (options, launch, session)
}

pub fn classify(event: HarnessStreamEvent) -> usize {
    match event {
        HarnessStreamEvent::TurnStarted { .. } => 0,
        HarnessStreamEvent::Delta { .. } => 1,
        HarnessStreamEvent::SubagentDelegated { .. } => 2,
        HarnessStreamEvent::SubagentTurnFinished { .. } => 3,
        HarnessStreamEvent::PermissionRequested(_) => 4,
        HarnessStreamEvent::PermissionCancelled { .. } => 5,
        HarnessStreamEvent::ElicitationRequested(_) => 6,
        HarnessStreamEvent::ElicitationCancelled { .. } => 7,
        HarnessStreamEvent::UnsupportedReverseRequest { .. } => 8,
        HarnessStreamEvent::BlockedExternalUrlAuth { .. } => 9,
        HarnessStreamEvent::FileDiff { .. } => 10,
        HarnessStreamEvent::TurnUsage { .. } => 11,
        HarnessStreamEvent::PlanChecklist { .. } => 12,
        HarnessStreamEvent::TurnIdleWarning { .. } => 13,
        HarnessStreamEvent::TurnIdleWarningCleared => 14,
        HarnessStreamEvent::TurnFinished { .. } => 15,
        HarnessStreamEvent::Failed { .. } => 16,
    }
}
