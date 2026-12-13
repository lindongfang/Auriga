use auriga_harness_api::{
    HarnessPermissionDecision, HarnessPermissionOption, HarnessPermissionRequest,
    HarnessStreamEvent, mpsc, oneshot,
};
#[test]
fn selecting_an_option_does_not_confirm_native_delivery() {
    let raw = r#"{"optionId":42,"extension":{"opaque":9007199254740993}}"#;
    for result in [true, false] {
        let (send, mut receive) = mpsc::channel(1);
        let (responder, mut decision) = oneshot::channel();
        let (commit, response_committed) = oneshot::channel();
        let option = HarnessPermissionOption {
            option_id: "42".into(),
            option_id_raw_json: "42".into(),
            label: None,
            kind: None,
            raw_json: raw.into(),
        };
        let request = HarnessPermissionRequest {
            approval_id: "approval".into(),
            subagent_session_id: None,
            tool_call_id: "call".into(),
            tool_name: "example".into(),
            options: vec![option],
            responder,
            response_committed,
        };
        let event = HarnessStreamEvent::PermissionRequested(request);
        assert!(!format!("{event:?}").contains("opaque"));
        send.try_send(event).expect("send");
        let HarnessStreamEvent::PermissionRequested(mut request) =
            receive.try_recv().expect("event")
        else {
            panic!("expected permission")
        };
        assert_eq!(request.options[0].raw_json, raw);
        request
            .responder
            .send(HarnessPermissionDecision::Selected {
                option_id_raw_json: request.options[0].option_id_raw_json.clone(),
            })
            .expect("reply");
        assert_eq!(
            decision.try_recv(),
            Ok(HarnessPermissionDecision::Selected {
                option_id_raw_json: "42".into()
            })
        );
        assert_eq!(
            request.response_committed.try_recv(),
            Err(oneshot::error::TryRecvError::Empty)
        );
        commit.send(result).expect("confirm");
        assert_eq!(request.response_committed.try_recv(), Ok(result));
    }
}
