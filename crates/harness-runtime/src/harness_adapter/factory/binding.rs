//! 每个操作持有发起时的绑定。重绑或换代替换整份记录，旧调用无法写入新记录。
use super::{Arc, Capability as C, DriverError, HarnessCapabilities, HarnessLaunchSpec, Mutex};
use auriga_harness_api::{CapabilityObservation as O, HarnessSessionHandle, SessionOptionScope};
use std::collections::{BTreeMap, HashMap};
use tokio::sync::OnceCell;

#[derive(Clone, Eq, PartialEq, Hash)]
struct Scope {
    harness: String,
    workspace: String,
    root: Option<String>,
    native: Option<String>,
}
impl Scope {
    fn new(spec: &HarnessLaunchSpec, id: Option<&str>) -> Self {
        Self {
            harness: spec.harness_id.clone(),
            workspace: spec.workspace_path.clone(),
            root: spec.root_session_id.clone(),
            native: id.map(str::to_owned),
        }
    }
}
const MAX_IDLE_SCOPES: usize = 1024;
type Flight = Arc<OnceCell<O>>;
#[derive(Default)]
pub(super) struct Binding {
    pub(super) snapshot: Option<HarnessCapabilities>,
    session: Option<std::sync::Weak<dyn HarnessSessionHandle>>,
    results: Mutex<BTreeMap<C, Flight>>,
    // 通过原描述的首项校验后，一个键至多对应一个可调用的作用域，不保存请求值。
    denied_options: Mutex<BTreeMap<String, SessionOptionScope>>,
}
impl Binding {
    pub(super) fn opened(
        caps: HarnessCapabilities,
        models: O,
        structured: O,
        session: &Arc<dyn HarnessSessionHandle>,
    ) -> Self {
        let results = [(C::Models, models), (C::StructuredContent, structured)]
            .into_iter()
            .filter(|(_, state)| *state != O::Unknown)
            .map(|(op, state)| (op, Arc::new(OnceCell::new_with(Some(state)))))
            .collect();
        Self {
            snapshot: Some(caps),
            session: Some(Arc::downgrade(session)),
            results: Mutex::new(results),
            ..Self::default()
        }
    }
    fn results(&self) -> std::sync::MutexGuard<'_, BTreeMap<C, Flight>> {
        self.results
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
    pub(super) fn flight(&self, op: C) -> Flight {
        self.results().entry(op).or_default().clone()
    }
    pub(super) fn observed(&self, op: C) -> O {
        self.results()
            .get(&op)
            .and_then(|v| v.get())
            .copied()
            .unwrap_or_default()
    }
    pub(super) fn denied(&self, op: C) -> bool {
        self.observed(op) == O::Unsupported
    }
    // 索引中的空闲记录不能延长会话寿命，也不能凭先前的肯定承诺已消失的入口。
    pub(super) fn has_content_entry(&self) -> bool {
        self.session
            .as_ref()
            .and_then(std::sync::Weak::upgrade)
            .is_some_and(|handle| handle.structured().is_some())
    }
    pub(super) fn deny(&self, op: C) {
        self.results()
            .insert(op, Arc::new(OnceCell::new_with(Some(O::Unsupported))));
        tracing::warn!(?op, "independent driver capability denied");
    }
    pub(super) fn deny_option(&self, scope: SessionOptionScope, key: &str) {
        self.denied_options
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(key.to_owned(), scope);
    }
    pub(super) fn option_denied(&self, scope: SessionOptionScope, key: &str) -> bool {
        self.denied_options
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(key)
            == Some(&scope)
    }
    pub(super) async fn record<T>(
        &self,
        op: C,
        request: impl std::future::Future<Output = Result<T, DriverError>>,
    ) -> Result<T, DriverError> {
        let result = request.await;
        if matches!(result, Err(DriverError::CapabilityUnsupported)) {
            self.deny(op);
        }
        result
    }
    fn restrict_flags(&self, c: &mut HarnessCapabilities) {
        let results = self.results();
        let allowed = |op| results.get(&op).and_then(|v| v.get()) != Some(&O::Unsupported);
        c.supports_fork &= allowed(C::ForkLatest);
        c.supports_native_resume &= allowed(C::Resume);
        c.supports_external_sessions &= allowed(C::List);
        c.supports_external_preview &= allowed(C::Preview);
        c.supports_effort &= allowed(C::Effort);
        c.supports_image_attachments &= allowed(C::Images);
        c.supports_review &= allowed(C::Review);
        c.supports_steer &= allowed(C::Steer);
        c.supports_revert &= allowed(C::Revert);
        c.supports_interactive_approval &= allowed(C::Approval);
        c.supports_elicitation &= allowed(C::Elicitation);
        c.supports_structured_diff &= allowed(C::FileDiff);
        c.supports_usage_telemetry &= allowed(C::Usage);
    }
    pub(super) fn restrict(&self, c: &mut HarnessCapabilities) {
        self.restrict_flags(c);
        if !c.supports_effort {
            c.supported_efforts.clear();
        }
        if self.denied(C::Models) {
            c.models.clear();
            c.default_model = None;
        }
        if self.denied(C::PermissionModes) {
            c.permission_modes.clear();
            c.default_permission_mode = None;
        }
        if self.denied(C::Options) {
            c.option_descriptors.clear();
            return;
        }
        let denied = self
            .denied_options
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        c.option_descriptors
            .retain(|d| denied.get(&d.key) != Some(&d.scope));
    }
}
// 一个会话句柄或一次在途请求持有一份租约。只读快照不参与计数。
#[derive(Default)]
pub(super) struct Lease {
    data: Arc<Binding>,
    owner: Option<(std::sync::Weak<Mutex<Index>>, Scope)>,
}
impl Lease {
    pub(super) fn fork_denial_check(&self) -> Option<super::ForkDenialCheck> {
        let (owner, key) = self.owner.clone()?;
        // 不延长租约或阻止空闲驱逐。即便原生编号相同，记录被替换后也不再认可。
        let dispatched = Arc::downgrade(&self.data);
        Some(Box::new(move |spec, native| {
            let Some(owner) = owner.upgrade() else {
                return false;
            };
            if key != Scope::new(spec, native) {
                return false;
            }
            let index = owner
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let current = index
                .active
                .get(&key)
                .map(|entry| &entry.data)
                .or_else(|| index.idle.get(&key));
            current.is_some_and(|data| {
                dispatched.ptr_eq(&Arc::downgrade(data)) && data.denied(C::ForkLatest)
            })
        }))
    }

