//! ACP-073 至 ACP-075。直接驱动生产回调，分开控制用户裁决与驱动实际提交。
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use crate::model::ElicitationQuestionAnswer;
use crate::model::{
    BoxFuture, HarnessElicitationDecision, HarnessPermissionDecision, HarnessStreamEvent as Event,
};
use auriga_harness_protocol::{
    AcpElicitationParseOutcome, AcpElicitationPayload, AcpElicitationRequest, AcpPermissionRequest,
    AcpProtocolGeneration, AcpUpdateEvent, CodexApprovalDecision, CodexApprovalKind,
    CodexApprovalMeta, CodexApprovalRequest, CodexUserInputRequest, DriverElicitationDecision,
    JsonRpcId, PermissionDecisionOutcome, parse_acp_elicitation_params,
    parse_codex_user_input_params, transport::router::RpcCorrelationId,
};
use futures_util::FutureExt;
use serde_json::{json, value::RawValue};
use tokio::sync::{mpsc, oneshot, watch};
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;

use super::acp::{
    approvals::{build_acp_elicitation_router, build_acp_permission_router},
    session::NativeSessionRoute,
};
use super::codex::{
    approvals::{build_codex_approval_router, build_codex_user_input_router},
    session::NativeThreadRoute,
};
use crate::harness_adapter::kernel::approvals::ReverseRequests;

const WAIT: Duration = Duration::from_secs(30);
const RAW_RULE: &str = r#"{"futureRule": {"seq":900719925474099312345}}"#;

#[derive(Clone, Copy, Debug)]
enum Path {
    AcpApproval,
    AcpQuestion,
    CodexApproval,
    CodexQuestion,
}

const PATHS: [Path; 4] = [
    Path::AcpApproval,
    Path::AcpQuestion,
    Path::CodexApproval,
    Path::CodexQuestion,
];

struct Request {
    owner: Arc<ReverseRequests>,
    published: watch::Sender<bool>,
    callback: BoxFuture<'static, bool>,
    cancel: CancellationToken,
    commit: oneshot::Sender<bool>,
    events: mpsc::Receiver<Event>,
    // 模拟生产会话泵持有强引用，两个驱动的路由均只持弱引用。
    _tx: mpsc::Sender<Event>,
}

fn raw(s: &str) -> Box<RawValue> {
    RawValue::from_string(s.to_owned()).expect("valid fixture JSON")
}

