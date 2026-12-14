#![allow(dead_code)]
use auriga_harness_protocol::transport::observer::{self, Connection, Observer};
use auriga_platform::process::{ManagedProcessSpec, is_local_ipc_env_key};
use serde_json::Value;
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};
use std::{ffi::OsString, sync::Mutex};
mod cache;
mod launch;
mod lifecycle;
mod shared;
use lifecycle::{Handshake, same_session, valid};
use shared::SharedTurns;
#[derive(Default, Clone)]
pub struct Audit {
    sample: Arc<Mutex<Option<Sample>>>,
    counters: Arc<Mutex<Vec<Arc<AtomicUsize>>>>,
}
impl Audit {
    pub fn registry(&self) -> Arc<auriga_platform::process::ManagedProcessRegistry> {
        let r = auriga_platform::process::ManagedProcessRegistry::new();
        self.attach(&r);
        r
    }
    pub fn attach(&self, registry: &auriga_platform::process::ManagedProcessRegistry) {
        let counter = Arc::new(AtomicUsize::new(0));
        assert!(observer::attach(
            registry,
            Arc::new(self.clone()),
            counter.clone()
        ));
        self.counters.lock().unwrap().push(counter);
    }
    fn created(&self) -> usize {
        self.counters
            .lock()
            .unwrap()
            .iter()
            .map(|c| c.load(Ordering::Acquire))
            .sum()
    }
    #[must_use]
    pub fn finish(&self, turn: bool) -> bool {
        let Some(s) = self
            .sample
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take()
        else {
            return false;
        };
        println!("requests={} created={}", s.launches, self.created());
        if self.created() != s.launches {
            return false;
        }
        if let Some(pair) = &s.shared {
            println!(
                "shared step={} launches={} initialized={} ready={} started={} turns={} invalid={}",
                pair.step, s.launches, s.initialized, s.ready, s.started, s.turns, s.invalid
            );
            return pair.step == 4
                && s.launches == 1
                && s.initialized == 1
                && s.ready == 1
                && s.started == 2
                && s.turns == 3
                && s.invalid == 0;
        }
        if s.lifecycle {
            return s.launches > 0
                && s.initialized == s.launches
                && s.invalid == 0
                && (!s.codex || s.ready == s.launches)
                && s.started > 0
                && s.turns >= 3
                && s.changes == usize::from(s.expected_mode.is_some())
                && s.turns >= s.after_restore + 2
                && s.after_restore > 0;
        }
        (if s.codex {
            s.launches > 0
        } else {
            s.launches == 1
        }) && s.initialized == s.launches
            && s.invalid == 0
            && (!s.codex || (s.ready == s.launches && s.started > 0))
            && (!turn || s.turns > 0)
    }
}
impl Observer for Audit {
    fn requested(&self, spec: &ManagedProcessSpec) -> Box<dyn Connection> {
        self.launch(spec);
        Box::new(Writer(self.clone(), Handshake::default()))
    }
}
struct Writer(Audit, Handshake);
impl Connection for Writer {
    fn sent(&mut self, line: &[u8]) {
        self.0.sent(line, &mut self.1);
    }
}
struct Sample {
    baseline: Option<auriga_platform::env::LoginEnvSnapshot>,
    shared: Option<SharedTurns>,
    args: Vec<OsString>,
    codex: bool,
    models: usize,
    launches: usize,
    initialized: usize,
    ready: usize,
    started: usize,
    turns: usize,
    restored: usize,
    after_restore: usize,
    lifecycle: bool,
    awaiting_restore: bool,
    original: Option<String>,
    expected_mode: Option<String>,
    changes: usize,
    invalid: usize,
}
#[cfg(test)]
mod tests {
    use super::valid;
    #[test]
    fn sibling_cancel_rejects_wrong_target_and_injected_text() {
        let mut pair = super::SharedTurns {
            a: "a".into(),
            b: "b".into(),
            step: 1,
        };
        assert!(!pair.observe("turn/start", &json!({"threadId":"b","input":[{"type":"text","text":"added prefix Without using tools, reply with only OK."}]})));
        assert!(pair.observe("turn/start", &json!({"threadId":"b","input":[{"type":"text","text":"Without using tools, reply with only OK."}]})));
        assert!(!pair.observe("turn/interrupt", &json!({"threadId":"b","turnId":"t"})));
        assert!(pair.observe("turn/interrupt", &json!({"threadId":"a","turnId":"t"})));
        assert!(!pair.observe("turn/interrupt", &json!({"threadId":"a","turnId":"t"})));
    }
    #[test]
    fn native_handshake_is_ordered_per_connection() {
        let mut a = super::Handshake::default();
        let mut b = super::Handshake::default();
        assert!(!a.accept("initialized"));
        assert!(a.accept("initialize"));
        assert!(!a.accept("thread/start"));
        assert!(b.accept("initialize"));
        assert!(a.accept("initialized"));
        assert!(!b.accept("turn/start"));
        assert!(a.accept("thread/start"));
        assert!(!a.accept("initialized"));
    }
    use serde_json::json;
    #[test]
    fn preview_load_is_not_a_resume_and_mode_cannot_be_replayed() {
        let audit = super::Audit::default();
        audit.begin_lifecycle(Some(Vec::new()), Some("low".into()));
        let mut state = super::Handshake::default();
        let load = br#"{"method":"session/load","params":{"sessionId":"s","cwd":"x"}}"#;
        let mode = br#"{"method":"session/set_mode","params":{"sessionId":"s","modeId":"low"}}"#;
        audit.bind_session("s");
        audit.sent(load, &mut state);
        audit.sent(mode, &mut state);
        audit.expect_restore();
        {
            let guard = audit.sample.lock().unwrap();
            let s = guard.as_ref().unwrap();
            assert_eq!((s.restored, s.changes, s.invalid), (0, 1, 0));
        }
        audit.sent(load, &mut state);
        audit.sent(mode, &mut state);
        audit.sent(
            br#"{"method":"session/load","params":{"sessionId":"other","cwd":"x"}}"#,
            &mut state,
        );
        audit.sent(
            br#"{"method":"session/prompt","params":{"sessionId":"other","prompt":[]}}"#,
            &mut state,
        );
        let s = audit.sample.lock().unwrap().take().unwrap();
        assert_eq!((s.restored, s.changes, s.invalid, s.turns), (1, 2, 3, 0));
    }

    #[test]
    fn different_native_id_never_matches_after_resume() {
        for method in ["thread/resume", "turn/start"] {
            assert!(super::same_session(
                method,
                &json!({"threadId":"a"}),
                Some("a")
            ));
            assert!(!super::same_session(
                method,
                &json!({"threadId":"b"}),
                Some("a")
            ));
        }
        for method in ["session/load", "session/resume", "session/prompt"] {
            assert!(!super::same_session(
                method,
                &json!({"sessionId":"b"}),
                Some("a")
            ));
        }
    }
    #[test]
    fn rejects_missing_ids_and_unrequested_settings() {
        for method in ["session/load", "session/resume"] {
            assert!(!valid(method, &json!({"cwd":"x"})));
            assert!(valid(method, &json!({"cwd":"x","sessionId":"s"})));
        }
        assert!(!valid("thread/resume", &json!({})));
        assert!(valid("thread/start", &json!({"cwd":"x","model":null})));
        assert!(!valid(
            "turn/start",
            &json!({"threadId":"s","input":[],"model":"x"})
        ));
        assert!(!valid("session/set_mode", &json!({})));
    }
}
