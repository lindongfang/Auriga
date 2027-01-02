use auriga_plugin_spi::direct::{DriverEvent, Reply};
use serde_json::{Value, json};

pub struct Request {
    id: Value,
    pub thread: String,
    action: Action,
}

enum Action {
    Execution(bool),
    Permission(Value),
    Questions(Vec<String>),
}

impl Request {
    pub fn key(thread: &str, turn: &str, id: &Value) -> String {
        json!([thread, turn, id]).to_string()
    }

    pub fn new(message: &Value, item: Option<Value>) -> Option<(Self, DriverEvent)> {
        let id = message
            .get("id")
            .filter(|v| v.is_string() || v.is_number())?
            .clone();
        let mut detail = message["params"].clone();
        let thread = detail["threadId"].as_str()?.to_owned();
        let request_id = Self::key(&thread, detail["turnId"].as_str()?, &id);
        let mut options = vec!["approve".to_owned(), "deny".to_owned()];
        let mut kind = "tool_call";
        let (action, title) = match message["method"].as_str()? {
            "item/commandExecution/requestApproval" => {
                let accept = detail["availableDecisions"].is_null()
                    || detail["availableDecisions"]
                        .as_array()
                        .is_some_and(|choices| choices.iter().any(|x| x == "accept"));
                if !accept {
                    options.remove(0);
                }
                (
                    Action::Execution(accept),
                    detail["command"].as_str().unwrap_or("执行命令").to_owned(),
                )
            }
            "item/fileChange/requestApproval" => (Action::Execution(true), "修改文件".into()),
            "item/permissions/requestApproval" => (
                Action::Permission(detail["permissions"].clone()),
                "授予本回合额外权限".into(),
            ),
            "item/tool/requestUserInput" => {
                let questions = detail["questions"].as_array()?;
                let ids = questions
                    .iter()
                    .map(|q| q["id"].as_str().map(str::to_owned))
                    .collect::<Option<Vec<_>>>()?;
                let first = questions.first()?;
                kind = "input";
                options = if ids.len() == 1 {
                    first["options"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|o| o["label"].as_str().map(str::to_owned))
                        .collect()
                } else {
                    Vec::new()
                };
                (Action::Questions(ids), first["question"].as_str()?.into())
            }
            _ => return None,
        };
        if let Some(item) = item {
            detail["item"] = item;
        }
        let event = DriverEvent::Interaction {
            request_id,
            kind: kind.into(),
            title,
            options,
            detail_json: detail.to_string(),
            expires_at: None,
        };
        Some((Self { id, thread, action }, event))
    }

    pub fn message(self, reply: Reply) -> Value {
        let result = match (self.action, reply) {
            (Action::Execution(true), Reply::Approve) => json!({"decision":"accept"}),
            (Action::Execution(_), _) => json!({"decision":"decline"}),
            (Action::Permission(p), Reply::Approve) if p.is_object() => {
                json!({"permissions":p,"scope":"turn"})
            }
            (Action::Permission(_), _) => json!({"permissions":{},"scope":"turn"}),
            (Action::Questions(ids), Reply::Input(text)) => {
                let mut answers = json!({});
                if ids.len() == 1 {
                    answers[&ids[0]] = json!({"answers":[text]});
                } else if let Ok(Value::Object(fields)) = serde_json::from_str(&text)
                    && ids
                        .iter()
                        .all(|id| fields.get(id).is_some_and(Value::is_string))
                {
                    for id in ids {
                        answers[&id] = json!({"answers":[fields[&id]]});
                    }
                }
                json!({"answers":answers})
            }
            (Action::Questions(_), _) => json!({"answers":{}}),
        };
        json!({"id":self.id,"result":result})
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn decide(method: &str, mut params: Value, reply: Reply) -> Value {
        params["threadId"] = "thread".into();
        params["turnId"] = "turn".into();
        let m = json!({"id":"x","method":format!("item/{method}"),"params":params});
        let response = Request::new(&m, None).unwrap().0.message(reply);
        assert_eq!(response["id"], "x");
        response["result"].clone()
    }

    #[test]
    fn approval_is_one_shot_and_malformed_answers_do_not_grant_permissions() {
        for method in [
            "commandExecution/requestApproval",
            "fileChange/requestApproval",
        ] {
            assert_eq!(
                decide(method, json!({}), Reply::Approve)["decision"],
                "accept"
            );
            assert_eq!(
                decide(method, json!({}), Reply::Deny)["decision"],
                "decline"
            );
            assert_eq!(
                decide(method, json!({}), Reply::Input("accept".into()))["decision"],
                "decline"
            );
        }
        let permissions = json!({"network":{"enabled":true}});
        let p = json!({"permissions":permissions});
        assert_eq!(
            decide("permissions/requestApproval", p.clone(), Reply::Approve),
            json!({"permissions":permissions,"scope":"turn"})
        );
        assert_eq!(
            decide("permissions/requestApproval", p, Reply::Deny)["permissions"],
            json!({})
        );
        assert_eq!(
            decide(
                "commandExecution/requestApproval",
                json!({"availableDecisions":["decline"]}),
                Reply::Approve
            )["decision"],
            "decline"
        );
    }

    #[test]
    fn user_input_correlates_by_question_id() {
        let params =
            json!({"questions":[{"id":"a","question":"first"},{"id":"b","question":"second"}]});
        let result = decide(
            "tool/requestUserInput",
            params.clone(),
            Reply::Input(r#"{"b":"B","a":"A"}"#.into()),
        );
        assert_eq!(result["answers"]["a"]["answers"][0], "A");
        assert_eq!(result["answers"]["b"]["answers"][0], "B");
        for reply in [Reply::Approve, Reply::Deny, Reply::Input("bad".into())] {
            assert_eq!(
                decide("tool/requestUserInput", params.clone(), reply)["answers"],
                json!({})
            );
        }
    }
}
