use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use auriga_plugin_spi::direct::{DriverEvent, Finish, Sink};
use auriga_plugin_spi::{EphemeralStreamEvent as Stream, ExtensionEvent};
use serde_json::{Value, json};

use crate::interaction::Request;
use crate::rpc::{Result, Writer};

pub struct State {
    pub thread: String,
    pub turn: Option<String>,
    pub requests: Mutex<HashMap<String, Request>>,
    pub commands: Mutex<HashSet<String>>,
    pub active: AtomicBool,
    pub disconnected: AtomicBool,
}

impl State {
    pub fn new(thread: String, turn: Option<String>) -> Arc<Self> {
        Arc::new(Self {
            thread,
            active: AtomicBool::new(turn.is_some()),
            turn,
            requests: Mutex::default(),
            commands: Mutex::default(),
            disconnected: AtomicBool::new(false),
        })
    }
}

pub struct Monitor {
    pub state: Arc<State>,
    pub sink: Sink,
    pub items: HashMap<String, Value>,
    pub usage_baseline: Option<(u64, u64)>,
}

impl Monitor {
    pub fn receive(&mut self, message: Result<Value>, writer: &Writer) {
        match message {
            Ok(message) => {
                if message["params"]["threadId"] != self.state.thread {
                    return;
                }
                if let Some(event) = self.event(&message) {
                    (self.sink)(event);
                } else if message.get("id").is_some() && self.is_current(&message["params"]) {
                    let _=writer.send(json!({"id":message["id"],"error":{"code":-32601,"message":"unsupported interaction"}}));
                }
            }
            Err(error) => {
                self.state.disconnected.store(true, Ordering::Release);
                if let Some(done) =
                    self.finish(Finish::Failed(format!("共享 daemon 连接已断开 {error:?}")))
                {
                    (self.sink)(done);
                }
            }
        }
    }

    fn is_current(&self, p: &Value) -> bool {
        self.state.active.load(Ordering::Acquire)
            && self
                .state
                .turn
                .as_deref()
                .is_some_and(|turn| p["turnId"] == turn || p["turn"]["id"] == turn)
    }

    fn finish(&mut self, result: Finish) -> Option<DriverEvent> {
        self.items.clear();
        self.state.requests.lock().unwrap().clear();
        self.state
            .active
            .swap(false, Ordering::AcqRel)
            .then_some(DriverEvent::Finished(result))
    }