#[tokio::test]
async fn ndc_007_unaddressable_permission_is_cancelled_before_publication() {
    let route = NativeSessionRoute::new("root".into(), AcpProtocolGeneration::V1, false);
    let (tx, mut events) = mpsc::channel(1);
    let router = build_acp_permission_router(Arc::new(OnceLock::from(route)), &tx, WAIT);
    let valid = r#"{"optionId":42,"kind":"allow_once"}"#;
    for (a, b) in [
        (
            valid,
            r#"{"optionId":"42","kind":"reject","label":{},"name":"same"}"#,
        ),
        (
            r#"{"optionId":"allow_once","kind":"allow_once"}"#,
            r#"{"optionId":"allow_\u006fnce","kind":"reject"}"#,
        ),
        (valid, r#"{"optionId":42,"kind":"reject"}"#),
        (valid, r#"[7,"same","same","allow_once"]"#),
        (valid, "7"),
        (valid, "null"),
        (valid, r#"{"name":"missing"}"#),
        (valid, r#"{"optionId":7,"optionId":8}"#),
    ] {
        for (left, right) in [(a, b), (b, a)] {
            let params = serde_json::from_str(&format!(
                r#"{{"sessionId":"root","toolCall":{{"toolCallId":"id"}},"options":[{left},{right}]}}"#
            )).unwrap();
            let (_commit, response_committed) = oneshot::channel();
            let result = router(&params).unwrap()(AcpPermissionRequest {
                request_id: JsonRpcId::Number(7),
                params,
                cancellation: CancellationToken::new(),
                response_committed,
            });
            let reply = tokio::select! {
                reply = timeout(Duration::from_secs(2), result) => reply.expect("cancellation stalled"),
                _ = events.recv() => panic!("invalid permission published"),
            };
            assert!(matches!(
                reply.outcome,
                PermissionDecisionOutcome::Cancelled
            ));
            assert!(matches!(
                events.try_recv(),
                Err(mpsc::error::TryRecvError::Empty)
            ));
        }
    }
}

#[tokio::test]
async fn ndc_007_unique_second_permission_preserves_raw_identifier_in_both_orders() {
    let route = NativeSessionRoute::new("root".into(), AcpProtocolGeneration::V1, false);
    let (tx, mut events) = mpsc::channel(1);
    let router = build_acp_permission_router(Arc::new(OnceLock::from(route)), &tx, WAIT);
    let escaped = r#""allow_\u006fnce""#;
    for (a, b) in [("42", escaped), (escaped, "42")] {
        let params = serde_json::from_str(&format!(
            r#"{{"sessionId":"root","toolCall":{{"toolCallId":"id"}},"options":[{{"optionId":{a},"name":"same"}},{{"optionId":{b},"label":{{}},"name":"same"}}]}}"#
        )).unwrap();
        let (commit, response_committed) = oneshot::channel();
        let reply = router(&params).unwrap()(AcpPermissionRequest {
            request_id: JsonRpcId::Number(7),
            params,
            cancellation: CancellationToken::new(),
            response_committed,
        });
        let selected = async {
            let Some(Event::PermissionRequested(req)) = events.recv().await else {
                panic!("missing approval");
            };
            assert_eq!(req.options.len(), 2);
            let option = &req.options[1];
            assert!(option.label.as_deref() == Some("same") && option.option_id_raw_json == b);
            req.responder
                .send(HarnessPermissionDecision::Selected {
                    option_id_raw_json: option.option_id_raw_json.clone(),
                })
                .expect("second option");
            assert!(req.response_committed.await.unwrap());
        };
        let confirm = async {
            assert!(
                matches!(reply.await.outcome, PermissionDecisionOutcome::Selected { option_id } if option_id.get() == b)
            );
            commit.send(true).unwrap();
        };
        timeout(WAIT, async { tokio::join!(confirm, selected) })
            .await
            .unwrap();
        assert!(events.try_recv().is_err());
    }
}

fn check_answer(decision: DriverElicitationDecision) -> bool {
    match decision {
        DriverElicitationDecision::Cancelled => false,
        DriverElicitationDecision::Submit {
            answers,
            custom_note,
        } => {
            assert_eq!(answers.len(), 1);
            assert_eq!(answers[0].question_id, "q");
            assert_eq!(answers[0].selected_option_ids, ["a"]);
            assert!(custom_note.is_none());
            true
        }
        DriverElicitationDecision::UrlAuthCompleted => panic!("unexpected URL auth"),
    }
}

type Invocation = (
    Arc<ReverseRequests>,
    watch::Sender<bool>,
    BoxFuture<'static, bool>,
);

fn sample_questions() -> serde_json::Value {
    json!([{"id":"q","question":"Choose","options":[{"id":"a","label":"A"}]}])
}

fn acp_invocation(
    path: Path,
    source: &str,
    wait: Duration,
    tx: &mpsc::Sender<Event>,
    cancellation: CancellationToken,
    response_committed: oneshot::Receiver<bool>,
) -> Option<Invocation> {
    let route = NativeSessionRoute::new("root".into(), AcpProtocolGeneration::V2, false);
    route.observe_delegation(&AcpUpdateEvent {
        session_id: "root".into(),
        update: raw(r#"{"sessionUpdate":"subagent_update","sessionId":"child"}"#),
        after_session_established: true,
        extra: std::collections::BTreeMap::new(),
    });
    let published = route.subagent_publisher("child").expect("registered child");
    let owner = Arc::clone(&route.reverse_requests);
    let root = Arc::new(OnceLock::from(route));
    let request_id = JsonRpcId::Number(7);
    let callback = if matches!(path, Path::AcpApproval) {
        let router = build_acp_permission_router(root, tx, wait);
        let params = serde_json::from_str(&format!(
            r#"{{
                "sessionId":"{source}","title":"test",
                "subject":{{"type":"tool_call","toolCall":{{"toolCallId":"item"}}}},
                "options":[{{"optionId":900719925474099312345}}]
            }}"#
        ))
        .expect("permission");
        router(&params)?(AcpPermissionRequest {
            request_id,
            params,
            cancellation,
            response_committed,
        })
        .map(|reply| match reply.outcome {
            PermissionDecisionOutcome::Selected { option_id } => {
                assert_eq!(option_id.get(), "900719925474099312345");
                true
            }
            PermissionDecisionOutcome::Cancelled => false,
        })
        .boxed()
    } else {
        let router = build_acp_elicitation_router(root, tx, wait);
        let wire = json!({"sessionId":source,"questions":sample_questions()});
        let (params, parsed) = parse_acp_elicitation_params(&raw(&wire.to_string())).expect("form");
        let AcpElicitationParseOutcome::Normalized {
            questions,
            allow_custom_input,
        } = parsed
        else {
            panic!("form")
        };
        let payload = AcpElicitationPayload::Form {
            questions,
            allow_custom_input,
        };
        router(&params)?(AcpElicitationRequest {
            request_id,
            params,
            payload,
            cancellation,
            response_committed,
        })
        .map(check_answer)
        .boxed()
    };

    Some((owner, published, callback))
}

fn codex_invocation(
    path: Path,
    source: &str,
    wait: Duration,
    tx: &mpsc::Sender<Event>,
    cancellation: CancellationToken,
    response_committed: oneshot::Receiver<bool>,
) -> Option<Invocation> {
    let route = NativeThreadRoute::new("root".into());
    route.prepare_publications(&["child".into()]);
    let published = route.subagent_publisher("child").expect("registered child");
    let owner = Arc::clone(&route.reverse_requests);
    let root = Arc::new(OnceLock::from(route));
    let raw_id = raw("7");
    let correlation_id = RpcCorrelationId::U64(7);
    let callback = if matches!(path, Path::CodexApproval) {
        let router = build_codex_approval_router(tx, &root, wait);
        let meta = CodexApprovalMeta {
            raw_id,
            correlation_id,
            kind: CodexApprovalKind::CommandExecution,
            thread_id: source.into(),
            turn_id: "turn".into(),
            item_id: "item".into(),
            reason: None,
            available_decisions: Some(vec![raw(RAW_RULE)]),
        };
        router(&meta)?(CodexApprovalRequest {
            meta,
            cancellation,
            response_committed,
        })
        .map(|reply| match reply {
            CodexApprovalDecision::Cancel => false,
            CodexApprovalDecision::RawJson(value) => {
                assert_eq!(value.get(), RAW_RULE);
                true
            }
            _ => panic!("unexpected native decision"),
        })
        .boxed()
    } else {
        let router = build_codex_user_input_router(tx, &root, wait);
        let wire = json!({"threadId":source, "questions":sample_questions()});
        let (params, questions, allow_custom_input) =
            parse_codex_user_input_params(&raw(&wire.to_string())).expect("input");
        router(&params)?(CodexUserInputRequest {
            raw_id,
            correlation_id,
            thread_id: params.thread_id,
            turn_id: params.turn_id,
            item_id: params.item_id,
            questions,
            allow_custom_input,
            cancellation,
            response_committed,
        })
        .map(check_answer)
        .boxed()
    };

    Some((owner, published, callback))
}

fn start(path: Path, source: &str, wait: Duration) -> Option<Request> {
    let (tx, events) = mpsc::channel(8);
    let (commit, response_committed) = oneshot::channel();
    let cancel = CancellationToken::new();
    let invoke = match path {
        Path::AcpApproval | Path::AcpQuestion => acp_invocation,
        Path::CodexApproval | Path::CodexQuestion => codex_invocation,
    };
    let (owner, published, callback) = invoke(
        path,
        source,
        wait,
        &tx,
        cancel.child_token(),
        response_committed,
    )?;
    Some(Request {
        owner,
        published,
        callback,
        cancel,
        commit,
        events,
        _tx: tx,
    })
}

struct Pending {
    id: String,
    receipt: oneshot::Receiver<bool>,
    respond: Box<dyn FnOnce(bool)>,
}

impl Request {
    async fn receive(&mut self, path: Path, child: Option<&str>) -> Pending {
        let event = tokio::select! {
            biased;
            _ = &mut self.callback => panic!("{path:?} returned before a decision"),
            event = self.events.recv() => event.expect("request"),
        };
        match (path, event) {
            (Path::AcpApproval | Path::CodexApproval, Event::PermissionRequested(req)) => {
                assert_eq!(req.subagent_session_id.as_deref(), child);
                let option_id_raw_json = req.options[0].option_id_raw_json.clone();
                Pending {
                    id: req.approval_id,
                    receipt: req.response_committed,
                    respond: Box::new(move |accept| {
                        let decision = if accept {
                            HarnessPermissionDecision::Selected { option_id_raw_json }
                        } else {
                            HarnessPermissionDecision::Cancelled
                        };
                        req.responder.send(decision).expect("decision");
                    }),
                }
            }
            (Path::AcpQuestion | Path::CodexQuestion, Event::ElicitationRequested(req)) => {
                assert_eq!(req.subagent_session_id.as_deref(), child);
                assert_eq!(req.questions[0].id, "q");
                assert_eq!(req.questions[0].options[0].id, "a");
                Pending {
                    id: req.elicitation_id,
                    receipt: req.response_committed,
                    respond: Box::new(move |accept| {
                        let decision = if accept {
                            HarnessElicitationDecision::Submit {
                                answers: vec![ElicitationQuestionAnswer {
                                    question_id: "q".into(),
                                    selected_option_ids: vec!["a".into()],
                                }],
                                custom_note: None,
                            }
                        } else {
                            HarnessElicitationDecision::Cancelled
                        };
                        req.responder.send(decision).expect("decision");
                    }),
                }
            }
            _ => panic!("wrong request type for {path:?}"),
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum Case {
    Submitted,
    ExplicitCancel,
    NotSubmitted,
    ReceiptClosed,
    ResponderClosed,
    PeerCancel,
    CallbackDropped,
    ReceiptAbandoned,
    ShutdownPending,
    ShutdownCommitted,
}

async fn root_case(path: Path, case: Case) {
    let mut req = start(path, "root", WAIT).expect("root");
    let Pending {
        id,
        receipt,
        respond,
    } = req.receive(path, None).await;
    let stop = CancellationToken::new();
    let mut receipt = Some(receipt);
    let committed = matches!(
        case,
        Case::Submitted | Case::ExplicitCancel | Case::ShutdownCommitted
    );
    if matches!(case, Case::ShutdownPending) {
        stop.cancel();
        tokio::join!(req.owner.drain(&stop), async {
            assert!(!req.callback.await);
            req.commit.send(false).expect("uncommitted");
        });
    } else {
        match case {
            Case::PeerCancel => {
                req.cancel.cancel();
                assert!(!req.callback.await);
            }
            Case::CallbackDropped => drop(req.callback),
            Case::ResponderClosed => {
                drop(respond);
                assert!(!req.callback.await);
            }
            _ => {
                let accept = !matches!(case, Case::ExplicitCancel);
                respond(accept);
                assert_eq!(req.callback.await, accept);
            }
        }
        assert_eq!(
            receipt.as_mut().expect("receiver").try_recv(),
            Err(oneshot::error::TryRecvError::Empty)
        );
        assert!(req.events.is_empty());
        if matches!(case, Case::ReceiptAbandoned) {
            receipt = None;
        }
        if matches!(case, Case::ReceiptClosed) {
            drop(req.commit);
        } else {
            req.commit.send(committed).expect("driver receipt");
        }
        if matches!(case, Case::ShutdownCommitted) {
            stop.cancel();
        }
        req.owner.drain(&stop).await;
    }
    if let Some(receipt) = receipt {
        assert_eq!(receipt.await.expect("forwarded receipt"), committed);
    }
    if !committed {
        let cancel = req.events.try_recv().expect("one compensation");
        match (path, cancel) {
            (
                Path::AcpApproval | Path::CodexApproval,
                Event::PermissionCancelled { approval_id },
            ) => assert_eq!(approval_id, id),
            (
                Path::AcpQuestion | Path::CodexQuestion,
                Event::ElicitationCancelled { elicitation_id },
            ) => assert_eq!(elicitation_id, id),
            _ => panic!("wrong compensation for {path:?}"),
        }
    }
    assert!(req.events.is_empty(), "unexpected extra event");
}

#[tokio::test]
async fn four_routes_pair_each_decision_with_its_own_driver_receipt() {
    for path in PATHS {
        for case in [
            Case::Submitted,
            Case::ExplicitCancel,
            Case::NotSubmitted,
            Case::ReceiptClosed,
            Case::ResponderClosed,
            Case::PeerCancel,
            Case::CallbackDropped,
            Case::ReceiptAbandoned,
            Case::ShutdownPending,
            Case::ShutdownCommitted,
        ] {
            timeout(Duration::from_secs(3), root_case(path, case))
                .await
                .unwrap_or_else(|_| panic!("{path:?} {case:?} stalled"));
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum Publication {
    Publish,
    Expire,
    Cancel,
    CancelAndPublish,
    Close,
    Shutdown,
}

async fn child_case(path: Path, action: Publication, source: &str) {
    let wait = if matches!(action, Publication::Expire) {
        Duration::from_millis(10)
    } else {
        WAIT
    };
    let mut req = start(path, source, wait).expect("registered child");
    // 单次轮询确保回调确已进入等待。同一线程在下次轮询前同时置位取消与发布。
    assert!(!*req.published.borrow());
    assert!(req.callback.as_mut().now_or_never().is_none());
    assert!(req.events.is_empty());
    let stop = CancellationToken::new();
    match action {
        Publication::Publish => {
            req.published.send_replace(true);
            let pending = req.receive(path, Some("child")).await;
            (pending.respond)(true);
            assert!(req.callback.await);
            req.commit.send(true).expect("commit");
            assert!(pending.receipt.await.expect("forwarded receipt"));
            req.owner.drain(&stop).await;
            assert!(req.events.is_empty());
            return;
        }
        Publication::Expire => (),
        Publication::Cancel => req.cancel.cancel(),
        Publication::CancelAndPublish => {
            req.cancel.cancel();
            req.published.send_replace(true);
        }
        Publication::Close => req.events.close(),
        Publication::Shutdown => stop.cancel(),
    }
    if stop.is_cancelled() {
        req.owner.drain(&stop).await;
        assert!(!req.callback.await);
    } else {
        assert!(!req.callback.await);
        req.owner.drain(&stop).await;
    }
    assert!(req.events.is_empty(), "orphan or duplicate event");
}

#[tokio::test]
async fn four_routes_wait_for_child_publication_and_fail_closed_on_cancel() {
    for path in PATHS {
        assert!(start(path, "foreign", WAIT).is_none());
        assert!(start(path, " foreign ", WAIT).is_none());
        match path {
            Path::AcpApproval | Path::CodexApproval => assert!(start(path, "  ", WAIT).is_none()),
            Path::AcpQuestion => {
                let blank = json!({"sessionId":"  ", "questions":sample_questions()});
                assert!(parse_acp_elicitation_params(&raw(&blank.to_string())).is_err());
            }
            Path::CodexQuestion => {
                let blank = json!({"threadId":"  ", "questions":sample_questions()});
                assert!(parse_codex_user_input_params(&raw(&blank.to_string())).is_err());
            }
        }
        let sources = match path {
            Path::AcpApproval | Path::AcpQuestion => {
                assert!(start(path, " child ", WAIT).is_none());
                &["child"][..]
            }
            // Codex 仅以协议层已确认的规范线程键查找同一个发布信号。
            Path::CodexApproval | Path::CodexQuestion => &["child", " child "][..],
        };
        for action in [
            Publication::Publish,
            Publication::Expire,
            Publication::Cancel,
            Publication::CancelAndPublish,
            Publication::Close,
            Publication::Shutdown,
        ] {
            for source in sources {
                timeout(Duration::from_secs(2), child_case(path, action, source))
                    .await
                    .unwrap_or_else(|_| panic!("{path:?} {action:?} stalled"));
            }
        }
    }
}
