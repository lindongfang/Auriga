//! 跟踪驱动事件端的寿命，分别验证卸载、失败事件和事件通道结束。
use super::*;

#[path = "catalog.rs"]
mod catalog;

#[derive(Clone, Copy)]
enum Disconnect {
    Unload,
    Failed,
    End,
}

async fn disconnect(rig: &mut Rig, sid: &str, reason: Disconnect, busy: bool) {
    let events = rig.sample.calls().binding.events.clone();
    if matches!(reason, Disconnect::Unload) {
        rig.host.app().unload_session(sid).await;
    } else {
        if busy {
            rig.hold_turn(sid).await;
            drop(rig.sample.calls().binding.held.take().unwrap());
        }
        let sender = events.upgrade().unwrap().lock().unwrap().take().unwrap();
        if matches!(reason, Disconnect::Failed) {
            sender
                .send(api::HarnessStreamEvent::Failed {
                    category: DriverError::InternalUnavailable,
                    message: "connection closed".into(),
                })
                .await
                .unwrap();
        }
        drop(sender);
        if busy {
            assert!(
                wait_turn_end(&mut rig.client, sid)
                    .await
                    .item_key
                    .ends_with(":error")
            );
        }
    }
    tokio::time::timeout(WAIT, async {
        while events.strong_count() != 0 {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("old driver handle was released");
    rig.client = InProcessProtocolClient::connect_local_owner(&rig.host).await;
    rig.subscribe(sid).await;
}

async fn first_rejection(rig: &mut Rig, sid: &str, scope: Scope) {
    rig.subscribe(sid).await;
    let mut watch = rig.observer().await;
    if scope == Scope::Session {
        rig.sample.calls().reject = Some(Failure::new(DriverError::CapabilityUnsupported));
        assert_eq!(
            rig.update(sid, patch("", "", &[(SHARED, "changed")])).await,
            Err(UNSUPPORTED)
        );
    } else {
        refuse_turn(rig, sid, prompt(sid, "first", Some("changed"), None), false).await;
    }
    let after = rig.check_reads(sid, &mut watch).await;
    assert_eq!(
        after
            .option_descriptors
            .iter()
            .filter(|d| d.key == SHARED)
            .count(),
        1
    );
}

fn external_first(rig: &Rig, text: &str, value: &str, blob: Option<String>) -> CommandPayload {
    let mut cmd = external(rig, Some(text), Some(value), blob);
    if let CommandPayload::ExternalSessionPrompt(q) = &mut cmd {
        q.native_session_id = "receipt:1".into();
        q.workspace_path = std::path::Path::new(&q.workspace_path)
            .join(".")
            .to_string_lossy()
            .into_owned();
    }
    cmd
}

fn attempts(rig: &Rig) -> (usize, usize, usize, usize) {
    let calls = rig.sample.calls();
    (
        calls.starts.len(),
        calls.resumes.len(),
        calls.sent.len(),
        calls.prompts.len(),
    )
}

async fn wrong_turn(rig: &mut Rig, sid: &str) {
    for value in ["base", "changed"] {
        for via_external in [false, true] {
            let blob = rig.stage("wrong").await;
            let mut cmd = if via_external {
                external_first(rig, "wrong", value, Some(blob.clone()))
            } else {
                prompt(sid, "wrong", Some(value), Some(blob.clone()))
            };
            if let CommandPayload::SessionPrompt(q) = &mut cmd {
                q.effort = Some("high".into());
            }
            rejected(&mut rig.client, cmd, INVALID).await;
            rig.release_unclaimed(&blob).await;
        }
    }
}

async fn wrong_config(rig: &mut Rig, sid: &str) {
    for value in ["base", "changed"] {
        assert_eq!(
            rig.update(sid, patch("", "", &[(SHARED, value)])).await,
            Err(INVALID)
        );
    }
}

async fn retry_legal_turn(rig: &mut Rig, sid: &str, value: &str, via_external: bool) {
    let cmd = if via_external {
        external_first(rig, "  retry\n", value, None)
    } else {
        prompt(sid, "  retry\n", Some(value), None)
    };
    let result = rig.client.send_command(cmd).await.unwrap();
    if let CommandResponse::ExternalSessionPrompt(response) = result {
        assert!(!response.newly_registered);
        assert_eq!(response.session_id, sid);
    }
    wait_retry(rig, sid).await;
    let calls = rig.sample.calls();
    assert_eq!(calls.resumes, ["receipt:1"]);
    assert_eq!(calls.binding.inputs.last().unwrap().0, "  retry\n");
    assert_eq!(
        calls
            .prompts
            .last()
            .unwrap()
            .turn_options
            .get(SHARED)
            .map(String::as_str),
        (value != "base").then_some(value)
    );
}

async fn wait_retry(rig: &mut Rig, sid: &str) {
    // 重新订阅会补发断连前的 t0:error。以本次用户消息为起点，随后第一个终态必须成功。
    tokio::time::timeout(WAIT, async {
        loop {
            let frame = rig.client.next_frame(WAIT).await.expect("user message");
            if let ServerFrame::StreamDelta { frame, .. } = frame
                && frame.stream_id == sid
                && frame.delta.kind == TimelineItemKind::UserPrompt
                && frame.delta.text_delta.as_deref() == Some("  retry\n")
            {
                break;
            }
        }
    })
    .await
    .expect("retry was published");
    let terminal = wait_turn_end(&mut rig.client, sid).await;
    assert!(
        terminal.item_key.ends_with(":turn_end"),
        "terminal={} attempts={:?}",
        terminal.item_key,
        attempts(rig)
    );
}

#[derive(Clone, Copy, PartialEq)]
enum Previous {
    Healthy,
    Refused,
    Renewed,
}

#[derive(Clone, Copy)]
enum Handshake {
    Reverse,
    Remove,
    DefaultChange,
    Same,
}

fn next_handshake(
    rig: &Rig,
    handshake: Handshake,
) -> (Option<ContractErrorCategory>, &'static str) {
    let mut fresh = api::Driver::capabilities(&rig.sample);
    let (expected_error, default) = match handshake {
        Handshake::Reverse => {
            fresh.option_descriptors.reverse();
            (Some(INVALID), "base")
        }
        Handshake::Remove => {
            fresh.option_descriptors.retain(|d| d.key != SHARED);
            (Some(UNSUPPORTED), "base")
        }
        Handshake::DefaultChange => {
            for desc in fresh
                .option_descriptors
                .iter_mut()
                .filter(|d| d.key == SHARED)
            {
                desc.default_value = Some("changed".into());
            }
            (None, "changed")
        }
        Handshake::Same => (None, "base"),
    };
    rig.sample.calls().opened_capabilities = Some(fresh);
    (expected_error, default)
}

async fn first_input_after_rebind(
    previous: Previous,
    handshake: Handshake,
    via_external: bool,
    attach: bool,
    value: &str,
) {
    let mut rig = Rig::with_scope(true, false, Some(Scope::Turn)).await;
    let sid = rig.first().await;
    if previous != Previous::Healthy {
        first_rejection(&mut rig, &sid, Scope::Turn).await;
        if previous == Previous::Renewed {
            rig.host.app().unload_session(&sid).await;
            rig.open(&sid).await.unwrap();
        }
    }
    disconnect(&mut rig, &sid, Disconnect::Unload, false).await;
    let (expected_error, default) = next_handshake(&rig, handshake);
    let before = attempts(&rig);
    let mut history = rig.history(&sid).await;
    let blob = if attach {
        Some(rig.stage("rebind").await)
    } else {
        None
    };
    let text = "  retry\n";
    let request = if via_external {
        external_first(&rig, text, value, blob.clone())
    } else {
        prompt(&sid, text, Some(value), blob.clone())
    };
    if let Some(category) = expected_error {
        rejected(&mut rig.client, request, category).await;
        if let Some(id) = &blob {
            rig.release_unclaimed(id).await;
        }
    } else {
        match (
            via_external,
            rig.client.send_command(request).await.unwrap(),
        ) {
            (true, CommandResponse::ExternalSessionPrompt(response)) => {
                assert!(!response.newly_registered);
                assert_eq!(response.session_id, sid);
            }
            (false, CommandResponse::SessionPrompt(response)) => {
                assert_eq!(response.session_id, sid);
            }
            _ => panic!("unexpected prompt result"),
        }
        wait_retry(&mut rig, &sid).await;
        history.push(text.to_owned());
        if let Some(id) = &blob {
            assert_eq!(rig.attachment_state(id), (0, 1));
        }
        let calls = rig.sample.calls();
        let sent = calls.prompts.last().unwrap();
        assert_eq!(sent.turn_options.len(), usize::from(value != default));
        assert!(sent.effort.is_none());
        assert_eq!(
            sent.turn_options.get(SHARED).map(String::as_str),
            (value != default).then_some(value)
        );
        assert_eq!(
            calls.binding.inputs.last(),
            Some(&(text.to_owned(), blob.into_iter().collect()))
        );
    }
    assert_eq!(rig.history(&sid).await, history);
    let current = rig.caps(&sid);
    let first = current.option_descriptors.iter().find(|d| d.key == SHARED);
    match handshake {
        Handshake::Remove => assert!(first.is_none()),
        Handshake::Reverse => assert_eq!(first.unwrap().scope, SessionOptionScopeWire::Session),
        _ => {
            let desc = first.unwrap();
            assert_eq!(desc.scope, SessionOptionScopeWire::Turn);
            assert_eq!(desc.default_value.as_deref(), Some(default));
        }
    }
    assert_eq!(rig.client.read_summary(&sid).await.queued_inputs, 0);
    assert_eq!(
        attempts(&rig),
        (
            before.0,
            before.1 + 1,
            before.2,
            before.3 + usize::from(expected_error.is_none())
        )
    );
    assert!(
        rig.sample
            .calls()
            .resumes
            .iter()
            .all(|native| native == "receipt:1")
    );
    rig.finish().await;
}

#[tokio::test]
async fn dbnd_r1_rebind_prechecks_options_before_effort_and_reuses_the_opened_handle() {
    for (scope, hidden, empty) in [
        (Scope::Session, false, false),
        (Scope::Turn, true, false),
        (Scope::Turn, false, false),
        (Scope::Turn, false, true),
    ] {
        let mut rig =
            Rig::configured(true, false, Some(scope), Some(api::Capability::Effort)).await;
        if empty {
            let mut old = api::Driver::capabilities(&rig.sample);
            old.option_descriptors.clear();
            rig.sample.calls().opened_capabilities = Some(old);
        }
        let sid = rig.first().await;
        if hidden {
            first_rejection(&mut rig, &sid, Scope::Turn).await;
        }
        disconnect(&mut rig, &sid, Disconnect::Unload, false).await;
        let before = attempts(&rig);
        let history = rig.history(&sid).await;
        let blob = rig.stage("effort-precheck").await;
        let request = |value| {
            let mut cmd = prompt(&sid, "  retry\n", Some(value), Some(blob.clone()));
            if let CommandPayload::SessionPrompt(params) = &mut cmd {
                params.effort = Some("high".into());
            }
            cmd
        };
        for value in [" ", "invalid"] {
            rejected(&mut rig.client, request(value), INVALID).await;
        }
        if scope == Scope::Session {
            rejected(&mut rig.client, request("base"), INVALID).await;
        }
        assert_eq!(rig.sample.calls().negotiations, 0);
        assert_eq!(attempts(&rig), before);
        assert_eq!(rig.history(&sid).await, history);
        assert_eq!(rig.attachment_state(&blob), (1, 0));
        if scope == Scope::Session {
            rig.release_unclaimed(&blob).await;
            rig.client
                .send_command(prompt(&sid, "  retry\n", None, None))
                .await
                .unwrap();
            wait_retry(&mut rig, &sid).await;
            assert!(
                rig.sample.calls().prompts.last() == Some(&api::TurnPromptOptions::default()),
                "ordinary prompt received an override"
            );
        } else {
            let mut fresh = api::Driver::capabilities(&rig.sample);
            for descriptor in fresh
                .option_descriptors
                .iter_mut()
                .filter(|d| d.key == SHARED)
            {
                descriptor.default_value = Some("changed".into());
            }
            rig.sample.calls().opened_capabilities = Some(fresh);
            rig.sample.calls().binding.effort_answer = Some(Ok(Observation::Supported));
            rig.client.send_command(request("base")).await.unwrap();
            wait_retry(&mut rig, &sid).await;
            assert_eq!(rig.attachment_state(&blob), (0, 1));
            let calls = rig.sample.calls();
            let sent = calls.prompts.last().unwrap();
            assert_eq!(sent.effort.as_deref(), Some("high"));
            assert_eq!(sent.turn_options.len(), 1);
            assert_eq!(sent.turn_options[SHARED], "base");
        }
        assert_eq!(
            attempts(&rig),
            (before.0, before.1 + 1, before.2, before.3 + 1)
        );
        rig.finish_with_probes(usize::from(scope == Scope::Turn))
            .await;
    }
}

#[tokio::test]
async fn dbnd_r1_first_input_uses_the_latest_handshake_on_every_rebind() {
    for previous in [Previous::Healthy, Previous::Refused, Previous::Renewed] {
        for handshake in [
            Handshake::Reverse,
            Handshake::Remove,
            Handshake::DefaultChange,
            Handshake::Same,
        ] {
            for via_external in [false, true] {
                for attach in [false, true] {
                    for value in ["base", "changed"] {
                        first_input_after_rebind(previous, handshake, via_external, attach, value)
                            .await;
                    }
                }
            }
        }
    }
}

#[tokio::test]
async fn dbnd_r1_scope_and_values_survive_disconnect_without_replaying_failed_keys() {
    for (reason, busy) in [
        (Disconnect::Unload, false),
        (Disconnect::Failed, true),
        (Disconnect::Failed, false),
        (Disconnect::End, true),
        (Disconnect::End, false),
    ] {
        for scope in [Scope::Session, Scope::Turn] {
            // 目录允许回合，实际目标可能先声明同名会话项。
            let mut rig = Rig::with_scope(true, false, Some(Scope::Turn)).await;
            let mut caps = api::Driver::capabilities(&rig.sample);
            if scope == Scope::Session {
                caps.option_descriptors.reverse();
            }
            rig.sample.calls().opened_capabilities = Some(caps);
            let sid = rig.first().await;
            first_rejection(&mut rig, &sid, scope).await;
            disconnect(&mut rig, &sid, reason, busy).await;
            let before = attempts(&rig);
            let history = rig.history(&sid).await;
            let saved = rig.host.app().session_hub().session_configs()[&sid].clone();
            let mut observer = InProcessProtocolClient::connect_local_owner(&rig.host).await;
            assert!(
                read_initial(&mut observer, &sid).await == rig.caps(&sid),
                "initial summary"
            );
            if scope == Scope::Session {
                wrong_turn(&mut rig, &sid).await;
            } else {
                wrong_config(&mut rig, &sid).await;
                rejected(
                    &mut rig.client,
                    prompt(&sid, "wrong", Some("invalid"), None),
                    INVALID,
                )
                .await;
            }
            assert!(
                rig.host.app().session_hub().session_configs()[&sid] == saved,
                "invalid requests changed configuration"
            );
            assert_eq!(rig.client.read_summary(&sid).await.queued_inputs, 0);
            assert_eq!(rig.history(&sid).await, history);
            assert_eq!(attempts(&rig), before);
            if scope == Scope::Turn {
                let value = if busy { "changed" } else { "base" };
                retry_legal_turn(&mut rig, &sid, value, busy).await;
                retry_legal_turn(&mut rig, &sid, if busy { "base" } else { "changed" }, !busy)
                    .await;
            } else {
                rig.open(&sid).await.unwrap();
                for value in ["base", "changed"] {
                    rig.update(&sid, patch("", "", &[(SHARED, value)]))
                        .await
                        .unwrap();
                }
                wrong_turn(&mut rig, &sid).await;
            }
            assert_eq!(rig.sample.calls().resumes, ["receipt:1"]);
            assert_eq!(rig.sample.calls().negotiations, 0);
            drop(observer);
            rig.host.shutdown().await;
            let calls = rig.sample.calls();
            assert_eq!(
                calls.closed,
                1 + usize::from(matches!(reason, Disconnect::Unload))
            );
            assert_eq!(calls.cancelled, 0);
        }
    }
}

#[tokio::test]
async fn dbnd_r1_renewed_handshake_rechecks_even_a_default_before_claim() {
    for remove in [false, true] {
        for value in ["base", "changed"] {
            let mut rig = Rig::with_scope(true, false, Some(Scope::Turn)).await;
            let sid = rig.first().await;
            first_rejection(&mut rig, &sid, Scope::Turn).await;
            disconnect(&mut rig, &sid, Disconnect::Unload, false).await;
            let before = rig.history(&sid).await;
            let mut fresh = api::Driver::capabilities(&rig.sample);
            if remove {
                fresh.option_descriptors.retain(|d| d.key != SHARED);
            } else {
                fresh.option_descriptors.reverse();
            }
            rig.sample.calls().opened_capabilities = Some(fresh);
            let blob = rig.stage("before").await;
            let cmd = prompt(
                &sid,
                "invalid after resume",
                Some(value),
                Some(blob.clone()),
            );
            rejected(
                &mut rig.client,
                cmd,
                if remove { UNSUPPORTED } else { INVALID },
            )
            .await;
            rig.release_unclaimed(&blob).await;
            assert_eq!(attempts(&rig), (1, 1, 0, 1));
            assert_eq!(rig.history(&sid).await, before);
            rig.finish().await;
        }
    }
}

#[tokio::test]
async fn dbnd_r1_rebound_turn_can_queue_and_context_drives_session_updates() {
    for scope in [Scope::Session, Scope::Turn] {
        let mut rig = Rig::with_scope(true, false, Some(scope)).await;
        let sid = rig.first().await;
        first_rejection(&mut rig, &sid, scope).await;
        disconnect(&mut rig, &sid, Disconnect::Unload, false).await;
        if scope == Scope::Session {
            for value in ["changed", "base"] {
                rig.update(&sid, patch("", "", &[(SHARED, value)]))
                    .await
                    .unwrap();
                assert_eq!(
                    rig.host.app().session_hub().session_configs()[&sid]
                        .pending_override_session_options[SHARED],
                    value
                );
                assert_eq!(attempts(&rig), (1, 0, 1, 0));
            }
            rig.update(&sid, patch("", "", &[(KEY, "changed")]))
                .await
                .unwrap();
            rig.open(&sid).await.unwrap();
            let calls = rig.sample.calls();
            assert_eq!(calls.sent.len(), 2);
            assert_eq!(calls.sent[1].session_options[SHARED], "base");
            assert_eq!(calls.sent[1].session_options[KEY], "changed");
        } else {
            rig.open(&sid).await.unwrap();
            retry_legal_turn(&mut rig, &sid, "base", false).await;
            rig.hold_turn(&sid).await;
            rig.client
                .send_command(prompt(&sid, "queued", Some("changed"), None))
                .await
                .unwrap();
            assert_eq!(rig.client.read_summary(&sid).await.queued_inputs, 1);
            rig.end_turn(&sid).await;
            assert!(
                wait_turn_end(&mut rig.client, &sid)
                    .await
                    .item_key
                    .ends_with(":turn_end")
            );
            assert_eq!(
                rig.sample.calls().prompts.last().unwrap().turn_options[SHARED],
                "changed"
            );
            assert_eq!(rig.client.read_summary(&sid).await.queued_inputs, 0);
        }
        rig.finish().await;
    }
}
