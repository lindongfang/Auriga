//! 独立统一幂等审批引擎（横跨三阶段 4 类 `ApprovalScope`）。
//!
//! 边界纪律：
//! - 独立于 `kernel::session`，承接平台控制层审批（`Delegation` / `WorkflowGate`）与
//!   Harness 原生交互审批（`ToolCall` / `UserInput`）；
//! - 终态不可覆写复活（`insert_pending` 拒绝重复 `approval_id`）；
//! - 阶段 3 纠偏防撞锁严格绑定 `lease_epoch` 与 `turn_id` 独占（防并发踩踏与跨回合误解锁）；
//! - 超时绝不静默吞掉：常规超时在纠偏期显式返回 `DeferredUntilInterventionEnd` 并在解锁时立转默认拒绝，
//!   同时提供 `force_expire_default_deny` 应对纠偏卡死的绝对硬超时兜底（F7 修复）。

mod native;
pub use native::{NativeDecision, Pending};

use std::collections::BTreeMap;

use auriga_protocol::{ApprovalScope, IntervenableTarget, OwnerKind};

/// 审批决策类型。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApprovalDecision {
    /// 批准放行。
    Approve,
    /// 拒绝或取消（超时默认结果）。
    RejectOrCancel { reason: String },
    /// 交互式文本或表单回复。
    UserInputReply { payload: String },
}

/// 审批记录状态机。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApprovalStatus {
    /// 等待人工决断。
    Pending,
    /// 已有确定性最终决策。
    Resolved(ApprovalDecision),
    /// 超时自动按默认拒绝终结。
    ExpiredDefaultDenied,
    /// 节点重启或租约递增导致旧审批失效。
    Invalidated,
}

/// 审批超时触发结果（绝不静默吞掉超时）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExpireOutcome {
    /// 已立即转为 `ExpiredDefaultDenied`。
    ExpiredNow,
    /// 审批早已处于终态，无需变更。
    AlreadyTerminal,
    /// 当前正处于活跃纠偏回合，已标记待纠偏结束瞬间立即转默认拒绝（无法事后被批准）。
    DeferredUntilInterventionEnd,
}

/// 持久化审批记录控制面锚点模型。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApprovalRecord {
    /// 审批唯一标识。
    pub approval_id: String,
    /// 审批作用域（`ToolCall | UserInput | Delegation | WorkflowGate`）。
    pub scope: ApprovalScope,
    /// 归属类别。
    pub owner_kind: OwnerKind,
    /// 归属实体标识。
    pub owner_id: String,
    /// 绑定租约代次，防止重启前旧审批延迟提交。
    pub lease_epoch: u64,
    /// 阶段 3 多路并行审批闸门可切入纠偏的上游分支目标清单（阶段 1/2 为空）。
    pub intervenable_targets: Vec<IntervenableTarget>,
    /// 若当前正处于阶段 3 对话纠偏回合，记录独占纠偏回合标识以阻断抢先批准与并发踩踏。
    pub active_intervention_turn_id: Option<String>,
    /// 纠偏期间若触发常规超时，置 `true` 确保纠偏结束瞬间自动转 `ExpiredDefaultDenied`。
    pub pending_expire_after_intervention: bool,
    /// 当前审批状态。
    pub status: ApprovalStatus,
    /// 生效决策的幂等键。
    pub decided_idempotency_key: Option<String>,
}

