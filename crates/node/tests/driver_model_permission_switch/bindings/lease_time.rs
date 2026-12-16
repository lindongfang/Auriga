//! DBND-007。租约绝对时间与等待期限分开控制，提交前复核最早的到期项。
use super::*;
use auriga_transcript_store::blob_file_path;

async fn timed(route: Route, step: Step, delta: i64, position: Option<usize>) {
    let (mut rig, sid) = route.open().await;
    let caps = rig.caps(&sid);
    let before = rig.history(&sid).await;
    let stable = rig.stage("expiry-other").await;
    let expiry = clock_ms() + 60_000;
    let short = stage_until(&rig, "expiry-test", expiry).await;
    let mut ids = vec![short];
    if let Some(index) = position {
        ids.insert(1 - index, stable.clone());
    }
    let store = store_of(&rig, &sid);
    let original: Vec<_> = ids.iter().map(|id| snapshot(&store, id).unwrap()).collect();
    let gate = Guard::hold(&store, step);
    let sent = clock_ms();
    let response = request(&rig, &sid, route, &ids).await;
    gate.reached(step).await;
    assert!(clock_ms() < expiry);
    if step != Step::Committed {
        for (file, orig) in ids.iter().zip(&original) {
            assert_eq!(snapshot(&store, file).as_ref(), Some(orig));
        }
    }
    let effective = expiry + delta;
    gate.0.set_time(effective);
    gate.resume();
    let result = response.await.unwrap();
    assert!(clock_ms() - sent < 5000);
    let (read, final_check) = gate.0.times();
    let initial = read.unwrap();
    if step == Step::Received {
        assert_eq!(initial, effective);
        assert!(initial > sent);
    } else {
        assert!((sent..expiry).contains(&initial));
    }
    store.flush_pending_keep_dirty(&sid).unwrap();
    if delta < 0 || step == Step::Committed {
        result.unwrap();
        assert!(final_check.is_some_and(|at| at < expiry));
        gate.check(&[
            Step::Submitted,
            Step::Received,
            Step::Checked,
            Step::Prepared,
            Step::Won,
            Step::Committed,
        ]);
        delivered(&mut rig, &sid, route, &ids).await;
        for file in &ids {
            let row = snapshot(&store, file).unwrap();
            assert_eq!(row.created, Some(initial));
            assert!(row.file && row.expires.is_none() && !row.temporary);
            assert_eq!(row.root.as_deref(), Some(sid.as_str()));
        }
        assert_eq!(store.purge_expired_ephemeral_blobs(expiry + 1).unwrap(), 0);
        claimed(&rig, &sid, &ids);
        if route == Route::Steer {
            rig.end_turn(&sid).await;
        }
    } else {
        assert_eq!(result.err(), Some(INVALID));
        if step == Step::Prepared {
            assert_eq!(final_check, Some(effective));
            gate.check(&[
                Step::Submitted,
                Step::Received,
                Step::Checked,
                Step::Prepared,
                Step::Rejected,
            ]);
        } else {
            assert_eq!(final_check, None);
            gate.check(&[Step::Submitted, Step::Received, Step::Rejected]);
        }
        unissued(&mut rig, &sid, route, &before).await;
        unchanged(&mut rig, &sid, &caps).await;
        for (file, orig) in ids.iter().zip(&original) {
            assert_eq!(snapshot(&store, file).as_ref(), Some(orig));
        }
        assert_eq!(store.purge_expired_ephemeral_blobs(expiry).unwrap(), 1);
        assert!(snapshot(&store, &ids[position.unwrap_or(0)]).is_none());
        rig.release_unclaimed(&stable).await;
        if route != Route::Idle {
            rig.end_turn(&sid).await;
        }
    }
    if position.is_none() && (delta < 0 || step == Step::Committed) {
        rig.release_unclaimed(&stable).await;
    }
    eprintln!(
        "DBND-Q17 {route:?} {position:?} step={step:?} delta={delta} sent={sent} read={initial} checked={final_check:?} expiry={expiry} steps={:?}",
        gate.0.steps()
    );
    drop(store);
    rig.finish().await;
}

#[tokio::test]
async fn dbnd_007_claim_earliest_expiry_across_three_inputs() {
    for route in ALL {
        for position in [None, Some(0), Some(1)] {
            for delta in [-1, 0, 1] {
                timed(route, Step::Prepared, delta, position).await;
            }
            for delta in [-1, 0] {
                timed(route, Step::Received, delta, position).await;
            }
            timed(route, Step::Committed, 1, position).await;
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Bad {
    Expired,
    Missing,
    File,
    Foreign,
    Claimed,
}

async fn invalid(route: Route, bad: Bad) {
    let (mut rig, sid) = route.open().await;
    let before = rig.history(&sid).await;
    let store = store_of(&rig, &sid);
    let stable = rig.stage("mixed-ok").await;
    let id = String::from("blob-binding-test-mixed-bad");
    let path = blob_file_path(store.blobs_dir(), &id).unwrap();
    match bad {
        Bad::Missing => {}
        Bad::Expired => {
            stage_until(&rig, "mixed-bad", clock_ms() - 10_000).await;
        }
        Bad::Foreign => {
            store
                .stage_ephemeral_blob(&id, "another-client", "image/png", b"sample", i64::MAX / 2)
                .unwrap();
        }
        Bad::Claimed | Bad::File => {
            assert_eq!(rig.stage("mixed-bad").await, id);
            if bad == Bad::File {
                assert!(path.starts_with(&rig.tmp.path));
                std::fs::remove_file(&path).unwrap();
            } else {
                let grant = rig
                    .host
                    .trust_gate()
                    .admit_local(
                        &HelloFrame::current(ClientKind::LocalWorkbench),
                        &LocalPeerEvidence::InProcessChannel,
                    )
                    .unwrap();
                assert_eq!(snapshot(&store, &id).unwrap().owner, grant.client_id());
                rig.host
                    .claim_for_grant_for_test(
                        &grant,
                        std::slice::from_ref(&id),
                        "previous",
                        clock_ms(),
                    )
                    .unwrap();
            }
        }
    }
    let ids = [stable, id];
    let rows = ids.each_ref().map(|key| snapshot(&store, key));
    assert!(rows[0].as_ref().is_some_and(|r| r.temporary && r.file));
    for batch in [ids.to_vec(), vec![ids[1].clone()]] {
        let result = rig.client.send_command(route.input(&sid, &batch)).await;
        assert_eq!(
            result.err().map(|e| e.0),
            Some(INVALID),
            "{route:?} {bad:?}"
        );
        store.flush_pending_keep_dirty(&sid).unwrap();
        assert_eq!(ids.each_ref().map(|key| snapshot(&store, key)), rows);
        unissued(&mut rig, &sid, route, &before).await;
    }
    rig.release_unclaimed(&ids[0]).await;
    if bad == Bad::Expired {
        assert_eq!(store.purge_expired_ephemeral_blobs(clock_ms()).unwrap(), 1);
        assert!(!path.exists());
    }
    drop(store);
    route.finish(rig, &sid).await;
}

#[tokio::test]
async fn dbnd_007_claim_single_and_mixed_invalid_never_change_ownership() {
    for route in ALL {
        for bad in [
            Bad::Expired,
            Bad::Missing,
            Bad::File,
            Bad::Foreign,
            Bad::Claimed,
        ] {
            invalid(route, bad).await;
        }
    }
}
