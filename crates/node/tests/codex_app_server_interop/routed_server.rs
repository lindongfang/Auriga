//! 同一受管连接上的两棵树。由客户端看见 B 的委派后启动 A，用回写帧驱动后续步骤。
use super::{StdoutWriter, Value, json, write_frame};
use std::collections::BTreeSet;

enum Nested {
    Repeated,
    StateOnly,
}

#[derive(Default)]
pub(super) struct Routes {
    roots: Vec<(String, String)>,
    replies: BTreeSet<String>,
    spaced: bool,
    nested: Option<Nested>,
    sibling: Option<(String, String)>,
    unloaded: bool,
}

fn delegate(
    out: &StdoutWriter,
    outer: &str,
    turn: &str,
    sender: &str,
    id: &str,
    children: &[&str],
) {
    write_frame(
        out,
        &json!({
            "method":"item/started","params":{"threadId":outer,"turnId":turn,"item":{
                "type":"collabAgentToolCall","id":id,"tool":"spawnAgent","status":"inProgress",
                "senderThreadId":sender,"receiverThreadIds":children
            }}
        }),
    );
}

fn interact(out: &StdoutWriter, child: &str, id: &str, question: bool) {
    let mut params = json!({"threadId":child,"turnId":"child-turn","itemId":id});
    let method = if question {
        params["questions"] = json!([{"id":"choice","header":"确认","question":"选择",
            "options":[{"id":"left","label":"left"},{"id":"right","label":"right"}]}]);
        "item/tool/requestUserInput"
    } else {
        params["startedAtMs"] = json!(1);
        "item/commandExecution/requestApproval"
    };
    write_frame(out, &json!({"id":id,"method":method,"params":params}));
}

fn delta(out: &StdoutWriter, tid: &str, turn: &str, value: &str) {
    write_frame(
        out,
        &json!({"method":"item/agentMessage/delta",
        "params":{"threadId":tid,"turnId":turn,"itemId":value,"delta":value}}),
    );
}

fn complete(out: &StdoutWriter, tid: &str, turn: &str) {
    write_frame(
        out,
        &json!({"method":"turn/completed",
        "params":{"threadId":tid,"turn":{"id":turn,"status":"completed"}}}),
    );
}

fn nested(
    out: &StdoutWriter,
    root: &str,
    turn: &str,
    other_root: &str,
    key: Option<&str>,
    prompt: &str,
) {
    for _ in 0..2 {
        delegate(out, root, turn, root, "one", &["X", " X ", "Y"]);
    }
    delegate(out, root, turn, root, "two", &["X"]);
    delegate(out, "\tX", "child-turn", "X ", " nested ", &[" Z "]);
    delegate(out, root, turn, other_root, "wrong", &["unbound"]);
    delegate(out, "X", "child-turn", "X", "loop", &["X", root, " ", ""]);
    delegate(out, root, turn, root, "conflict", &["Y", other_root]);
    delegate(out, "missing", turn, "missing", "absent", &["unbound"]);
    interact(out, "unbound", "unbound-approval", false);
    interact(out, "unbound", "unbound-question", true);
    let params = match prompt {
        "嵌套委派普通数组" => json!(["Y"]),
        "嵌套委派转义数组" => json!(["Y\t"]),
        "嵌套委派无关字段" => json!({"future":"Y\t"}),
        _ => json!({"threadId":"unbound"}),
    };
    write_frame(
        out,
        &json!({"id":"unbound-unknown","method":"future/absent","params":params}),
    );
    delta(out, "Z", "grandchild-turn", "z-body");
    delta(out, "X ", "child-turn", "x-body");
    delta(out, "Y", "child-turn", "y-body");
    complete(out, "Z", "grandchild-turn");
    complete(out, " Z", "grandchild-turn");
    write_frame(
        out,
        &json!({
            "method":"item/completed","params":{"threadId":root,"turnId":turn,"item":{
                "type":"collabAgentToolCall","id":"one","tool":"spawnAgent","status":"completed",
                "senderThreadId":root,"receiverThreadIds":[" X ","Y"],
                "agentsStates":{(key.unwrap_or("X")):{"status":"completed"},"Y":{"status":"completed"}}
            }}
        }),
    );
    if key.is_none() {
        complete(out, "\tX", "child-turn");
    }
}