/// 审批决断与状态机错误分类（对应网关 `404` / `409 Conflict`）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApprovalError {
    /// 审批记录不存在。
    NotFound(String),
    /// 重复的审批标识（禁止覆写复活已存在或已终结审批记录）。
    DuplicateApprovalId(String),
    /// 初始插入记录状态必须为 `Pending` 且无脏锁。
    InvalidInitialRecord(String),
    /// 提交的 `lease_epoch` 与当前记录不匹配（已过期）。
    StaleLeaseEpoch { expected: u64, actual: u64 },
    /// 审批已被其他幂等键决断或已终结。
    AlreadyResolvedConflict,
    /// 当前存在进行中的对话纠偏回合，禁止并发开启第二纠偏或抢先批准。
    InterventionInProgress { turn_id: String },
    /// 结束纠偏时提供的 `turn_id` 与当前持锁回合不匹配。
    InterventionTurnMismatch {
        expected: Option<String>,
        actual: String,
    },
    /// 提交决策的 `idempotency_key` 为空或纯空白。
    InvalidIdempotencyKey,
    /// 提交的决策类型或负载与审批作用域不匹配（审查 #2 修复）。
    InvalidDecisionForScope {
        scope: ApprovalScope,
        detail: String,
    },
    /// 当前审批不支持阶段 3 流程对话纠偏（仅 `WorkflowStep` + `WorkflowGate` 且具备可纠偏目标允许，审查 #4 修复）。
    InterventionNotAllowed {
        scope: ApprovalScope,
        owner_kind: OwnerKind,
    },
}

/// 集中校验审批决策与负载是否满足对应作用域的领域契约（审查 #2 修复）。
fn validate_decision_for_scope(
    scope: ApprovalScope,
    decision: &ApprovalDecision,
) -> Result<(), ApprovalError> {
    match (scope, decision) {
        (
            ApprovalScope::ToolCall | ApprovalScope::Delegation | ApprovalScope::WorkflowGate,
            ApprovalDecision::Approve | ApprovalDecision::RejectOrCancel { .. },
        ) => Ok(()),
        (
            ApprovalScope::ToolCall | ApprovalScope::Delegation | ApprovalScope::WorkflowGate,
            ApprovalDecision::UserInputReply { .. },
        ) => Err(ApprovalError::InvalidDecisionForScope {
            scope,
            detail: "UserInputReply is not allowed for approval scopes expecting Approve or RejectOrCancel".to_string(),
        }),
        (ApprovalScope::UserInput, ApprovalDecision::RejectOrCancel { .. }) => Ok(()),
        (ApprovalScope::UserInput, ApprovalDecision::UserInputReply { payload }) => {
            if payload.trim().is_empty() {
                return Err(ApprovalError::InvalidDecisionForScope {
                    scope,
                    detail: "UserInputReply payload must not be blank".to_string(),
                });
            }
            Ok(())
        }
        (ApprovalScope::UserInput, ApprovalDecision::Approve) => {
            Err(ApprovalError::InvalidDecisionForScope {
                scope,
                detail: "UserInput approval requires a non-empty UserInputReply or RejectOrCancel"
                    .to_string(),
            })
        }
    }
}

/// 审批决断后的领域回调端口（各阶段按作用域注册，内核不反向依赖 `domains`）。
pub trait ApprovalResolutionHandler: Send + Sync {
    /// 返回处理器负责的作用域集合。
    fn scopes(&self) -> &'static [ApprovalScope];

    /// 当审批达成最终决策时执行回调。
    fn on_resolved(&self, record: &ApprovalRecord, decision: &ApprovalDecision);
}

/// 节点统一幂等审批引擎骨架。
#[derive(Debug, Default)]
pub struct ApprovalEngine {
    records: BTreeMap<String, ApprovalRecord>,
}

impl ApprovalEngine {
    /// 创建空审批引擎骨架。
    pub fn new() -> Self {
        Self::default()
    }

    /// 按标识只读查看审批记录。
    pub fn get(&self, approval_id: &str) -> Option<&ApprovalRecord> {
        self.records.get(approval_id)
    }

    /// 登记一条全新挂起审批请求：拒绝覆盖任何已存在（含已终结）的同 ID 记录。
    pub fn insert_pending(&mut self, record: ApprovalRecord) -> Result<(), ApprovalError> {
        if self.records.contains_key(&record.approval_id) {
            return Err(ApprovalError::DuplicateApprovalId(record.approval_id));
        }
        if record.status != ApprovalStatus::Pending
            || record.active_intervention_turn_id.is_some()
            || record.pending_expire_after_intervention
            || record.decided_idempotency_key.is_some()
        {
            return Err(ApprovalError::InvalidInitialRecord(record.approval_id));
        }
        self.records.insert(record.approval_id.clone(), record);
        Ok(())
    }

