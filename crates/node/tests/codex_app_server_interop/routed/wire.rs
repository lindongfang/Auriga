//! 用受控进程实收的 JSON 行作对照。所有比较先于打印，错误只返回固定的类别。
use super::TempTestDir;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::Path;

const B: &str = "codex-raw-root-1";
const A: &str = "codex-raw-root-2";
const ACCEPT: &str = r#""result":{"decision":"accept"}"#;
const CANCEL: &str = r#""result":{"decision":"cancel"}"#;
const DECLINE: &str = r#""result":{"decision":"decline"}"#;
const LEFT: &str = r#""result":{"answers":{"choice":{"answers":["left"]}}}"#;
const RIGHT: &str = r#""result":{"answers":{"choice":{"answers":["right"]}}}"#;
const EMPTY: &str = r#""result":{"answers":{}}"#;
const UNKNOWN: &str =
    r#""error":{"code":-32601,"message":"method not supported by Auriga client"}"#;

pub(super) struct Capture {
    cwd: String,
    frames: Vec<String>,
}

impl Capture {
    pub(super) fn read(tmp: &TempTestDir, pid: u32) -> Self {
        let meta = std::fs::read_to_string(tmp.sub("meta")).expect("launch record");
        let mut pids = meta.lines().filter_map(|s| s.strip_prefix("PID="));
        assert!(
            pids.next() == Some(pid.to_string().as_str()) && pids.next().is_none(),
            "driver process identity"
        );
        let mut args = meta.lines().filter_map(|s| s.strip_prefix("ARGS="));
        assert!(
            args.next() == Some("[]") && args.next().is_none(),
            "driver arguments"
        );
        let frames = std::fs::read_to_string(tmp.sub("stdin"))
            .expect("complete wire")
            .lines()
            .map(|line| {
                let (sender, raw) = line.split_once('\t').expect("wire record");
                assert!(sender == pid.to_string(), "different driver instance");
                raw.to_owned()
            })
            .collect();
        Self {
            cwd: tmp.sub("workspace").to_string_lossy().into_owned(),
            frames,
        }
    }

    // 经客户端建会话时，宿主会先解析工作区物理路径。直接适配器用例保留传入路径。
    pub(super) fn read_for_session(tmp: &TempTestDir, pid: u32) -> Self {
        let mut capture = Self::read(tmp, pid);
        capture.cwd = resolve_session_cwd(&tmp.sub("workspace"));
        capture
    }

    pub(super) fn cwd(&self) -> &str {
        &self.cwd
    }

    pub(super) fn len(&self) -> usize {
        self.frames.len()
    }

    pub(super) fn verify_trees(&self, prompt: &str, question: Option<bool>) {
        let expected = self.expected_trees(prompt, question, &self.cwd);
        expected.verify(&self.frames);
        if question == Some(true) {
            expected.reject_mutations(&self.frames);
        }
        println!(
            "handshake=1 models=2 starts=2 turns=2 releases=2 replies={}",
            expected.replies.len()
        );
    }

    pub(super) fn expect_trees_request_mismatch(
        &self,
        prompt: &str,
        question: Option<bool>,
        wrong_cwd: &str,
    ) {
        let expected = self.expected_trees(prompt, question, wrong_cwd);
        assert_eq!(
            expected.check(&self.frames),
            Err("request bytes"),
            "不同 cwd 拼写或目录必须被逐字节校验拒绝"
        );
    }

