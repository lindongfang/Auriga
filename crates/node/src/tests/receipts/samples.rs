//! DREG-007 独立列出命令、处理器结果及允许落盘的 v1 字段。
//! 期望数据不用端口转换、回执编码或协议响应序列化生成。
use super::{C, R, Value, json, w};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use hpke::{Kem as _, Serializable as _, kem::DhP256HkdfSha256};

pub(super) struct Sample {
    pub kind: &'static str,
    pub command: C,
    pub response: R,
    pub payload: Value,
}

macro_rules! sample {
    ($kind:ident, $params:expr, $result:expr, $fields:tt) => {
        Sample {
            kind: stringify!($kind),
            command: C::$kind($params),
            response: R::$kind($result),
            payload: json!({(stringify!($kind)): $fields}),
        }
    };
}

const GENERATION: &str = "tg1_0000000000000009_0000000000000001";

fn sessions(cases: &mut Vec<Sample>) {
    let generation = w::TimelineGeneration::new(9, 1);
    cases.push(sample!(SessionCreate, w::SessionCreateParams{
        workspace_path:"/private/workspace".into(), harness_id:"mock".into(),
        title:Some("private title".into()), model:None, permission_mode:None,
        use_worktree:None, base_branch:None, new_branch:None,session_options:std::collections::BTreeMap::new()
    },w::SessionCreatedResult{session_id:"s".into(),generation},
    {"session_id":"s","generation":GENERATION}));
    for title in [Some("private title".into()), None] {
        cases.push(
            sample!(SessionRename,w::SessionRenameParams{session_id:"s".into(),title},
        w::SessionMutationAck{session_id:"s".into()},{"session_id":"s"}),
        );
    }
    cases.push(sample!(SessionConfigUpdate,w::SessionConfigUpdateParams{session_id:"s".into(),model:Some("private-model".into()),permission_mode:None,session_options:std::collections::BTreeMap::new()},
    w::SessionMutationAck{session_id:"s".into()},{"session_id":"s"}));
    cases.push(sample!(SessionPrompt,w::SessionPromptParams{session_id:"s".into(),text:"private prompt".into(),attachment_blob_ids:vec![],effort:None,turn_options:std::collections::BTreeMap::new()},
    w::SessionPromptAcceptedResult{session_id:"s".into(),run_id:"run".into()},{"session_id":"s","run_id":"run"}));
    cases.push(
        sample!(SessionCancel,w::SessionCancelParams{session_id:"s".into()},
    w::EmptyCommandAck{accepted:true},{"accepted":true}),
    );
    cases.push(sample!(SessionSteer,w::SessionSteerParams{session_id:"s".into(),text:"private steer".into(),attachment_blob_ids:vec![]},
    w::SessionSteeredResult{session_id:"s".into(),run_id:"run".into(),turn_id:"turn".into()},
    {"session_id":"s","run_id":"run","turn_id":"turn"}));
}

fn lifecycle(cases: &mut Vec<Sample>) {
    let generation = w::TimelineGeneration::new(9, 1);
    cases.push(sample!(SessionFork,w::SessionForkParams{session_id:"s".into(),use_worktree:None,base_branch:None,new_branch:None},
    w::SessionForkedResult{source_session_id:"s".into(),forked_session_id:"f".into(),generation},
    {"source_session_id":"s","forked_session_id":"f","generation":GENERATION}));
    cases.push(sample!(SessionRevert,w::SessionRevertParams{session_id:"s".into(),before_turn_index:1},
    w::SessionRevertedResult{session_id:"s".into(),generation,reverted_to_turn_index:1,filesystem_unchanged:true},
    {"session_id":"s","generation":GENERATION,"reverted_to_turn_index":1,"filesystem_unchanged":true}));
    cases.push(sample!(SessionReview,w::SessionReviewParams{session_id:"s".into(),target:w::ReviewTargetWire::UncommittedChanges},
    w::SessionReviewStartedResult{session_id:"s".into(),run_id:"run".into(),generation},
    {"session_id":"s","run_id":"run","generation":GENERATION}));
    for archived in [true, false] {
        cases.push(sample!(SessionArchive,w::SessionArchiveParams{session_id:"s".into(),archived,cleanup_worktree:false},
        w::SessionArchivedResult{session_id:"s".into(),archived},
        {"session_id":"s","archived":archived}));
    }
    for (attempted, succeeded) in [(false, false), (true, false), (true, true)] {
        cases.push(sample!(SessionDeleteHard,w::SessionDeleteHardParams{session_id:"s".into(),cleanup_worktree:false},
        w::SessionDeletedResult{session_id:"s".into(),deleted:true,native_delete_attempted:attempted,native_delete_succeeded:succeeded},
        {"session_id":"s","deleted":true,"native_delete_attempted":attempted,"native_delete_succeeded":succeeded}));
    }
}

