//! 可选泛型短 TTL 只读连接池（供有状态 stdio 后端按需内部组合）。

use std::collections::{HashMap, VecDeque};
use std::future::Future;
use std::time::{Duration, Instant};

use tokio::sync::Mutex;

struct PoolEntry<C> {
    conn: C,
    stored_at: Instant,
}

struct PoolState<C> {
    entries: HashMap<String, PoolEntry<C>>,
    order: VecDeque<String>,
}

/// 按键缓存可复用连接并支持容量与 TTL 淘汰的可选泛型连接池。
pub struct ShortTtlReadPool<C> {
    max_entries: usize,
    ttl: Duration,
    state: Mutex<PoolState<C>>,
}

impl<C> ShortTtlReadPool<C> {
    /// 创建具备最大容量与过期时长的只读连接池。
    #[must_use]
    pub fn new(max_entries: usize, ttl: Duration) -> Self {
        Self {
            max_entries: max_entries.max(1),
            ttl,
            state: Mutex::new(PoolState {
                entries: HashMap::new(),
                order: VecDeque::new(),
            }),
        }
    }

    /// 取出指定键尚未过期的可用连接；若存在已过期条目则返回 `None` 并将过期连接归入驱逐列表。
    pub async fn take_fresh(&self, key: &str) -> (Option<C>, Vec<C>) {
        let now = Instant::now();
        let mut guard = self.state.lock().await;
        let expired = Self::collect_expired(&mut guard, now, self.ttl);
        let entry = guard.entries.remove(key);
        if entry.is_some() {
            guard.order.retain(|k| k != key);
        }
        (entry.map(|e| e.conn), expired)
    }

    /// 归还连接并在超容或发现过期条目时返回应被关闭的被驱逐连接列表。
    pub async fn put(&self, key: String, conn: C) -> Vec<C> {
        let now = Instant::now();
        let mut guard = self.state.lock().await;
        let mut evicted = Self::collect_expired(&mut guard, now, self.ttl);
        if let Some(prev) = guard.entries.remove(&key) {
            guard.order.retain(|k| k != &key);
            evicted.push(prev.conn);
        }
        while guard.entries.len() >= self.max_entries {
            let Some(oldest_key) = guard.order.pop_front() else {
                break;
            };
            if let Some(old) = guard.entries.remove(&oldest_key) {
                evicted.push(old.conn);
            }
        }
        guard.order.push_back(key.clone());
        guard.entries.insert(
            key,
            PoolEntry {
                conn,
                stored_at: now,
            },
        );
        evicted
    }

    /// 精确驱逐指定键的缓存连接。
    pub async fn evict_by_key(&self, key: &str) -> Option<C> {
        let mut guard = self.state.lock().await;
        guard.order.retain(|k| k != key);
        guard.entries.remove(key).map(|e| e.conn)
    }

    /// 清空并返回当前池内全部连接（用于停机排空或工作区强制清理）。
    pub async fn evict_all(&self) -> Vec<C> {
        let mut guard = self.state.lock().await;
        guard.order.clear();
        guard.entries.drain().map(|(_, e)| e.conn).collect()
    }

    /// 返回当前池内保留的连接数量。
    pub async fn len(&self) -> usize {
        self.state.lock().await.entries.len()
    }

    /// 返回连接池当前是否为空。
    pub async fn is_empty(&self) -> bool {
        self.len().await == 0
    }

    /// 停机排空所有连接并依次执行异步关闭回调。
    pub async fn drain_with<F, Fut>(&self, mut close: F)
    where
        F: FnMut(C) -> Fut,
        Fut: Future<Output = ()>,
    {
        let items = self.evict_all().await;
        for conn in items {
            close(conn).await;
        }
    }

    fn collect_expired(state: &mut PoolState<C>, now: Instant, ttl: Duration) -> Vec<C> {
        let mut expired_keys = Vec::new();
        for (k, entry) in &state.entries {
            if now.saturating_duration_since(entry.stored_at) >= ttl {
                expired_keys.push(k.clone());
            }
        }
        let mut evicted = Vec::with_capacity(expired_keys.len());
        for k in expired_keys {
            state.order.retain(|item| item != &k);
            if let Some(entry) = state.entries.remove(&k) {
                evicted.push(entry.conn);
            }
        }
        evicted
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    #[tokio::test]
    async fn pool_enforces_capacity_ttl_eviction_and_drain() {
        let pool = ShortTtlReadPool::new(2, Duration::from_millis(40));
        assert!(pool.put("k1".to_owned(), 1_u32).await.is_empty());
        assert!(pool.put("k2".to_owned(), 2_u32).await.is_empty());
        // 第 3 个条目触发容量淘汰最旧条目 k1。
        let evicted = pool.put("k3".to_owned(), 3_u32).await;
        assert_eq!(evicted, vec![1]);
        assert_eq!(pool.len().await, 2);

        // 取出 k2。
        let (taken, expired) = pool.take_fresh("k2").await;
        assert_eq!(taken, Some(2));
        assert!(expired.is_empty());

        // 驱逐 k3。
        assert_eq!(pool.evict_by_key("k3").await, Some(3));
        assert_eq!(pool.len().await, 0);

        // 校验 TTL 过期。
        let _ = pool.put("k_ttl".to_owned(), 99_u32).await;
        tokio::time::sleep(Duration::from_millis(60)).await;
        let (taken_after_ttl, expired_after_ttl) = pool.take_fresh("k_ttl").await;
        assert_eq!(taken_after_ttl, None);
        assert_eq!(expired_after_ttl, vec![99]);

        // 校验 evict_all 与 drain_with 异步排空。
        let _ = pool.put("a".to_owned(), 10_u32).await;
        let _ = pool.put("b".to_owned(), 20_u32).await;
        let closed_sum = Arc::new(AtomicUsize::new(0));
        let sum_ref = Arc::clone(&closed_sum);
        pool.drain_with(move |v| {
            let sum_ref = Arc::clone(&sum_ref);
            async move {
                sum_ref.fetch_add(v as usize, Ordering::Relaxed);
            }
        })
        .await;
        assert_eq!(closed_sum.load(Ordering::Relaxed), 30);
        assert_eq!(pool.len().await, 0);
    }
}