    /// 标记审批进入阶段 3 对话纠偏状态：校验 `lease_epoch` 与独占锁，禁止并发踩踏覆盖。
    pub fn begin_intervention(
        &mut self,
        approval_id: &str,
        lease_epoch: u64,
        turn_id: impl Into<String>,
    ) -> Result<(), ApprovalError> {
        let turn_id = turn_id.into();
        if turn_id.trim().is_empty() {
            return Err(ApprovalError::InvalidInitialRecord(
                "empty intervention turn_id".to_string(),
            ));
        }
        let record = self
            .records
            .get_mut(approval_id)
            .ok_or_else(|| ApprovalError::NotFound(approval_id.to_string()))?;

        if record.lease_epoch != lease_epoch {
            return Err(ApprovalError::StaleLeaseEpoch {
                expected: record.lease_epoch,
                actual: lease_epoch,
            });
        }
        if record.status != ApprovalStatus::Pending {
            return Err(ApprovalError::AlreadyResolvedConflict);
        }
        // 审查 #4 修复：阶段 3 纠偏防撞锁仅适用于具备上游可纠偏目标的流程审批闸门，禁止直聊审批误入纠偏延期超时
        if record.scope != ApprovalScope::WorkflowGate
            || record.owner_kind != OwnerKind::WorkflowStep
            || record.intervenable_targets.is_empty()
        {
            return Err(ApprovalError::InterventionNotAllowed {
                scope: record.scope,
                owner_kind: record.owner_kind,
            });
        }
        if let Some(existing) = &record.active_intervention_turn_id {
            return Err(ApprovalError::InterventionInProgress {
                turn_id: existing.clone(),
            });
        }
        record.active_intervention_turn_id = Some(turn_id);
        Ok(())
    }

    /// 结束对话纠偏：必须核对持锁 `turn_id` 一致；若期间已触发超时则立即转为默认拒绝。
    pub fn end_intervention(
        &mut self,
        approval_id: &str,
        turn_id: &str,
    ) -> Result<ApprovalStatus, ApprovalError> {
        let record = self
            .records
            .get_mut(approval_id)
            .ok_or_else(|| ApprovalError::NotFound(approval_id.to_string()))?;

        if record.active_intervention_turn_id.as_deref() != Some(turn_id) {
            return Err(ApprovalError::InterventionTurnMismatch {
                expected: record.active_intervention_turn_id.clone(),
                actual: turn_id.to_string(),
            });
        }

        record.active_intervention_turn_id = None;
        if record.pending_expire_after_intervention && record.status == ApprovalStatus::Pending {
            record.pending_expire_after_intervention = false;
            record.status = ApprovalStatus::ExpiredDefaultDenied;
        }
        Ok(record.status.clone())
    }

