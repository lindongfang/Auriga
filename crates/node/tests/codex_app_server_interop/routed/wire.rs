//! 用受控进程实收的 JSON 行作对照。所有比较先于打印，错误只返回固定的类别。
use super::TempTestDir;
use serde_json::{Value, json};
use std::collections::BTreeMap;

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

    pub(super) fn len(&self) -> usize {
        self.frames.len()
    }

    pub(super) fn verify_trees(&self, prompt: &str, question: Option<bool>) {
        let mut expected = Expected::new();
        expected.start(&self.cwd);
        expected.turn(B, "先委派 Y");
        expected.start(&self.cwd);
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
        expected.verify(&self.frames);
        if question == Some(true) {
            expected.reject_mutations(&self.frames);
        }
        println!(
            "handshake=1 models=2 starts=2 turns=2 releases=2 replies={}",
            expected.replies.len()
        );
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
            panic!("wire mismatch: {category}");
        }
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