impl Routes {
    pub(super) fn established(&mut self, out: &StdoutWriter, root: &str, resumed: bool) {
        if self.roots.is_empty() {
            self.roots.push((root.to_owned(), String::new()));
            delegate(out, root, "idle", root, "owner", &["Y"]);
            return;
        }
        let id = if resumed { "fresh" } else { "first" };
        delegate(out, root, "idle", root, id, &[" X ", "Y"]);
        interact(out, "X\t", id, false);
        delegate(out, root, "idle", &self.roots[0].0, "invalid", &["invalid"]);
        delegate(out, root, "idle", root, "rejected", &["Y"]);
    }

    pub(super) fn late(&mut self, out: &StdoutWriter, root: &str) {
        if self.unloaded || root == self.roots[0].0 {
            return;
        }
        self.unloaded = true;
        delegate(out, root, "old", root, "stale", &["unbound"]);
        delta(out, "X", "old", "old-x");
        interact(out, "X", "old-approval", false);
        interact(out, "X", "old-question", true);
        write_frame(
            out,
            &json!({"id":"old-unknown","method":"future/old","params":{"threadId":"X"}}),
        );
        delta(out, "Y", "other", "still-bound");
    }

    pub(super) fn turn(&mut self, out: &StdoutWriter, root: String, turn: String, text: &str) {
        match text {
            "sibling" => self.sibling = Some((root, turn)),
            "cancel" => {}
            _ => {
                delta(out, &root, &turn, "fresh-body");
                complete(out, &root, &turn);
            }
        }
    }

    pub(super) fn finish_sibling(&mut self, out: &StdoutWriter) {
        if let Some((root, turn)) = self.sibling.take() {
            delta(out, &root, &turn, "healthy");
            complete(out, &root, &turn);
        }
    }

    pub(super) fn start(&mut self, out: &StdoutWriter, tid: &str, turn: &str, prompt: &str) {
        self.roots.push((tid.to_owned(), turn.to_owned()));
        if prompt == "先委派 Y" {
            delegate(out, tid, turn, tid, "owner", &["Y"]);
            return;
        }
        if prompt.starts_with("嵌套委派") {
            let key = match prompt {
                "嵌套委派仅状态" => Some("X"),
                "嵌套委派空白状态" => Some("  X "),
                _ => None,
            };
            self.nested = Some(if key.is_some() {
                Nested::StateOnly
            } else {
                Nested::Repeated
            });
            nested(out, tid, turn, &self.roots[0].0, key, prompt);
            return;
        }
        self.spaced = prompt.contains("空白");
        let question = prompt.contains("提问");
        let child = if self.spaced {
            delegate(
                out,
                &format!(" {tid}"),
                turn,
                &format!("{tid} "),
                " mix ",
                &[" X ", "Y\t"],
            );
            if question { "\tX" } else { "X\t" }
        } else {
            delegate(out, tid, turn, tid, " mix ", &["X", "Y"]);
            "X"
        };
        interact(out, child, " x-first ", question);
        interact(out, "Y", "y-approve", false);
        write_frame(
            out,
            &json!({"id":"y-unknown","method":"future/diagnostic",
            "params":{"threadId":if self.spaced { "Y\t" } else { "Y" },"detail":"ROUTED_PRIVATE"}}),
        );
        delta(
            out,
            if self.spaced { "X " } else { "X" },
            "child-turn",
            "x-body",
        );
        delta(out, "Y", "child-turn", "y-body");
        if self.spaced {
            let old = format!(" {turn} ");
            delta(out, &format!(" {tid}"), &old, "stale-root");
            complete(out, &format!("{tid}\t"), &old);
        }
    }

    pub(super) fn reply(&mut self, out: &StdoutWriter, id: &Value) {
        let Some(id) = id.as_str() else { return };
        if !self.replies.insert(id.to_owned()) {
            return;
        }
        if id == "y-approve" {
            interact(out, "Y", "y-ask", true);
        }
        if self.replies.len() != if self.nested.is_some() { 3 } else { 4 } {
            return;
        }
        complete(out, "Y", "child-turn");
        if !matches!(self.nested, Some(Nested::StateOnly)) {
            complete(out, if self.spaced { " X" } else { "X" }, "child-turn");
        }
        for (idx, (tid, turn)) in self.roots.iter().enumerate() {
            let body = if idx == 0 { "b-root" } else { "a-root" };
            if self.spaced && idx == 1 {
                delta(out, &format!("{tid}\t"), turn, body);
                complete(out, &format!("\t{tid}"), turn);
            } else {
                delta(out, tid, turn, body);
                complete(out, tid, turn);
            }
        }
    }
}
