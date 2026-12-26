//! 输入认领在有界写队列中只保留原来的一次提交资格。
#[cfg(any(test, feature = "test-support"))]
use super::claim_probe::{Probe, Step};
use super::{
    Arc, Duration, HashSet, Instant, LeaseScope, RecvTimeoutError, StoredBlobMeta, TranscriptError,
    TranscriptStore, TrySendError, WriteCmd, mpsc, now_unix_ms, validate_blob_id,
};
use std::sync::OnceLock;

pub(super) type Reply = Result<Option<Vec<StoredBlobMeta>>, TranscriptError>;

#[derive(Clone)]
pub(super) enum ClaimClock {
    Supplied(i64),
    Live {
        deadline: Instant,
        decision: Arc<OnceLock<bool>>,
        #[cfg(any(test, feature = "test-support"))]
        probe: Option<Arc<Probe>>,
    },
}

impl ClaimClock {
    pub(super) fn active(&self) -> bool {
        match self {
            Self::Supplied(_) => true,
            Self::Live {
                deadline, decision, ..
            } => decision.get().is_none() && Instant::now() < *deadline,
        }
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(super) fn mark(&self, step: Step) {
        if let Self::Live {
            probe: Some(probe), ..
        } = self
        {
            probe.mark(step);
        }
    }

    pub(super) fn now_ms(&self, deciding: bool) -> Result<i64, TranscriptError> {
        #[cfg(not(any(test, feature = "test-support")))]
        let _ = deciding;
        if let Self::Supplied(now) = self {
            return Ok(*now);
        }
        let now = now_unix_ms();
        if now == 0 {
            return Err(TranscriptError::io(
                "读取附件租期时钟",
                std::io::Error::other("无法确定当前时间"),
            ));
        }
        #[cfg(any(test, feature = "test-support"))]
        if let Self::Live {
            probe: Some(probe), ..
        } = self
        {
            return Ok(probe.sample(now, deciding));
        }
        Ok(now)
    }

    // 在最后的可回滚点决定。即使等待方的定时器尚未调度，写方也不能越过原期限。
    pub(super) fn try_commit(&self, first_expiry: i64) -> Result<bool, TranscriptError> {
        let Self::Live {
            deadline, decision, ..
        } = self
        else {
            return Ok(true);
        };
        let mut result = Ok(false);
        decision.get_or_init(|| {
            result = self.now_ms(true).and_then(|now| {
                #[cfg(any(test, feature = "test-support"))]
                let tick = match self {
                    Self::Live {
                        probe: Some(probe), ..
                    } => probe.commit_time(*deadline),
                    _ => Instant::now(),
                };
                #[cfg(not(any(test, feature = "test-support")))]
                let tick = Instant::now();
                if tick >= *deadline {
                    Ok(false)
                } else if first_expiry <= now {
                    Err(TranscriptError::BlobLeaseError {
                        context: "临时 Blob 租约已过期",
                    })
                } else {
                    Ok(true)
                }
            });
            matches!(result, Ok(true))
        });
        result
    }
}

impl TranscriptStore {
    /// 在写事务内按当前时间认领。每批独占一个未决定的 `decision`。
    /// 等待方可写入 false 表示撤销。写方只有在截止前率先写入 true 才能提交。
    /// 已撤销或过期的等待返回 `Ok(None)`。写方先取得资格后返回原事务实际结果。
    ///
    /// # Errors
    ///
    /// 标识、归属、租期或任一实物无效时整批拒绝，存储错误原样返回。
    pub fn claim_for_input(
        &self,
        blob_ids: &[String],
        root_session_id: &str,
        owner_client_id: &str,
        deadline: Instant,
        decision: Arc<OnceLock<bool>>,
    ) -> Result<Option<Vec<StoredBlobMeta>>, TranscriptError> {
        self.claim_for_input_scoped(
            blob_ids,
            root_session_id,
            owner_client_id,
            deadline,
            decision,
            None,
        )
    }

