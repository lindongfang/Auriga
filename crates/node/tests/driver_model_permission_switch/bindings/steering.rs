//! DBND-007。真实事务和实际追加分别核对，不能只数附件或依赖响应类别。
use super::*;

#[path = "claims.rs"]
mod claims;

fn append(sid: &str, files: &[String]) -> CommandPayload {
    CommandPayload::SessionSteer(SessionSteerParams {
        session_id: sid.into(),
        text: TEXT.into(),
        attachment_blob_ids: files.to_vec(),
    })
}

async fn pair(rig: &Rig, label: &str) -> [String; 2] {
    let ids = [
        rig.stage(&format!("{label}-z")).await,
        rig.stage(&format!("{label}-a")).await,
    ];
    assert!(ids[0] > ids[1]);
    ids
}

fn claimed(rig: &Rig, sid: &str, files: &[String]) {
    let db = rusqlite::Connection::open_with_flags(
        rig.tmp.sub("data").join("transcript.db"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap();
    for id in files {
        assert_eq!(rig.attachment_state(id), (0, 1));
        let owner: String = db
            .query_row(
                "SELECT root_session_id FROM session_blob_refs WHERE blob_id = ?1",
                [id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(owner, sid);
    }
}

async fn replay(
    client: &mut InProcessProtocolClient,
    request_id: &str,
    sid: &str,
    ids: &[String; 2],
    expected: Result<(&str, &str), ContractErrorCategory>,
) {
    for _ in 0..2 {
        let result = client
            .send_command_with_id(request_id, append(sid, ids))
            .await;
        match expected {
            Ok((run, turn)) => {
                let CommandResponse::SessionSteer(reply) = result.expect("accepted steer") else {
                    panic!("steer result")
                };
                assert_eq!(reply.session_id, sid);
                assert_eq!(reply.run_id, run);
                assert_eq!(reply.turn_id, turn);
            }
            Err(kind) => assert_eq!(result.err().map(|e| e.0), Some(kind)),
        }
    }
    let mut reversed = ids.clone();
    reversed.reverse();
    for changed in [append(sid, &reversed), steer(sid, ids.to_vec())] {
        let err = client.send_command_with_id(request_id, changed).await.err();
        assert_eq!(err.map(|e| e.0), Some(INVALID));
    }
}

async fn not_delivered(rig: &mut Rig, sid: &str, error: ContractErrorCategory) {
    let files = pair(rig, "reject").await;
    let history = rig.history(sid).await;
    let calls = attempts(rig);
    let count = rig.sample.calls().binding.steers.len();
    let caps = rig.caps(sid);
    let running = rig.client.read_summary(sid).await.is_running;
    replay(&mut rig.client, "local-refusal", sid, &files, Err(error)).await;
    assert_eq!(rig.history(sid).await, history);
    assert_eq!(attempts(rig), calls);
    assert_eq!(rig.sample.calls().binding.steers.len(), count);
    assert_eq!(rig.client.read_summary(sid).await.is_running, running);
    unchanged(rig, sid, &caps).await;
    for id in files {
        rig.release_unclaimed(&id).await;
    }
}

#[tokio::test]
async fn dbnd_007_dispatch_idle_and_missing_turn_keep_the_files_temporary() {
    for stage in ["idle", "unloaded", "waiting", "finished", "sibling"] {
        let mut rig = Rig::with_scope(true, false, Some(Scope::Turn)).await;
        let sid = rig.first().await;
        rig.subscribe(&sid).await;
        let mut target = sid.clone();
        match stage {
            "unloaded" => disconnect(&mut rig, &sid, Disconnect::Unload, false).await,
            "waiting" => {
                rig.sample.calls().binding.next_turn = NextTurn::Waiting;
                rig.client
                    .send_command(prompt(&sid, "wait", None, None))
                    .await
                    .unwrap();
                assert!(rig.client.read_summary(&sid).await.is_running);
            }
            "finished" => {
                rig.hold_turn(&sid).await;
                rig.end_turn(&sid).await;
            }
            "sibling" => {
                target = rig.first().await;
                rig.hold_turn(&sid).await;
            }
            _ => {}
        }
        not_delivered(&mut rig, &target, INVALID).await;
        if stage == "waiting" || stage == "sibling" {
            assert!(rig.client.read_summary(&sid).await.is_running);
            rig.end_turn(&sid).await;
        }
        rig.finish().await;
    }
}

#[tokio::test]
async fn dbnd_007_dispatch_steer_honors_image_and_steer_denials_before_claim() {
    for deny_image in [true, false] {
        for reload_first in [true, false] {
            let mut rig = Rig::with_scope(true, false, Some(Scope::Turn)).await;
            let sid = rig.first().await;
            if reload_first {
                reload(&rig).await;
            }
            if deny_image {
                let cmd = prompt(&sid, "initial", None, Some(rig.stage("image").await));
                refuse_turn(&mut rig, &sid, cmd, false).await;
            }
            rig.subscribe(&sid).await;
            rig.hold_turn(&sid).await;
            if !deny_image {
                rig.sample.calls().binding.reject_steer = true;
                rejected(&mut rig.client, steer(&sid, vec![]), UNSUPPORTED).await;
            }
            if !reload_first {
                reload(&rig).await;
            }
            not_delivered(&mut rig, &sid, UNSUPPORTED).await;
            if deny_image {
                rig.client.send_command(steer(&sid, vec![])).await.unwrap();
            } else {
                rejected(&mut rig.client, steer(&sid, vec![]), UNSUPPORTED).await;
            }
            assert_eq!(rig.sample.calls().binding.steers.len(), 1);
            rig.end_turn(&sid).await;
            rig.finish().await;
        }
    }
}

#[tokio::test]
async fn dbnd_007_dispatch_steer_is_bound_to_the_requested_active_turn() {
    let mut rig = Rig::with_scope(true, false, Some(Scope::Turn)).await;
    let one = rig.first().await;
    let two = rig.first().await;
    rig.subscribe(&one).await;
    rig.subscribe(&two).await;
    rig.hold_turn(&one).await;
    let first = rig.sample.calls().binding.held.take().unwrap();
    rig.hold_turn(&two).await;
    let second = rig.sample.calls().binding.held.take().unwrap();
    reload(&rig).await;
    for (n, sid, other) in [(2, &two, &one), (1, &one, &two)] {
        let prior = rig.caps(sid);
        let sibling = rig.history(other).await;
        let turn = format!("turn-{n}");
        let run = format!("run_{sid}_1");
        for fail in [true, false] {
            let label = format!("deliver-{n}-{fail}");
            let files = pair(&rig, &label).await;
            let before = rig.sample.calls().binding.steers.len();
            let mut history = rig.history(sid).await;
            rig.sample.calls().binding.reject_steer = fail;
            let expected = if fail {
                Err(UNSUPPORTED)
            } else {
                Ok((run.as_str(), turn.as_str()))
            };
            replay(&mut rig.client, &label, sid, &files, expected).await;
            claimed(&rig, sid, &files);
            {
                let log = rig.sample.calls();
                assert_eq!(log.binding.steers.len(), before + 1);
                assert!(
                    log.binding.steers[before] == (TEXT.into(), files.to_vec(), turn.clone()),
                    "steer payload"
                );
            }
            if !fail {
                history.push(TEXT.into());
            }
            assert_eq!(rig.history(sid).await, history);
            assert_eq!(rig.history(other).await, sibling);
            assert!(rig.client.read_summary(sid).await.is_running);
            unchanged(&mut rig, sid, &prior).await;
        }
        rig.client.send_command(steer(sid, vec![])).await.unwrap();
        assert_eq!(rig.sample.calls().binding.steers.last().unwrap().2, turn);
    }
    assert_eq!(attempts(&rig), (2, 0, 0, 2));
    for (sid, tx) in [(&one, first), (&two, second)] {
        rig.sample.calls().binding.held = Some(tx);
        rig.end_turn(sid).await;
        assert!(!rig.client.read_summary(sid).await.is_running);
    }
    // 最后一次创建记录的是第二个事件端，只卸载该会话。
    disconnect(&mut rig, &two, Disconnect::Unload, false).await;
    rig.open(&two).await.unwrap();
    rig.hold_turn(&two).await;
    rig.client.send_command(steer(&two, vec![])).await.unwrap();
    assert_eq!(
        rig.sample.calls().binding.steers.last().unwrap().2,
        "turn-3"
    );
    rig.end_turn(&two).await;
    rig.finish().await;
}

#[tokio::test]
async fn dbnd_007_dispatch_same_owner_is_required_for_the_whole_steer() {
    let mut rig = Rig::with_scope(true, false, Some(Scope::Turn)).await;
    let sid = rig.first().await;
    rig.subscribe(&sid).await;
    rig.hold_turn(&sid).await;
    let grant = crate::support::admit_remote_client_grant(&rig.host, "steer-test");
    let local = rig
        .host
        .trust_gate()
        .admit_local(
            &HelloFrame::current(ClientKind::LocalWorkbench),
            &LocalPeerEvidence::InProcessChannel,
        )
        .unwrap();
    assert_ne!(grant.client_id(), local.client_id());
    let ids = [
        "blob-remote-steer-z".to_owned(),
        "blob-remote-steer-a".to_owned(),
    ];
    for id in &ids {
        rig.host
            .stage_ephemeral_blob_for_grant(
                &grant,
                id.clone(),
                "image/png".into(),
                b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDRsample".to_vec(),
                i64::MAX / 2,
            )
            .await
            .unwrap();
    }
    let mut remote = InProcessProtocolClient::connect_pre_authorized(
        &rig.host,
        grant,
        ClientKind::RemoteSessionClient,
        AccessScope::RemoteClient,
    )
    .await;
    let own = rig.stage("owner").await;
    let history = rig.history(&sid).await;
    let expired = "blob-expired-steer-file";
    rig.host
        .stage_ephemeral_blob_for_grant(
            &local,
            expired.into(),
            "image/png".into(),
            b"\x89PNG\r\n\x1a\n\x00\x00\x00\rIHDRsample".to_vec(),
            1,
        )
        .await
        .unwrap();
    assert_eq!(rig.attachment_state(expired), (1, 0));
    for id in ["blob-not-staged-00", expired, ids[0].as_str()] {
        rejected(
            &mut rig.client,
            append(&sid, &[own.clone(), id.to_owned()]),
            INVALID,
        )
        .await;
        assert_eq!(rig.attachment_state(&own), (1, 0));
    }
    rejected(
        &mut remote,
        append(&sid, &[ids[0].clone(), own.clone()]),
        INVALID,
    )
    .await;
    for id in &ids {
        assert_eq!(rig.attachment_state(id), (1, 0));
    }
    assert!(rig.sample.calls().binding.steers.is_empty());
    assert_eq!(rig.history(&sid).await, history);
    rig.release_unclaimed(&own).await;
    replay(
        &mut remote,
        "remote-accepted",
        &sid,
        &ids,
        Ok((&format!("run_{sid}_1"), "turn-1")),
    )
    .await;
    claimed(&rig, &sid, &ids);
    assert!(
        rig.sample.calls().binding.steers == [(TEXT.into(), ids.to_vec(), "turn-1".into())],
        "remote payload and owner"
    );
    rig.end_turn(&sid).await;
    drop(remote);
    rig.finish().await;
}