    /// 幂等提交审批决策：拒绝空或纯空白幂等键；相同幂等键返回首次确定性结果，不同幂等键或过期租约返回冲突错误。
    pub fn resolve(
        &mut self,
        approval_id: &str,
        lease_epoch: u64,
        idempotency_key: &str,
        decision: ApprovalDecision,
    ) -> Result<ApprovalDecision, ApprovalError> {
        if idempotency_key.trim().is_empty() {
            return Err(ApprovalError::InvalidIdempotencyKey);
        }

        let record = self
            .records
            .get_mut(approval_id)
            .ok_or_else(|| ApprovalError::NotFound(approval_id.to_string()))?;

        if record.lease_epoch != lease_epoch {
            return Err(ApprovalError::StaleLeaseEpoch {
                expected: record.lease_epoch,
                actual: lease_epoch,
            });
        }

        if let Some(turn_id) = &record.active_intervention_turn_id {
            return Err(ApprovalError::InterventionInProgress {
                turn_id: turn_id.clone(),
            });
        }

        // 审查 #2 修复：写入终态或核对幂等键前严格校验决策类型与负载是否匹配当前作用域
        validate_decision_for_scope(record.scope, &decision)?;

        match &record.status {
            ApprovalStatus::Pending => {
                record.status = ApprovalStatus::Resolved(decision.clone());
                record.decided_idempotency_key = Some(idempotency_key.to_string());
                Ok(decision)
            }
            ApprovalStatus::Resolved(existing)
                if record.decided_idempotency_key.as_deref() == Some(idempotency_key) =>
            {
                Ok(existing.clone())
            }
            ApprovalStatus::Resolved(_)
            | ApprovalStatus::ExpiredDefaultDenied
            | ApprovalStatus::Invalidated => Err(ApprovalError::AlreadyResolvedConflict),
        }
    }

    /// 常规超时触发：若处于纠偏中绝不静默吞掉，而是标记待纠偏结束瞬间立即转默认拒绝并返回明确结果。
    pub fn expire_to_default_deny(
        &mut self,
        approval_id: &str,
    ) -> Result<ExpireOutcome, ApprovalError> {
        let record = self
            .records
            .get_mut(approval_id)
            .ok_or_else(|| ApprovalError::NotFound(approval_id.to_string()))?;

        if record.status != ApprovalStatus::Pending {
            return Ok(ExpireOutcome::AlreadyTerminal);
        }
        if record.active_intervention_turn_id.is_some() {
            record.pending_expire_after_intervention = true;
            return Ok(ExpireOutcome::DeferredUntilInterventionEnd);
        }
        record.status = ApprovalStatus::ExpiredDefaultDenied;
        Ok(ExpireOutcome::ExpiredNow)
    }

