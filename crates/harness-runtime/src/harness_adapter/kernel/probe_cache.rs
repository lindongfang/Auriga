//! 协议中立的 L3 泛型能力探测缓存（世代隔离 + Singleflight 单飞合并 + 失败冷却 + 同世代值合并）。

use std::collections::HashMap;
use std::future::Future;
use std::hash::Hash;
use std::sync::{Mutex, RwLock};
use std::time::{Duration, Instant};

use crate::model::DriverError;
use tokio_util::sync::CancellationToken;

use crate::harness_guardrails::{SingleflightGroup, SingleflightRole, await_singleflight_follower};

/// 能力探测失败后的默认冷却窗口时长（30 秒）。
pub(crate) const DEFAULT_PROBE_FAILURE_COOLDOWN: Duration = Duration::from_secs(30);

/// 单次能力探测执行结果。
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum ProbeOutcome<V> {
    /// 探测成功并产出最新发现值（将经同世代合并闭包写入缓存）。
    Ready(V),
    /// 探测失败（若当前世代尚未探测成功，则记录失败冷却时间）。
    Failed(DriverError),
    /// 因宿主停机或守护取消而中止（不写入缓存，也不写入失败冷却）。
    Cancelled,
}

#[derive(Clone, Debug)]
struct ProbeEntryState<V> {
    generation: u64,
    cached: Option<V>,
    probed_in_generation: bool,
    last_failure_at: Option<Instant>,
}

impl<V> Default for ProbeEntryState<V> {
    fn default() -> Self {
        Self {
            generation: 0,
            cached: None,
            probed_in_generation: false,
            last_failure_at: None,
        }
    }
}

type MergeFn<V> = Box<dyn Fn(Option<V>, V) -> V + Send + Sync>;

/// 泛型能力探测缓存：统一封装按 key 世代递增失效、`(K, u64)` Singleflight 单飞、
/// 失败冷却窗口与自定义同世代值合并策略。
pub(crate) struct CapabilityProbeCache<K, V>
where
    K: Clone + Eq + Hash + Send + Sync + 'static,
    V: Clone + Send + Sync + 'static,
{
    states: RwLock<HashMap<K, ProbeEntryState<V>>>,
    singleflight: SingleflightGroup<(K, u64), ()>,
    failure_cooldown: Mutex<Duration>,
    merge_fn: MergeFn<V>,
}

