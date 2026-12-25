//! IVW-017。两图提交和执行登记分属两个提交点。只在隔离根观测，不补偿既有会话。
use super::*;
use auriga_node::test_support::control_store::{ControlStoreConfig, SqliteControlStore};
use auriga_platform::lock::DirectoryLock;
use auriga_protocol::{ClientFrame, CommandOutcome};
use auriga_transcript_store::TranscriptStoreConfig;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Entry {
    Direct,
    External,
    FirstExternal,
    Queued,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    RegistrationFailure,
    NativeRefusal,
    LostReceipt,
    Success,
}

async fn prepare(rig: &mut Rig, entry: Entry) -> Option<String> {
    let sid = match entry {
        Entry::Direct | Entry::Queued => rig.first().await,
        Entry::External | Entry::FirstExternal => {
            rig.discover().await;
            if entry == Entry::FirstExternal {
                return None;
            }
            let register = external(rig, None, None, None);
            let CommandResponse::ExternalSessionPrompt(opened) =
                rig.client.send_command(register).await.unwrap()
            else {
                panic!("external registration")
            };
            assert!(opened.newly_registered && opened.run_id.is_none());
            opened.session_id
        }
    };
    rig.subscribe(&sid).await;
    if entry == Entry::Queued {
        rig.hold_turn(&sid).await;
    }
    Some(sid)
}

fn check_store(
    store: &TranscriptStore,
    sid: &str,
    ids: &[String; 2],
    entry: Entry,
    prompts: usize,
) {
    for id in ids {
        let row = snapshot(store, id);
        if entry == Entry::FirstExternal {
            assert!(row.is_none());
            assert!(
                !auriga_transcript_store::blob_file_path(store.blobs_dir(), id)
                    .unwrap()
                    .exists()
            );
        } else {
            let row = row.unwrap();
            assert!(row.file && !row.temporary && row.references == 1);
            assert_eq!(row.root.as_deref(), Some(sid));
        }
    }
    let counts: (i64, i64, i64) = reader(store).query_row(
        r#"SELECT COUNT(DISTINCT anchor_seq),
                  COUNT(CASE WHEN instr(payload_json, '"promptStatus":"cancelled_queued"') > 0 THEN 1 END),
                  (SELECT COUNT(*) FROM session_blob_refs WHERE root_session_id=?1)
           FROM transcript_events WHERE root_session_id=?1 AND item_kind='user_prompt'"#,
        [sid], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
    ).unwrap();
    assert_eq!(
        counts,
        (
            i64::try_from(prompts).unwrap(),
            i64::from(entry == Entry::Queued),
            if entry == Entry::FirstExternal { 0 } else { 2 }
        )
    );
}

