//! 协议中立的反向权限审批与结构化提问归一化转换及并发取消守卫辅助。

use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::model::{ElicitationOption, ElicitationQuestion};
use crate::model::{
    HarnessElicitationDecision, HarnessElicitationRequest, HarnessElicitationUrlAuth,
    HarnessPermissionDecision, HarnessPermissionOption, HarnessPermissionRequest,
    HarnessStreamEvent,
};
use auriga_harness_protocol::{
    DriverElicitationAnswer, DriverElicitationDecision, DriverElicitationQuestion,
};
use tokio::sync::{mpsc, oneshot, watch};
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;

/// 恢复原生会话后进程内序号会从头开始，但同一会话的审批审计跨重启保留。
pub(crate) fn approval_id(prefix: &str, seq: u64) -> Option<String> {
    let high = auriga_platform::random::generate_host_boot_id().ok()?;
    let low = auriga_platform::random::generate_host_boot_id().ok()?;
    Some(format!("{prefix}_{seq}_{high:016x}{low:016x}"))
}

/// 将驱动层归一化提问子题集合转换为上行契约 [`ElicitationQuestion`] 列表。
#[must_use]
pub fn driver_questions_to_wire(
    questions: &[DriverElicitationQuestion],
) -> Vec<ElicitationQuestion> {
    questions
        .iter()
        .map(|q| ElicitationQuestion {
            id: q.id.clone(),
            short_stem: q.short_stem.clone(),
            prompt: q.prompt.clone(),
            multi_select: q.multi_select,
            options: q
                .options
                .iter()
                .map(|opt| ElicitationOption {
                    id: opt.id.clone(),
                    label: opt.label.clone(),
                    description: opt.description.clone(),
                    recommended: opt.recommended,
                })
                .collect(),
        })
        .collect()
}

/// 将控制面回传的 [`HarnessElicitationDecision`] 转换为驱动层决策模型。
#[must_use]
pub fn harness_decision_to_driver(
    decision: HarnessElicitationDecision,
) -> DriverElicitationDecision {
    match decision {
        HarnessElicitationDecision::Submit {
            answers,
            custom_note,
        } => DriverElicitationDecision::Submit {
            answers: answers
                .into_iter()
                .map(|ans| DriverElicitationAnswer {
                    question_id: ans.question_id,
                    selected_option_ids: ans.selected_option_ids,
                })
                .collect(),
            custom_note,
        },
        HarnessElicitationDecision::UrlAuthCompleted => DriverElicitationDecision::UrlAuthCompleted,
        HarnessElicitationDecision::Cancelled => DriverElicitationDecision::Cancelled,
    }
}

/// 每棵会话树独占回执任务，任务自身只持取消信号，避免与集合形成引用环。
#[derive(Default)]
pub(crate) struct ReverseRequests {
    receipts: Mutex<JoinSet<()>>,
    closing: CancellationToken,
    stop_sending: CancellationToken,
}

#[derive(Clone)]
pub(crate) struct ReverseTarget {
    owner: Arc<ReverseRequests>,
    events: mpsc::WeakSender<HarnessStreamEvent>,
    child: Option<(String, watch::Receiver<bool>)>,
    publication_timeout: Duration,
}

impl ReverseRequests {
    /// 在驱动的同步路由阶段绑定来源。未登记的子会话不会占用待决名额。
    pub(crate) fn target(
        self: &Arc<Self>,
        events: &mpsc::WeakSender<HarnessStreamEvent>,
        root: &str,
        source: &str,
        publication: impl FnOnce() -> Option<watch::Receiver<bool>>,
        publication_timeout: Duration,
    ) -> Option<ReverseTarget> {
        if source.trim().is_empty() || self.closing.is_cancelled() {
            return None;
        }
        let child = if source == root {
            None
        } else {
            Some((source.to_owned(), publication()?))
        };
        Some(ReverseTarget {
            owner: Arc::clone(self),
            events: events.clone(),
            child,
            publication_timeout,
        })
    }

    /// 连接关闭或路由注销后调用。故障时控制面仍会读事件，主动停机时则可能已停止消费。
    pub(crate) async fn drain(&self, stop: &CancellationToken) {
        let mut receipts = {
            let mut tasks = self
                .receipts
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            self.closing.cancel();
            std::mem::take(&mut *tasks)
        };
        while !receipts.is_empty() {
            tokio::select! {
                () = stop.cancelled(), if !self.stop_sending.is_cancelled() => self.stop_sending.cancel(),
                _ = receipts.join_next() => {}
            }
        }
    }
}

