use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use auriga_platform::fs_guard::is_same_or_within_root;
use auriga_plugin_spi::direct::{Activity, DriverEvent, Finish, Sink};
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

    fn interaction(&self, m: &Value, item: Option<Value>) -> Option<DriverEvent> {
        let (request, event) = Request::new(m, item)?;
        let DriverEvent::Interaction { request_id, .. } = &event else {
            return None;
        };
        self.requests
            .lock()
            .unwrap()
            .entry(request_id.clone())
            .or_insert(request);
        Some(event)
    }

    fn resolve(&self, thread: &str, turn: &str, id: &Value) -> Option<DriverEvent> {
        let key = Request::key(thread, turn, id);
        self.requests
            .lock()
            .unwrap()
            .remove(&key)
            .map(|_| DriverEvent::Dismiss(key))
    }

    fn clear_requests(&self, thread: &str) {
        self.requests
            .lock()
            .unwrap()
            .retain(|_, request| request.thread != thread);
    }
}

enum Child {
    Starting,
    Running { turn: String, task: String },
    Ended(String),
}

pub struct Monitor {
    state: Arc<State>,
    sink: Sink,
    cwd: String,
    children: HashMap<String, Child>,
    items: HashMap<(String, String), Value>,
    usage_baseline: Option<(u64, u64)>,
}

impl Monitor {
    pub fn new(state: Arc<State>, cwd: String, sink: Sink) -> Self {
        Self {
            state,
            sink,
            cwd,
            children: HashMap::new(),
            items: HashMap::new(),
            usage_baseline: None,
        }
    }

    pub fn receive(&mut self, message: Result<Value>, writer: &Writer) {
        match message {
            Ok(message) => {
                if let Some(event) = self.route(&message) {
                    (self.sink)(event);
                } else if message.get("id").is_some()
                    && message["params"]["threadId"] == self.state.thread
                    && self.is_current(&message["params"])
                    && message["params"]["isBlocking"] != false
                {
                    let _=writer.send(json!({"id":message["id"],"error":{"code":-32601,"message":"unsupported interaction"}}));
                }
            }
            Err(error) => {
                self.state.disconnected.store(true, Ordering::Release);
                self.state.requests.lock().unwrap().clear();
                if self.state.active.load(Ordering::Acquire)
                    || self
                        .children
                        .values()
                        .any(|child| !matches!(child, Child::Ended(_)))
                {
                    (self.sink)(DriverEvent::Activity(Activity::Lost));
                }
                if let Some(done) =
                    self.finish(Finish::Failed(format!("共享 daemon 连接已断开 {error:?}")))
                {
                    (self.sink)(done);
                }
            }
        }
    }

    fn route(&mut self, m: &Value) -> Option<DriverEvent> {
        let p = &m["params"];
        let thread = p["threadId"].as_str()?;
        if p["isBlocking"] == false && m["method"] == "item/tool/requestUserInput" {
            return None;
        }
        if thread == self.state.thread {
            return self.event(m);
        }
        let child = self.children.get(thread)?;
        let method = m["method"].as_str()?;
        if method == "turn/started" {
            let turn = p["turn"]["id"].as_str()?;
            if turn.is_empty() || p["turn"]["rootTurnId"] != self.state.turn.as_deref()? {
                return None;
            }
            let (task, announce) = match child {
                Child::Starting => (thread.to_owned(), false),
                Child::Ended(previous) if previous != turn => (turn.to_owned(), true),
                _ => return None,
            };
            self.children.insert(
                thread.into(),
                Child::Running {
                    turn: turn.into(),
                    task: task.clone(),
                },
            );
            return announce.then_some(DriverEvent::Activity(Activity::Started(task)));
        }
        if method == "turn/completed" {
            let id = p["turn"]["id"].as_str()?;
            let task_id = match child {
                Child::Running { turn, task } if turn == id => task.clone(),
                Child::Starting
                    if !id.is_empty()
                        && p["turn"]["rootTurnId"] == self.state.turn.as_deref()? =>
                {
                    thread.to_owned()
                }
                _ => return None,
            };
            self.children.insert(thread.into(), Child::Ended(id.into()));
            self.clear_thread(thread);
            return Some(DriverEvent::Activity(Activity::Ended(task_id)));
        }
        let Child::Running { turn, task } = child else {
            return None;
        };
        let event = if method == "serverRequest/resolved" {
            self.state.resolve(thread, turn, &p["requestId"])?
        } else if p["turnId"] == *turn {
            if m.get("id").is_none() {
                self.item(thread, method, &p["item"]);
                return None;
            }
            self.interaction(thread, m)?
        } else {
            return None;
        };
        Some(DriverEvent::Activity(Activity::Signal {
            task_id: task.clone(),
            event: Box::new(event),
        }))
    }

