use super::{AccessScope, ClientKind, Connected, PROTOCOL_VERSION, WelcomeFrame, local};
use crate::state::{Intent, State};
use auriga_protocol::{
    CommandOutcome, ContractErrorCategory, DisconnectReason, ServerFrame, StreamLaggedNotice,
    SubscriptionTarget, TimelineEventStamp, TimelineGeneration, WatchState, WatchTopic,
    codec::encode_frame_bytes,
};
use std::{
    num::NonZeroU64,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

#[test]
fn invalid_welcome() {
    let welcome = WelcomeFrame {
        node_id: "a".into(),
        protocol_version: PROTOCOL_VERSION,
        product_version: String::new(),
        granted_scope: AccessScope::RemoteClient,
        accepted_features: vec![],
    };
    let verify = |w| Connected::verify((), w, ClientKind::RemoteSessionClient, Some("a"));
    assert!(verify(welcome.clone()).is_ok());
    assert!(
        verify(WelcomeFrame {
            node_id: "b".into(),
            ..welcome.clone()
        })
        .is_err()
    );
    assert!(
        verify(WelcomeFrame {
            protocol_version: 0,
            ..welcome.clone()
        })
        .is_err()
    );
    assert!(
        verify(WelcomeFrame {
            granted_scope: AccessScope::LocalOwner,
            ..welcome
        })
        .is_err()
    );
}

#[test]
fn fragments() {
    let frame = ServerFrame::Goodbye {
        reason: DisconnectReason::HostShutdown,
    };
    let bytes = encode_frame_bytes(&frame).expect("fixture");
    let stop = AtomicBool::new(false);
    let parse = |input: &[u8], cancel, slow| {
        let mut bytes = input.iter();
        let end = Instant::now()
            + if slow {
                Duration::from_millis(10)
            } else {
                Duration::from_secs(2)
            };
        local::read_frame(
            |buf, _| {
                if slow {
                    std::thread::sleep(Duration::from_millis(4));
                }
                if cancel {
                    stop.store(true, Ordering::Release);
                }
                if let Some(byte) = bytes.next() {
                    buf[0] = *byte;
                    Ok(Some(1))
                } else {
                    Ok(Some(0))
                }
            },
            end,
            end,
            &stop,
        )
    };
    assert_eq!(parse(&bytes, false, false), Ok(Some(frame)));
    for bad in [
        &bytes[..bytes.len() - 1],
        &[0; 4],
        &[255; 4],
        &[0, 0, 0, 1, 255],
    ] {
        assert!(parse(bad, false, false).is_err());
    }
    assert!(parse(&bytes, false, true).is_err());
    assert!(parse(&bytes, true, false).is_err());
}

#[test]
fn interleaved() {
    let mut state = State::default();
    let result = |id: &str| ServerFrame::CommandResult {
        request_id: id.into(),
        outcome: CommandOutcome::Err {
            category: ContractErrorCategory::InvalidRequest,
            message: String::new(),
        },
    };
    state.requests.extend(["1".to_owned(), "2".to_owned()]);
    let watch = || {
        Intent::new(SubscriptionTarget::Watch {
            topic: WatchTopic::SessionsSummary,
        })
    };
    state.active.insert("good".into(), watch());
    assert_eq!(state.route(&result("2")), Ok(true));
    for category in [
        ContractErrorCategory::Unauthorized,
        ContractErrorCategory::InvalidRequest,
    ] {
        state.active.insert("bad".into(), watch());
        assert_eq!(
            state.route(&ServerFrame::SubscriptionRejected {
                subscription_id: "bad".into(),
                category,
                message: String::new()
            }),
            Ok(true)
        );
        assert!(!state.active.contains_key("bad"));
    }
    let update = ServerFrame::WatchUpdate {
        subscription_id: "good".into(),
        revision: 2,
        state: WatchState::SessionsSummary(vec![]),
    };
    assert_eq!(state.route(&update), Ok(true));
    assert_eq!(state.route(&update), Ok(false));
    assert_eq!(state.route(&result("2")), Ok(false));
    assert_eq!(state.route(&result("3")), Ok(false));
    assert_eq!(state.route(&result("1")), Ok(true));
    assert!(state.requests.is_empty());
}

#[test]
fn cursor() {
    let mut state = State::default();
    let g = TimelineGeneration::new(1, 1);
    let h = TimelineGeneration::new(1, 2);
    let stamp = |generation, n| {
        TimelineEventStamp::try_new_anchor(generation, NonZeroU64::new(n).expect("nonzero"))
            .expect("stamp")
    };
    let id = "s";
    state.active.insert(
        id.into(),
        Intent::new(SubscriptionTarget::CursorStream {
            stream_id: id.into(),
            resume_cursor: None,
        }),
    );
    let delta = |generation, n| ServerFrame::StreamDelta {
        subscription_id: id.into(),
        frame: auriga_protocol::CursorStreamFrame {
            stream_id: id.into(),
            stamp: stamp(generation, n),
            merge_mode: auriga_protocol::DeltaMergeMode::Append,
            coalesced: false,
            delta: serde_json::from_str(
                r#"{"itemKey":"k","kind":"assistant_message","turnIndex":0,"isComplete":false}"#,
            )
            .expect("delta"),
        },
    };
    for (n, expected) in [(2, true), (5, true), (5, false), (3, false), (9, true)] {
        assert_eq!(state.route(&delta(g, n)), Ok(expected));
    }
    let i = state.active.get_mut(id).expect("intent");
    assert!(!i.applied(stamp(g, 4)));
    assert!(i.applied(stamp(g, 5)));
    let mut resumed = Intent::new(i.target.clone());
    assert_eq!(resumed.accept(&delta(g, 5)), Ok(false));
    assert_eq!(resumed.accept(&delta(g, 9)), Ok(true));
    assert_eq!(
        state.route(&ServerFrame::StreamReset {
            subscription_id: id.into(),
            generation: h
        }),
        Ok(true)
    );
    assert!(
        !state
            .active
            .get_mut(id)
            .expect("intent")
            .applied(stamp(g, 9))
    );
    assert_eq!(state.route(&delta(h, 1)), Ok(true));
    assert_eq!(state.route(&delta(g, 10)), Ok(false));
    assert_eq!(
        state.route(&ServerFrame::StreamLagged {
            subscription_id: id.into(),
            notice: StreamLaggedNotice {
                generation: h,
                watermark_event_seq: 100
            }
        }),
        Ok(true)
    );
    assert!(state.active.is_empty());
}
