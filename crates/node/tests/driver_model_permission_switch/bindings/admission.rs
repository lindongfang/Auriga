//! 认领、执行登记和实际交付是三个独立的观察点。
use super::*;

#[path = "formal.rs"]
mod formal;

fn registration(sid: &str, fail: bool) -> mpsc::Receiver<()> {
    if !fail {
        return next_admission(sid);
    }
    let (entered, seen) = mpsc::sync_channel(1);
    let (permit, go) = mpsc::sync_channel(1);
    drop(permit);
    auriga_control_store::recovery::block_admission(sid.to_owned(), entered, go);
    seen
}

async fn boundaries(route: Route, fail: bool, refuse: bool) {
    let (mut rig, sid) = route.open().await;
    let before = rig.history(&sid).await;
    let ids = pair(&rig, "boundary").await;
    let store = store_of(&rig, &sid);
    let mut observe = rig.host.blob_lease_adapter().observe_submission().unwrap();
    let guard = ADMISSION.lock().await;
    let admit = registration(&sid, fail);
    let gate = Guard::hold(&store, Step::Prepared);
    if refuse {
        if route == Route::Steer {
            rig.sample.calls().binding.reject_steer = true;
        } else {
            rig.sample.calls().binding.next_turn = NextTurn::Reject;
        }
    }
    let response = request(&rig, &sid, route, &ids).await;
    gate.reached(Step::Prepared).await;
    assert_eq!(admit.try_recv(), Err(mpsc::TryRecvError::Empty));
    gate.resume();
    let result = response.await.unwrap();
    let one = tokio::time::timeout(WAIT, observe.recv())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(one.decision(), Some(true));
    gate.check(&[
        Step::Submitted,
        Step::Received,
        Step::Checked,
        Step::Prepared,
        Step::Won,
        Step::Committed,
    ]);
    claimed(&rig, &sid, &ids);
    if route == Route::Queued || (!fail && !refuse) {
        result.unwrap();
    } else {
        assert_eq!(
            result.err(),
            Some(if fail { UNAVAILABLE } else { UNSUPPORTED })
        );
    }
    if route == Route::Queued {
        assert_eq!(admit.try_recv(), Err(mpsc::TryRecvError::Empty));
        assert_eq!(rig.client.read_summary(&sid).await.queued_inputs, 1);
        assert_eq!(attempts(&rig).3, 1);
        rig.end_turn(&sid).await;
    }
    if route == Route::Steer {
        assert_eq!(admit.try_recv(), Err(mpsc::TryRecvError::Empty));
        assert!(
            rig.sample.calls().binding.steers == [(TEXT.into(), ids.to_vec(), "turn-1".into())],
            "steer payload"
        );
        assert_eq!(
            rig.history(&sid).await.len(),
            before.len() + usize::from(!refuse)
        );
        rig.end_turn(&sid).await;
    } else {
        if route == Route::Queued && (fail || refuse) {
            let terminal = wait_turn_end(&mut rig.client, &sid).await;
            assert!(terminal.item_key.ends_with(":error"));
        } else if !fail && !refuse {
            wait_retry(&mut rig, &sid).await;
        }
        assert_eq!(admit.try_recv(), Ok(()));
        assert_eq!(
            attempts(&rig).3,
            usize::from(route == Route::Queued) + usize::from(!fail)
        );
        if !fail {
            assert!(
                rig.sample.calls().binding.inputs.last() == Some(&(TEXT.into(), ids.to_vec())),
                "prompt payload"
            );
        }
        if route == Route::Idle && fail {
            assert_eq!(rig.history(&sid).await, before);
        }
    }
    assert!(observe.try_recv().is_err());
    assert_eq!(rig.client.read_summary(&sid).await.queued_inputs, 0);
    drop(guard);
    claimed(&rig, &sid, &ids);
    eprintln!(
        "DBND-Q16 {route:?} claim=committed registration_error={fail} native_reject={refuse} delivered={} refs=2",
        !fail
    );
    drop(store);
    rig.finish().await;
}

#[tokio::test]
async fn dbnd_007_claim_before_admission_and_native_delivery() {
    for route in ALL {
        for (fail, refuse) in [(false, false), (false, true), (true, false)] {
            if fail && route == Route::Steer {
                continue;
            }
            boundaries(route, fail, refuse).await;
        }
    }
}

#[tokio::test]
async fn dbnd_007_claim_no_admission_on_invalid_and_no_claim_on_empty_input() {
    for route in ALL {
        let (mut rig, sid) = route.open().await;
        let _guard = ADMISSION.lock().await;
        let admit = next_admission(&sid);
        let mut observe = rig.host.blob_lease_adapter().observe_submission().unwrap();
        let missing = [String::from("missing-claim-attachment")];
        let result = rig.client.send_command(route.input(&sid, &missing)).await;
        assert_eq!(result.err().map(|err| err.0), Some(INVALID));
        let one = tokio::time::timeout(WAIT, observe.recv())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(one.decision(), Some(false));
        assert_eq!(admit.try_recv(), Err(mpsc::TryRecvError::Empty));
        rig.client
            .send_command(route.input(&sid, &[]))
            .await
            .unwrap();
        if route == Route::Queued {
            rig.end_turn(&sid).await;
        }
        if route == Route::Steer {
            rig.end_turn(&sid).await;
            assert_eq!(admit.try_recv(), Err(mpsc::TryRecvError::Empty));
        } else {
            wait_retry(&mut rig, &sid).await;
            assert_eq!(admit.try_recv(), Ok(()));
        }
        assert!(observe.try_recv().is_err());
        rig.finish().await;
    }
}
