//! 独立的可信接收者。计数在回调进入时增加，异步确认及其回收另记。
use auriga_extension::api::{
    API_VERSION, Declaration, Event, Kind, Receipt, Reception, Subscriber,
};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU32, Ordering},
};
use std::time::Instant;
use tokio::sync::oneshot;

struct Attempt {
    event: Event,
    entered: Instant,
    released: Option<Instant>,
}

pub(crate) struct Sink {
    pub declaration: Declaration,
    pub count: Arc<AtomicU32>,
    attempts: Arc<Mutex<Vec<Attempt>>>,
    next: Mutex<Option<oneshot::Receiver<Receipt>>>,
    pub active: Arc<AtomicU32>,
    pub returned: Arc<AtomicU32>,
    pub peak: AtomicU32,
    pub directory: std::sync::OnceLock<std::path::PathBuf>,
    pub effects: Arc<AtomicU32>,
}

impl Sink {
    pub fn new(id: &str, version: &str, subscriptions: Vec<Kind>) -> Self {
        Self {
            declaration: Declaration {
                id: id.into(),
                version: version.into(),
                api_version: API_VERSION,
                subscriptions,
            },
            count: Arc::default(),
            attempts: Arc::default(),
            next: Mutex::default(),
            active: Arc::default(),
            returned: Arc::default(),
            peak: AtomicU32::new(0),
            directory: std::sync::OnceLock::new(),
            effects: Arc::default(),
        }
    }

    pub fn hold(&self) -> oneshot::Sender<Receipt> {
        let (tx, rx) = oneshot::channel();
        assert!(self.next.lock().unwrap().replace(rx).is_none());
        tx
    }

    pub fn events(&self) -> Vec<Event> {
        self.attempts
            .lock()
            .unwrap()
            .iter()
            .map(|a| a.event.clone())
            .collect()
    }

    pub fn timing(&self, index: usize) -> (Instant, Option<Instant>) {
        let attempts = self.attempts.lock().unwrap();
        let a = &attempts[index];
        (a.entered, a.released)
    }
}

struct Pending {
    active: Arc<AtomicU32>,
    attempts: Arc<Mutex<Vec<Attempt>>>,
    index: usize,
}

impl Drop for Pending {
    fn drop(&mut self) {
        let released = Instant::now();
        self.active.fetch_sub(1, Ordering::SeqCst);
        self.attempts.lock().unwrap()[self.index].released = Some(released);
    }
}

impl Subscriber for Sink {
    fn declaration(&self) -> Declaration {
        self.declaration.clone()
    }

    fn receive(&self, event: Event) -> Reception {
        let entered = Instant::now();
        self.count.fetch_add(1, Ordering::SeqCst);
        let active = self.active.fetch_add(1, Ordering::SeqCst) + 1;
        self.peak.fetch_max(active, Ordering::SeqCst);
        let returned = self.returned.clone();
        let next = self.next.lock().unwrap().take();
        let record = self
            .directory
            .get()
            .map(|dir| (dir.clone(), event.clone(), self.effects.clone()));
        let pending = {
            let mut attempts = self.attempts.lock().unwrap();
            let index = attempts.len();
            attempts.push(Attempt {
                event,
                entered,
                released: None,
            });
            Pending {
                active: self.active.clone(),
                attempts: self.attempts.clone(),
                index,
            }
        };
        Box::pin(async move {
            let _pending = pending;
            if let Some((dir, event, count)) = record {
                tokio::task::spawn_blocking(move || {
                    if super::record_once(&dir, &event) {
                        count.fetch_add(1, Ordering::SeqCst);
                    }
                })
                .await
                .unwrap();
            }
            let receipt = if let Some(rx) = next {
                rx.await.unwrap_or(Receipt::Retry)
            } else {
                Receipt::Accepted
            };
            returned.fetch_add(1, Ordering::SeqCst);
            receipt
        })
    }
}