    fn event(&mut self, m: &Value) -> Option<DriverEvent> {
        let method = m["method"].as_str()?;
        let p = &m["params"];
        if method == "serverRequest/resolved" {
            let key = p["requestId"].to_string();
            return self
                .state
                .requests
                .lock()
                .unwrap()
                .remove(&key)
                .map(|_| DriverEvent::Dismiss(key));
        }
        if !self.is_current(p) {
            return matches!(method, "turn/completed" | "item/completed")
                .then_some(DriverEvent::ExternalUpdated);
        }
        if m.get("id").is_some() {
            let item = p["itemId"]
                .as_str()
                .and_then(|id| self.items.get(id))
                .cloned();
            let (request, event) = Request::new(m, item)?;
            self.state
                .requests
                .lock()
                .unwrap()
                .insert(m["id"].to_string(), request);
            return Some(event);
        }
        let delta = || p["delta"].as_str().map(str::to_owned);
        match method {
            "turn/completed" => {
                let turn = &p["turn"];
                let terminal = match turn["status"].as_str()? {
                    "completed" => Finish::Completed,
                    "interrupted" => Finish::Cancelled,
                    _ => Finish::Failed(
                        turn["error"]["message"]
                            .as_str()
                            .unwrap_or("Codex 回合未完成")
                            .to_owned(),
                    ),
                };
                self.finish(terminal)
            }
            "item/agentMessage/delta" => Some(DriverEvent::Stream(Stream::TextDelta(delta()?))),
            "item/reasoning/summaryTextDelta" => {
                Some(DriverEvent::Stream(Stream::ReasoningDelta(delta()?)))
            }
            "item/commandExecution/outputDelta" | "item/fileChange/outputDelta" => {
                Some(DriverEvent::Stream(Stream::ToolOutputChunk(delta()?)))
            }
            "thread/tokenUsage/updated" => {
                // Each monitor belongs to one turn. Infer the previous turns' totals once,
                // so repeated notifications and multi-call turns both report the correct usage.
                let usage = &p["tokenUsage"];
                let input = usage["total"]["inputTokens"].as_u64()?;
                let output = usage["total"]["outputTokens"].as_u64()?;
                let (prior_input, prior_output) = *self.usage_baseline.get_or_insert((
                    input.checked_sub(usage["last"]["inputTokens"].as_u64()?)?,
                    output.checked_sub(usage["last"]["outputTokens"].as_u64()?)?,
                ));
                Some(DriverEvent::Usage {
                    input: input.checked_sub(prior_input)?,
                    output: output.checked_sub(prior_output)?,
                })
            }
            "item/started" | "item/completed" => {
                let item = &p["item"];
                let kind = item["type"].as_str()?;
                if matches!(kind, "agentMessage" | "reasoning" | "userMessage") {
                    return None;
                }
                let id = item["id"].as_str()?;
                if kind == "commandExecution" {
                    self.state.commands.lock().unwrap().insert(id.to_owned());
                }
                if method == "item/started" && matches!(kind, "commandExecution" | "fileChange") {
                    self.items.insert(id.to_string(), item.clone());
                } else {
                    self.items.remove(id);
                }
                Some(extension(
                    method,
                    p,
                    item["command"].as_str().unwrap_or(kind),
                ))
            }
            "turn/started" | "item/reasoning/textDelta" | "rawResponseItem/completed" => None,
            _ => Some(extension(method, p, method)),
        }
    }
}

fn extension(method: &str, p: &Value, summary: &str) -> DriverEvent {
    DriverEvent::Extension(ExtensionEvent {
        namespace: "codex".into(),
        event_type: method.into(),
        summary: summary.to_owned(),
        payload_json: p.to_string(),
        display_hint: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usage_excludes_earlier_turns_and_counts_each_call_once() {
        let mut monitor = Monitor {
            state: State::new("thread".into(), Some("ours".into())),
            sink: Arc::new(|_| {}),
            items: HashMap::new(),
            usage_baseline: None,
        };
        let usage = |input, output| {
            json!({"method":"thread/tokenUsage/updated","params":{
                "turnId":"ours","tokenUsage":{"total":{"inputTokens":input,"outputTokens":output},
                "last":{"inputTokens":23,"outputTokens":9}}
            }})
        };
        for _ in 0..2 {
            assert!(matches!(
                monitor.event(&usage(46, 18)),
                Some(DriverEvent::Usage {
                    input: 23,
                    output: 9
                })
            ));
        }
        assert!(matches!(
            monitor.event(&usage(69, 27)),
            Some(DriverEvent::Usage {
                input: 46,
                output: 18
            })
        ));
    }

    #[test]
    fn other_turns_can_invalidate_history_but_never_finish_our_turn() {
        let mut monitor = Monitor {
            state: State::new("thread".into(), Some("ours".into())),
            sink: Arc::new(|_| {}),
            items: HashMap::new(),
            usage_baseline: None,
        };
        let completed = |id| json!({"method":"turn/completed","params":{"threadId":"thread","turn":{"id":id,"status":"interrupted"}}});
        assert!(matches!(
            monitor.event(&completed("other")),
            Some(DriverEvent::ExternalUpdated)
        ));
        assert!(monitor.state.active.load(Ordering::Acquire));
        assert!(matches!(
            monitor.event(&completed("ours")),
            Some(DriverEvent::Finished(Finish::Cancelled))
        ));
        assert!(!monitor.state.active.load(Ordering::Acquire));
    }
}
