//! DBND-007。原会话未卸载，环境代际已变化。实收、会话发布与执行登记分别断言。
use super::*;

#[path = "steering.rs"]
mod steering;

async fn reload(rig: &Rig) {
    let mut other = InProcessProtocolClient::connect_local_owner(&rig.host).await;
    let cmd = CommandPayload::HarnessReloadEnv(HarnessReloadEnvParams {
        harness_id: Some(ID.into()),
    });
    let CommandResponse::HarnessReloadEnv(report) = other.send_command(cmd).await.unwrap() else {
        panic!("reload")
    };
    assert_eq!(report.reloaded_harness_ids, [ID]);
}

// 当前测试二进制共用一个登记屏障。
static ADMISSION: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

// 控制库只允许写线程访问。预先放行下一次登记，在重试前后各检查一次信号。
fn next_admission(sid: &str) -> std::sync::mpsc::Receiver<()> {
    let (entered, seen) = std::sync::mpsc::sync_channel(1);
    let (permit, go) = std::sync::mpsc::sync_channel(1);
    permit.send(()).unwrap();
    auriga_control_store::recovery::block_admission(sid.to_owned(), entered, go);
    seen
}

async fn unchanged(rig: &mut Rig, sid: &str, caps: &HarnessCapabilities) {
    assert!(rig.caps(sid) == *caps, "live and persisted");
    let listed = rig.client.read_summary(sid).await;
    assert!(listed.capabilities == *caps, "list");
    assert_eq!(listed.queued_inputs, 0);
    let mut observer = InProcessProtocolClient::connect_local_owner(&rig.host).await;
    assert!(
        read_initial(&mut observer, sid).await == *caps,
        "subscription"
    );
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Field {
    Image,
    Effort,
    Key,
    Review,
}

impl Field {
    fn request(self, sid: &str, blob: Option<String>) -> CommandPayload {
        match self {
            Self::Image => prompt(sid, TEXT, None, blob),
            Self::Effort => with_effort(prompt(sid, TEXT, None, blob), "high"),
            Self::Key => prompt(sid, TEXT, Some("changed"), blob),
            Self::Review => review(sid),
        }
    }
}

async fn refused(field: Field, reload_first: bool, busy: bool) {
    let review = field == Field::Review;
    let mut rig =
        Rig::configured(true, false, Some(Scope::Turn), review.then_some(C::Review)).await;
    let mut opened = api::Driver::capabilities(&rig.sample);
    opened.supports_review = review;
    rig.sample.calls().opened_capabilities = Some(opened);
    let sid = rig.first().await;
    let events = rig.sample.calls().binding.events.clone();
    let original = rig.caps(&sid);
    if reload_first {
        reload(&rig).await;
    }
    let first = if field == Field::Image {
        Some(rig.stage("first").await)
    } else {
        None
    };
    let mut cmd = field.request(&sid, first.clone());
    if let CommandPayload::SessionPrompt(q) = &mut cmd {
        q.text = "first-refusal".into();
    }
    if review {
        rejected(&mut rig.client, cmd, UNSUPPORTED).await;
    } else {
        refuse_turn(&mut rig, &sid, cmd, false).await;
    }
    if let Some(blob) = first {
        assert_eq!(rig.attachment_state(&blob), (0, 1));
    }
    let published = rig.caps(&sid);
    assert_eq!(original == published, reload_first);
    if !reload_first {
        reload(&rig).await;
    }
    rig.subscribe(&sid).await;
    if busy {
        rig.hold_turn(&sid).await;
    }
    let before = attempts(&rig);
    let history = rig.history(&sid).await;
    let revisions = Revisions::new(rig.host.app().session_hub());
    let rev = revisions.current();
    let guard = ADMISSION.lock().await;
    let admission = next_admission(&sid);
    // 已登记外部输入会按既有契约预检一次目录。本次句柄检查和普通正文均不另查。
    let reads = catalog_reads(&rig) + usize::from(field == Field::Key);
    let blob = if review {
        None
    } else {
        Some(rig.stage("retry").await)
    };
    if field == Field::Key {
        for external in [false, true] {
            let mut cmd = request(&rig, &sid, "base", blob.as_deref().unwrap(), external);
            let opts = match &mut cmd {
                CommandPayload::SessionPrompt(q) => &mut q.turn_options,
                CommandPayload::ExternalSessionPrompt(q) => &mut q.turn_options,
                _ => unreachable!(),
            };
            opts.insert("once".into(), "changed".into());
            rejected(&mut rig.client, cmd, UNSUPPORTED).await;
        }
        rejected(
            &mut rig.client,
            prompt(&sid, TEXT, Some("base"), None),
            UNSUPPORTED,
        )
        .await;
        rejected(
            &mut rig.client,
            prompt(&sid, TEXT, Some("outside"), None),
            INVALID,
        )
        .await;
    }
    let error = if review && busy { INVALID } else { UNSUPPORTED };
    rejected(&mut rig.client, field.request(&sid, blob.clone()), error).await;
    assert_eq!(attempts(&rig), before);
    assert_eq!(rig.sample.calls().binding.reviews, usize::from(review));
    assert_eq!(rig.history(&sid).await, history);
    assert_eq!(catalog_reads(&rig), reads);
    assert_eq!(revisions.current(), rev);
    if let Some(blob) = blob {
        rig.release_unclaimed(&blob).await;
    }
    unchanged(&mut rig, &sid, &published).await;
    if busy {
        rig.end_turn(&sid).await;
    }
    assert_eq!(
        admission.try_recv(),
        Err(std::sync::mpsc::TryRecvError::Empty)
    );
    plain(&mut rig, &sid, 2 + usize::from(busy)).await;
    assert_eq!(admission.try_recv(), Ok(()));
    drop(guard);
    assert_eq!(catalog_reads(&rig), reads);
    assert!(events.ptr_eq(&rig.sample.calls().binding.events));
    if field == Field::Key {
        let other = options(None, Some(("once", "changed")));
        let cmd = Route::Hot.command(&rig, Some(&sid), None, other.clone());
        rig.client.send_command(cmd).await.unwrap();
        wait_retry(&mut rig, &sid).await;
        assert!(
            rig.sample.calls().prompts.last() == Some(&other),
            "unrelated turn key"
        );
    }
    disconnect(&mut rig, &sid, Disconnect::Unload, false).await;
    rig.open(&sid).await.unwrap();
    assert_eq!(rig.sample.calls().resumes, ["receipt:1"]);
    assert!(!events.ptr_eq(&rig.sample.calls().binding.events));
    assert!(rig.caps(&sid) == original, "new lease");
    if review {
        rig.sample.calls().review_turn = Some("review-resumed");
        rig.client
            .send_command(field.request(&sid, None))
            .await
            .unwrap();
        assert_eq!(rig.sample.calls().binding.reviews, 2);
        assert!(
            wait_turn_end(&mut rig.client, &sid)
                .await
                .item_key
                .ends_with(":turn_end")
        );
    } else {
        let id = rig.stage("resumed").await;
        let cmd = field.request(&sid, Some(id.clone()));
        let expected = match field {
            Field::Image => Turn::default(),
            Field::Key => options(None, Some((SHARED, "changed"))),
            Field::Effort => options(Some("high"), None),
            Field::Review => unreachable!(),
        };
        delivered(&mut rig, &sid, cmd, id, expected).await;
    }
    rig.finish().await;
}

async fn check_field(field: Field) {
    for reload_first in [true, false] {
        for busy in [false, true] {
            refused(field, reload_first, busy).await;
        }
    }
}

#[tokio::test]
async fn dbnd_007_dispatch_image() {
    check_field(Field::Image).await;
}

#[tokio::test]
async fn dbnd_007_dispatch_key_before_stripping_default() {
    check_field(Field::Key).await;
}

#[tokio::test]
async fn dbnd_007_dispatch_effort() {
    check_field(Field::Effort).await;
}

#[tokio::test]
async fn dbnd_007_dispatch_review_before_admission() {
    check_field(Field::Review).await;
}

#[tokio::test]
async fn dbnd_007_dispatch_only_declared_receivers_check_their_own_projection() {
    for declared in [true, false] {
        for route in [Route::Hot, Route::Create, Route::Resume] {
            let mut rig = Rig::new(declared, false).await;
            rig.sample.calls().binding.raw_projection = Some(api::HarnessCapabilities::default());
            let sid = route.prepare(&mut rig).await.unwrap();
            if route != Route::Hot {
                rig.open(&sid).await.unwrap();
            }
            let caps = rig.caps(&sid);
            assert!(!caps.supports_image_attachments);
            reload(&rig).await;
            let id = rig.stage("dispatch-identity").await;
            let candidate = prompt(&sid, TEXT, None, Some(id.clone()));
            let before = attempts(&rig);
            if declared {
                rejected(&mut rig.client, candidate, UNSUPPORTED).await;
                rig.release_unclaimed(&id).await;
                assert_eq!(before, attempts(&rig));
            } else {
                delivered(&mut rig, &sid, candidate, id, Turn::default()).await;
            }
            unchanged(&mut rig, &sid, &caps).await;
            assert_eq!(rig.sample.calls().binding.projection_reads, 0);
            rig.finish().await;
        }
    }
}
