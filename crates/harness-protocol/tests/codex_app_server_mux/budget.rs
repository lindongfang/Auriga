use super::{
    Arc, BTreeMap, BufRead, CodexAppServerLaunchConfig, DriverError, MAX_CODEX_LINE_BYTES,
    ManagedProcessRegistry, Path, RawValue, TempTestDir, TurnStartParams, Value, Write, build_rt,
    complete_mock_handshake, connect_codex_app_server, fs, json, mock_spec, read_next_json,
    write_json_line,
};
use auriga_harness_protocol::{CodexSandboxPolicy, TurnSteerParams};

pub(super) fn serve(reader: &mut impl BufRead, stdout: &mut impl Write, log: Option<&Path>) {
    complete_mock_handshake(reader, stdout, log);
    while let Some(msg) = read_next_json(reader, log) {
        let result = match msg["method"].as_str() {
            Some("turn/start") => json!({"turn":{"id":"turn", "status":"inProgress"}}),
            Some("turn/steer") => json!({"turnId":"turn"}),
            _ => panic!("unexpected operation"),
        };
        write_json_line(stdout, &json!({"id":msg["id"],"result":result}));
    }
}

fn expected(
    method: &str,
    params: &impl serde::Serialize,
    count: impl Fn(usize) -> Result<usize, DriverError>,
) -> String {
    let expected = format!(
        r#"{{"id":{},"method":"{method}","params":{}}}"#,
        u64::MAX,
        serde_json::to_string(params).unwrap()
    );
    let n = expected.len();
    assert_eq!(count(n).unwrap(), n);
    assert_eq!(count(n + 1).unwrap(), n);
    assert!(matches!(
        count(n - 1),
        Err(DriverError::LineTooLarge { .. })
    ));
    expected
}

pub(super) fn run() {
    let dir = TempTestDir::new("ndc-turn");
    let log = dir.path.join("input");
    let registry = ManagedProcessRegistry::new();
    let cfg = CodexAppServerLaunchConfig::new(mock_spec("ndc-budget", Some(&log), None, None));
    build_rt().block_on(async {
        let (conn, _rx) = connect_codex_app_server(Arc::clone(&registry), cfg)
            .await
            .unwrap();
        let pid = conn.pid().unwrap();
        let raw = |s: &str| RawValue::from_string(s.to_owned()).unwrap();
        let mut start = TurnStartParams {
            thread_id: format!("{} 中文\\\" ", "t".repeat(210)),
            input: vec![
                raw(r#"{"type":"text","text":" 中文\n\"\\ "}"#),
                raw(r#"{"type":"future", "n":900719925474099312345}"#),
            ],
            cwd: Some("a\\b".into()),
            effort: Some("high".into()),
            model: Some("m".into()),
            approval_policy: Some("on-request".into()),
            sandbox_policy: Some(CodexSandboxPolicy::ReadOnly),
            extra: BTreeMap::from([("x".into(), raw(r#"{ "more" : [1.20e+03] }"#))]),
        };
        let mut steer = TurnSteerParams {
            thread_id: start.thread_id.clone(),
            expected_turn_id: " 预期回合\\\" ".into(),
            input: start.input.clone(),
            client_user_message_id: Some("m".into()),
            extra: start.extra.clone(),
        };
        let first = expected("turn/start", &start, |n| start.budgeted_frame_len(n));
        conn.turn_start(&start).await.unwrap();
        let second = expected("turn/steer", &steer, |n| steer.budgeted_frame_len(n));
        conn.turn_steer(&steer).await.unwrap();
        for (params, method_len) in [
            (&mut start.extra, first.len()),
            (&mut steer.extra, second.len()),
        ] {
            params.insert(
                "pad".into(),
                raw(&format!(
                    "\"{}\"",
                    "a".repeat(MAX_CODEX_LINE_BYTES - method_len - r#","pad":"""#.len())
                )),
            );
        }
        assert_eq!(
            start.budgeted_frame_len(usize::MAX).unwrap(),
            MAX_CODEX_LINE_BYTES
        );
        assert_eq!(
            steer.budgeted_frame_len(usize::MAX).unwrap(),
            MAX_CODEX_LINE_BYTES
        );
        start.thread_id.push('a');
        steer.expected_turn_id.push('a');
        assert!(matches!(
            start.budgeted_frame_len(usize::MAX),
            Err(DriverError::LineTooLarge { .. })
        ));
        assert!(matches!(
            steer.budgeted_frame_len(usize::MAX),
            Err(DriverError::LineTooLarge { .. })
        ));
        start.thread_id.push_str(&"a".repeat(18));
        steer.expected_turn_id.push_str(&"a".repeat(18));
        conn.turn_start(&start).await.unwrap();
        conn.turn_steer(&steer).await.unwrap();
        start.thread_id.push('a');
        steer.expected_turn_id.push('a');
        assert!(matches!(
            conn.turn_start(&start).await,
            Err(DriverError::LineTooLarge { .. })
        ));
        assert!(matches!(
            conn.turn_steer(&steer).await,
            Err(DriverError::LineTooLarge { .. })
        ));
        conn.shutdown().await.unwrap();
        assert!(!registry.is_pid_managed(pid));
        let lines = fs::read_to_string(&log).unwrap();
        let frames: Vec<_> = lines.lines().collect();
        assert_eq!(frames.len(), 6);
        let init_id = serde_json::from_str::<Value>(frames[0]).unwrap()["id"]
            .as_u64()
            .unwrap();
        for (i, request) in [first, second].into_iter().enumerate() {
            let actual = request.replacen(
                &u64::MAX.to_string(),
                &(init_id + 1 + i as u64).to_string(),
                1,
            );
            assert!(frames[i + 2] == actual, "Codex request bytes differ");
            assert_eq!(frames[i + 4].len(), MAX_CODEX_LINE_BYTES);
        }
        eprintln!("NDC-001 codex requests=4 hard_limit=2 rejected=2");
    });
}