    /// 携带发起组认领，沿用原输入的截止时间和唯一提交资格。
    ///
    /// # Errors
    ///
    /// 组不匹配时整批拒绝，其余错误同 [`Self::claim_for_input`]。
    pub fn claim_for_input_scoped(
        &self,
        blob_ids: &[String],
        root_session_id: &str,
        owner_client_id: &str,
        deadline: Instant,
        decision: Arc<OnceLock<bool>>,
        scope: Option<LeaseScope>,
    ) -> Result<Option<Vec<StoredBlobMeta>>, TranscriptError> {
        self.submit_claim(
            blob_ids,
            root_session_id,
            owner_client_id,
            &ClaimClock::Live {
                deadline,
                decision,
                #[cfg(any(test, feature = "test-support"))]
                probe: self.next_claim.lock().ok().and_then(|mut slot| slot.take()),
            },
            scope,
        )
    }

    pub(super) fn submit_claim(
        &self,
        blob_ids: &[String],
        root_session_id: &str,
        owner_client_id: &str,
        clock: &ClaimClock,
        scope: Option<LeaseScope>,
    ) -> Reply {
        if root_session_id.trim().is_empty() {
            return Err(TranscriptError::InvalidArgument {
                context: "root_session_id 不能为空",
            });
        }
        if owner_client_id.trim().is_empty() {
            return Err(TranscriptError::InvalidArgument {
                context: "owner_client_id 不能为空",
            });
        }
        if blob_ids.is_empty() {
            return Ok(Some(Vec::new()));
        }
        let mut unique_ids = Vec::with_capacity(blob_ids.len());
        let mut seen = HashSet::with_capacity(blob_ids.len());
        for id in blob_ids {
            validate_blob_id(id)?;
            if seen.insert(id.clone()) {
                unique_ids.push(id.clone());
            }
        }
        let root_session_id = root_session_id.to_owned();
        let owner_client_id = owner_client_id.to_owned();
        let build = |reply| WriteCmd::ClaimForSession {
            blob_ids: unique_ids,
            root_session_id,
            owner_client_id,
            clock: clock.clone(),
            scope,
            reply,
        };
        let ClaimClock::Live {
            deadline, decision, ..
        } = clock
        else {
            return self.send_sync_cmd(build);
        };

        let sender = self
            .tx
            .lock()
            .map_err(|_| TranscriptError::StoreClosed)?
            .clone()
            .ok_or(TranscriptError::StoreClosed)?;
        let (reply, waiting) = mpsc::sync_channel(1);
        let mut cmd = build(reply);
        #[cfg(any(test, feature = "test-support"))]
        clock.mark(Step::Submitted);
        loop {
            if !clock.active() {
                return Ok(None);
            }
            match sender.try_send(cmd) {
                Ok(()) => {
                    #[cfg(any(test, feature = "test-support"))]
                    clock.mark(Step::Queued);
                    break;
                }
                Err(TrySendError::Disconnected(_)) => return Err(TranscriptError::StoreClosed),
                Err(TrySendError::Full(pending)) => {
                    // SyncSender 没有稳定的限时发送接口。仅队满时在阻塞线程内短暂停顿。
                    #[cfg(any(test, feature = "test-support"))]
                    clock.mark(Step::Full);
                    cmd = pending;
                    std::thread::sleep(
                        Duration::from_millis(5)
                            .min(deadline.saturating_duration_since(Instant::now())),
                    );
                }
            }
        }
        // 超时后释放未获提交资格的桥接线程，不能丢下一个永久等回执的阻塞任务。
        let remaining = deadline.saturating_duration_since(Instant::now());
        match waiting.recv_timeout(remaining) {
            Ok(result) => result,
            Err(RecvTimeoutError::Disconnected) => Err(TranscriptError::StoreClosed),
            Err(RecvTimeoutError::Timeout) if !*decision.get_or_init(|| false) => Ok(None),
            Err(RecvTimeoutError::Timeout) => {
                waiting.recv().map_err(|_| TranscriptError::StoreClosed)?
            }
        }
    }
}