impl ReverseTarget {
    pub(crate) async fn permission(
        self,
        cancellation: CancellationToken,
        committed: oneshot::Receiver<bool>,
        approval_id: String,
        tool_call_id: String,
        tool_name: String,
        options: Vec<HarnessPermissionOption>,
    ) -> Option<HarnessPermissionDecision> {
        let cancelled = HarnessStreamEvent::PermissionCancelled {
            approval_id: approval_id.clone(),
        };
        self.forward(
            cancellation,
            committed,
            cancelled,
            |subagent_session_id, responder, response_committed| {
                HarnessStreamEvent::PermissionRequested(HarnessPermissionRequest {
                    approval_id,
                    subagent_session_id,
                    tool_call_id,
                    tool_name,
                    options,
                    responder,
                    response_committed,
                })
            },
        )
        .await
    }

    pub(crate) async fn elicitation(
        self,
        cancellation: CancellationToken,
        committed: oneshot::Receiver<bool>,
        elicitation_id: String,
        questions: Vec<ElicitationQuestion>,
        allow_custom_input: bool,
        url_auth: Option<HarnessElicitationUrlAuth>,
    ) -> DriverElicitationDecision {
        let cancelled = HarnessStreamEvent::ElicitationCancelled {
            elicitation_id: elicitation_id.clone(),
        };
        self.forward(
            cancellation,
            committed,
            cancelled,
            |subagent_session_id, responder, response_committed| {
                HarnessStreamEvent::ElicitationRequested(HarnessElicitationRequest {
                    elicitation_id,
                    subagent_session_id,
                    questions,
                    allow_custom_input,
                    url_auth,
                    responder,
                    response_committed,
                })
            },
        )
        .await
        .map_or(
            DriverElicitationDecision::Cancelled,
            harness_decision_to_driver,
        )
    }

    async fn forward<R>(
        self,
        cancellation: CancellationToken,
        committed: oneshot::Receiver<bool>,
        cancelled: HarnessStreamEvent,
        request: impl FnOnce(
            Option<String>,
            oneshot::Sender<R>,
            oneshot::Receiver<bool>,
        ) -> HarnessStreamEvent,
    ) -> Option<R> {
        let events = self.events.upgrade()?;
        let owner = self.owner;
        tokio::select! {
            biased;
            () = cancellation.cancelled() => None,
            () = owner.closing.cancelled() => None,
            () = events.closed() => None,
            result = async {
                let child = if let Some((id, mut published)) = self.child {
                    tokio::time::timeout(self.publication_timeout, published.wait_for(|sent| *sent))
                        .await.ok()?.ok()?;
                    Some(id)
                } else {
                    None
                };
                let permit = events.reserve().await.ok()?;
                let (responder, decision) = oneshot::channel();
                let (receipt, response_committed) = oneshot::channel();
                let event = request(child, responder, response_committed);
                {
                    // 驱动可能随时丢弃回调。投递和登记之间不能有挂起点，也不能与排空交错。
                    let mut tasks = owner.receipts.lock().ok()?;
                    if owner.closing.is_cancelled() || cancellation.is_cancelled() || events.is_closed() {
                        return None;
                    }
                    while tasks.try_join_next().is_some() {}
                    permit.send(event);
                    tasks.spawn(forward_receipt(
                        committed, receipt, events.clone(), cancelled,
                        owner.closing.clone(), owner.stop_sending.clone(),
                    ));
                }
                decision.await.ok()
            } => result,
        }
    }
}

