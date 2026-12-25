use super::{Fixture, HarnessNativeLifecycle, Request};
use serde_json::Value;
use serde_json::value::RawValue;

enum Frame {
    Request(usize, Request),
    Reply(u64, &'static str),
}

pub(super) struct Transcript {
    frames: Vec<Frame>,
    connections: usize,
}

impl Transcript {
    pub(super) fn new<F: Fixture>(cwd: &str) -> Self {
        let mut expected = Self {
            frames: Vec::new(),
            connections: 1,
        };
        expected.extend(0, F::handshake());
        expected.send(0, F::create(cwd));
        expected.extend(0, F::after_open());
        expected
    }

    pub(super) fn next_session<F: Fixture>(&mut self) -> usize {
        if F::LIFECYCLE == HarnessNativeLifecycle::SharedServer {
            return 0;
        }
        let index = self.connections;
        self.connections += 1;
        self.extend(index, F::handshake());
        index
    }

    pub(super) fn send(&mut self, index: usize, request: Request) {
        self.frames.push(Frame::Request(index, request));
    }

    pub(super) fn extend(&mut self, index: usize, requests: impl IntoIterator<Item = Request>) {
        for request in requests {
            self.send(index, request);
        }
    }

    pub(super) fn release<F: Fixture>(&mut self, index: usize, native: &str) {
        self.extend(index, F::release(native));
    }

    pub(super) fn reply(&mut self, id: u64, raw: &'static str) {
        self.frames.push(Frame::Reply(id, raw));
    }

    pub(super) fn check(&self, lines: &[String], launches: &[(u32, Vec<String>)]) {
        assert_eq!(launches.len(), self.connections, "connection count");
        assert_eq!(lines.len(), self.frames.len(), "frame count");
        let mut next_id = vec![1_u64; self.connections];
        for (line, frame) in lines.iter().zip(&self.frames) {
            let (pid, wire) = line.split_once('\t').expect("recorded process");
            let pid = pid.parse::<u32>().expect("PID");
            match frame {
                Frame::Reply(id, expected) => {
                    assert_eq!(pid, launches[0].0);
                    let reply: Reply = serde_json::from_str(wire).expect("approval reply");
                    assert!(
                        reply.id == *id && reply.result.get() == *expected,
                        "approval reply changed"
                    );
                }
                Frame::Request(index, (method, body)) => {
                    assert_eq!(pid, launches[*index].0, "wrong connection for {method}");
                    let rpc: Value = serde_json::from_str(wire).expect("request");
                    assert!(rpc["method"] == *method, "expected {method}");
                    if matches!(*method, "initialized" | "session/cancel") {
                        assert!(rpc.get("id").is_none(), "unexpected notification id");
                    } else {
                        assert!(rpc["id"] == next_id[*index], "request id for {method}");
                        next_id[*index] += 1;
                    }
                    assert!(rpc["params"] == *body, "unexpected parameters for {method}");
                    if *method == "initialized" {
                        assert!(rpc.get("params").is_none());
                    }
                    if matches!(*method, "turn/start" | "session/prompt") {
                        check_blocks(wire, body);
                    }
                }
            }
        }
    }
}

#[derive(serde::Deserialize)]
struct Reply<'a> {
    id: u64,
    #[serde(borrow)]
    result: &'a RawValue,
}

fn check_blocks(wire: &str, body: &Value) {
    #[derive(serde::Deserialize)]
    struct Envelope<'a> {
        #[serde(borrow)]
        params: Blocks<'a>,
    }
    #[derive(serde::Deserialize)]
    struct Blocks<'a> {
        #[serde(borrow, alias = "input")]
        prompt: &'a RawValue,
    }
    let frame: Envelope = serde_json::from_str(wire).expect("input blocks");
    let blocks = body.get("input").unwrap_or(&body["prompt"]);
    let text = serde_json::to_string(&blocks[0]["text"]).expect("text");
    let expected = format!(r#"[{{"text":{text},"type":"text"}}]"#);
    assert!(frame.params.prompt.get() == expected, "input bytes changed");
}
