//! Parameterized standard protocol fixtures. These are not real Harness compatibility evidence.
mod approval_owner_data;
mod child_history;
mod discovery;
mod message_id;
mod permission_subject;
mod request_lifetime;
use super::test_support::*;
use super::*;
use serde_json::{Value, json};
use std::time::Duration;
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader, DuplexStream, ReadHalf, WriteHalf},
    time::{Instant, timeout},
};
type Client = TestClient;
type Peer = (BufReader<ReadHalf<DuplexStream>>, WriteHalf<DuplexStream>);
fn deadline() -> Instant {
    Instant::now() + Duration::from_secs(2)
}
fn pair() -> (Client, Peer) {
    let (a, b) = tokio::io::duplex(128 * 1024);
    let (ar, aw) = tokio::io::split(a);
    let (br, bw) = tokio::io::split(b);
    (TestClient::new(ar, aw), (BufReader::new(br), bw))
}
async fn sent(peer: &mut Peer) -> Value {
    let mut line = String::new();
    timeout(Duration::from_secs(2), peer.0.read_line(&mut line))
        .await
        .expect("bounded")
        .expect("read");
    serde_json::from_str(&line).expect("JSON")
}
async fn feed(peer: &mut Peer, value: Value) {
    let mut b = serde_json::to_vec(&value).expect("encode");
    b.push(b'\n');
    timeout(Duration::from_secs(2), peer.1.write_all(&b))
        .await
        .expect("bounded")
        .expect("write");
}
fn init_result(v: Version) -> Value {
    match v {
        Version::V1 => {
            json!({"protocolVersion":1,"agentInfo":{"name":"fixture","version":"fixed"},"agentCapabilities":{"sessionCapabilities":{"resume":{},"close":{}},"promptCapabilities":{"image":true}}})
        }
        Version::V2 => {
            json!({"protocolVersion":2,"info":{"name":"fixture","version":"fixed"},"capabilities":{"session":{"prompt":{"image":{}}}}})
        }
    }
}
async fn ready(offer: Version, selected: Version) -> (Client, Peer) {
    let (mut c, mut p) = pair();
    let id = c.initialize(offer, deadline()).await.expect("initialize");
    let request = sent(&mut p).await;
    assert_eq!(request["params"]["protocolVersion"], offer.number());
    assert_eq!(
        request["params"].get("clientInfo").is_some(),
        offer == Version::V1
    );
    assert_eq!(
        request["params"].get("info").is_some(),
        offer == Version::V2
    );
    feed(
        &mut p,
        json!({"jsonrpc":"2.0","id":id.json(),"result":init_result(selected)}),
    )
    .await;
    assert!(matches!(
        c.next(deadline()).await.expect("init response"),
        Incoming::Response {
            response: Response::Initialized(_),
            ..
        }
    ));
    assert_eq!(c.strategy().expect("strategy").version(), selected);
    (c, p)
}
#[tokio::test]
async fn selected_version_bootstrap_once_and_capability_gates() {
    for (offer, selected) in [
        (Version::V1, Version::V1),
        (Version::V2, Version::V2),
        (Version::V2, Version::V1),
    ] {
        let (c, mut p) = ready(offer, selected).await;
        assert_eq!(
            c.initialize(offer, deadline()).await.expect_err("once"),
            AcpError::AlreadyInitialized
        );
        let strategy = c.strategy().expect("strategy");
        let session = parse_session(&json!("s")).expect("id");
        assert!(strategy.prompt(session.clone(), &json!([])).is_ok());
        assert_eq!(
            strategy
                .prompt(
                    session.clone(),
                    &json!([{ "type":"future","data":"do not flatten" }])
                )
                .is_ok(),
            selected == Version::V2
        );
        assert!(
            strategy
                .prompt(
                    session,
                    &json!([{"type":"audio","data":"AA","mimeType":"audio/wav"}])
                )
                .is_err()
        );
        c.shutdown(deadline()).await.expect("close");
        assert!(c.is_closed());
        let mut eof = String::new();
        assert_eq!(
            timeout(Duration::from_secs(1), p.0.read_line(&mut eof))
                .await
                .expect("bounded EOF")
                .expect("EOF"),
            0
        );
    }
}
#[tokio::test]
async fn bootstrap_rejects_unknown_above_offer_bad_id_shape_and_no_common_version() {
    for result in [
        json!({"protocolVersion":3}),
        json!({"protocolVersion":2,"info":null}),
        json!({"protocolVersion":2,"info":{"name":"missing version"}}),
    ] {
        let (mut c, mut p) = pair();
        let id = c.initialize(Version::V2, deadline()).await.expect("init");
        sent(&mut p).await;
        feed(
            &mut p,
            json!({"jsonrpc":"2.0","id":id.json(),"result":result}),
        )
        .await;
        assert!(c.next(deadline()).await.is_err());
        assert!(c.is_closed());
        assert_eq!(
            c.initialize(Version::V1, deadline())
                .await
                .expect_err("never reinit"),
            AcpError::AlreadyInitialized
        );
    }
    let (mut c, mut p) = pair();
    let id = c.initialize(Version::V1, deadline()).await.expect("init");
    sent(&mut p).await;
    feed(
        &mut p,
        json!({"jsonrpc":"2.0","id":id.json(),"result":init_result(Version::V2)}),
    )
    .await;
    assert_eq!(
        c.next(deadline()).await.expect_err("above offer"),
        AcpError::IncompatibleVersion
    );
    let (mut c, mut p) = pair();
    c.initialize(Version::V2, deadline()).await.expect("init");
    sent(&mut p).await;
    feed(
        &mut p,
        json!({"jsonrpc":"2.0","id":99,"result":init_result(Version::V1)}),
    )
    .await;
    assert_eq!(
        c.next(deadline()).await.expect_err("mismatch"),
        AcpError::UnmatchedResponse
    );
    let (mut c, mut p) = pair();
    let id = c.initialize(Version::V2, deadline()).await.expect("init");
    sent(&mut p).await;
    feed(&mut p,json!({"jsonrpc":"2.0","id":id.json(),"error":{"code":-32022,"message":"private peer diagnostic"}})).await;
    assert!(matches!(
        c.next(deadline()).await.expect("remote fact"),
        Incoming::Response {
            response: Response::RemoteError {
                code: -32022,
                occupied: false,
                scope_changed: false,
                not_found: false,
            },
            ..
        }
    ));
    assert!(c.is_closed());
}
#[tokio::test]
async fn prompt_insertion_and_cancel_are_not_completion() {
    for v in [Version::V1, Version::V2] {
        let (mut c, mut p) = ready(v, v).await;
        let session = parse_session(&json!("s")).expect("id");
        let request = c
            .strategy()
            .expect("strategy")
            .prompt(
                session.clone(),
                &json!([{"type":"text","text":"synthetic","_meta":{"future":[1,true]}}]),
            )
            .expect("prompt");
        let id = c.request(request, deadline()).await.expect("write");
        let sent = sent(&mut p).await;
        assert_eq!(
            sent["params"]["prompt"][0]["_meta"]["future"],
            json!([1, true])
        );
        c.cancel(&session, deadline()).await.expect("cancel");
        let cancel = super::tests::sent(&mut p).await;
        assert!(cancel.get("id").is_none());
        assert_eq!(c.pending_count(), 1);
        let result = match v {
            Version::V1 => json!({"stopReason":"cancelled","future":{"x":1}}),
            Version::V2 => json!({"messageId":"msg1","future":{"x":1}}),
        };
        feed(
            &mut p,
            json!({"jsonrpc":"2.0","id":id.json(),"result":result}),
        )
        .await;
        match c.next(deadline()).await.expect("response") {
            Incoming::Response {
                response: Response::Prompt(result),
                ..
            } => assert!(matches!(
                (v, result),
                (Version::V1, PromptResult::Completed { .. })
                    | (Version::V2, PromptResult::Inserted { .. })
            )),
            _ => panic!("prompt response"),
        }
        if v == Version::V2 {
            feed(&mut p,json!({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s","update":{"sessionUpdate":"state_update","state":"idle","stopReason":"cancelled"}}})).await;
            assert!(matches!(
                c.next(deadline()).await.expect("idle"),
                Incoming::Update {
                    event: SessionEvent::State { .. },
                    origin: UpdateOrigin::Live,
                    ..
                }
            ));
        }
    }
}
#[tokio::test]
async fn resume_without_replay_requires_v2_snapshot_and_marks_boundary() {
    for v in [Version::V1, Version::V2] {
        let (mut c, mut p) = ready(v, v).await;
        let s = parse_session(&json!("original")).expect("id");
        let r = c
            .strategy()
            .expect("strategy")
            .resume(s, "C:/fixture")
            .expect("resume");
        let id = c.request(r, deadline()).await.expect("send");
        let msg = sent(&mut p).await;
        assert!(msg["params"].get("replayFrom").is_none());
        assert_eq!(msg["method"], "session/resume");
        if v == Version::V2 {
            feed(&mut p,json!({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"original","update":{"sessionUpdate":"state_update","state":"idle"}}})).await;
            assert!(matches!(
                c.next(deadline()).await.expect("snapshot"),
                Incoming::Update {
                    origin: UpdateOrigin::DuringResume,
                    ..
                }
            ));
        }
        feed(&mut p, json!({"jsonrpc":"2.0","id":id.json(),"result":{}})).await;
        assert!(matches!(
            c.next(deadline()).await.expect("resumed"),
            Incoming::Response {
                response: Response::Resumed { .. },
                ..
            }
        ));
    }
    let (mut c, mut p) = ready(Version::V2, Version::V2).await;
    let r = c
        .strategy()
        .expect("strategy")
        .resume(parse_session(&json!("s")).expect("id"), "C:/fixture")
        .expect("request");
    let id = c.request(r, deadline()).await.expect("send");
    sent(&mut p).await;
    feed(&mut p, json!({"jsonrpc":"2.0","id":id.json(),"result":{}})).await;
    assert_eq!(
        c.next(deadline()).await.expect_err("missing snapshot"),
        AcpError::MissingSnapshot
    );
}

fn permission(v: Version, id: &Value) -> Value {
    let mut params = json!({"sessionId":"s","options":[{"optionId":"allow","name":"synthetic allow","kind":"allow_once"},{"optionId":"reject","name":"synthetic reject","kind":"reject_once"}],"future":{"scope":[{"x":true}]}});
    match v {
        Version::V1 => params["toolCall"] = json!({"toolCallId":"tool1"}),
        Version::V2 => {
            params["title"] = json!("synthetic");
            params["subject"] = json!({"type":"tool_call","toolCall":{"toolCallId":"tool1"}});
        }
    }
    json!({"jsonrpc":"2.0","id":id,"method":"session/request_permission","params":params})
}
#[tokio::test]
async fn permission_original_advertisement_typed_ids_once_and_fail_closed() {
    for v in [Version::V1, Version::V2] {
        let (mut c, mut p) = ready(v, v).await;
        for id in [json!(1), json!("1")] {
            feed(&mut p, permission(v, &id)).await;
            let Incoming::Permission(mut request) = c.next(deadline()).await.expect("permission")
            else {
                panic!("permission")
            };
            assert_eq!(
                request
                    .tool
                    .as_ref()
                    .expect("reference without rawInput")
                    .as_str(),
                "tool1"
            );
            let raw = request.raw.bytes().to_vec();
            assert!(json_fields(&request.raw)["params"]["future"].is_object());
            let option = parse_option(&json!("forged")).expect("id");
            request.options.push(PermissionChoice {
                id: option.clone(),
                kind: "allow_once".into(),
                raw: raw_value(&json!({"optionId":"forged","kind":"allow_once"})),
            });
            assert_eq!(
                c.permission_response(&request, Some(&option), deadline())
                    .await
                    .expect_err("must reparse original"),
                AcpError::InvalidOption
            );
            let allow = parse_option(&json!("allow")).expect("id");
            c.permission_response(&request, Some(&allow), deadline())
                .await
                .expect("response");
            let response = sent(&mut p).await;
            assert_eq!(response["id"], id);
            assert_eq!(response["result"]["outcome"]["optionId"], "allow");
            assert_eq!(request.raw.bytes(), raw);
            assert_eq!(
                c.permission_response(&request, Some(&allow), deadline())
                    .await
                    .expect_err("spent"),
                AcpError::UnmatchedResponse
            );
        }
        feed(&mut p, permission(v, &json!(1))).await;
        assert!(c.next(deadline()).await.is_err());
        assert!(c.is_closed());
    }
}
#[tokio::test]
async fn unknown_permission_options_and_subjects_preserve_manual_original_selection() {
    for v in [Version::V1, Version::V2] {
        let (mut c, mut p) = ready(v, v).await;
        let mut frame = permission(v, &json!("unknown"));
        frame["params"]["options"][0]["kind"] = json!("future_allow");
        if v == Version::V2 {
            frame["params"]["subject"] = json!({"type":"future","payload":{"x":[1,2]}});
        }
        feed(&mut p, frame).await;
        let Incoming::Permission(request) = c.next(deadline()).await.expect("request") else {
            panic!("permission")
        };
        assert!(!request.options[0].supported());
        c.permission_response(&request, Some(&request.options[0].id), deadline())
            .await
            .expect("manual original advertised choice");
        assert_eq!(
            sent(&mut p).await["result"]["outcome"]["outcome"],
            "selected"
        );
    }
}
#[tokio::test]
async fn raw_unknown_deep_structure_and_extensions_survive() {
    for v in [Version::V1, Version::V2] {
        let (mut c, mut p) = ready(v, v).await;
        let mut nested = json!({"unknown":"exact structure"});
        for _ in 0..12 {
            nested = json!({"a":[nested]});
        }
        let frame = json!({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s","update":{"sessionUpdate":"future_update","data":nested}},"_meta":{"x":1}});
        let expected = serde_json::to_vec(&frame).expect("bytes");
        feed(&mut p, frame.clone()).await;
        let Incoming::Update {
            raw,
            event: SessionEvent::Other { .. },
            ..
        } = c.next(deadline()).await.expect("unknown preserved")
        else {
            panic!("unknown")
        };
        assert_eq!(raw.bytes(), expected);
        assert_eq!(json_fields(&raw)["params"], frame["params"]);
        assert!(!format!("{raw:?}").contains("exact structure"));
        feed(
            &mut p,
            json!({"jsonrpc":"2.0","id":"unsupported","method":"future/method"}),
        )
        .await;
        let Incoming::UnsupportedRequest(id) = c.next(deadline()).await.expect("unsupported")
        else {
            panic!("unsupported")
        };
        c.reject_unsupported(id.id(), deadline())
            .await
            .expect("reject");
        assert_eq!(sent(&mut p).await["error"]["code"], -32601);
    }
}
#[tokio::test]
async fn pending_out_of_order_no_retransmission_duplicate_response_and_deadline() {
    let (mut c, mut p) = ready(Version::V2, Version::V2).await;
    let first = c
        .request(
            c.strategy()
                .expect("strategy")
                .new_session("C:/a")
                .expect("new"),
            deadline(),
        )
        .await
        .expect("first");
    let second = c
        .request(
            c.strategy()
                .expect("strategy")
                .new_session("C:/b")
                .expect("new"),
            deadline(),
        )
        .await
        .expect("second");
    sent(&mut p).await;
    sent(&mut p).await;
    for id in [&second, &first] {
        feed(
            &mut p,
            json!({"jsonrpc":"2.0","id":id.json(),"result":{"sessionId":"s"}}),
        )
        .await;
        let Incoming::Response { id: actual, .. } = c.next(deadline()).await.expect("response")
        else {
            panic!("response")
        };
        assert_eq!(&actual, id);
    }
    feed(
        &mut p,
        json!({"jsonrpc":"2.0","id":first.json(),"result":{"sessionId":"s"}}),
    )
    .await;
    assert_eq!(
        c.next(deadline()).await.expect_err("duplicate"),
        AcpError::UnmatchedResponse
    );
    let (mut c, mut p) = ready(Version::V1, Version::V1).await;
    let req = c
        .strategy()
        .expect("strategy")
        .new_session("C:/a")
        .expect("request");
    c.request(req, Instant::now() + Duration::from_millis(20))
        .await
        .expect("write");
    sent(&mut p).await;
    assert_eq!(
        c.next(deadline()).await.expect_err("no automatic retry"),
        AcpError::Deadline
    );
    assert!(c.is_closed());
    assert_eq!(c.pending_count(), 0);
    assert_eq!(
        c.initialize(Version::V1, deadline())
            .await
            .expect_err("no retry"),
        AcpError::AlreadyInitialized
    );
}
#[tokio::test]
async fn cancellation_safe_partial_read_and_poisoned_partial_write() {
    let (mut c, mut p) = pair();
    let id = c.initialize(Version::V1, deadline()).await.expect("init");
    sent(&mut p).await;
    let bytes = serde_json::to_vec(
        &json!({"jsonrpc":"2.0","id":id.json(),"result":init_result(Version::V1)}),
    )
    .expect("encode");
    p.1.write_all(&bytes[..8]).await.expect("partial");
    assert!(
        timeout(Duration::from_millis(5), c.next(deadline()))
            .await
            .is_err()
    );
    p.1.write_all(&bytes[8..]).await.expect("rest");
    p.1.write_all(b"\n").await.expect("newline");
    assert!(matches!(
        c.next(deadline())
            .await
            .expect("complete after cancelled read"),
        Incoming::Response {
            response: Response::Initialized(_),
            ..
        }
    ));
    let (stream, _peer) = tokio::io::duplex(1);
    let (reader, writer) = tokio::io::split(stream);
    let c = TestClient::new(reader, writer);
    assert!(
        timeout(
            Duration::from_millis(5),
            c.initialize(Version::V1, deadline())
        )
        .await
        .is_err()
    );
    assert!(c.is_closed());
    assert_eq!(
        c.initialize(Version::V1, deadline())
            .await
            .expect_err("unknown write never retry"),
        AcpError::AlreadyInitialized
    );
    assert!(
        c.shutdown(Instant::now() + Duration::from_millis(10))
            .await
            .is_ok()
    );
}
#[tokio::test]
async fn strict_envelope_depth_duplicates_fractional_ids_and_capacities() {
    for bytes in [
        br#"{"jsonrpc":"2.0","id":1,"id":1,"result":{}}"#.as_slice(),
        br#"{"jsonrpc":"2.0","id":1.5,"result":{}}"#.as_slice(),
        br#"{"jsonrpc":"2.0","id":1,"result":{},"error":{}}"#.as_slice(),
    ] {
        let (mut c, mut p) = pair();
        c.initialize(Version::V1, deadline()).await.expect("init");
        sent(&mut p).await;
        p.1.write_all(bytes).await.expect("malformed");
        p.1.write_all(b"\n").await.expect("newline");
        assert!(c.next(deadline()).await.is_err());
        assert!(c.is_closed());
    }
    assert_ne!(
        parse_rpc(&json!(1)).expect("numeric"),
        parse_rpc(&json!("1")).expect("string")
    );
    assert!(parse_rpc(&json!("x".repeat(1025))).is_err());
    let (c, mut p) = ready(Version::V1, Version::V1).await;
    for _ in 0..64 {
        let r = c
            .strategy()
            .expect("strategy")
            .new_session("C:/fixture")
            .expect("request");
        c.request(r, deadline()).await.expect("capacity slot");
        sent(&mut p).await;
    }
    let r = c
        .strategy()
        .expect("strategy")
        .new_session("C:/fixture")
        .expect("request");
    assert_eq!(
        c.request(r, deadline()).await.expect_err("bounded pending"),
        AcpError::Capacity
    );
    c.shutdown(deadline()).await.expect("close");
}

#[tokio::test]
async fn version_specific_tool_patch_semantics_do_not_collapse_null_and_omission() {
    for v in [Version::V1, Version::V2] {
        let (c, _p) = ready(v, v).await;
        let strategy = c.strategy().expect("strategy");
        assert_eq!(
            strategy.tool_name_patch(&json!({})).expect("omitted"),
            ToolNamePatch::Unchanged
        );
        assert_eq!(
            strategy
                .tool_name_patch(&json!({"name":null}))
                .expect("null"),
            if v == Version::V1 {
                ToolNamePatch::Unchanged
            } else {
                ToolNamePatch::Clear
            }
        );
        assert_eq!(
            strategy
                .tool_name_patch(&json!({"name":"updated"}))
                .expect("set"),
            ToolNamePatch::Set("updated".into())
        );
        let current = json!({"keep":1,"remove":2,"nested":{"old":true}});
        let update = json!({"_meta":{"remove":null,"nested":{"new":true}}});
        if v == Version::V2 {
            assert_eq!(
                strategy
                    .tool_metadata_patch(&current, &update)
                    .expect("patch"),
                json!({"keep":1,"nested":{"new":true}})
            );
            assert_eq!(
                strategy
                    .tool_metadata_patch(&current, &json!({"_meta":null}))
                    .expect("clear"),
                Value::Null
            );
        } else {
            assert_eq!(
                strategy
                    .tool_metadata_patch(&current, &update)
                    .expect_err("no v2 rule for v1"),
                AcpError::UnsupportedCapability
            );
        }
    }
}
#[tokio::test]
async fn command_subject_can_reference_standard_observed_tool_without_requiring_one() {
    let (mut c, mut p) = ready(Version::V2, Version::V2).await;
    let mut frame = permission(Version::V2, &json!("cmd"));
    frame["params"]["subject"] = json!({"type":"command","command":"synthetic command","cwd":"C:/fixture","toolCallId":"tool1"});
    feed(&mut p, frame).await;
    let Incoming::Permission(request) = c.next(deadline()).await.expect("command subject") else {
        panic!("permission")
    };
    assert!(request.supported_subject);
    assert_eq!(request.tool.expect("tool").as_str(), "tool1");
    let mut frame = permission(Version::V2, &json!("unassociated"));
    frame["params"]["subject"] =
        json!({"type":"command","command":"synthetic command","cwd":"C:/fixture"});
    feed(&mut p, frame).await;
    let Incoming::Permission(request) = c.next(deadline()).await.expect("unassociated") else {
        panic!("permission")
    };
    assert!(request.supported_subject);
    assert!(request.tool.is_none());
    c.permission_response(&request, Some(&request.options[0].id), deadline())
        .await
        .expect("standard command request without tool association");
}

#[tokio::test]
async fn acp_frame_byte_ceiling_exact_and_over_with_owned_writer_tasks() {
    timeout(Duration::from_secs(75), async {
        const LIMIT: usize = 32 * 1024 * 1024;
        for extra in [0usize, 1] {
            let (mut client, mut peer) = ready(Version::V2, Version::V2).await;
            let prefix = br#"{"jsonrpc":"2.0","method":"future","params":{"data":""#;
            let suffix = br#""}}"#;
            let body_len = LIMIT + extra - prefix.len() - suffix.len();
            let mut bytes = Vec::with_capacity(LIMIT + extra + 2);
            bytes.extend_from_slice(prefix);
            bytes.resize(bytes.len() + body_len, b'x');
            bytes.extend_from_slice(suffix);
            assert_eq!(bytes.len(), LIMIT + extra);
            bytes.extend_from_slice(b"\r\n");
            let mut tasks = tokio::task::JoinSet::new();
            tasks.spawn(async move { peer.1.write_all(&bytes).await });
            let result = client.next(Instant::now() + Duration::from_secs(30)).await;
            assert!(matches!(result, Ok(Incoming::UnknownNotification { .. })));
            tasks.join_next().await.unwrap().unwrap().unwrap();
        }
    })
    .await
    .expect("bounded frame fixture");
}
#[tokio::test]
async fn acp_structure_and_native_id_limits_are_explicit() {
    let mut nested = json!({"x":1});
    for _ in 0..97 {
        nested = json!({"x":nested});
    }
    let bytes = serde_json::to_vec(&nested).expect("deep");
    assert!(RawMessage::parse(bytes).is_ok());
    let many = json!({"items":vec![Value::Null;131_073]});
    assert!(RawMessage::parse(serde_json::to_vec(&many).expect("many")).is_ok());
    assert!(parse_tool(&json!("x".repeat(4097))).is_ok());
}

#[tokio::test]
async fn permission_source_cannot_cross_connections_even_for_identical_wire_ids() {
    for v in [Version::V1, Version::V2] {
        let (mut first, mut first_peer) = ready(v, v).await;
        let (mut second, mut second_peer) = ready(v, v).await;
        for peer in [&mut first_peer, &mut second_peer] {
            feed(peer, permission(v, &json!("same-id"))).await;
        }
        let Incoming::Permission(request) = first.next(deadline()).await.expect("first source")
        else {
            panic!("permission")
        };
        let Incoming::Permission(second_request) =
            second.next(deadline()).await.expect("second source")
        else {
            panic!("permission")
        };
        let allow = &request.options[0].id;
        assert_eq!(
            second
                .permission_response(&request, Some(allow), deadline())
                .await
                .expect_err("foreign source"),
            AcpError::InvalidRequestScope
        );
        second
            .permission_response(&second_request, None, deadline())
            .await
            .expect("own source cancellation");
        assert_eq!(
            sent(&mut second_peer).await["result"]["outcome"]["outcome"],
            "cancelled"
        );
        first
            .permission_response(&request, None, deadline())
            .await
            .expect("own source cancellation");
    }
}

#[tokio::test]
async fn already_elapsed_deadline_never_writes_even_when_stream_is_ready() {
    let (client, mut peer) = ready(Version::V2, Version::V2).await;
    let request = client
        .strategy()
        .expect("strategy")
        .new_session("C:/fixture")
        .expect("request");
    assert_eq!(
        client
            .request(request, Instant::now() - Duration::from_millis(1))
            .await
            .expect_err("expired before write"),
        AcpError::Deadline
    );
    assert!(!client.is_closed());
    assert_eq!(client.pending_count(), 0);
    let mut line = String::new();
    assert!(
        timeout(Duration::from_millis(10), peer.0.read_line(&mut line))
            .await
            .is_err()
    );
    assert!(line.is_empty());
    client.shutdown(deadline()).await.expect("cleanup");
}

#[tokio::test]
async fn oversized_outbound_serialization_preserves_complete_frame() {
    let (client, mut peer) = ready(Version::V2, Version::V2).await;
    let request = client
        .strategy()
        .unwrap()
        .new_session(&"x".repeat(32 * 1024 * 1024))
        .unwrap();
    let task = tokio::spawn(async move {
        let mut line = String::new();
        timeout(Duration::from_secs(30), peer.0.read_line(&mut line))
            .await
            .unwrap()
            .unwrap();
        let value: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(
            value["params"]["cwd"].as_str().unwrap().len(),
            32 * 1024 * 1024
        );
        peer
    });
    client
        .request(request, Instant::now() + Duration::from_secs(30))
        .await
        .unwrap();
    let _peer = task.await.unwrap();
    assert!(!client.is_closed());
    client.shutdown(deadline()).await.unwrap();
}
#[tokio::test]
async fn acp_r001_v1_only_five_official_stop_reasons_complete_unknown_raw_is_retained() {
    timeout(Duration::from_secs(10),async{
 for reason in ["end_turn","max_tokens","max_turn_requests","refusal","cancelled"]{let(mut client,mut peer)=ready(Version::V1,Version::V1).await;let request=client.strategy().expect("strategy").prompt(parse_session(&json!("s")).expect("id"),&json!([{"type":"text","text":"fixture"}])).expect("request");let id=client.request(request,deadline()).await.expect("send");sent(&mut peer).await;feed(&mut peer,json!({"jsonrpc":"2.0","id":id.json(),"result":{"stopReason":reason}})).await;let Incoming::Response{response:Response::Prompt(PromptResult::Completed{stop_reason}),..}=client.next(deadline()).await.expect("known completion")else{panic!("known completion")};assert_eq!(stop_reason.as_ref(),reason);assert!(!client.is_closed());}
 for reason in [json!("future_or_invalid"),json!(""),Value::Null,json!(5),json!({"future":true})]{let(mut client,mut peer)=ready(Version::V1,Version::V1).await;let request=client.strategy().expect("strategy").prompt(parse_session(&json!("s")).expect("id"),&json!([{"type":"text","text":"fixture"}])).expect("request");let id=client.request(request,deadline()).await.expect("send");sent(&mut peer).await;let frame=json!({"jsonrpc":"2.0","id":id.json(),"result":{"stopReason":reason,"unknown":{"nested":[1,true,{"source":"retained"}]}}});let expected=serde_json::to_vec(&frame).expect("raw");feed(&mut peer,frame).await;assert_eq!(client.next(deadline()).await.expect_err("unknown never Completed"),AcpError::InvalidMessage);assert!(client.is_closed());assert_eq!(client.pending_count(),0);let raw=client.take_rejected_message().expect("bounded raw retained");assert_eq!(raw.bytes(),expected);assert!(client.take_rejected_message().is_none());assert_eq!(client.next(deadline()).await.expect_err("no replay"),AcpError::Closed);let mut line=String::new();assert_eq!(timeout(Duration::from_secs(1),peer.0.read_line(&mut line)).await.unwrap().unwrap(),0);assert!(line.is_empty());}
 let(client,_peer)=ready(Version::V1,Version::V1).await;assert_eq!(client.strategy().expect("strategy").prompt_result(&json!({})).expect_err("missing reason"),AcpError::InvalidMessage);
 let(mut client,mut peer)=ready(Version::V2,Version::V2).await;feed(&mut peer,json!({"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"s","update":{"sessionUpdate":"state_update","state":"future_state","stopReason":"future_reason"}}})).await;assert!(matches!(client.next(deadline()).await.expect("raw control fact"),Incoming::Update{event:SessionEvent::State{..},..})); // No Completed variant is produced for raw v2 control state.
}).await.expect("bounded R001 regression");
}
async fn ready_with_result(version: Version, result: Value) -> (Client, Peer) {
    let (mut client, mut peer) = pair();
    let id = client.initialize(version, deadline()).await.expect("init");
    sent(&mut peer).await;
    feed(
        &mut peer,
        json!({"jsonrpc":"2.0","id":id.json(),"result":result}),
    )
    .await;
    client.next(deadline()).await.expect("selected");
    (client, peer)
}
fn without_image(version: Version) -> Value {
    match version {
        Version::V1 => json!({"protocolVersion":1,"agentCapabilities":{}}),
        Version::V2 => {
            json!({"protocolVersion":2,"info":{"name":"target","version":"fixture"},"capabilities":{"session":{}}})
        }
    }
}
#[tokio::test]
async fn acp_r002_foreign_and_stale_strategy_requests_rejected_before_registration_or_write() {
    timeout(Duration::from_secs(10), async {
        for source_version in [Version::V1, Version::V2] {
            for target_version in [Version::V1, Version::V2] {
                let (source, _source_peer) = ready(source_version, source_version).await;
                let stale = source.strategy().expect("source strategy").clone();
                let (mut target, mut target_peer) =
                    ready_with_result(target_version, without_image(target_version)).await;
                assert!(
                    !target
                        .strategy()
                        .expect("target strategy")
                        .negotiated()
                        .capabilities
                        .image
                );
                let session = parse_session(&json!("s")).expect("id");
                let request = stale
                    .prompt(
                        session.clone(),
                        &json!([{"type":"image","data":"AA","mimeType":"image/png"}]),
                    )
                    .expect("source supports image");
                assert_eq!(
                    target
                        .request(request, deadline())
                        .await
                        .expect_err("cross strategy capability bypass rejected"),
                    AcpError::InvalidRequestScope
                );
                assert_eq!(target.pending_count(), 0);
                assert!(!target.is_closed());
                let mut line = String::new();
                assert!(
                    timeout(
                        Duration::from_millis(10),
                        target_peer.0.read_line(&mut line)
                    )
                    .await
                    .is_err()
                );
                assert!(line.is_empty());
                source
                    .shutdown(deadline())
                    .await
                    .expect("old source shutdown");
                let stale_request = stale
                    .resume(session, "C:/fixture")
                    .expect("old source supported resume");
                assert_eq!(
                    target
                        .request(stale_request, deadline())
                        .await
                        .expect_err("old connection strategy cannot revive"),
                    AcpError::InvalidRequestScope
                );
                assert_eq!(target.pending_count(), 0);
                assert!(!target.is_closed());
                let legitimate = target
                    .strategy()
                    .expect("target own strategy")
                    .new_session("C:/fixture")
                    .expect("target still usable");
                let id = target
                    .request(legitimate, deadline())
                    .await
                    .expect("own request");
                assert_eq!(id, RpcId::Integer(2));
                let sent_frame = sent(&mut target_peer).await;
                assert_eq!(sent_frame["method"], "session/new");
                feed(
                    &mut target_peer,
                    json!({"jsonrpc":"2.0","id":id.json(),"result":{"sessionId":"new"}}),
                )
                .await;
                assert!(matches!(
                    target.next(deadline()).await.expect("own response"),
                    Incoming::Response {
                        response: Response::NewSession(_),
                        ..
                    }
                ));
            }
        }
    })
    .await
    .expect("bounded R002 regression");
}

#[tokio::test]
async fn child_history_offer_uses_versioned_client_metadata() {
    for version in [Version::V1, Version::V2] {
        let (client, mut peer) = pair();
        client
            .initialize(version, deadline())
            .await
            .expect("initialize");
        let request = sent(&mut peer).await;
        let capabilities = if version == Version::V1 {
            "clientCapabilities"
        } else {
            "capabilities"
        };
        assert_eq!(
            request["params"][capabilities]["_meta"]["io.github.lindongfang.acp-remote/child-history"],
            json!({"version":1})
        );
    }
}

#[tokio::test]
async fn nsi_003_occupancy_capability_and_structured_remote_error() {
    let setup_v2 = setup(Version::V2, "C:/fixture");

    // 1. Capabilities.occupancy_detection only set on explicit capability declaration.
    let (mut c_occ, mut p_occ) = pair();
    let id = c_occ
        .initialize(Version::V2, deadline())
        .await
        .expect("init");
    sent(&mut p_occ).await;
    feed(
        &mut p_occ,
        json!({
            "jsonrpc": "2.0",
            "id": id.json(),
            "result": {
                "protocolVersion": 2,
                "info": {"name": "fixture", "version": "fixed"},
                "capabilities": {
                    "occupancyDetection": true,
                    "session": {"resume": {}}
                }
            }
        }),
    )
    .await;
    c_occ.next(deadline()).await.expect("init reply");
    let strat = c_occ.strategy().expect("strategy").0.clone();
    assert!(strat.negotiated().capabilities.occupancy_detection);

    // Structured occupancy via -32042, data.occupied: true, data.reason closed enum vs generic error text.
    let session = parse_session(&json!("occ-1")).expect("sid");
    for (err_obj, expected_occupied) in [
        (json!({"code": -32042, "message": "locked"}), true),
        (
            json!({"code": -32000, "message": "x", "data": {"occupied": true}}),
            true,
        ),
        (
            json!({"code": -32000, "message": "x", "data": {"reason": "session_occupied"}}),
            true,
        ),
        (
            json!({"code": -32000, "message": "x", "data": {"reason": "busy_external"}}),
            true,
        ),
        (
            json!({"code": -32000, "message": "session occupied in text only", "data": {"reason": "other"}}),
            false,
        ),
        (json!({"code": -32004, "message": "not found"}), false),
    ] {
        let req = strat
            .load_for_execution(session.clone(), &setup_v2)
            .expect("req");
        let rid = c_occ.request(req, deadline()).await.expect("send");
        let _ = sent(&mut p_occ).await;
        feed(
            &mut p_occ,
            json!({"jsonrpc": "2.0", "id": rid.json(), "error": err_obj}),
        )
        .await;
        let Incoming::Response {
            response: Response::RemoteError { occupied, .. },
            ..
        } = c_occ.next(deadline()).await.expect("err response")
        else {
            panic!("expected RemoteError");
        };
        assert_eq!(occupied, expected_occupied, "error={err_obj}");
    }
}

#[tokio::test]
async fn nsi_003_v1_load_session_execution_route_and_strict_resume() {
    let (mut c_v1, mut p_v1) = pair();
    let id = c_v1
        .initialize(Version::V1, deadline())
        .await
        .expect("init v1");
    sent(&mut p_v1).await;
    feed(
        &mut p_v1,
        json!({
            "jsonrpc": "2.0",
            "id": id.json(),
            "result": {
                "protocolVersion": 1,
                "agentInfo": {"name": "fixture-v1", "version": "1.0"},
                "agentCapabilities": {"loadSession": true}
            }
        }),
    )
    .await;
    c_v1.next(deadline()).await.expect("v1 ack");
    let strat = c_v1.strategy().expect("strategy").0.clone();
    assert!(!strat.negotiated().capabilities.list);
    assert!(!strat.negotiated().capabilities.resume);
    assert!(strat.negotiated().capabilities.standard_replay);
    assert!(!strat.negotiated().capabilities.occupancy_detection);

    let setup_v1 = setup(Version::V1, "C:/fixture");
    let session = parse_session(&json!("v1-ext")).expect("sid");
    assert_eq!(
        strat
            .resume(session.clone(), &setup_v1)
            .expect_err("strict resume requires resume cap"),
        AcpError::UnsupportedCapability
    );
    let req = strat
        .load_for_execution(session, &setup_v1)
        .expect("V1 loadSession route");
    let rid = c_v1.request(req, deadline()).await.expect("send");
    let sent_req = sent(&mut p_v1).await;
    assert_eq!(sent_req["method"], "session/load");
    feed(
        &mut p_v1,
        json!({"jsonrpc": "2.0", "id": rid.json(), "result": {}}),
    )
    .await;
    assert!(matches!(
        c_v1.next(deadline()).await.expect("resumed"),
        Incoming::Response {
            response: Response::Resumed { .. },
            ..
        }
    ));

    // pure_memory (no loadSession, no resume) rejected cleanly.
    let (mut c_pm, mut p_pm) = pair();
    let pm_id = c_pm
        .initialize(Version::V1, deadline())
        .await
        .expect("init pm");
    sent(&mut p_pm).await;
    feed(
        &mut p_pm,
        json!({
            "jsonrpc": "2.0",
            "id": pm_id.json(),
            "result": {
                "protocolVersion": 1,
                "agentInfo": {"name": "pm", "version": "1.0"},
                "agentCapabilities": {}
            }
        }),
    )
    .await;
    c_pm.next(deadline()).await.expect("pm ack");
    let pm_strat = c_pm.strategy().expect("strat").0.clone();
    assert_eq!(
        pm_strat
            .load_for_execution(parse_session(&json!("pm-1")).expect("sid"), &setup_v1)
            .expect_err("pure_memory must reject"),
        AcpError::UnsupportedCapability
    );
}

#[tokio::test]
async fn sdl_003_delete_capability_three_states() {
    use crate::domain::native_dispatch::NativeDeleteCapability;

    // 1. V2 with capabilities.session object but no `delete` key -> Unsupported.
    let (c_v2_none, p_v2_none) = ready(Version::V2, Version::V2).await;
    let caps_none = c_v2_none.strategy().expect("v2").negotiated().capabilities;
    assert!(!caps_none.delete);
    assert!(!caps_none.delete_scope_guard);
    assert_eq!(
        caps_none.delete_capability(),
        NativeDeleteCapability::Unsupported
    );
    drop(p_v2_none.1);

    // 2. V1 & V2 with `"delete": {}` -> UnverifiedScope, Strategy::delete rejected.
    for (ver, init_payload) in [
        (
            Version::V1,
            json!({
                "protocolVersion": 1,
                "agentInfo": {"name": "pi-like", "version": "1.0"},
                "agentCapabilities": {"sessionCapabilities": {"delete": {}}}
            }),
        ),
        (
            Version::V2,
            json!({
                "protocolVersion": 2,
                "info": {"name": "codex-like", "version": "2.5"},
                "capabilities": {"session": {"delete": {}}}
            }),
        ),
    ] {
        let (mut c_unv, mut p_unv) = pair();
        let rid = c_unv.initialize(ver, deadline()).await.expect("init");
        sent(&mut p_unv).await;
        feed(
            &mut p_unv,
            json!({"jsonrpc": "2.0", "id": rid.json(), "result": init_payload}),
        )
        .await;
        c_unv.next(deadline()).await.expect("ack");
        let strat = c_unv.strategy().expect("strat").0.clone();
        assert_eq!(
            strat.negotiated().capabilities.delete_capability(),
            NativeDeleteCapability::UnverifiedScope
        );
        let sid = parse_session(&json!("s-unv")).expect("sid");
        assert_eq!(
            strat
                .delete(
                    sid,
                    &[String::from("s-unv")],
                    "digest-1",
                    ExtensionFields::empty().expect("empty"),
                )
                .expect_err("unverified scope must refuse session/delete RPC"),
            AcpError::UnsupportedCapability
        );
    }
}

#[tokio::test]
async fn sdl_003_delete_rpc_roundtrip() {
    use crate::domain::native_dispatch::NativeDeleteCapability;

    let (mut c_ok, mut p_ok) = pair();
    let rid = c_ok
        .initialize(Version::V2, deadline())
        .await
        .expect("init");
    sent(&mut p_ok).await;
    feed(
        &mut p_ok,
        json!({
            "jsonrpc": "2.0",
            "id": rid.json(),
            "result": {
                "protocolVersion": 2,
                "info": {"name": "guarded", "version": "1.0"},
                "capabilities": {"session": {"delete": {"scopeGuard": true}}}
            }
        }),
    )
    .await;
    c_ok.next(deadline()).await.expect("ack");
    let strat = c_ok.strategy().expect("strat").0.clone();
    assert_eq!(
        strat.negotiated().capabilities.delete_capability(),
        NativeDeleteCapability::VerifiedFixedScope
    );
    let sid = parse_session(&json!("s-root")).expect("sid");
    let del_req = strat
        .delete(
            sid,
            &[String::from("s-child"), String::from("s-root")],
            "sha256-fixed",
            ExtensionFields::empty().expect("empty"),
        )
        .expect("build delete req");
    let del_id = c_ok.request(del_req, deadline()).await.expect("send");
    let wire = sent(&mut p_ok).await;
    assert_eq!(wire["method"], "session/delete");
    assert_eq!(wire["params"]["sessionId"], "s-root");
    assert_eq!(
        wire["params"]["targetSessionIds"],
        json!(["s-child", "s-root"])
    );
    assert_eq!(wire["params"]["scopeDigest"], "sha256-fixed");
    feed(
        &mut p_ok,
        json!({"jsonrpc": "2.0", "id": del_id.json(), "result": {}}),
    )
    .await;
    assert!(matches!(
        c_ok.next(deadline()).await.expect("deleted"),
        Incoming::Response {
            response: Response::Deleted { .. },
            ..
        }
    ));
}

#[tokio::test]
async fn sdl_003_delete_remote_error_fields() {
    let (mut c_ok, mut p_ok) = pair();
    let rid = c_ok
        .initialize(Version::V2, deadline())
        .await
        .expect("init");
    sent(&mut p_ok).await;
    feed(
        &mut p_ok,
        json!({
            "jsonrpc": "2.0",
            "id": rid.json(),
            "result": {
                "protocolVersion": 2,
                "info": {"name": "guarded", "version": "1.0"},
                "capabilities": {"session": {"delete": {"scopeGuard": true}}}
            }
        }),
    )
    .await;
    c_ok.next(deadline()).await.expect("ack");
    let strat = c_ok.strategy().expect("strat").0.clone();
    let sid = parse_session(&json!("s-root")).expect("sid");

    for (err_obj, exp_occ, exp_scope, exp_nf) in [
        (
            json!({"code": -32043, "message": "scope expanded"}),
            false,
            true,
            false,
        ),
        (
            json!({"code": -32000, "message": "x", "data": {"scopeChanged": true}}),
            false,
            true,
            false,
        ),
        (
            json!({"code": -32004, "message": "gone"}),
            false,
            false,
            true,
        ),
        (
            json!({"code": -32602, "message": "Session not found"}),
            false,
            false,
            true,
        ),
        (
            json!({"code": -32602, "message": "invalid parameter type"}),
            false,
            false,
            false,
        ),
        (
            json!({"code": -32042, "message": "session not found", "data": {"notFound": true}}),
            true,
            false,
            false,
        ),
    ] {
        let req = strat
            .delete(
                sid.clone(),
                &[String::from("s-root")],
                "sha256-fixed",
                ExtensionFields::empty().expect("empty"),
            )
            .expect("req");
        let id = c_ok.request(req, deadline()).await.expect("send");
        let _ = sent(&mut p_ok).await;
        feed(
            &mut p_ok,
            json!({"jsonrpc": "2.0", "id": id.json(), "error": err_obj}),
        )
        .await;
        let Incoming::Response {
            response:
                Response::RemoteError {
                    occupied,
                    scope_changed,
                    not_found,
                    ..
                },
            ..
        } = c_ok.next(deadline()).await.expect("err response")
        else {
            panic!("expected RemoteError");
        };
        assert_eq!(occupied, exp_occ, "err={err_obj}");
        assert_eq!(scope_changed, exp_scope, "err={err_obj}");
        assert_eq!(not_found, exp_nf, "err={err_obj}");
    }
}