    pub(super) fn expect_trees_mutated_cwd_rejected(
        &self,
        prompt: &str,
        question: Option<bool>,
        foreign_cwd: &str,
    ) {
        let expected = self.expected_trees(prompt, question, &self.cwd);
        let from = format!(r#""cwd":{}"#, json!(&self.cwd));
        let to = format!(r#""cwd":{}"#, json!(foreign_cwd));
        assert_ne!(from, to, "变异目标 cwd 必须与原物理路径不同");
        expected.reject_changed(&self.frames, &from, &to, "request bytes");
    }

    fn expected_trees(&self, prompt: &str, question: Option<bool>, cwd: &str) -> Expected {
        let mut expected = Expected::new();
        expected.start(cwd);
        expected.turn(B, "先委派 Y");
        expected.start(cwd);
        expected.turn(A, prompt);
        if let Some(question) = question {
            expected.reply(" x-first ", if question { LEFT } else { ACCEPT });
            expected.reply("y-approve", DECLINE);
            expected.reply("y-unknown", UNKNOWN);
            expected.reply("y-ask", RIGHT);
        } else {
            expected.reply("unbound-approval", CANCEL);
            expected.reply("unbound-question", EMPTY);
            expected.reply("unbound-unknown", UNKNOWN);
        }
        // 两棵树的正常停机可按任一顺序释放，每个目标恰好一次。
        let release_b_first = self
            .frames
            .get(self.frames.len().saturating_sub(2))
            .is_some_and(|raw| raw.contains(B));
        let (first, second) = if release_b_first { (B, A) } else { (A, B) };
        expected.release(first);
        expected.release(second);
        expected
    }

    pub(super) fn verify_lifecycle(&self, a: &str, b: &str, cancelled: &str) {
        assert!(a == A && b == B && cancelled == "turn-2", "native targets");
        let mut expected = Expected::new();
        expected.start(&self.cwd);
        expected.start(&self.cwd);
        expected.reply("first", ACCEPT);
        expected.turn(b, "sibling");
        expected.turn(a, "cancel");
        expected.call(
            "turn/interrupt",
            &format!(
                r#"{{"threadId":{},"turnId":{}}}"#,
                json!(a),
                json!(cancelled)
            ),
        );
        expected.turn(a, "reuse");
        expected.release(a);
        expected.reply("old-approval", CANCEL);
        expected.reply("old-question", EMPTY);
        expected.reply("old-unknown", UNKNOWN);
        expected.call(
            "thread/resume",
            &format!(r#"{{"threadId":{},"cwd":{}}}"#, json!(a), json!(self.cwd)),
        );
        expected.call("model/list", "{}");
        expected.reply("fresh", ACCEPT);
        expected.turn(a, "restored");
        expected.release(a);
        expected.release(b);
        expected.verify(&self.frames);
        expected.reject_changed(
            &self.frames,
            r#""threadId":"codex-raw-root-2","cwd":"#,
            r#""threadId":"other","cwd":"#,
            "request bytes",
        );
        println!("CDRT-007 reaped=1 turns=4 interrupt=1 resume=1 replies=5");
    }
}

#[derive(Default)]
struct Expected {
    requests: Vec<String>,
    replies: BTreeMap<&'static str, String>,
    next_id: usize,
}

impl Expected {
    fn new() -> Self {
        let mut expected = Self::default();
        let init = format!(
            r#"{{"clientInfo":{{"name":"auriga","title":"Auriga","version":"{}"}},"capabilities":{{"experimentalApi":false}}}}"#,
            env!("CARGO_PKG_VERSION")
        );
        expected.call("initialize", &init);
        expected.requests.push(r#"{"method":"initialized"}"#.into());
        expected
    }

    fn call(&mut self, method: &str, params: &str) {
        self.next_id += 1;
        self.requests.push(format!(
            r#"{{"id":{},"method":"{method}","params":{params}}}"#,
            self.next_id
        ));
    }

    fn start(&mut self, cwd: &str) {
        self.call("thread/start", &json!({"cwd":cwd}).to_string());
        self.call("model/list", "{}");
    }

    fn turn(&mut self, thread: &str, text: &str) {
        let input = json!([{"type":"text","text":text}]);
        self.call(
            "turn/start",
            &format!(r#"{{"threadId":{},"input":{input}}}"#, json!(thread)),
        );
    }

    fn release(&mut self, thread: &str) {
        self.call(
            "thread/unsubscribe",
            &json!({"threadId":thread}).to_string(),
        );
    }

    fn reply(&mut self, id: &'static str, body: &str) {
        let raw = format!(r#"{{"id":{},{body}}}"#, json!(id));
        assert!(
            self.replies.insert(id, raw).is_none(),
            "fixture reply collision"
        );
    }

    fn check(&self, frames: &[String]) -> Result<(), &'static str> {
        let mut requests = self.requests.iter();
        let mut replies = self.replies.clone();
        for raw in frames {
            let event: Value = serde_json::from_str(raw).map_err(|_| "invalid JSON")?;
            if event.get("method").is_some() {
                let expected = requests.next().ok_or("extra request")?;
                if raw != expected {
                    return Err("request bytes");
                }
            } else {
                let id = event["id"].as_str().ok_or("reply id")?;
                let expected = replies.remove(id).ok_or("unexpected reply")?;
                if *raw != expected {
                    return Err("reply bytes");
                }
            }
        }
        if requests.next().is_some() || !replies.is_empty() {
            return Err("incomplete exchange");
        }
        Ok(())
    }

    fn verify(&self, frames: &[String]) {
        if let Err(category) = self.check(frames) {
            if category == "request bytes" {
                let diag = self.describe_request_mismatch(frames);
                panic!("wire mismatch: {category} ({diag})");
            }
            panic!("wire mismatch: {category}");
        }
    }

    /// 仅输出固定白名单方法分类与布尔特征，严禁打印原始路径、报文或正文。
    fn describe_request_mismatch(&self, frames: &[String]) -> String {
        let mut requests = self.requests.iter();
        let mut request_index = 0usize;
        for raw in frames {
            let Ok(actual) = serde_json::from_str::<Value>(raw) else {
                break;
            };
            if actual.get("method").is_none() {
                continue;
            }
            request_index += 1;
            let Some(expected_raw) = requests.next() else {
                break;
            };
            if raw != expected_raw {
                let expected = serde_json::from_str::<Value>(expected_raw).ok();
                let actual_method = classify_method(actual.get("method").and_then(Value::as_str));
                let expected_method = classify_method(
                    expected
                        .as_ref()
                        .and_then(|v| v.get("method"))
                        .and_then(Value::as_str),
                );
                let actual_cwd = actual
                    .get("params")
                    .and_then(|p| p.get("cwd"))
                    .and_then(Value::as_str);
                let expected_cwd = expected
                    .as_ref()
                    .and_then(|v| v.get("params"))
                    .and_then(|p| p.get("cwd"))
                    .and_then(Value::as_str);
                let cwd_only = match (actual_cwd, expected_cwd) {
                    (Some(a), Some(e)) if a != e => {
                        let from = format!(r#""cwd":{}"#, json!(e));
                        let to = format!(r#""cwd":{}"#, json!(a));
                        expected_raw.contains(&from) && expected_raw.replacen(&from, &to, 1) == *raw
                    }
                    _ => false,
                };
                let same_physical_cwd = match (actual_cwd, expected_cwd) {
                    (Some(a), Some(e)) => {
                        matches!(
                            (std::fs::canonicalize(a), std::fs::canonicalize(e)),
                            (Ok(pa), Ok(pe)) if pa == pe
                        )
                    }
                    _ => false,
                };
                return format!(
                    "request={request_index} actual_method={actual_method} expected_method={expected_method} cwd_only={cwd_only} same_physical_cwd={same_physical_cwd}"
                );
            }
        }
        "request=0 actual_method=unknown expected_method=unknown cwd_only=false same_physical_cwd=false".to_owned()
    }

    fn reject_changed(&self, frames: &[String], from: &str, to: &str, category: &str) {
        let mut altered = frames.to_vec();
        let raw = altered
            .iter_mut()
            .find(|s| s.contains(from))
            .expect("mutation target");
        *raw = raw.replacen(from, to, 1);
        assert!(
            self.check(&altered) == Err(category),
            "undetected wire change"
        );
    }

    fn reject_mutations(&self, frames: &[String]) {
        for (from, to) in [
            (
                r#""input":["#,
                r#""input":[{"type":"text","text":"extra"},"#,
            ),
            (r#""type":"text""#, r#""type":"text","context":"extra""#),
            (r#""cwd":""#, r#""cwd":"other"#),
            (r#""id":2,"#, r#""id":1,"#),
        ] {
            self.reject_changed(frames, from, to, "request bytes");
        }
        for to in [r#""left","extra""#, r#""\u006ceft""#] {
            self.reject_changed(frames, r#""left""#, to, "reply bytes");
        }
        let mut duplicate = frames.to_vec();
        duplicate.push(self.replies[" x-first "].clone());
        assert!(
            self.check(&duplicate) == Err("unexpected reply"),
            "repeated reply"
        );
        println!("CDRT-008 rejected_wire_changes=7");
    }
}

/// 从夹具目录独立解析工作区物理路径，并与平台规范化契约交叉核验。
///
/// 不读取实测帧反推期望；直接适配器用例仍通过 [`Capture::read`] 保留传入路径原值。
fn resolve_session_cwd(workspace: &Path) -> String {
    assert!(workspace.is_dir(), "workspace fixture directory must exist");
    let raw_canonical = std::fs::canonicalize(workspace).expect("canonicalize fixture workspace");
    let independent = {
        #[cfg(windows)]
        {
            let text = raw_canonical.to_string_lossy();
            let stripped = if let Some(unc_tail) = text.strip_prefix(r"\\?\UNC\") {
                format!(r"\\{unc_tail}")
            } else if let Some(drive_tail) = text.strip_prefix(r"\\?\") {
                drive_tail.to_owned()
            } else {
                text.into_owned()
            };
            let bytes = stripped.as_bytes();
            if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
                let mut chars: Vec<char> = stripped.chars().collect();
                chars[0] = chars[0].to_ascii_uppercase();
                chars.into_iter().collect::<String>()
            } else {
                stripped
            }
        }
        #[cfg(not(windows))]
        {
            raw_canonical.to_string_lossy().into_owned()
        }
    };
    let platform = auriga_platform::paths::canonicalize_workspace_path(workspace)
        .expect("platform canonical workspace")
        .to_string_lossy()
        .into_owned();
    assert_eq!(
        independent, platform,
        "夹具独立物理路径解析与平台工作区规范化契约不一致"
    );
    independent
}

fn classify_method(method: Option<&str>) -> &'static str {
    match method {
        Some("initialize") => "initialize",
        Some("initialized") => "initialized",
        Some("thread/start") => "thread/start",
        Some("thread/resume") => "thread/resume",
        Some("thread/unsubscribe") => "thread/unsubscribe",
        Some("model/list") => "model/list",
        Some("turn/start") => "turn/start",
        Some("turn/interrupt") => "turn/interrupt",
        Some(_) => "other",
        None => "missing",
    }
}

#[test]
fn routed_wire_mismatch_summary_is_redacted_and_distinguishes_cwd_only() {
    let tmp = TempTestDir::new("wire-diag-redacted");
    let ws = tmp.sub("private-workspace-sentinel");
    let other = tmp.sub("private-other-sentinel");
    std::fs::create_dir_all(&ws).expect("workspace");
    std::fs::create_dir_all(&other).expect("other");

    let canonical = resolve_session_cwd(&ws);
    let alias = ws
        .join(".")
        .join("..")
        .join("private-workspace-sentinel")
        .to_string_lossy()
        .into_owned();
    let foreign = resolve_session_cwd(&other);
    assert_ne!(alias, canonical);

    let mut expected = Expected::new();
    expected.start(&canonical);

    // 1. 同物理目录别名差异：必须被逐字节拒绝，且脱敏摘要识别为 cwd_only=true, same_physical_cwd=true。
    let mut alias_frames = expected.requests.clone();
    alias_frames[2] = format!(
        r#"{{"id":2,"method":"thread/start","params":{}}}"#,
        json!({"cwd": &alias})
    );
    assert_eq!(expected.check(&alias_frames), Err("request bytes"));
    let alias_diag = expected.describe_request_mismatch(&alias_frames);
    assert_eq!(
        alias_diag,
        "request=3 actual_method=thread/start expected_method=thread/start cwd_only=true same_physical_cwd=true"
    );
    assert!(!alias_diag.contains("private-workspace-sentinel"));

    // 2. 不同物理目录（真实错误）：必须被逐字节拒绝，且 same_physical_cwd=false。
    let mut foreign_frames = expected.requests.clone();
    foreign_frames[2] = format!(
        r#"{{"id":2,"method":"thread/start","params":{}}}"#,
        json!({"cwd": &foreign})
    );
    assert_eq!(expected.check(&foreign_frames), Err("request bytes"));
    let foreign_diag = expected.describe_request_mismatch(&foreign_frames);
    assert_eq!(
        foreign_diag,
        "request=3 actual_method=thread/start expected_method=thread/start cwd_only=true same_physical_cwd=false"
    );
    assert!(!foreign_diag.contains("private-other-sentinel"));

    // 3. 含额外字段的真实协议变异：cwd_only=false，且不回显正文或敏感哨兵。
    let mut mutated_frames = expected.requests.clone();
    mutated_frames[2] = format!(
        r#"{{"id":2,"method":"thread/start","params":{{"cwd":{},"extra":"SECRET_SENTINEL"}}}}"#,
        json!(&canonical)
    );
    assert_eq!(expected.check(&mutated_frames), Err("request bytes"));
    let mutated_diag = expected.describe_request_mismatch(&mutated_frames);
    assert_eq!(
        mutated_diag,
        "request=3 actual_method=thread/start expected_method=thread/start cwd_only=false same_physical_cwd=true"
    );
    assert!(!mutated_diag.contains("SECRET_SENTINEL"));
}
