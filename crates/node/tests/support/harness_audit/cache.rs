use super::*;
impl Audit {
    /// 两个实例按序探测。即使共享进程，也必须排除重复的 model/list。
    #[must_use]
    pub fn cache_checkpoint(&self, nodes: usize) -> bool {
        let guard = self
            .sample
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(s) = guard.as_ref() else {
            return false;
        };
        println!(
            "cache nodes={nodes} launches={} handshakes={} lists={} invalid={}",
            s.launches, s.initialized, s.models, s.invalid
        );
        s.invalid == 0
            && self.created() == nodes
            && s.launches == nodes
            && s.initialized == nodes
            && s.started == 0
            && s.turns == 0
            && (!s.codex || (s.models == nodes && s.ready == nodes))
    }
}