    fn item(&mut self, thread: &str, method: &str, item: &Value) {
        let Some(id) = item["id"].as_str() else {
            return;
        };
        if item["type"] == "collabAgentToolCall"
            && item["tool"] == "spawnAgent"
            && method == "item/completed"
            && item["status"] == "completed"
            && item["senderThreadId"] == thread
        {
            for receiver in item["receiverThreadIds"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
            {
                if receiver.is_empty()
                    || receiver == self.state.thread
                    || self.children.contains_key(receiver)
                    || matches!(
                        item["agentsStates"][receiver]["status"].as_str(),
                        Some("completed" | "errored" | "shutdown" | "interrupted")
                    )
                {
                    continue;
                }
                self.children.insert(receiver.to_owned(), Child::Starting);
                (self.sink)(DriverEvent::Activity(Activity::Started(
                    receiver.to_owned(),
                )));
            }
        }
        if matches!(
            item["type"].as_str(),
            Some("commandExecution" | "fileChange")
        ) {
            let key = (thread.to_owned(), id.to_owned());
            if method == "item/started" {
                self.items.insert(key, item.clone());
            } else if method == "item/completed" {
                self.items.remove(&key);
            }
        }
    }

    fn interaction(&self, thread: &str, m: &Value) -> Option<DriverEvent> {
        let p = &m["params"];
        let item = p["itemId"]
            .as_str()
            .and_then(|id| self.items.get(&(thread.to_owned(), id.to_owned())));
        if thread != self.state.thread {
            for path in [
                p.get("cwd"),
                p.get("grantRoot"),
                item.and_then(|v| v.get("cwd")),
            ]
            .into_iter()
            .flatten()
            .filter(|v| !v.is_null())
            {
                if !is_same_or_within_root(path.as_str()?, &self.cwd) {
                    return None;
                }
            }
        }
        self.state.interaction(m, item.cloned())
    }

    fn clear_thread(&mut self, thread: &str) {
        self.items.retain(|(key, _), _| key != thread);
        self.state.clear_requests(thread);
    }

    fn is_current(&self, p: &Value) -> bool {
        self.state.active.load(Ordering::Acquire)
            && self.state.turn.as_deref().is_some_and(|turn| {
                p["turnId"].as_str().or_else(|| p["turn"]["id"].as_str()) == Some(turn)
            })
    }

    fn finish(&mut self, result: Finish) -> Option<DriverEvent> {
        self.clear_thread(&self.state.thread.clone());
        self.state
            .active
            .swap(false, Ordering::AcqRel)
            .then_some(DriverEvent::Finished(result))
    }

    fn event(&mut self, m: &Value) -> Option<DriverEvent> {
        let method = m["method"].as_str()?;
        let p = &m["params"];
        if method == "serverRequest/resolved" {
            return self.state.resolve(
                &self.state.thread,
                self.state.turn.as_deref()?,
                &p["requestId"],
            );
        }
        if !self.is_current(p) {
            return matches!(method, "turn/completed" | "item/completed")
                .then_some(DriverEvent::ExternalUpdated);
        }
        if m.get("id").is_some() {
            return self.interaction(&self.state.thread, m);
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
                self.item(p["threadId"].as_str()?, method, item);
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

    fn spawn(sender: &str, child: &str) -> Value {
        json!({"method":"item/completed","params":{"threadId":"thread","turnId":"ours","item":{
            "id":"spawn","type":"collabAgentToolCall","tool":"spawnAgent","status":"completed",
            "senderThreadId":sender,"receiverThreadIds":[child],"agentsStates":{(child):{"status":"pendingInit"}}
        }}})
    }

    fn start(child: &str, root: &str) -> Value {
        json!({"method":"turn/started","params":{"threadId":child,"turn":{"id":"child-turn","rootTurnId":root}}})
    }

    fn approval(child: &str, turn: &str, cwd: &str) -> Value {
        json!({"method":"item/commandExecution/requestApproval","id":0,
            "params":{"threadId":child,"turnId":turn,"itemId":"command","cwd":cwd,"command":"Get-Location"}})
    }

    fn monitor() -> (Monitor, std::sync::mpsc::Receiver<DriverEvent>) {
        let (tx, rx) = std::sync::mpsc::channel();
        (
            Monitor::new(
                State::new("thread".into(), Some("ours".into())),
                r"D:\test".into(),
                Arc::new(move |e| tx.send(e).unwrap()),
            ),
            rx,
        )
    }

    #[test]
    fn only_owned_children_can_request_human_input() {
        let (mut monitor, events) = monitor();
        let prompt = approval("child", "child-turn", r"D:\test");
        monitor.route(&spawn("foreign", "child"));
        monitor.route(&start("child", "ours"));
        assert!(events.try_recv().is_err());
        assert!(monitor.route(&prompt).is_none());
        monitor.route(&spawn("thread", "child"));
        monitor.route(&spawn("thread", "child"));
        assert!(
            matches!(events.try_recv(), Ok(DriverEvent::Activity(Activity::Started(id))) if id == "child")
        );
        assert!(events.try_recv().is_err());
        monitor.route(&start("child", "foreign"));
        assert!(monitor.route(&prompt).is_none());
        monitor.route(&start("child", "ours"));
        for event in [
            approval("child", "other-turn", r"D:\test"),
            approval("child", "child-turn", r"D:\foreign"),
            json!({"method":"thread/status/changed","params":{"threadId":"child","status":{"type":"active","activeFlags":["waitingOnApproval"]}}}),
            json!({"method":"item/agentMessage/delta","params":{"threadId":"child","turnId":"child-turn","delta":"private"}}),
            json!({"method":"item/tool/requestUserInput","id":1,"params":{"threadId":"child","turnId":"child-turn",
                "isBlocking":false,"questions":[{"id":"q","question":"optional"}]}}),
        ] {
            assert!(monitor.route(&event).is_none());
        }
        assert!(
            matches!(monitor.route(&prompt), Some(DriverEvent::Activity(Activity::Signal {task_id,event}))
            if task_id == "child" && matches!(*event, DriverEvent::Interaction { .. }))
        );
    }

    #[test]
    fn an_early_child_start_cannot_create_a_pending_request_or_hide_a_confirmed_end() {
        let (mut monitor, _events) = monitor();
        monitor.route(&start("child", "ours"));
        monitor.route(&spawn("thread", "child"));
        assert!(
            monitor
                .route(&approval("child", "child-turn", r"D:\test"))
                .is_none()
        );
        let completed = |root| {
            json!({"method":"turn/completed","params":{"threadId":"child",
            "turn":{"id":"child-turn","rootTurnId":root,"status":"completed"}}})
        };
        assert!(monitor.route(&completed("foreign")).is_none());
        assert!(
            matches!(monitor.route(&completed("ours")), Some(DriverEvent::Activity(Activity::Ended(id))) if id=="child")
        );
    }

    #[test]
    fn finishing_the_parent_cannot_consume_or_dismiss_a_child_request() {
        let (mut monitor, _events) = monitor();
        monitor.route(&spawn("thread", "child"));
        monitor.route(&start("child", "ours"));
        let main = monitor.route(&approval("thread", "ours", r"D:\test"));
        let nested = monitor.route(&approval("child", "child-turn", r"D:\test"));
        let Some(DriverEvent::Interaction {
            request_id: parent_id,
            ..
        }) = main
        else {
            panic!()
        };
        let Some(DriverEvent::Activity(Activity::Signal { event, .. })) = nested else {
            panic!()
        };
        let DriverEvent::Interaction { request_id, .. } = *event else {
            panic!()
        };
        assert_ne!(parent_id, request_id);
        let done = |id, turn| json!({"method":"turn/completed","params":{"threadId":id,"turn":{"id":turn,"status":"completed"}}});
        assert!(matches!(
            monitor.route(&done("thread", "ours")),
            Some(DriverEvent::Finished(Finish::Completed))
        ));
        assert!(monitor.route(&done("child", "stale")).is_none());
        let resolve =
            |id| json!({"method":"serverRequest/resolved","params":{"threadId":id,"requestId":0}});
        assert!(monitor.route(&resolve("thread")).is_none());
        assert!(
            matches!(monitor.route(&resolve("child")), Some(DriverEvent::Activity(Activity::Signal {event,..}))
            if matches!(event.as_ref(), DriverEvent::Dismiss(key) if key == &request_id))
        );
        assert!(monitor.route(&resolve("child")).is_none());
        assert!(
            matches!(monitor.route(&done("child","child-turn")), Some(DriverEvent::Activity(Activity::Ended(id))) if id == "child")
        );
        assert!(
            monitor
                .route(&approval("child", "child-turn", r"D:\test"))
                .is_none()
        );
        assert!(monitor.route(&done("child", "child-turn")).is_none());
    }

    #[test]
    fn usage_excludes_earlier_turns_and_counts_each_call_once() {
        let mut monitor = Monitor::new(
            State::new("thread".into(), Some("ours".into())),
            String::new(),
            Arc::new(|_| {}),
        );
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
        let mut monitor = Monitor::new(
            State::new("thread".into(), Some("ours".into())),
            String::new(),
            Arc::new(|_| {}),
        );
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
