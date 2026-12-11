//! 协议中立的反向权限审批与结构化提问归一化转换及并发取消守卫辅助。

use std::time::Duration;

use auriga_contract::{ElicitationOptionWire, ElicitationQuestionWire};
use auriga_control_plane::ports::harness::{HarnessElicitationDecision, HarnessStreamEvent};
use auriga_harness_driver::{
    DriverElicitationAnswer, DriverElicitationDecision, DriverElicitationQuestion,
};
use tokio::sync::{mpsc, oneshot, watch};
use tokio_util::sync::CancellationToken;

/// 将驱动层归一化提问子题集合转换为上行契约 [`ElicitationQuestionWire`] 列表。
#[must_use]
pub fn driver_questions_to_wire(
    questions: &[DriverElicitationQuestion],
) -> Vec<ElicitationQuestionWire> {
    questions
        .iter()
        .map(|q| ElicitationQuestionWire {
            id: q.id.clone(),
            short_stem: q.short_stem.clone(),
            prompt: q.prompt.clone(),
            multi_select: q.multi_select,
            options: q
                .options
                .iter()
                .map(|opt| ElicitationOptionWire {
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

/// 在转发子 Agent 审批/提问之前，等待子 Agent 委派事件发布就绪（超时或通道失效返回 `false`）。
pub(crate) async fn wait_subagent_publication_ready(
    published: Option<watch::Receiver<bool>>,
    timeout: Duration,
    cancellation: &CancellationToken,
) -> bool {
    let Some(mut published) = published else {
        return false;
    };
    tokio::select! {
        biased;
        () = cancellation.cancelled() => false,
        res = tokio::time::timeout(timeout, published.wait_for(|sent| *sent)) => {
            res.is_ok_and(|inner| inner.is_ok())
        }
    }
}

/// 并发监听取消信号向上行事件通道发送反向请求事件，并等待控制面回复（通道关闭/取消返回 `None`）。
#[allow(dead_code)]
pub(crate) async fn forward_reverse_request_with_cancel<R>(
    events_tx: &mpsc::Sender<HarnessStreamEvent>,
    event: HarnessStreamEvent,
    resp_rx: oneshot::Receiver<R>,
    cancellation: &CancellationToken,
) -> Option<R> {
    let sent = tokio::select! {
        biased;
        () = cancellation.cancelled() => return None,
        res = events_tx.send(event) => res.is_ok(),
    };
    if !sent {
        return None;
    }
    tokio::select! {
        biased;
        () = cancellation.cancelled() => None,
        res = resp_rx => res.ok(),
    }
}

#[cfg(test)]
mod tests {
    use auriga_harness_driver::DriverElicitationOption;

    use super::*;

    #[tokio::test]
    async fn forward_reverse_request_respects_cancellation_and_publication_wait() {
        let (tx, mut rx) = mpsc::channel(4);
        let (resp_tx, resp_rx) = oneshot::channel::<u32>();
        let cancel = CancellationToken::new();

        let (pub_tx, pub_rx) = watch::channel(false);
        let wait_fut =
            wait_subagent_publication_ready(Some(pub_rx), Duration::from_secs(1), &cancel);
        let _ = pub_tx.send(true);
        assert!(wait_fut.await);

        let send_task = tokio::spawn({
            let cancel = cancel.clone();
            async move {
                forward_reverse_request_with_cancel(
                    &tx,
                    HarnessStreamEvent::TurnIdleWarningCleared,
                    resp_rx,
                    &cancel,
                )
                .await
            }
        });
        let _ = rx.recv().await.expect("event received");
        cancel.cancel();
        drop(resp_tx);
        assert_eq!(send_task.await.expect("join"), None);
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
