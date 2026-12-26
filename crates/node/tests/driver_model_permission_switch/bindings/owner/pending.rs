//! 上传已交给阻塞池，清理在写线程先完成。两个运行时只共享同一受控宿主。
use super::*;
use std::task::Poll;

#[test]
fn ivl_003_queued_upload_cannot_return_after_its_group_is_cleaned() {
    for new_first in [false, true] {
        queued(new_first);
    }
}

fn queued(new_first: bool) {
    let main = Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    let blocked = isolated_runtime();
    let (release, task) = hold_pool(&blocked);
    let mut rig = main.block_on(Rig::with_scope(true, false, Some(Scope::Turn)));
    let sid = main.block_on(rig.first());
    let store = store_of(&rig, &sid);
    let key = "blob-pending-old-body";
    let grant = local(&rig.host);
    let orphan = main.block_on(rig.stage("old-in-store"));
    let old_body = rig.host.stage_ephemeral_blob_for_grant(
        &grant,
        key.into(),
        "image/png".into(),
        image(1),
        i64::MAX / 2,
    );
    let mut old_body = Box::pin(old_body);
    blocked.block_on(std::future::poll_fn(|cx| {
        assert!(old_body.as_mut().poll(cx).is_pending());
        Poll::Ready(())
    }));
    main.block_on(disconnect(rig.client));
    removed(&store, &orphan);
    removed(&store, key);
    rig.client = main.block_on(InProcessProtocolClient::connect_local_owner(&rig.host));
    if new_first {
        main.block_on(upload(&rig.host, &grant, key, 2));
    }
    release.send(()).unwrap();
    blocked.block_on(task).unwrap();
    assert_eq!(blocked.block_on(old_body).err(), Some(INVALID));
    store.flush_pending_keep_dirty(&sid).unwrap();
    if !new_first {
        removed(&store, key);
        main.block_on(upload(&rig.host, &grant, key, 2));
    }
    temporary(&store, key, OWNER);
    check_bytes(&store, key, 2);
    main.block_on(async {
        rig.subscribe(&sid).await;
        let ids = [key.to_owned()];
        rig.client
            .send_command(Route::Idle.input(&sid, &ids))
            .await
            .unwrap();
        delivered(&mut rig, &sid, Route::Idle, &ids).await;
        persistent(&store, key, &sid, 2);
        rig.finish().await;
    });
    eprintln!(
        "IVL-003 pool=1 cleaned_before_resume=true new_first={new_first} rejected_old=1 delivered_new=1"
    );
}