    /// 绝对硬超时兜底：即便纠偏回合卡死也强制清空锁并立即默认拒绝，防止永久挂起。
    pub fn force_expire_default_deny(
        &mut self,
        approval_id: &str,
    ) -> Result<ExpireOutcome, ApprovalError> {
        let record = self
            .records
            .get_mut(approval_id)
            .ok_or_else(|| ApprovalError::NotFound(approval_id.to_string()))?;

        if record.status != ApprovalStatus::Pending {
            return Ok(ExpireOutcome::AlreadyTerminal);
        }
        record.active_intervention_turn_id = None;
        record.pending_expire_after_intervention = false;
        record.status = ApprovalStatus::ExpiredDefaultDenied;
        Ok(ExpireOutcome::ExpiredNow)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_gate(id: &str) -> ApprovalRecord {
        ApprovalRecord {
            approval_id: id.to_string(),
            scope: ApprovalScope::WorkflowGate,
            owner_kind: OwnerKind::WorkflowStep,
            owner_id: "run-1:gate-c".to_string(),
            lease_epoch: 3,
            intervenable_targets: vec![IntervenableTarget {
                work_item_id: "item-b".to_string(),
                session_id: "sess-b".to_string(),
                worktree_ref: "wt-b".to_string(),
            }],
            active_intervention_turn_id: None,
            pending_expire_after_intervention: false,
            status: ApprovalStatus::Pending,
            decided_idempotency_key: None,
        }
    }

    #[test]
    fn enforces_idempotency_lease_epoch_exclusive_intervention_and_non_silent_expiry() {
        let mut engine = ApprovalEngine::new();
        engine
            .insert_pending(sample_gate("appr-1"))
            .expect("首次插入");

        // F7：禁止重复插入覆盖已有审批
        assert_eq!(
            engine.insert_pending(sample_gate("appr-1")),
            Err(ApprovalError::DuplicateApprovalId("appr-1".to_string()))
        );

        // 过期 lease_epoch 必拒（resolve 与 begin_intervention 均校验）
        assert_eq!(
            engine.resolve("appr-1", 2, "k1", ApprovalDecision::Approve),
            Err(ApprovalError::StaleLeaseEpoch {
                expected: 3,
                actual: 2
            })
        );
        assert_eq!(
            engine.begin_intervention("appr-1", 2, "turn-a"),
            Err(ApprovalError::StaleLeaseEpoch {
                expected: 3,
                actual: 2
            })
        );

        // F7：并发第二纠偏必拒，错误 turn_id 不可解锁
        engine
            .begin_intervention("appr-1", 3, "turn-a")
            .expect("进入纠偏 A");
        assert_eq!(
            engine.begin_intervention("appr-1", 3, "turn-b"),
            Err(ApprovalError::InterventionInProgress {
                turn_id: "turn-a".to_string()
            })
        );
        assert_eq!(
            engine.end_intervention("appr-1", "turn-b"),
            Err(ApprovalError::InterventionTurnMismatch {
                expected: Some("turn-a".to_string()),
                actual: "turn-b".to_string()
            })
        );
        assert_eq!(
            engine.resolve("appr-1", 3, "k1", ApprovalDecision::Approve),
            Err(ApprovalError::InterventionInProgress {
                turn_id: "turn-a".to_string()
            })
        );
        assert_eq!(
            engine.end_intervention("appr-1", "turn-a"),
            Ok(ApprovalStatus::Pending)
        );

        // R3-F2：拒绝空或纯空白 idempotency_key，防止相反决策共享空键绕过冲突检查
        assert_eq!(
            engine.resolve("appr-1", 3, "", ApprovalDecision::Approve),
            Err(ApprovalError::InvalidIdempotencyKey)
        );
        assert_eq!(
            engine.resolve(
                "appr-1",
                3,
                "   \t ",
                ApprovalDecision::RejectOrCancel {
                    reason: "blank key".to_string()
                }
            ),
            Err(ApprovalError::InvalidIdempotencyKey)
        );
        assert_eq!(
            engine.get("appr-1").map(|r| &r.status),
            Some(&ApprovalStatus::Pending)
        );

        // 首个合法请求生效；同幂等键重放幂等返回；不同幂等键冲突；禁止重插复活终态
        assert_eq!(
            engine.resolve("appr-1", 3, "k1", ApprovalDecision::Approve),
            Ok(ApprovalDecision::Approve)
        );
        assert_eq!(
            engine.resolve(
                "appr-1",
                3,
                "k1",
                ApprovalDecision::RejectOrCancel {
                    reason: "ignored replay".to_string()
                }
            ),
            Ok(ApprovalDecision::Approve)
        );
        assert_eq!(
            engine.resolve("appr-1", 3, "k2", ApprovalDecision::Approve),
            Err(ApprovalError::AlreadyResolvedConflict)
        );
        assert_eq!(
            engine.insert_pending(sample_gate("appr-1")),
            Err(ApprovalError::DuplicateApprovalId("appr-1".to_string()))
        );

        // F7：纠偏期间触发超时绝不静默吞掉，纠偏结束瞬间立即转默认拒绝，事后无法被批准
        engine
            .insert_pending(sample_gate("appr-2"))
            .expect("插入 2");
        engine
            .begin_intervention("appr-2", 3, "turn-stall")
            .expect("进入纠偏");
        assert_eq!(
            engine.expire_to_default_deny("appr-2"),
            Ok(ExpireOutcome::DeferredUntilInterventionEnd)
        );
        assert_eq!(
            engine.end_intervention("appr-2", "turn-stall"),
            Ok(ApprovalStatus::ExpiredDefaultDenied)
        );
        assert_eq!(
            engine.resolve("appr-2", 3, "k-late", ApprovalDecision::Approve),
            Err(ApprovalError::AlreadyResolvedConflict)
        );

        // F7：绝对硬超时可立即强断卡死纠偏并转默认拒绝
        engine
            .insert_pending(sample_gate("appr-3"))
            .expect("插入 3");
        engine
            .begin_intervention("appr-3", 3, "turn-hung")
            .expect("进入纠偏");
        assert_eq!(
            engine.force_expire_default_deny("appr-3"),
            Ok(ExpireOutcome::ExpiredNow)
        );
        assert_eq!(
            engine.get("appr-3").map(|r| &r.status),
            Some(&ApprovalStatus::ExpiredDefaultDenied)
        );

        // 审查 #2 & #4 回归：直聊 ToolCall 禁止接受 UserInputReply、禁止进入流程纠偏，常规超时立即拒绝
        let direct_tool = ApprovalRecord {
            approval_id: "appr-direct-tool".to_string(),
            scope: ApprovalScope::ToolCall,
            owner_kind: OwnerKind::Direct,
            owner_id: "sess-1".to_string(),
            lease_epoch: 1,
            intervenable_targets: vec![],
            active_intervention_turn_id: None,
            pending_expire_after_intervention: false,
            status: ApprovalStatus::Pending,
            decided_idempotency_key: None,
        };
        engine
            .insert_pending(direct_tool)
            .expect("插入直聊工具审批");
        assert!(matches!(
            engine.resolve(
                "appr-direct-tool",
                1,
                "k-bad-reply",
                ApprovalDecision::UserInputReply {
                    payload: String::new()
                }
            ),
            Err(ApprovalError::InvalidDecisionForScope {
                scope: ApprovalScope::ToolCall,
                ..
            })
        ));
        // 无效决策绝不占终态，后续合法拒绝仍正常生效
        assert_eq!(
            engine.get("appr-direct-tool").map(|r| &r.status),
            Some(&ApprovalStatus::Pending)
        );
        assert_eq!(
            engine.begin_intervention("appr-direct-tool", 1, "turn-x"),
            Err(ApprovalError::InterventionNotAllowed {
                scope: ApprovalScope::ToolCall,
                owner_kind: OwnerKind::Direct
            })
        );
        assert_eq!(
            engine.expire_to_default_deny("appr-direct-tool"),
            Ok(ExpireOutcome::ExpiredNow)
        );
        assert_eq!(
            engine.get("appr-direct-tool").map(|r| &r.status),
            Some(&ApprovalStatus::ExpiredDefaultDenied)
        );

        // 审查 #2 回归：UserInput 审批拒绝空白回复与 Approve，接受非空回复
        let direct_input = ApprovalRecord {
            approval_id: "appr-direct-input".to_string(),
            scope: ApprovalScope::UserInput,
            owner_kind: OwnerKind::Direct,
            owner_id: "sess-1".to_string(),
            lease_epoch: 1,
            intervenable_targets: vec![],
            active_intervention_turn_id: None,
            pending_expire_after_intervention: false,
            status: ApprovalStatus::Pending,
            decided_idempotency_key: None,
        };
        engine
            .insert_pending(direct_input)
            .expect("插入直聊输入审批");
        assert!(matches!(
            engine.resolve(
                "appr-direct-input",
                1,
                "k-empty",
                ApprovalDecision::UserInputReply {
                    payload: "   ".to_string()
                }
            ),
            Err(ApprovalError::InvalidDecisionForScope {
                scope: ApprovalScope::UserInput,
                ..
            })
        ));
        assert!(matches!(
            engine.resolve(
                "appr-direct-input",
                1,
                "k-approve",
                ApprovalDecision::Approve
            ),
            Err(ApprovalError::InvalidDecisionForScope {
                scope: ApprovalScope::UserInput,
                ..
            })
        ));
        assert_eq!(
            engine.resolve(
                "appr-direct-input",
                1,
                "k-ok",
                ApprovalDecision::UserInputReply {
                    payload: "yes".to_string()
                }
            ),
            Ok(ApprovalDecision::UserInputReply {
                payload: "yes".to_string()
            })
        );
    }
}