impl<K, V> CapabilityProbeCache<K, V>
where
    K: Clone + Eq + Hash + Send + Sync + 'static,
    V: Clone + Send + Sync + 'static,
{
    /// 使用显式失败冷却窗口与同世代值合并闭包构造能力探测缓存。
    #[must_use]
    pub(crate) fn new<M>(failure_cooldown: Duration, merge_fn: M) -> Self
    where
        M: Fn(Option<V>, V) -> V + Send + Sync + 'static,
    {
        Self {
            states: RwLock::new(HashMap::new()),
            singleflight: SingleflightGroup::new(),
            failure_cooldown: Mutex::new(failure_cooldown),
            merge_fn: Box::new(merge_fn),
        }
    }

    /// 使用默认 30 秒失败冷却窗口与同世代值合并闭包构造能力探测缓存。
    #[must_use]
    pub(crate) fn with_default_cooldown<M>(merge_fn: M) -> Self
    where
        M: Fn(Option<V>, V) -> V + Send + Sync + 'static,
    {
        Self::new(DEFAULT_PROBE_FAILURE_COOLDOWN, merge_fn)
    }

    /// 动态调整失败冷却窗口时长（主要供测试缩时）。
    pub(crate) fn set_failure_cooldown(&self, cooldown: Duration) {
        if let Ok(mut guard) = self.failure_cooldown.lock() {
            *guard = cooldown;
        }
    }

    /// 返回当前生效的失败冷却窗口时长。
    #[must_use]
    pub(crate) fn failure_cooldown(&self) -> Duration {
        self.failure_cooldown
            .lock()
            .map_or(DEFAULT_PROBE_FAILURE_COOLDOWN, |guard| *guard)
    }

    /// 读取指定 key 当前所处世代号（未初始化时为 `0`）。
    #[must_use]
    pub(crate) fn current_generation(&self, key: &K) -> u64 {
        self.states
            .read()
            .ok()
            .and_then(|guard| guard.get(key).map(|state| state.generation))
            .unwrap_or(0)
    }

    /// 读取指定 key 当前世代缓存值。
    #[must_use]
    pub(crate) fn get(&self, key: &K) -> Option<V> {
        self.states
            .read()
            .ok()
            .and_then(|guard| guard.get(key).and_then(|state| state.cached.clone()))
    }

    #[cfg(test)]
    #[must_use]
    pub(crate) fn is_probed(&self, key: &K) -> bool {
        self.states
            .read()
            .ok()
            .and_then(|guard| guard.get(key).map(|state| state.probed_in_generation))
            .unwrap_or(false)
    }

    #[cfg(test)]
    #[must_use]
    pub(crate) fn is_in_cooldown(&self, key: &K, now: Instant) -> bool {
        let cooldown = self.failure_cooldown();
        self.states
            .read()
            .ok()
            .and_then(|guard| {
                guard
                    .get(key)
                    .map(|state| entry_in_cooldown(state, cooldown, now))
            })
            .unwrap_or(false)
    }

    #[cfg(test)]
    #[must_use]
    pub(crate) fn has_failure_recorded(&self, key: &K) -> bool {
        self.states
            .read()
            .ok()
            .and_then(|guard| guard.get(key).map(|state| state.last_failure_at.is_some()))
            .unwrap_or(false)
    }

    /// 按 `expected_gen` 校验世代一致性并通过 `merge_fn` 合并写入缓存。
    ///
    /// 仅返回是否接受本次写入。合并后的目录值由 `get` 读取，不能用作当前连接的协商结果。
    pub(crate) fn record_value_for_generation(
        &self,
        key: K,
        expected_gen: u64,
        incoming: V,
        mark_probed: bool,
    ) -> bool {
        let Ok(mut guard) = self.states.write() else {
            return false;
        };
        let entry = guard.entry(key).or_default();
        if entry.generation != expected_gen {
            return false;
        }
        // 交出旧值，允许合并函数复用当前世代的工作区索引，避免每次新建复制整表。
        entry.cached = Some((self.merge_fn)(entry.cached.take(), incoming));
        entry.probed_in_generation |= mark_probed;
        entry.last_failure_at = None;
        true
    }

    /// 按 `expected_gen` 记录探测失败冷却（仅当仍处于同世代且尚未探测成功时生效）。
    pub(crate) fn record_failure_for_generation(&self, key: K, expected_gen: u64) {
        if let Ok(mut guard) = self.states.write() {
            let entry = guard.entry(key).or_default();
            if entry.generation == expected_gen && !entry.probed_in_generation {
                entry.last_failure_at = Some(Instant::now());
            }
        }
    }

    /// 递增指定 key 的世代号并原子驱逐该 key 的缓存、探测完成标志与失败冷却记录。
    pub(crate) fn bump_generation(&self, key: K) -> u64 {
        let Ok(mut guard) = self.states.write() else {
            return 0;
        };
        let entry = guard.entry(key).or_default();
        entry.generation = entry.generation.saturating_add(1);
        entry.cached = None;
        entry.probed_in_generation = false;
        entry.last_failure_at = None;
        entry.generation
    }

    fn probe_status_for(&self, key: &K) -> Option<(u64, bool)> {
        let cooldown = self.failure_cooldown();
        let now = Instant::now();
        let guard = self.states.read().ok()?;
        if let Some(state) = guard.get(key) {
            let skip = state.probed_in_generation || entry_in_cooldown(state, cooldown, now);
            Some((state.generation, skip))
        } else {
            Some((0, false))
        }
    }

    /// 按单飞合并、冷却跳过与世代隔离策略执行探测刷新。
    pub(crate) async fn refresh<F, Fut>(&self, key: K, shutdown: &CancellationToken, probe: F)
    where
        F: FnOnce(u64) -> Fut,
        Fut: Future<Output = ProbeOutcome<V>>,
    {
        if shutdown.is_cancelled() {
            return;
        }
        let Some((expected_gen, should_skip)) = self.probe_status_for(&key) else {
            return;
        };
        if should_skip {
            return;
        }

        let leader = match self.singleflight.enter((key.clone(), expected_gen)) {
            SingleflightRole::Leader(guard) => guard,
            SingleflightRole::Follower(rx) => {
                let _ = await_singleflight_follower(rx, shutdown).await;
                return;
            }
        };

        let double_check_skip = self
            .probe_status_for(&key)
            .is_none_or(|(gen_now, skip)| gen_now != expected_gen || skip);
        if double_check_skip {
            let _ = leader.finish(Ok(()));
            return;
        }

        let outcome = probe(expected_gen).await;
        if shutdown.is_cancelled() {
            let _ = leader.finish(Ok(()));
            return;
        }
        match outcome {
            ProbeOutcome::Ready(value) => {
                let _ = self.record_value_for_generation(key, expected_gen, value, true);
                let _ = leader.finish(Ok(()));
            }
            ProbeOutcome::Failed(category) => {
                self.record_failure_for_generation(key, expected_gen);
                let _ = leader.finish(Err(category));
            }
            ProbeOutcome::Cancelled => {
                let _ = leader.finish(Ok(()));
            }
        }
    }
}

