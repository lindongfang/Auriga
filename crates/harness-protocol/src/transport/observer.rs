//! 测试观测仅借用请求与成功写出的帧，连接在提交前固定归属。
use auriga_platform::process::{ManagedProcessRegistry, ManagedProcessSpec};
use std::sync::{Arc, atomic::AtomicUsize};
pub trait Observer: Send + Sync {
    fn requested(&self, spec: &ManagedProcessSpec) -> Box<dyn Connection>;
}
pub trait Connection: Send {
    fn sent(&mut self, line: &[u8]);
}
struct Binding(Arc<dyn Observer>);
#[must_use]
pub fn attach(
    scope: &ManagedProcessRegistry,
    observer: Arc<dyn Observer>,
    created: Arc<AtomicUsize>,
) -> bool {
    scope.observe_creations(Arc::new(Binding(observer)), created)
}
pub(super) fn start(
    scope: &ManagedProcessRegistry,
    spec: &ManagedProcessSpec,
) -> Option<Box<dyn Connection>> {
    Some(scope.observation::<Binding>()?.0.requested(spec))
}