    pub(super) fn current_snapshot(
        &self,
        spec: &HarnessLaunchSpec,
        native: Option<&str>,
    ) -> Option<HarnessCapabilities> {
        let (owner, key) = self.owner.as_ref()?;
        if key != &Scope::new(spec, native) {
            return None;
        }
        let owner = owner.upgrade()?;
        let index = owner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let active = &index.active.get(key)?.data;
        if !Arc::ptr_eq(active, &self.data) {
            return None;
        }
        let mut caps = active.snapshot.clone()?;
        active.restrict(&mut caps);
        Some(caps)
    }
}
impl std::ops::Deref for Lease {
    type Target = Binding;
    fn deref(&self) -> &Binding {
        &self.data
    }
}
impl Drop for Lease {
    fn drop(&mut self) {
        let Some((owner, key)) = self.owner.take() else {
            return;
        };
        let Some(owner) = owner.upgrade() else {
            return;
        };
        let mut index = owner
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(entry) = index.active.get_mut(&key) else {
            return;
        };
        // 换代或重绑后，旧租约不能减少新绑定的引用，也不能重新入缓存。
        if !Arc::ptr_eq(&entry.data, &self.data) {
            return;
        }
        entry.users -= 1;
        if entry.users == 0 {
            index.active.remove(&key);
            if index.idle.len() >= MAX_IDLE_SCOPES
                && let Some(victim) = index.idle.keys().next().cloned()
            {
                index.idle.remove(&victim);
            }
            index.idle.insert(key, self.data.clone());
        }
    }
}
struct Active {
    data: Arc<Binding>,
    users: usize,
}
#[derive(Default)]
struct Index {
    generation: Arc<Binding>,
    active: HashMap<Scope, Active>,
    idle: HashMap<Scope, Arc<Binding>>,
}
impl Index {
    fn matches_open(&self, key: &Scope, old: &Lease) -> bool {
        if key.root.is_none() && key.native.is_none() {
            return Arc::ptr_eq(&self.generation, &old.data);
        }
        self.active
            .get(key)
            .is_some_and(|v| Arc::ptr_eq(&v.data, &old.data))
    }
    fn bind(&mut self, owner: &Observations, key: Scope, fresh: Option<Arc<Binding>>) -> Lease {
        if let Some(data) = fresh {
            self.idle.remove(&key);
            self.active.insert(key.clone(), Active { data, users: 0 });
        }
        let entry = self.active.entry(key.clone()).or_insert_with(|| Active {
            data: self.idle.remove(&key).unwrap_or_default(),
            users: 0,
        });
        entry.users += 1;
        Lease {
            data: entry.data.clone(),
            owner: Some((Arc::downgrade(&owner.0), key)),
        }
    }
}
#[derive(Default)]
pub(super) struct Observations(Arc<Mutex<Index>>);
impl Observations {
    fn index(&self) -> std::sync::MutexGuard<'_, Index> {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
    pub(super) fn invalidate(&self) {
        *self.index() = Index::default();
    }
    pub(super) fn lookup(
        &self,
        spec: &HarnessLaunchSpec,
        id: Option<&str>,
    ) -> Option<Arc<Binding>> {
        let key = Scope::new(spec, id);
        let index = self.index();
        index
            .active
            .get(&key)
            .map(|v| &v.data)
            .or_else(|| index.idle.get(&key))
            .cloned()
    }
    pub(super) fn begin_open(&self, spec: &HarnessLaunchSpec) -> Lease {
        if spec.root_session_id.is_none() {
            return Lease {
                data: self.index().generation.clone(),
                owner: None,
            };
        }
        self.acquire(spec, None)
    }
    pub(super) fn current_open(
        &self,
        spec: &HarnessLaunchSpec,
        id: Option<&str>,
        old: &Lease,
    ) -> bool {
        self.index().matches_open(&Scope::new(spec, id), old)
    }
    pub(super) fn acquire(&self, spec: &HarnessLaunchSpec, id: Option<&str>) -> Lease {
        self.index().bind(self, Scope::new(spec, id), None)
    }
    pub(super) fn replace(
        &self,
        spec: &HarnessLaunchSpec,
        id: Option<&str>,
        old: &Lease,
        native: Option<&str>,
        binding: Binding,
    ) -> Option<Lease> {
        let key = Scope::new(spec, id);
        let mut index = self.index();
        if !index.matches_open(&key, old) {
            return None;
        }
        let data = Arc::new(binding);
        if key.root.is_some() {
            let keep = |k: &Scope| {
                k.harness != key.harness || k.workspace != key.workspace || k.root != key.root
            };
            index.active.retain(|k, _| keep(k));
            index.idle.retain(|k, _| keep(k));
        } else if id.is_some() {
            index.active.remove(&key);
        } else if native.is_none() {
            return Some(Lease { data, owner: None });
        }
        Some(index.bind(self, Scope::new(spec, native.or(id)), Some(data)))
    }
    pub(super) fn current(
        &self,
        spec: &HarnessLaunchSpec,
        id: Option<&str>,
        lease: &Lease,
    ) -> bool {
        self.index()
            .active
            .get(&Scope::new(spec, id))
            .is_some_and(|v| Arc::ptr_eq(&v.data, &lease.data))
    }
    // 不具备目标标识的目录仅公布当前范围内仍能保证的能力。
    pub(super) fn restrict_catalog(
        &self,
        harness: Option<&str>,
        workspace: Option<&str>,
        caps: &mut HarnessCapabilities,
    ) {
        let index = self.index();
        let active = index.active.iter().map(|(k, v)| (k, &v.data));
        for (key, binding) in active.chain(&index.idle) {
            if harness.is_none_or(|h| key.harness == h)
                && workspace.is_none_or(|w| key.workspace == w)
            {
                binding.restrict_flags(caps);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn last_release_bounds_idle_cache_without_losing_active_or_newer_results() {
        let observations = Observations::default();
        let spec = HarnessLaunchSpec {
            harness_id: "fixture".into(),
            workspace_path: "work".into(),
            root_session_id: None,
        };
        let hold = observations.acquire(&spec, Some("live"));
        hold.deny(C::Delete);
        let other = observations.acquire(&spec, Some("live"));
        drop(hold);
        let pending: Vec<_> = (0..MAX_IDLE_SCOPES + 50)
            .map(|i| observations.acquire(&spec, Some(&i.to_string())))
            .collect();
        assert_eq!(observations.index().active.len(), MAX_IDLE_SCOPES + 51);
        drop(pending);
        assert_eq!(observations.index().active.len(), 1);
        assert_eq!(observations.index().idle.len(), MAX_IDLE_SCOPES);
        assert!(observations.acquire(&spec, Some("live")).denied(C::Delete));
        drop(other);
        assert!(observations.index().active.is_empty());
        assert_eq!(observations.index().idle.len(), MAX_IDLE_SCOPES);
        let old = observations.acquire(&spec, Some("live"));
        observations.invalidate();
        let fresh = observations.acquire(&spec, Some("live"));
        drop(old);
        assert!(observations.current(&spec, Some("live"), &fresh));
        assert!(!fresh.denied(C::Delete));
        drop(fresh);
        assert_eq!(observations.index().idle.len(), 1);
    }
}