fn interaction(cases: &mut Vec<Sample>) {
    use w::{
        ElicitationCardStatus as Card, ElicitationDecisionInput as Input,
        PermissionDecisionInput as Choice,
    };
    for decision in [
        Choice::Selected {
            option_id: "private option".into(),
        },
        Choice::Cancelled,
    ] {
        cases.push(sample!(ApprovalDecide,w::ApprovalDecideParams{session_id:"s".into(),approval_id:"a".into(),decision},
        w::ApprovalDecidedResult{session_id:"s".into(),approval_id:"a".into(),applied:true},
        {"session_id":"s","approval_id":"a","applied":true}));
    }
    for (decision, status, stored) in [
        (Input::Cancelled, Card::Cancelled, "cancelled"),
        (Input::UrlAuthCompleted, Card::Submitted, "submitted"),
        (
            Input::Submit {
                answers: vec![],
                custom_note: Some("private note".into()),
            },
            Card::Submitted,
            "submitted",
        ),
    ] {
        cases.push(sample!(ElicitationRespond,w::ElicitationRespondParams{session_id:"s".into(),elicitation_id:"e".into(),decision},
        w::ElicitationRespondedResult{session_id:"s".into(),elicitation_id:"e".into(),status},
        {"session_id":"s","elicitation_id":"e","status":stored}));
    }
    for newly_registered in [false, true] {
        for with_text in [false, true] {
            cases.push(sample!(ExternalSessionPrompt,w::ExternalSessionPromptParams{
                workspace_path:"/private/workspace".into(),harness_id:"mock".into(),native_session_id:"private-native-id".into(),
                title:None,text:with_text.then(||"private text".into()),attachment_blob_ids:vec![],effort:None,turn_options:std::collections::BTreeMap::new()
            },w::ExternalSessionPromptResult{session_id:"s".into(),generation:w::TimelineGeneration::new(9,1),run_id:with_text.then(||"run".into()),newly_registered},
            {"session_id":"s","generation":GENERATION,"run_id":with_text.then_some("run"),"newly_registered":newly_registered}));
        }
    }
}

fn devices(cases: &mut Vec<Sample>, public: &[u8]) {
    use w::{PairingRequestStatusWire as Status, RemotePeerRole as Role};
    for (role, stored) in [(Role::Client, "client"), (Role::Notifier, "notifier")] {
        let device = w::DeviceApprovedResult {
            device_id: "d".into(),
            role,
            auth_generation: 3,
        };
        cases.push(sample!(DeviceApprove,w::DeviceApproveParams{device_id:"d".into(),role,public_key_b64:STANDARD.encode(public)},
        device.clone(),{"device_id":"d","role":stored,"auth_generation":3}));
        for granted_role in [None, Some(role)] {
            cases.push(sample!(PairingRequestDecide,w::PairingRequestDecideParams{request_id:"r".into(),approve:true,granted_role},
            w::PairingRequestDecidedResult{request_id:"r".into(),status:Status::Approved,approved_device:Some(device.clone())},
            {"request_id":"r","status":"approved","approved_device":{"device_id":"d","role":stored,"auth_generation":3}}));
        }
    }
    cases.push(sample!(PairingRequestDecide,w::PairingRequestDecideParams{request_id:"r".into(),approve:false,granted_role:None},
    w::PairingRequestDecidedResult{request_id:"r".into(),status:Status::Rejected,approved_device:None},
    {"request_id":"r","status":"rejected","approved_device":null}));
    for revoked in [false, true] {
        cases.push(
            sample!(DeviceRevoke,w::DeviceRevokeParams{device_id:"d".into()},
        w::DeviceRevokeResult{device_id:"d".into(),revoked,auth_generation:revoked.then_some(3)},
        {"device_id":"d","revoked":revoked,"auth_generation":revoked.then_some(3)}),
        );
    }
    let (_, target) = DhP256HkdfSha256::derive_keypair(&[0x73; 32]);
    cases.push(sample!(PushTargetRegister,w::PushTargetRegisterParams{notifier_device_id:"relay".into(),hpke_public_key_b64:STANDARD.encode(target.to_bytes())},
    w::PushTargetRegisteredResult{push_target_id:"target".into(),notifier_device_id:"relay".into(),updated_at_ms:42},
    {"push_target_id":"target","notifier_device_id":"relay","updated_at_ms":42}));
    for removed in [false, true] {
        cases.push(sample!(PushTargetUnregister,w::EmptyCommandParams{},
        w::PushTargetUnregisteredResult{removed,push_target_id:removed.then(||"target".into())},
        {"removed":removed,"push_target_id":removed.then_some("target")}));
    }
}

pub(super) fn all(public: &[u8]) -> Vec<Sample> {
    let mut cases = Vec::new();
    sessions(&mut cases);
    lifecycle(&mut cases);
    interaction(&mut cases);
    devices(&mut cases, public);
    cases
}