fn entry_in_cooldown<V>(state: &ProbeEntryState<V>, cooldown: Duration, now: Instant) -> bool {
    if cooldown.is_zero() {
        return false;
    }
    state
        .last_failure_at
        .is_some_and(|failed_at| now.saturating_duration_since(failed_at) < cooldown)
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use tokio::sync::Notify;

    use super::*;

    #[derive(Clone, Debug, Default, Eq, PartialEq)]
    struct SampleValue {
        items: Vec<&'static str>,
        note: Option<&'static str>,
    }

    fn non_degrading_merge(
        existing: Option<SampleValue>,
        mut incoming: SampleValue,
    ) -> SampleValue {
        let Some(prev) = existing else {
            return incoming;
        };
        if incoming.items.is_empty() && !prev.items.is_empty() {
            incoming.items = prev.items;
        }
        if incoming.note.is_none() {
            incoming.note = prev.note;
        }
        incoming
    }

    #[tokio::test]
    async fn cancelled_follower_is_local_and_caches_are_scoped_by_instance_and_driver() {
        let a = CapabilityProbeCache::with_default_cooldown(non_degrading_merge);
        let b = CapabilityProbeCache::with_default_cooldown(non_degrading_merge);
        let live = CancellationToken::new();
        let stop = CancellationToken::new();
        let value = |name| SampleValue {
            items: vec![name],
            note: None,
        };
        let key = "same".to_owned();
        let gate = Notify::new();
        let leader = a.refresh(key.clone(), &live, |_| async {
            gate.notified().await;
            ProbeOutcome::Ready(value("leader"))
        });
        tokio::pin!(leader);
        tokio::select! {biased; () = &mut leader => panic!("early return"), () = std::future::ready(()) => {}}
        let follower = a.refresh(key.clone(), &stop, |_| async { panic!("duplicate probe") });
        tokio::pin!(follower);
        tokio::select! {biased; () = &mut follower => panic!("not waiting"), () = std::future::ready(()) => {}}
        stop.cancel();
        tokio::time::timeout(Duration::from_secs(2), follower)
            .await
            .unwrap();
        assert!(a.get(&key).is_none());
        assert!(!a.has_failure_recorded(&key));
        b.refresh(key.clone(), &live, |_| async {
            ProbeOutcome::Ready(value("other instance"))
        })
        .await;
        a.refresh("other".to_owned(), &live, |_| async {
            ProbeOutcome::Ready(value("other driver"))
        })
        .await;
        gate.notify_one();
        leader.await;
        a.refresh(key.clone(), &live, |_| async { panic!("lost warm value") })
            .await;
        assert_eq!(a.get(&key), Some(value("leader")));
        a.bump_generation(key.clone());
        assert!(a.get(&key).is_none());
        assert_eq!(b.get(&key), Some(value("other instance")));
        assert_eq!(a.get(&"other".to_owned()), Some(value("other driver")));
    }

    #[tokio::test]
    async fn singleflight_deduplicates_concurrent_refresh_and_skips_when_probed() {
        let cache: Arc<CapabilityProbeCache<String, SampleValue>> = Arc::new(
            CapabilityProbeCache::with_default_cooldown(non_degrading_merge),
        );
        let cancel = CancellationToken::new();
        let probe_calls = Arc::new(AtomicUsize::new(0));
        let entered = Arc::new(Notify::new());
        let release = Arc::new(Notify::new());

        let c1 = Arc::clone(&cache);
        let calls1 = Arc::clone(&probe_calls);
        let entered1 = Arc::clone(&entered);
        let release1 = Arc::clone(&release);
        let cancel1 = cancel.clone();
        let t1 = tokio::spawn(async move {
            c1.refresh("driver-a".to_owned(), &cancel1, |_| async move {
                calls1.fetch_add(1, Ordering::SeqCst);
                entered1.notify_one();
                release1.notified().await;
                ProbeOutcome::Ready(SampleValue {
                    items: vec!["m1"],
                    note: Some("primary"),
                })
            })
            .await;
        });

        entered.notified().await;

        let c2 = Arc::clone(&cache);
        let calls2 = Arc::clone(&probe_calls);
        let cancel2 = cancel.clone();
        let t2 = tokio::spawn(async move {
            c2.refresh("driver-a".to_owned(), &cancel2, |_| async move {
                calls2.fetch_add(1, Ordering::SeqCst);
                ProbeOutcome::Ready(SampleValue {
                    items: vec!["m2"],
                    note: None,
                })
            })
            .await;
        });

        tokio::task::yield_now().await;
        release.notify_waiters();
        let _ = tokio::join!(t1, t2);

        assert_eq!(probe_calls.load(Ordering::SeqCst), 1);
        assert_eq!(
            cache.get(&"driver-a".to_owned()),
            Some(SampleValue {
                items: vec!["m1"],
                note: Some("primary"),
            })
        );
        assert!(cache.is_probed(&"driver-a".to_owned()));

        // 同世代已探测成功后再次 refresh 必须跳过。
        cache
            .refresh("driver-a".to_owned(), &cancel, |_| async {
                probe_calls.fetch_add(1, Ordering::SeqCst);
                ProbeOutcome::Ready(SampleValue::default())
            })
            .await;
        assert_eq!(probe_calls.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn cooldown_skips_retry_until_expired_and_cancelled_skips_cooldown() {
        let cache =
            CapabilityProbeCache::new(Duration::from_millis(50), |_, incoming: SampleValue| {
                incoming
            });
        let cancel = CancellationToken::new();
        let calls = Arc::new(AtomicUsize::new(0));

        // 1. Cancelled 不写入冷却，紧接着仍可继续探测。
        cache
            .refresh("driver-b".to_owned(), &cancel, |_| {
                let calls = Arc::clone(&calls);
                async move {
                    calls.fetch_add(1, Ordering::SeqCst);
                    ProbeOutcome::Cancelled
                }
            })
            .await;
        assert_eq!(calls.load(Ordering::SeqCst), 1);
        assert!(!cache.has_failure_recorded(&"driver-b".to_owned()));

        // 2. Failed 写入冷却，窗口内跳过后续探测。
        cache
            .refresh("driver-b".to_owned(), &cancel, |_| {
                let calls = Arc::clone(&calls);
                async move {
                    calls.fetch_add(1, Ordering::SeqCst);
                    ProbeOutcome::Failed(DriverError::InternalUnavailable)
                }
            })
            .await;
        assert_eq!(calls.load(Ordering::SeqCst), 2);
        assert!(cache.is_in_cooldown(&"driver-b".to_owned(), Instant::now()));

        cache
            .refresh("driver-b".to_owned(), &cancel, |_| {
                let calls = Arc::clone(&calls);
                async move {
                    calls.fetch_add(1, Ordering::SeqCst);
                    ProbeOutcome::Ready(SampleValue {
                        items: vec!["late"],
                        note: None,
                    })
                }
            })
            .await;
        assert_eq!(calls.load(Ordering::SeqCst), 2);

        // 3. 冷却到期后重新允许探测并覆盖成功结果。
        tokio::time::sleep(Duration::from_millis(75)).await;
        cache
            .refresh("driver-b".to_owned(), &cancel, |_| {
                let calls = Arc::clone(&calls);
                async move {
                    calls.fetch_add(1, Ordering::SeqCst);
                    ProbeOutcome::Ready(SampleValue {
                        items: vec!["recovered"],
                        note: Some("ok"),
                    })
                }
            })
            .await;
        assert_eq!(calls.load(Ordering::SeqCst), 3);
        assert!(!cache.has_failure_recorded(&"driver-b".to_owned()));
        assert_eq!(
            cache.get(&"driver-b".to_owned()),
            Some(SampleValue {
                items: vec!["recovered"],
                note: Some("ok"),
            })
        );
    }

    #[test]
    fn generation_isolation_non_degrading_merge_and_overwrite_strategies() {
        let non_degrading = CapabilityProbeCache::with_default_cooldown(non_degrading_merge);
        let key = "driver-a".to_owned();
        assert!(non_degrading.record_value_for_generation(
            key.clone(),
            0,
            SampleValue {
                items: vec!["m1", "m2"],
                note: Some("v1"),
            },
            true,
        ));
        assert_eq!(
            non_degrading.get(&key).expect("initial").items,
            vec!["m1", "m2"]
        );

        // 同世代空候选不得降级覆写既有非空值。
        assert!(non_degrading.record_value_for_generation(
            key.clone(),
            0,
            SampleValue::default(),
            true,
        ));
        let merged2 = non_degrading.get(&key).expect("merged");
        assert_eq!(merged2.items, vec!["m1", "m2"]);
        assert_eq!(merged2.note, Some("v1"));

        // 已探测成功后再记录同世代失败不得写入冷却。
        non_degrading.record_failure_for_generation("driver-a".to_owned(), 0);
        assert!(!non_degrading.has_failure_recorded(&"driver-a".to_owned()));

        // bump_generation 递增世代、清空缓存与冷却，并拒绝旧世代迟到写入。
        let next_gen = non_degrading.bump_generation("driver-a".to_owned());
        assert_eq!(next_gen, 1);
        assert_eq!(non_degrading.current_generation(&"driver-a".to_owned()), 1);
        assert!(non_degrading.get(&"driver-a".to_owned()).is_none());
        assert!(!non_degrading.is_probed(&"driver-a".to_owned()));

        assert!(!non_degrading.record_value_for_generation(
            "driver-a".to_owned(),
            0,
            SampleValue {
                items: vec!["stale"],
                note: None,
            },
            true,
        ));
        assert!(non_degrading.get(&"driver-a".to_owned()).is_none());
        non_degrading.record_failure_for_generation("driver-a".to_owned(), 0);
        assert!(!non_degrading.has_failure_recorded(&"driver-a".to_owned()));

        // 覆盖式 merge_fn 应允许同世代新非空快照直接替换旧快照。
        let overwrite =
            CapabilityProbeCache::with_default_cooldown(|_, incoming: SampleValue| incoming);
        let _ = overwrite.record_value_for_generation(
            (),
            0,
            SampleValue {
                items: vec!["old"],
                note: Some("old"),
            },
            true,
        );
        assert!(overwrite.record_value_for_generation(
            (),
            0,
            SampleValue {
                items: vec!["new"],
                note: None,
            },
            true,
        ));
        assert_eq!(
            overwrite.get(&()).expect("replaced"),
            SampleValue {
                items: vec!["new"],
                note: None,
            }
        );
    }

    #[tokio::test]
    async fn bump_generation_unblocks_new_generation_refresh_and_discards_stale_result() {
        let cache: Arc<CapabilityProbeCache<String, SampleValue>> = Arc::new(
            CapabilityProbeCache::with_default_cooldown(non_degrading_merge),
        );
        let cancel = CancellationToken::new();
        let probe_calls = Arc::new(AtomicUsize::new(0));
        let entered_gen0 = Arc::new(Notify::new());
        let release_gen0 = Arc::new(Notify::new());

        let cache0 = Arc::clone(&cache);
        let cancel0 = cancel.clone();
        let calls0 = Arc::clone(&probe_calls);
        let entered0 = Arc::clone(&entered_gen0);
        let release0 = Arc::clone(&release_gen0);
        let gen0_task = tokio::spawn(async move {
            cache0
                .refresh("driver-c".to_owned(), &cancel0, |expected_gen| async move {
                    assert_eq!(expected_gen, 0);
                    calls0.fetch_add(1, Ordering::SeqCst);
                    entered0.notify_one();
                    release0.notified().await;
                    ProbeOutcome::Ready(SampleValue {
                        items: vec!["stale-gen0"],
                        note: None,
                    })
                })
                .await;
        });

        entered_gen0.notified().await;
        assert_eq!(cache.bump_generation("driver-c".to_owned()), 1);

        // 旧世代 0 仍挂起时，新世代 1 并发 refresh 必须立即独立执行而不被旧 Singleflight 阻塞。
        tokio::time::timeout(
            Duration::from_secs(2),
            cache.refresh("driver-c".to_owned(), &cancel, |expected_gen| {
                let calls1 = Arc::clone(&probe_calls);
                async move {
                    assert_eq!(expected_gen, 1);
                    calls1.fetch_add(1, Ordering::SeqCst);
                    ProbeOutcome::Ready(SampleValue {
                        items: vec!["gen1"],
                        note: Some("fresh"),
                    })
                }
            }),
        )
        .await
        .expect("新世代 refresh 不得被旧世代阻塞");

        assert_eq!(
            cache.get(&"driver-c".to_owned()),
            Some(SampleValue {
                items: vec!["gen1"],
                note: Some("fresh"),
            })
        );

        release_gen0.notify_waiters();
        gen0_task.await.expect("gen0 task join");

        assert_eq!(probe_calls.load(Ordering::SeqCst), 2);
        assert_eq!(
            cache.get(&"driver-c".to_owned()),
            Some(SampleValue {
                items: vec!["gen1"],
                note: Some("fresh"),
            })
        );
    }
}
