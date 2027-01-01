use super::*;
use crate::{
    domains::direct::DirectChatDomain,
    gateway::{DirectPolicy, origin::Origins},
    kernel::{
        runtime::PluginRuntimeFacade,
        session::{SessionService, fixture},
        store::AccessStore,
    },
};
use std::time::Instant;

fn key(n: u8) -> RequestKey {
    RequestKey {
        hash: [n; 32],
        fingerprint: [n; 32],
    }
}

fn setup(dir: &std::path::Path) -> Result<(Node, String, String)> {
    let mut db = AccessStore::open(dir, Some(&[workspace::register_root(dir)?]))?;
    let workspace_id = db.workspaces()?.remove(0).workspace_id;
    let token = db.pair("phone", now())?.access_token;
    let service = SessionService::new(PluginRuntimeFacade::new(fixture::host()));
    let node = Node::new(
        db,
        Origins::new("127.0.0.1:8787".parse().unwrap(), None, &[])?,
        DirectChatDomain::new(service),
        DirectPolicy {
            approval_timeout: 300,
            trusted: vec![],
        },
    );
    let session = execute(
        &node,
        &token,
        &key(1),
        Command::Sessions {
            workspace_id,
            driver_id: "plugin.test.echo".into(),
            native_ref: None,
        },
    )?;
    Ok((node, token, session.session_id))
}

fn turn(id: &str, epoch: i64, text: &str) -> Command {
    Command::Turns {
        session_id: id.into(),
        lease_epoch: epoch,
        text: text.into(),
        skills: vec![],
        attachments: vec![],
        config: BTreeMap::new(),
    }
}

#[tokio::test]
async fn same_key_waiters_replay_one_synchronously_completed_turn() -> Result<()> {
    let dir = tempfile::tempdir().unwrap();
    let (node, token, id) = setup(dir.path())?;
    let gate = node.direct.session_service().gate(&id);
    let submit = || {
        let (n, t, s) = (node.clone(), token.clone(), id.clone());
        tokio::task::spawn_blocking(move || execute(&n, &t, &key(2), turn(&s, 0, "first")))
    };
    let (first, retry) = {
        let _guard = gate.lock().unwrap();
        let requests = (submit(), submit());
        let deadline = Instant::now() + Duration::from_secs(5);
        while Arc::strong_count(&gate) < 3 {
            assert!(
                Instant::now() < deadline,
                "both requests must reach the session gate"
            );
            std::thread::yield_now();
        }
        requests
    };
    for result in [first, retry] {
        let receipt = result.await.unwrap()?;
        assert_eq!(receipt.session_id, id);
        assert_eq!(receipt.lease_epoch, 1);
        assert_eq!(receipt.outcome, "accepted");
    }
    let session = node.lock()?.db.session(&id)?.unwrap();
    assert_eq!(session.state, "completed");
    assert_eq!(session.lease_epoch, 1);
    assert_eq!(
        execute(&node, &token, &key(3), turn(&id, 1, "next"))?.lease_epoch,
        2
    );
    Ok(())
}

#[tokio::test]
async fn expired_reply_cannot_reach_a_replacement_turn() -> Result<()> {
    let dir = tempfile::tempdir().unwrap();
    let (node, token, id) = setup(dir.path())?;
    execute(&node, &token, &key(2), turn(&id, 0, "wait"))?;
    let first = node.lock()?.db.expired(now()).pop().unwrap();
    let gate = node.direct.session_service().gate(&id);
    {
        let _guard = gate.lock().unwrap();
        let n = node.clone();
        let expired = first.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        tokio::task::spawn_blocking(move || {
            let _ = tx.send(expire(&n, expired));
        });
        rx.recv_timeout(Duration::from_secs(2))
            .expect("busy session blocked expiry worker")?;
        assert!(node.lock()?.db.approval(&first.approval_id).is_some());
    }
    node.sink(id.clone(), 1)(auriga_plugin_spi::direct::DriverEvent::Finished(
        auriga_plugin_spi::direct::Finish::Completed,
    ));
    execute(&node, &token, &key(3), turn(&id, 1, "wait"))?;
    assert!(matches!(
        expire(&node, first),
        Err(Error::Rejected(StatusCode::CONFLICT))
    ));
    let a = node.lock()?;
    let pending = a.db.expired(i64::MAX);
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].lease_epoch, 2);
    assert_eq!(a.db.session(&id)?.unwrap().state, "waiting_approval");
    let current = pending[0].clone();
    drop(a);
    expire(&node, current)?;
    assert_eq!(node.lock()?.db.session(&id)?.unwrap().state, "running");
    Ok(())
}

#[test]
fn background_holds_the_observer_until_the_last_task_ends() -> Result<()> {
    use auriga_plugin_spi::direct::{Activity, DriverEvent, Finish};

    let runtime = tokio::runtime::Builder::new_current_thread()
        .max_blocking_threads(1)
        .build()
        .unwrap();
    runtime.block_on(async {
        let dir = tempfile::tempdir().unwrap();
        let (node, token, id) = setup(dir.path())?;
        let view = attach(&node, id.clone())?;
        execute(&node, &token, &key(2), turn(&id, 0, "wait"))?;
        let sink = node.sink(id.clone(), 1);
        for task in ["child", "sibling"] {
            sink(DriverEvent::Activity(Activity::Started(task.into())));
        }
        sink(DriverEvent::Finished(Finish::Completed));
        detach(&node, view)?;
        sink(DriverEvent::Activity(Activity::Ended("child".into())));
        tokio::task::spawn_blocking(|| ()).await.unwrap();
        assert!(!fixture::RELEASED.lock().unwrap().contains(&id));
        assert_eq!(node.lock()?.db.session(&id)?.unwrap().state, "completed");
        sink(DriverEvent::Activity(Activity::Ended("sibling".into())));
        sink(DriverEvent::Activity(Activity::Ended("sibling".into())));
        tokio::task::spawn_blocking(|| ()).await.unwrap();
        assert_eq!(
            fixture::RELEASED
                .lock()
                .unwrap()
                .iter()
                .filter(|s| **s == id)
                .count(),
            1
        );
        Ok(())
    })
}

#[test]
fn last_viewer_and_completion_release_the_observer_once() -> Result<()> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .max_blocking_threads(1)
        .build()
        .unwrap();
    runtime.block_on(async {
        let dir = tempfile::tempdir().unwrap();
        let (node, token, id) = setup(dir.path())?;
        let view = attach(&node, id.clone())?;
        let (resume, pause) = std::sync::mpsc::channel();
        let blocked =
            tokio::task::spawn_blocking(move || pause.recv_timeout(Duration::from_secs(5)));
        execute(&node, &token, &key(2), turn(&id, 0, "first"))?;
        detach(&node, view)?;
        resume.send(()).unwrap();
        blocked.await.unwrap().unwrap();
        tokio::task::spawn_blocking(|| ()).await.unwrap();
        let released = fixture::RELEASED.lock().unwrap();
        assert_eq!(released.iter().filter(|s| **s == id).count(), 1);
        Ok(())
    })
}
