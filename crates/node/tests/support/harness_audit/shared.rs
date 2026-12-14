use super::*;
/// 共享守护的单次样本，只保留两个测试会话的标识及步骤。
#[derive(Default)]
pub(super) struct SharedTurns {
    pub(super) a: String,
    pub(super) b: String,
    pub(super) step: usize,
}

impl SharedTurns {
    pub(super) fn observe(&mut self, method: &str, params: &Value) -> bool {
        if !matches!(method, "turn/start" | "turn/interrupt") {
            return true;
        }
        let (expected, text) = match self.step {
            0 => (
                &self.a,
                Some("Without tools, count from 1 to 200, one number per line."),
            ),
            1 => (&self.b, Some("Without using tools, reply with only OK.")),
            2 => (&self.a, None),
            3 => (&self.b, Some("Without using tools, reply with only READY.")),
            _ => return false,
        };
        let valid = !expected.is_empty()
            && self.a != self.b
            && params["threadId"].as_str() == Some(expected.as_str())
            && match text {
                None => {
                    method == "turn/interrupt"
                        && params["turnId"].as_str().is_some_and(|v| !v.is_empty())
                }
                Some(t) => {
                    method == "turn/start"
                        && params["input"].as_array().is_some_and(|v| {
                            v.len() == 1 && v[0]["type"] == "text" && v[0]["text"] == t
                        })
                }
            };
        if valid {
            self.step += 1;
        }
        valid
    }
}
impl Audit {
    pub fn bind_siblings(&self, a: &str, b: &str) {
        if let Some(s) = self
            .sample
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_mut()
        {
            s.shared = Some(SharedTurns {
                a: a.into(),
                b: b.into(),
                step: 0,
            });
        }
    }

    #[must_use]
    pub fn shared_step(&self) -> Option<usize> {
        let guard = self
            .sample
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let s = guard.as_ref()?;
        s.shared.as_ref().map(|pair| pair.step)
    }
}
