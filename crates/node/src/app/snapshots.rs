#[cfg(any(test, feature = "test-support"))]
use super::Arc;
use super::{
    AttentionDigestEnvelope, AttentionSnapshot, AttentionTransition, AttentionUrgency,
    ConnectionGrant, ContractErrorCategory, ControlPlaneApp, HashMap, NotifierWatchToken,
    SessionSummary, TimelineGeneration, WatchState, WatchTopic, broadcast, build_session_summary,
    seal_attention_digest_envelope_sec1,
};

impl ControlPlaneApp {
    pub(super) async fn load_session_summaries(
        &self,
        include_archived: bool,
    ) -> Result<Vec<SessionSummary>, ContractErrorCategory> {
        let catalog = self
            .session_catalog
            .read(&self.control_store, include_archived)
            .await?;
        let fallback_gen = TimelineGeneration::new(self.trust.host_boot_id(), 0);
        let live_map = self.session_hub.live_summaries();
        let cfg_map = self.session_hub.session_configs();
        let mut cap_cache = HashMap::new();
        let mut summaries = Vec::with_capacity(catalog.sessions.len());
        for s in &catalog.sessions {
            let live = live_map.get(&s.session_id);
            let cfg_snap = cfg_map.get(&s.session_id);
            if live.is_none_or(|l| l.capabilities.is_none())
                && cfg_snap.is_none_or(|c| c.capabilities.is_none())
                && !cap_cache.contains_key(&s.harness_id)
            {
                let caps = self.harness_port.capabilities(&s.harness_id).await;
                cap_cache.insert(&s.harness_id, caps);
            }
            let ws_path = catalog
                .paths
                .get(&s.workspace_id)
                .cloned()
                .unwrap_or_default();
            summaries.push(build_session_summary(
                s.clone(),
                ws_path,
                live,
                cfg_snap,
                fallback_gen,
                cap_cache.get(&s.harness_id),
            ));
        }
        Ok(summaries)
    }

    /// 读取指定 `Watch` 主题的当前状态快照（按 [`ConnectionGrant`] 校验主题权限）。
    ///
    /// # Errors
    ///
    /// 权限不足返回 [`ContractErrorCategory::Unauthorized`]，未知主题返回 [`ContractErrorCategory::InvalidRequest`]。
    pub async fn read_watch_snapshot(
        &self,
        grant: &ConnectionGrant,
        topic: WatchTopic,
    ) -> Result<WatchState, ContractErrorCategory> {
        if !self.trust.is_grant_current(grant) {
            return Err(ContractErrorCategory::Unauthorized);
        }
        match topic {
            WatchTopic::HostStatus => {
                if grant.read_token().is_none() && grant.admin_token().is_none() {
                    return Err(ContractErrorCategory::Unauthorized);
                }
                let active_sessions = self.session_hub.active_session_count().await;
                Ok(WatchState::HostStatus(
                    self.build_host_status_snapshot(active_sessions),
                ))
            }
            WatchTopic::PairedDevices => {
                if grant.admin_token().is_none() {
                    return Err(ContractErrorCategory::Unauthorized);
                }
                let devices = self.trust.list_device_summaries()?;
                Ok(WatchState::PairedDevices(devices))
            }
            WatchTopic::SessionsSummary => {
                if grant.read_token().is_none() {
                    return Err(ContractErrorCategory::Unauthorized);
                }
                let summaries = self.load_session_summaries(false).await?;
                Ok(WatchState::SessionsSummary(summaries))
            }
            WatchTopic::AttentionDigest => {
                let Some(notifier) = grant.notifier_token() else {
                    return Err(ContractErrorCategory::Unauthorized);
                };
                let snapshot = self.session_hub.attention_tracker().current_snapshot();
                if snapshot.total_count == 0 {
                    return Ok(WatchState::AttentionDigest(Vec::new()));
                }
                let envelopes = self.seal_attention_envelopes_for_notifier(
                    notifier,
                    AttentionUrgency::Alert,
                    &snapshot,
                    None,
                )?;
                Ok(WatchState::AttentionDigest(envelopes))
            }
            WatchTopic::Unknown => Err(ContractErrorCategory::InvalidRequest),
        }
    }

    /// 读取当前关注状态聚合器快照（供 `AttentionDigest` 滞后恢复复用）。
    #[must_use]
    pub fn current_attention_snapshot(&self) -> AttentionSnapshot {
        self.session_hub.attention_tracker().current_snapshot()
    }

    /// 返回待关注状态差分聚合器引用（供控制面订阅任务与集成验证使用）。
    #[must_use]
    #[cfg(any(test, feature = "test-support"))]
    pub fn attention_tracker(&self) -> &Arc<crate::domain::attention::AttentionTracker> {
        self.session_hub.attention_tracker()
    }

    /// 针对目标 `NotifierWatchToken` 过滤并加密签发其授权范围内的 `AttentionDigestEnvelope` 列表。
    ///
    /// # Errors
    ///
    /// 若信任查询失败或 HPKE 封装异常返回 [`ContractErrorCategory`]。
    pub fn seal_attention_envelopes_for_notifier(
        &self,
        notifier: &NotifierWatchToken,
        urgency: AttentionUrgency,
        snapshot: &AttentionSnapshot,
        target_push_id_filter: Option<&str>,
    ) -> Result<Vec<AttentionDigestEnvelope>, ContractErrorCategory> {
        let mut targets = self.trust.list_push_targets_for_notifier(notifier)?;
        if let Some(only_push_id) = target_push_id_filter {
            targets.retain(|target| target.push_target_id == only_push_id);
        }
        if targets.is_empty() {
            return Ok(Vec::new());
        }
        let tracker = self.session_hub.attention_tracker();
        let mut envelopes = Vec::with_capacity(targets.len());
        for target in targets {
            let revision = tracker.allocate_revision(&target.push_target_id);
            let env = seal_attention_digest_envelope_sec1(
                &self.config.node_id,
                &target.push_target_id,
                &target.hpke_public_key_sec1,
                revision,
                urgency,
                &snapshot.plaintext,
            )?;
            envelopes.push(env);
        }
        Ok(envelopes)
    }

    /// 在同一原子短锁内采样首帧快照、生成首帧加密信封并返回关注事件广播接收端。
    ///
    /// # Errors
    ///
    /// 非 `RemoteNotifier` 调用返回 [`ContractErrorCategory::Unauthorized`]；加密异常返回 [`ContractErrorCategory::InternalUnavailable`]。
    pub fn subscribe_attention_digest(
        &self,
        grant: &ConnectionGrant,
    ) -> Result<
        (
            Vec<AttentionDigestEnvelope>,
            bool,
            broadcast::Receiver<AttentionTransition>,
        ),
        ContractErrorCategory,
    > {
        let Some(notifier) = grant.notifier_token() else {
            return Err(ContractErrorCategory::Unauthorized);
        };
        let (snapshot, rx) = self
            .session_hub
            .attention_tracker()
            .subscribe_with_snapshot();
        if snapshot.total_count == 0 {
            return Ok((Vec::new(), false, rx));
        }
        let envelopes = self.seal_attention_envelopes_for_notifier(
            notifier,
            AttentionUrgency::Alert,
            &snapshot,
            None,
        )?;
        let has_active_badge = !envelopes.is_empty();
        Ok((envelopes, has_active_badge, rx))
    }
}
