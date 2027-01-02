use super::*;

fn start(id: &str) -> DriverEvent {
    DriverEvent::Activity(Activity::Started(id.into()))
}

fn end(id: &str) -> DriverEvent {
    DriverEvent::Activity(Activity::Ended(id.into()))
}

fn signal(id: &str, event: DriverEvent) -> DriverEvent {
    DriverEvent::Activity(Activity::Signal {
        task_id: id.into(),
        event: Box::new(event),
    })
}

fn check(db: &AccessStore, main: &str, status: &str, cards: usize) -> Result<()> {
    let data = snapshot(db, 0)?;
    let session = &data["session"];
    assert_eq!(session["state"], main);
    assert_eq!(session["activity"]["status"], status);
    assert_eq!(data["approvals"].as_array().unwrap().len(), cards);
    Ok(())
}

#[test]
fn retry_keeps_running_between_attempts_and_rejects_the_first_attempts_late_events() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let mut db = begin(tmp.path())?;
    let emit = |db: &mut AccessStore, event| db.on_event("s", 1, event, i64::MAX);

    // SPI 不区分子任务成功或失败，失败也只结束这次执行。主回合仍在接手。
    emit(&mut db, start("first"))?;
    emit(&mut db, end("first"))?;
    check(&db, "running", "running", 0)?;
    emit(&mut db, start("retry"))?;
    emit(&mut db, DriverEvent::Finished(Finish::Completed))?;
    check(&db, "completed", "running", 0)?;

    let cursor = db.events().cursor();
    emit(&mut db, start("first"))?;
    emit(&mut db, signal("first", interaction()))?;
    emit(&mut db, end("first"))?;
    assert_eq!(db.events().cursor(), cursor);
    check(&db, "completed", "running", 0)?;
    assert!(matches!(
        emit(&mut db, end("retry"))?,
        Some(TurnChange::BackgroundEnded(_))
    ));
    check(&db, "completed", "idle", 0)
}

#[test]
fn sibling_approval_takes_priority_until_decided_without_losing_the_other_reply() -> Result<()> {
    for tool_first in [false, true] {
        let tmp = tempfile::tempdir()?;
        let mut db = begin(tmp.path())?;
        let emit = |db: &mut AccessStore, event| db.on_event("s", 1, event, i64::MAX);
        emit(&mut db, start("tool"))?;
        emit(&mut db, start("question"))?;
        emit(&mut db, DriverEvent::Finished(Finish::Completed))?;
        let tool = signal("tool", interaction());
        let question = signal(
            "question",
            DriverEvent::Interaction {
                request_id: "edit".into(),
                kind: "editor".into(),
                title: "Edit".into(),
                options: vec![],
                detail_json: "{}".into(),
                expires_at: None,
            },
        );
        let order = if tool_first {
            [tool, question]
        } else {
            [question, tool]
        };
        for event in order {
            emit(&mut db, event)?;
        }
        check(&db, "completed", "waiting_approval", 2)?;
        let pending = |kind: &str| {
            db.pending
                .values()
                .find(|p| p.kind == kind)
                .unwrap()
                .clone()
        };
        let tool = pending("tool_call");
        let edit = pending("editor");

        db.accept(
            &key(4),
            "s",
            1,
            Action::Decide(&tool, &NativeDecision::Deny, "phone"),
        )?;
        check(&db, "completed", "waiting_input", 1)?;
        emit(
            &mut db,
            signal("tool", DriverEvent::Dismiss(edit.request_id.clone())),
        )?;
        assert!(emit(&mut db, end("tool"))?.is_none());
        check(&db, "completed", "waiting_input", 1)?;
        assert_eq!(
            snapshot(&db, 0)?["approvals"][0]["approval_id"],
            edit.approval_id
        );
        let reply = edit.response("input", Some("ok".into()), 0);
        assert_eq!(reply, NativeDecision::Input("ok".into()));
        db.accept(&key(5), "s", 1, Action::Decide(&edit, &reply, "desktop"))?;
        check(&db, "completed", "running", 0)?;
        emit(&mut db, end("question"))?;
        check(&db, "completed", "idle", 0)?;
    }
    Ok(())
}

#[test]
fn the_new_lease_must_confirm_each_of_the_previous_parallel_tasks() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let mut db = begin(tmp.path())?;
    for id in ["a", "b"] {
        db.on_event("s", 1, start(id), 0)?;
    }
    db.on_event("s", 1, DriverEvent::Finished(Finish::Completed), 0)?;
    let next = db
        .accept(&key(3), "s", 1, Action::Start("next", &driver()))?
        .lease_epoch;
    db.on_event("s", next, start("a"), 0)?;
    let cursor = db.events().cursor();
    db.on_event("s", 1, end("b"), 0)?;
    db.on_event("s", next, signal("b", interaction()), i64::MAX)?;
    assert_eq!(db.events().cursor(), cursor);
    assert_eq!(snapshot(&db, 0)?["session"]["activity"]["sync"], "unknown");
    db.on_event("s", next, start("b"), 0)?;
    assert_eq!(snapshot(&db, 0)?["session"]["activity"]["sync"], "current");
    db.on_event(
        "s",
        next,
        DriverEvent::Finished(Finish::Failed("failure".into())),
        0,
    )?;
    assert!(db.on_event("s", next, end("b"), 0)?.is_none());
    check(&db, "failed", "running", 0)?;
    db.on_event("s", next, end("a"), 0)?;
    check(&db, "failed", "idle", 0)
}

#[test]
fn restarting_with_a_pending_child_invalidates_the_card_but_not_the_unknown_work() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let mut db = begin(tmp.path())?;
    db.on_event("s", 1, start("child"), 0)?;
    db.on_event("s", 1, DriverEvent::Finished(Finish::Completed), 0)?;
    db.on_event("s", 1, task(interaction()), i64::MAX)?;
    check(&db, "completed", "waiting_approval", 1)?;
    let pending = db.pending.values().next().unwrap().clone();
    drop(db);

    let mut db = AccessStore::open(tmp.path(), None)?;
    let unknown = |db: &AccessStore| -> Result<()> {
        let data = snapshot(db, 0)?;
        assert_eq!(data["approvals"], json!([]));
        assert_eq!(data["session"]["state"], "completed");
        assert_eq!(data["session"]["activity"]["sync"], "unknown");
        assert_eq!(
            data["session"]["activity"].get("status"),
            Some(&Value::Null)
        );
        Ok(())
    };
    unknown(&db)?;
    assert!(
        db.accept(
            &key(4),
            "s",
            1,
            Action::Decide(&pending, &NativeDecision::Approve, "phone")
        )
        .is_err()
    );
    assert!(db.receipt(&key(4))?.is_none());
    let next = db
        .accept(&key(5), "s", 1, Action::Start("new", &driver()))?
        .lease_epoch;
    db.on_event("s", next, DriverEvent::Activity(Activity::Tracking), 0)?;
    check(&db, "running", "running", 0)?;
    db.on_event("s", 1, end("child"), 0)?;
    db.on_event("s", next, DriverEvent::Finished(Finish::Completed), 0)?;
    unknown(&db)?;
    drop(db);
    unknown(&AccessStore::open(tmp.path(), None)?)
}