async fn exercise(entry: Entry, outcome: Outcome) {
    let mut rig = Rig::with_scope(true, false, Some(Scope::Turn)).await;
    let original = prepare(&mut rig, entry).await;
    let ids = pair(&rig, "formal").await;
    let store = Arc::clone(rig.host.transcript_store().unwrap());
    let command = match entry {
        Entry::Direct | Entry::Queued => Route::Idle.input(original.as_deref().unwrap(), &ids),
        Entry::External | Entry::FirstExternal => {
            let mut cmd = external(&rig, Some(TEXT), None, None);
            let CommandPayload::ExternalSessionPrompt(params) = &mut cmd else {
                unreachable!()
            };
            params.attachment_blob_ids = ids.to_vec();
            cmd
        }
    };
    let before = match &original {
        Some(sid) => rig.history(sid).await,
        None => Vec::new(),
    };
    let previous = attempts(&rig).3;
    let failed = outcome == Outcome::RegistrationFailure;
    let mut observe = rig.host.blob_lease_adapter().observe_submission().unwrap();
    let refused = outcome == Outcome::NativeRefusal;
    if outcome == Outcome::Success || refused {
        let mut invalid = command.clone();
        let options = match &mut invalid {
            CommandPayload::SessionPrompt(p) => &mut p.turn_options,
            CommandPayload::ExternalSessionPrompt(p) => &mut p.turn_options,
            _ => unreachable!(),
        };
        options.insert("unknown-option".into(), "bad".into());
        rejected(&mut rig.client, invalid, UNSUPPORTED).await;
        assert_eq!(attempts(&rig).3, previous);
        assert!(observe.try_recv().is_err());
        assert_eq!(rig.history(original.as_deref().unwrap()).await, before);
        for id in &ids {
            assert_eq!(rig.attachment_state(id), (1, 0));
        }
    }

    let mut sender = InProcessProtocolClient::connect_local_owner(&rig.host).await;
    let serial = ADMISSION.lock().await;
    let gate = Guard::hold(&store, Step::Committed);
    sender
        .send_raw(ClientFrame::Command {
            request_id: "ivw-017".into(),
            command: command.clone(),
        })
        .await;
    gate.reached(Step::Committed).await;
    // 首次外部登记的会话标识直到宿主完成登记才可见。
    let sid = original.unwrap_or_else(|| mapping(&rig, NATIVE).unwrap());
    claimed(&rig, &sid, &ids);
    assert_eq!(attempts(&rig).3, previous);
    assert_eq!(observe.try_recv().unwrap().decision(), Some(true));
    let admission = super::registration(&sid, failed);
    if refused {
        rig.sample.calls().binding.next_turn = NextTurn::Reject;
    }
    gate.resume();
    if outcome != Outcome::LostReceipt {
        let Some(ServerFrame::CommandResult {
            request_id,
            outcome: result,
        }) = sender.next_frame(WAIT).await
        else {
            panic!("missing command result")
        };
        assert_eq!(request_id, "ivw-017");
        if failed && entry != Entry::Queued {
            assert!(matches!(
                result,
                CommandOutcome::Err {
                    category: UNAVAILABLE,
                    ..
                }
            ));
        } else if refused {
            assert!(matches!(
                result,
                CommandOutcome::Err {
                    category: UNSUPPORTED,
                    ..
                }
            ));
        } else {
            assert!(matches!(result, CommandOutcome::Ok { .. }));
        }
    }
    if entry == Entry::Queued {
        assert_eq!(rig.client.read_summary(&sid).await.queued_inputs, 1);
        assert_eq!(admission.try_recv(), Err(mpsc::TryRecvError::Empty));
        rig.end_turn(&sid).await;
        assert!(
            wait_turn_end(&mut rig.client, &sid)
                .await
                .item_key
                .ends_with(":error")
        );
        assert_eq!(rig.client.read_summary(&sid).await.queued_inputs, 0);
    } else if refused {
        assert_eq!(rig.client.read_summary(&sid).await.queued_inputs, 0);
        assert_eq!(attempts(&rig).3, previous + 1);
        assert!(
            rig.sample
                .calls()
                .binding
                .inputs
                .last()
                .eq(&Some(&(TEXT.into(), ids.to_vec()))),
            "driver input mismatch"
        );
        for id in &ids {
            assert_eq!(
                rig.client.blob_lease_release(id).await.err().map(|e| e.0),
                Some(INVALID)
            );
        }
        claimed(&rig, &sid, &ids);
        assert_eq!(rig.history(&sid).await.len(), before.len() + 1);
    } else if !failed {
        // 回执丢失组由原连接独立确认实收，发送端始终不读命令结果。
        delivered(&mut rig, &sid, Route::Idle, &ids).await;
    }
    drop(sender);
    assert_eq!(admission.try_recv(), Ok(()));
    assert!(observe.try_recv().is_err());
    drop(serial);
    if matches!(entry, Entry::External | Entry::FirstExternal) {
        assert_eq!(
            mapping(&rig, NATIVE).as_deref(),
            (entry == Entry::External).then_some(sid.as_str())
        );
    }
    if failed && matches!(entry, Entry::Direct | Entry::External) {
        for id in &ids {
            assert_eq!(
                rig.client.blob_lease_release(id).await.err().map(|e| e.0),
                Some(INVALID)
            );
        }
        rejected(&mut rig.client, command, INVALID).await;
        assert_eq!(rig.history(&sid).await, before);
    }
    let prompts = before.len() + usize::from(!failed || entry == Entry::Queued);
    store.flush_pending_keep_dirty(&sid).unwrap();
    check_store(&store, &sid, &ids, entry, prompts);
    drop(rig.client);
    rig.host.shutdown().await;
    assert_eq!(
        rig.sample.calls().binding.inputs.len(),
        previous + usize::from(!failed)
    );
    let _lock = DirectoryLock::try_acquire(&rig.host.paths().lock_file, None).unwrap();
    let control = SqliteControlStore::open(
        rig.host.control_store().db_path(),
        ControlStoreConfig::default(),
    )
    .unwrap();
    assert_eq!(
        control.get_session(&sid).unwrap().is_some(),
        entry != Entry::FirstExternal
    );
    control.shutdown().unwrap();
    let reopened = TranscriptStore::open(
        store.db_path(),
        store.blobs_dir(),
        TranscriptStoreConfig::default(),
    )
    .unwrap();
    check_store(&reopened, &sid, &ids, entry, prompts);
    reopened.shutdown().unwrap();
    eprintln!(
        "IVW-017 {entry:?} {outcome:?} claimed=2 delivered={} prompts={prompts} reopened=true",
        usize::from(!failed)
    );
}

#[tokio::test]
async fn ivw_017_claimed_before_registration_failure() {
    for entry in [
        Entry::Direct,
        Entry::External,
        Entry::FirstExternal,
        Entry::Queued,
    ] {
        exercise(entry, Outcome::RegistrationFailure).await;
    }
}

#[tokio::test]
async fn ivw_017_rejection_before_claim_and_lost_receipt_after_delivery() {
    for entry in [Entry::Direct, Entry::External] {
        for outcome in [Outcome::Success, Outcome::LostReceipt] {
            exercise(entry, outcome).await;
        }
    }
}

#[tokio::test]
async fn ivw_017_same_unsupported_before_claim_and_after_delivery() {
    for entry in [Entry::Direct, Entry::External] {
        exercise(entry, Outcome::NativeRefusal).await;
    }
}
