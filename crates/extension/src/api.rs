//! 仅传递事件状态及稳定的不透明标识。确认表示已接收。
use std::{collections::HashSet, pin::Pin};

pub const API_VERSION: u16 = 1;
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    TurnCompleted,
    TurnFailed,
    ApprovalPending,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Event {
    pub id: String,
    pub kind: Kind,
}
#[derive(Clone, Debug)]
pub struct Declaration {
    pub id: String,
    pub api_version: u16,
    pub version: String,
    pub subscriptions: Vec<Kind>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Receipt {
    Accepted,
    Retry,
}
pub type Reception = Pin<Box<dyn Future<Output = Receipt> + Send + 'static>>;
/// 仅支持可信、协作式异步实现。不得阻塞，取消后可能以同一 ID 重投。
pub trait Subscriber: Send + Sync + 'static {
    fn declaration(&self) -> Declaration;
    fn receive(&self, event: Event) -> Reception;
}

/// 每个接收者分别使用。业务成功后才记录，不提供跨重启持久化。
#[derive(Default)]
pub struct Received(HashSet<String>);
impl Received {
    #[must_use]
    pub fn contains(&self, event: &Event) -> bool {
        self.0.contains(&event.id)
    }
    pub fn confirm(&mut self, event: &Event) -> bool {
        self.0.insert(event.id.clone())
    }
}
