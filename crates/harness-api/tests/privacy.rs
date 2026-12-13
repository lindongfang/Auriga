use auriga_harness_api::{HarnessLaunchSpec, SessionOptionPatch, TurnPromptOptions};

#[test]
fn debug_does_not_reveal_config_or_workspace() {
    let secret = "private-sentinel";
    let patch = SessionOptionPatch {
        model: Some(secret.into()),
        ..Default::default()
    };
    let options = TurnPromptOptions {
        effort: Some(secret.into()),
        ..Default::default()
    };
    let launch = HarnessLaunchSpec {
        harness_id: "example".into(),
        workspace_path: secret.into(),
        root_session_id: None,
    };
    for output in [
        format!("{patch:?}"),
        format!("{options:#?}"),
        format!("{launch:?}"),
    ] {
        assert!(!output.contains(secret));
    }
}

#[test]
fn structured_blocks_preserve_lexical_content_without_debug_leaks() {
    use auriga_harness_api::{ContentBlock, ContentDelta, DeltaMergeMode, mpsc};
    let raw = r#"{"id":9007199254740993,"private":"sentinel"}"#;
    let blocks = vec![
        ContentBlock::Text("  sentinel\n".into()),
        ContentBlock::Tool {
            call_id: "a".into(),
            raw_json: raw.into(),
        },
        ContentBlock::Extension {
            name: "extra".into(),
            raw_json: raw.into(),
        },
    ];
    let (tx, mut rx) = mpsc::channel(1);
    tx.try_send(ContentDelta {
        item_key: "item".into(),
        blocks: blocks.clone(),
        merge_mode: DeltaMergeMode::Append,
    })
    .unwrap();
    let delta = rx.try_recv().unwrap();
    assert_eq!(delta.blocks, blocks);
    assert!(!format!("{delta:?} {:?}", delta.blocks).contains("sentinel"));
}
