//! 统一受控会话（`ManagedSession`）、回合控制模式与所有者回调内核骨架。
//!
//! 边界纪律：
//! - 严禁依赖 HTTP 框架、具体内置插件 crate 或 `crate::domains`；
//! - 三阶段（直聊 / 群聊成员 / 流程步骤）共享同一套会话底座，通过 `SessionOwnerHook` 反转通知。

use auriga_protocol::{DriverId, OwnerKind};

use crate::kernel::runtime::PluginRuntimeFacade;

/// 会话控制权模式（为阶段 3 在 `ApprovalGate` 或失败点切入对话纠偏不误触步骤推进打底）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SessionControlMode {
    /// 正常态：直聊由用户驱动，群聊/流程由对应编排域驱动。
    OwnerDriven,
    /// 人工纠偏态：人工临时接管目标会话发送纠偏对话，不触发流程步骤自动推进。
    HumanIntervention { gate_approval_id: String },
}

/// 当目标会话正忙时的新回合派发策略（为阶段 2 群聊有序排队与授权纠偏打底）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BusyDispatchPolicy {
    /// 会话忙碌时直接拒绝（阶段 1 默认策略）。
    RejectIfBusy,
    /// 排队等待当前回合完成后按序投递（阶段 2 群聊默认策略）。
    QueueFollowUp,
    /// 若驱动支持 `steer` 则运行中注入纠偏。
    SteerIfSupported,
}

/// 会话回合终结通知（供纵向业务域通过 `SessionOwnerHook` 订阅）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TurnFinishedNotice {
    /// 会话标识。
    pub session_id: String,
    /// 归属类别。
    pub owner_kind: OwnerKind,
    /// 归属实体标识（直聊为 `session_id`，群聊为 `room_id`，流程为 `work_item_id`）。
    pub owner_id: String,
    /// 回合标识。
    pub turn_id: String,
}

/// 纵向业务域向内核注册的所有者回调钩子（反转依赖，确保 `kernel` 永不依赖 `domains`）。
pub trait SessionOwnerHook: Send + Sync {
    /// 订阅的归属类别。
    fn owner_kind(&self) -> OwnerKind;

    /// 当归属该类别的会话回合结束时触发回调。
    fn on_turn_finished(&self, notice: &TurnFinishedNotice);
}

/// 节点受控会话内核服务骨架。
pub struct SessionService {
    runtime: PluginRuntimeFacade,
}

impl SessionService {
    /// 使用插件运行时门面构造会话服务。
    pub fn new(runtime: PluginRuntimeFacade) -> Self {
        Self { runtime }
    }

    /// 检查给定协议驱动标识是否已在当前节点注册。
    pub fn supports_driver(&self, driver_id: &DriverId) -> bool {
        self.runtime.supports_driver(driver_id)
    }

    /// 返回当前已注册插件数量。
    pub fn registered_plugin_count(&self) -> usize {
        self.runtime.registered_plugin_count()
    }

    /// 返回内部运行时门面只读引用。
    pub fn runtime(&self) -> &PluginRuntimeFacade {
        &self.runtime
    }

    /// 返回内部运行时门面可变引用。
    pub fn runtime_mut(&mut self) -> &mut PluginRuntimeFacade {
        &mut self.runtime
    }
}
