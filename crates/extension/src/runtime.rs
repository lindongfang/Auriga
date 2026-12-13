//! 每个接收者各自轮询已持久化的到期项，唤醒信号只用于减少延迟。
use super::api::{API_VERSION, Declaration, Event, Receipt, Reception, Subscriber};
use std::{
    collections::{BTreeMap, HashSet},
    sync::Arc,
    time::Duration,
};
use tokio::{sync::Notify, task::JoinHandle};
use tokio_util::sync::CancellationToken;

#[derive(Clone)]
pub struct Delivery {
    pub event: Event,
    pub epoch: i64,
    pub cancelled: CancellationToken,
}
pub trait Outbox: Send + Sync + 'static {
    /// 接收任务的存活范围。退出或取消时同步关闭渠道。
    fn online(&self, _id: &str) -> Option<CancellationToken> {
        Some(CancellationToken::new())
    }
    fn begin(&self, _id: &str, item: &Delivery, receiver: &dyn Subscriber) -> Option<Reception> {
        (!item.cancelled.is_cancelled()).then(|| receiver.receive(item.event.clone()))
    }
    /// 交付前复核世代和授权。存储操作在阻塞线程执行。
    fn next(&self, id: &str) -> Option<Delivery>;
    /// 返回确认或重试状态是否已持久化。
    fn finish(&self, id: &str, item: &Delivery, accepted: bool) -> bool;
}

#[derive(Default)]
pub struct Registry(BTreeMap<String, (Declaration, Arc<dyn Subscriber>)>);
#[derive(Debug, PartialEq, Eq)]
pub enum Rejection {
    Invalid,
    Incompatible,
    Duplicate,
}
impl Registry {
    /// # Errors
    /// 拒绝重复标识、无效声明和不兼容的接口。
    pub fn register(&mut self, subscriber: Arc<dyn Subscriber>) -> Result<(), Rejection> {
        let d = subscriber.declaration();
        if d.api_version != API_VERSION {
            return Err(Rejection::Incompatible);
        }
        if !(1..=64).contains(&d.id.len())
            || !d
                .id
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-')
            || d.version.trim().is_empty()
            || d.subscriptions.is_empty()
            || d.subscriptions.iter().collect::<HashSet<_>>().len() != d.subscriptions.len()
        {
            return Err(Rejection::Invalid);
        }
        if self.0.contains_key(&d.id) {
            return Err(Rejection::Duplicate);
        }
        self.0.insert(d.id.clone(), (d, subscriber));
        Ok(())
    }
    pub fn declarations(&self) -> impl Iterator<Item = &Declaration> {
        self.0.values().map(|(d, _)| d)
    }
    #[must_use]
    pub fn start(
        self,
        source: &Arc<dyn Outbox>,
        wake: &Arc<Notify>,
        stop: &CancellationToken,
    ) -> Vec<JoinHandle<()>> {
        self.0
            .into_iter()
            .map(|(id, (_, receiver))| {
                tokio::spawn(worker(
                    id,
                    receiver,
                    source.clone(),
                    wake.clone(),
                    stop.clone(),
                ))
            })
            .collect()
    }
}

async fn worker(
    id: String,
    receiver: Arc<dyn Subscriber>,
    source: Arc<dyn Outbox>,
    wake: Arc<Notify>,
    stop: CancellationToken,
) {
    let Some(lifetime) = source.online(&id) else {
        return;
    };
    let _lifetime = lifetime.drop_guard();
    while !stop.is_cancelled() {
        let notified = wake.notified();
        let db = source.clone();
        let key = id.clone();
        let Ok(next) = tokio::task::spawn_blocking(move || db.next(&key)).await else {
            break;
        };
        let Some(item) = next else {
            tokio::select! {
            ()=stop.cancelled()=>break,
            ()=notified=>(),
            ()=tokio::time::sleep(Duration::from_secs(1))=>(),
            }
            continue;
        };
        let accepted = deliver(source.clone(), id.clone(), receiver.clone(), &item, &stop).await;
        if stop.is_cancelled() {
            break;
        }
        if item.cancelled.is_cancelled() {
            continue;
        }
        let db = source.clone();
        let key = id.clone();
        match tokio::task::spawn_blocking(move || db.finish(&key, &item, accepted)).await {
            Ok(true) => (),
            Err(_) => break,
            Ok(false) => tokio::select! {
                () = stop.cancelled() => break,
                () = tokio::time::sleep(Duration::from_secs(1)) => (),
            },
        }
    }
}

async fn deliver(
    source: Arc<dyn Outbox>,
    id: String,
    receiver: Arc<dyn Subscriber>,
    item: &Delivery,
    stop: &CancellationToken,
) -> bool {
    let copy = item.clone();
    let cancel = item.cancelled.clone();
    let shutdown = stop.clone();
    let mut callback = tokio::spawn(async move {
        if cancel.is_cancelled() || shutdown.is_cancelled() {
            return Receipt::Retry;
        }
        let Some(future) = source.begin(&id, &copy, receiver.as_ref()) else {
            return Receipt::Retry;
        };
        future.await
    });
    tokio::select! {
    biased;
    ()=stop.cancelled()=>(),
    ()=item.cancelled.cancelled()=>(),
    result=&mut callback=>return matches!(result,Ok(Receipt::Accepted)),
    ()=tokio::time::sleep(Duration::from_secs(5))=>(),
    }
    callback.abort();
    let _ = callback.await;
    false
}
