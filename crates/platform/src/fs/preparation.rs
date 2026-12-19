//! Windows 目录不共享删除权。仅协调进程内可复用私有目录的准备阶段。
use super::Identity;
use std::{
    collections::BTreeMap,
    sync::{Arc, Condvar, Mutex, PoisonError},
};

type Key = (Identity, String);
static ACTIVE: Mutex<BTreeMap<Key, Arc<Condvar>>> = Mutex::new(BTreeMap::new());

pub(super) struct Preparation(Key);

impl Preparation {
    pub(super) fn acquire(parent: Identity, name: &str) -> Self {
        let key = (parent, name.to_ascii_lowercase());
        let mut active = ACTIVE.lock().unwrap_or_else(PoisonError::into_inner);
        while let Some(signal) = active.get(&key).cloned() {
            #[cfg(test)]
            super::preparation_tests::waiting(parent);
            active = signal.wait(active).unwrap_or_else(PoisonError::into_inner);
        }
        active.insert(key.clone(), Arc::new(Condvar::new()));
        Self(key)
    }
}

impl Drop for Preparation {
    fn drop(&mut self) {
        let signal = ACTIVE
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&self.0);
        if let Some(signal) = signal {
            signal.notify_all();
        }
    }
}

#[cfg(test)]
pub(super) fn active(parent: Identity, name: &str) -> bool {
    ACTIVE
        .lock()
        .unwrap()
        .contains_key(&(parent, name.to_ascii_lowercase()))
}