async fn forward_receipt(
    mut committed: oneshot::Receiver<bool>,
    receipt: oneshot::Sender<bool>,
    events: mpsc::Sender<HarnessStreamEvent>,
    cancelled: HarnessStreamEvent,
    closing: CancellationToken,
    stop_sending: CancellationToken,
) {
    // 驱动在回调返回后才确认写入。注销与已提交回执可能并发，不能用请求取消推断提交失败。
    let sent = tokio::select! {
        biased;
        result = &mut committed => result.unwrap_or(false),
        () = closing.cancelled() => {
            matches!(tokio::time::timeout(Duration::from_secs(1), committed).await, Ok(Ok(true)))
        }
    };
    // SessionActor 在等待回执时不能消费事件，务必先回执，再等待补偿容量。
    let _ = receipt.send(sent);
    if !sent {
        tokio::select! {
            biased;
            _ = events.send(cancelled) => {}
            () = stop_sending.cancelled() => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use auriga_harness_protocol::DriverElicitationOption;

    use super::*;

    #[test]
    fn resumed_approval_does_not_repeat_a_previous_process_sequence() {
        for prefix in ["appr", "appr_codex"] {
            let old = format!("{prefix}_1");
            let first = approval_id(prefix, 1).expect("first process");
            let resumed = approval_id(prefix, 1).expect("restarted process");
            assert_ne!(first, resumed);
            assert_ne!(old, resumed);
            assert!(resumed.starts_with(&format!("{old}_")));
        }
    }

    #[tokio::test]
    async fn reverse_receipt_compensates_after_backpressure_and_drains_on_stop() {
        enum End {
            Resume,
            Stop,
            Closed,
            LostDriver,
        }
        for end in [End::Resume, End::Stop, End::Closed, End::LostDriver] {
            let owner = Arc::new(ReverseRequests::default());
            let (tx, mut rx) = mpsc::channel(1);
            let target = || owner.target(&tx.downgrade(), "root", "root", || None, Duration::ZERO);
            let (commit, committed) = oneshot::channel();
            let mut callback = Box::pin(target().expect("active").permission(
                CancellationToken::new(),
                committed,
                "approval".into(),
                "item".into(),
                "tool".into(),
                vec![],
            ));
            tokio::select! {
                biased;
                _ = &mut callback => panic!("must wait for decision"),
                () = std::future::ready(()) => {}
            }
            let HarnessStreamEvent::PermissionRequested(req) = rx.try_recv().expect("request")
            else {
                panic!("wrong event");
            };
            drop(callback);
            let stop = CancellationToken::new();
            if matches!(end, End::LostDriver) {
                stop.cancel();
                tokio::time::timeout(Duration::from_secs(3), owner.drain(&stop))
                    .await
                    .expect("lost driver must not block shutdown");
                assert!(!req.response_committed.await.expect("fail closed"));
                assert!(commit.is_closed());
            } else {
                tx.try_send(HarnessStreamEvent::TurnIdleWarningCleared)
                    .expect("fill");
                commit.send(false).expect("driver receipt");
                // 先等待失败回执，模拟此时无法读取事件的 SessionActor。
                assert!(
                    !tokio::time::timeout(Duration::from_secs(1), req.response_committed)
                        .await
                        .expect("receipt blocked by full queue")
                        .expect("receipt")
                );
                match end {
                    End::Closed => rx.close(),
                    End::Stop => stop.cancel(),
                    End::Resume => assert!(matches!(
                        rx.try_recv(),
                        Ok(HarnessStreamEvent::TurnIdleWarningCleared)
                    )),
                    End::LostDriver => unreachable!(),
                }
                tokio::time::timeout(Duration::from_secs(1), owner.drain(&stop))
                    .await
                    .expect("all receipts drained");
            }
            assert!(target().is_none());
            if matches!(end, End::Resume | End::LostDriver) {
                assert!(
                    matches!(rx.try_recv(), Ok(HarnessStreamEvent::PermissionCancelled { approval_id }) if approval_id == "approval")
                );
            } else {
                assert!(matches!(
                    rx.try_recv(),
                    Ok(HarnessStreamEvent::TurnIdleWarningCleared)
                ));
            }
            assert!(rx.is_empty());
        }
    }

    #[test]
    fn converts_questions_and_decisions_losslessly() {
        let qs = vec![DriverElicitationQuestion {
            id: "q1".to_owned(),
            short_stem: Some("Stem".to_owned()),
            prompt: "Choose".to_owned(),
            multi_select: true,
            options: vec![DriverElicitationOption {
                id: "o1".to_owned(),
                label: "One".to_owned(),
                description: None,
                recommended: true,
                raw_json_value: None,
                raw_label: None,
            }],
            is_free_text_only: false,
            is_other: false,
        }];
        let wire = driver_questions_to_wire(&qs);
        assert_eq!(wire.len(), 1);
        assert_eq!(wire[0].options[0].id, "o1");

        assert_eq!(
            harness_decision_to_driver(HarnessElicitationDecision::Cancelled),
            DriverElicitationDecision::Cancelled
        );
    }
}
