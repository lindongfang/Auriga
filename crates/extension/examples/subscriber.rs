//! 默认特性，无调度依赖。
use auriga_extension::api::{
    API_VERSION, Declaration, Event, Kind, Receipt, Received, Reception, Subscriber,
};
use std::sync::Mutex;
#[derive(Default)]
struct Example(Mutex<Received>);
impl Subscriber for Example {
    fn declaration(&self) -> Declaration {
        Declaration {
            id: "example".into(),
            api_version: API_VERSION,
            version: "1".into(),
            subscriptions: vec![Kind::TurnCompleted],
        }
    }
    fn receive(&self, event: Event) -> Reception {
        let receipt = if let Ok(mut seen) = self.0.lock() {
            if !seen.contains(&event) {
                // 示例只记录接收。实际扩展应将业务结果和去重记录一起提交。
                seen.confirm(&event);
            }
            Receipt::Accepted
        } else {
            Receipt::Retry
        };
        Box::pin(std::future::ready(receipt))
    }
}
fn main() {
    let example = Example::default();
    assert_eq!(example.declaration().api_version, API_VERSION);
    let event = Event {
        id: "opaque".into(),
        kind: Kind::TurnCompleted,
    };
    let mut seen = Received::default();
    assert!(seen.confirm(&event));
    assert!(!seen.confirm(&event));
}
