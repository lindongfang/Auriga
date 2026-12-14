use super::*;
impl Audit {
    pub fn codex(&self) {
        self.begin(vec!["app-server".into(), "--stdio".into()], true);
    }
    pub fn begin(&self, args: Vec<OsString>, codex: bool) {
        *self
            .sample
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(Sample {
            baseline: None,
            shared: None,
            args,
            codex,
            models: 0,
            launches: 0,
            initialized: 0,
            ready: 0,
            started: 0,
            turns: 0,
            restored: 0,
            after_restore: 0,
            lifecycle: false,
            awaiting_restore: false,
            original: None,
            expected_mode: None,
            changes: 0,
            invalid: 0,
        });
    }
    /// 只在独立样本内比较登录快照，不展示环境变量名或值。
    pub fn bind_environment(&self, baseline: auriga_platform::env::LoginEnvSnapshot) {
        if let Some(s) = self
            .sample
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .as_mut()
        {
            s.baseline = Some(baseline);
        }
    }
    pub fn launch(&self, spec: &ManagedProcessSpec) {
        let mut state = self
            .sample
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let Some(s) = state.as_mut() else { return };
        s.launches += 1;
        if s.baseline
            .as_ref()
            .is_some_and(|base| spec.inherit_parent_env || &spec.base_env != base.as_env_map())
            || !spec.env_overrides.is_empty()
            || s.args != spec.args
            || spec
                .build_clean_env()
                .keys()
                .any(|k| is_local_ipc_env_key(k))
        {
            s.invalid += 1;
        }
    }
}
