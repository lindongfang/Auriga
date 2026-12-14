use super::{
    AcpDriverError, AcpLaunchConfig, AcpProtocolGeneration, Arc, BTreeMap, BufRead,
    MAX_ACP_LINE_BYTES, MOCK_OUT_ENV, ManagedProcessRegistry, SessionPromptParams, Value, Write,
    build_rt, connect_acp, env, fs, mock_spec, raw, unique_temp_dir, write_rpc,
};

pub(super) fn serve(mode: &str, reader: &mut impl BufRead, stdout: &mut impl Write) {
    let mut log = fs::File::create(env::var_os(MOCK_OUT_ENV).unwrap()).unwrap();
    let version = if mode == "ndc1" { 1 } else { 2 };
    for line in reader.lines().map_while(Result::ok) {
        writeln!(log, "{line}").unwrap();
        let msg: Value = serde_json::from_str(&line).unwrap();
        let result = match msg["method"].as_str() {
            Some("initialize") => serde_json::json!({"protocolVersion":version}),
            Some("session/prompt") if version == 1 => serde_json::json!({"stopReason":"end_turn"}),
            Some("session/prompt") => serde_json::json!({"messageId":"m"}),
            _ => panic!("unexpected request"),
        };
        write_rpc(
            stdout,
            &serde_json::json!({"jsonrpc":"2.0","id":msg["id"],"result":result}),
        );
    }
}

pub(super) fn run() {
    let rt = build_rt();
    for (mode, version) in [
        ("ndc1", AcpProtocolGeneration::V1),
        ("ndc2", AcpProtocolGeneration::V2),
    ] {
        let dir = unique_temp_dir(mode);
        fs::create_dir_all(&dir).unwrap();
        let log = dir.join("input");
        let registry = ManagedProcessRegistry::new();
        let cfg = AcpLaunchConfig::new(mock_spec(mode, Some(&log)));
        let (conn, _rx) = rt
            .block_on(connect_acp(Arc::clone(&registry), cfg))
            .unwrap();
        let pid = conn.pid().unwrap();
        assert_eq!(conn.protocol_generation(), version);
        let mut params = SessionPromptParams {
            session_id: format!("{} \t中文\"\\ ", "s".repeat(220)),
            prompt: vec![
                raw(r#"{"type":"text","text":" 中文\n\"\\ "}"#),
                raw(r#"{"type":"future", "n":900719925474099312345}"#),
            ],
            extra: BTreeMap::from([("x".into(), raw(r#"{ "more" : [1.20e+03] }"#))]),
        };
        let expected = format!(
            r#"{{"jsonrpc":"2.0","id":{},"method":"session/prompt","params":{}}}"#,
            u64::MAX,
            serde_json::to_string(&params).unwrap()
        );
        let n = expected.len();
        assert_eq!(params.budgeted_frame_len(n).unwrap(), n);
        assert_eq!(params.budgeted_frame_len(n + 1).unwrap(), n);
        assert!(matches!(
            params.budgeted_frame_len(n - 1),
            Err(AcpDriverError::LineTooLarge { .. })
        ));
        for _ in 0..2 {
            rt.block_on(conn.session_prompt(&params)).unwrap();
        }
        params.extra.insert("pad".into(), raw("\"\""));
        let pad = MAX_ACP_LINE_BYTES - params.budgeted_frame_len(usize::MAX).unwrap();
        let set_pad = |p: &mut SessionPromptParams, count| {
            p.extra
                .insert("pad".into(), raw(&format!("\"{}\"", "x".repeat(count))));
        };
        set_pad(&mut params, pad);
        assert_eq!(
            params.budgeted_frame_len(usize::MAX).unwrap(),
            MAX_ACP_LINE_BYTES
        );
        set_pad(&mut params, pad + 1);
        assert!(matches!(
            params.budgeted_frame_len(usize::MAX),
            Err(AcpDriverError::LineTooLarge { .. })
        ));
        // 当前真实编号仍是一位，连接按实际字节数接受硬限。
        set_pad(&mut params, pad + 19);
        rt.block_on(conn.session_prompt(&params)).unwrap();
        set_pad(&mut params, pad + 20);
        assert!(matches!(
            rt.block_on(conn.session_prompt(&params)),
            Err(AcpDriverError::LineTooLarge { .. })
        ));
        rt.block_on(conn.shutdown()).unwrap();
        assert!(!registry.is_pid_managed(pid));
        let lines = fs::read_to_string(&log).unwrap();
        fs::remove_dir_all(dir).unwrap();
        let frames: Vec<_> = lines.lines().collect();
        assert_eq!(frames.len(), 4);
        let first = serde_json::from_str::<Value>(frames[0]).unwrap()["id"]
            .as_u64()
            .unwrap();
        for (i, frame) in frames[1..3].iter().enumerate() {
            let id = first + 1 + i as u64;
            assert!(
                *frame == expected.replacen(&u64::MAX.to_string(), &id.to_string(), 1),
                "ACP request bytes differ"
            );
        }
        assert_eq!(frames[3].len(), MAX_ACP_LINE_BYTES);
        eprintln!("NDC-001 {mode} budget={n} prompts=3 hard_limit=1 rejected=1");
    }
}
