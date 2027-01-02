mod activity;
pub(crate) use activity::Observation;
pub use activity::SessionSnapshot;
mod dispatch;
pub(crate) use dispatch::Operation;
#[cfg(test)]
pub(crate) mod fixture;

use crate::kernel::runtime::PluginRuntimeFacade;
use auriga_harness::GuardedPlugin;
use auriga_protocol::{DriverId, OwnerKind};
use serde::Serialize;
use serde_json::Value;
use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex, Weak},
};

#[derive(Clone, Debug, Serialize)]
pub struct Session {
    pub session_id: String,
    pub node_id: String,
    pub owner_kind: String,
    pub owner_id: String,
    pub workspace_id: String,
    pub driver_id: String,
    pub native_ref: Option<String>,
    pub lease_epoch: i64,
    pub state: String,
    pub input_tokens: i64,
    pub output_tokens: i64,
    pub capabilities: Value,
}

impl Session {
    pub fn busy(&self) -> bool {
        matches!(
            self.state.as_str(),
            "running" | "waiting_input" | "waiting_approval"
        )
    }
}

pub(crate) struct RunningTurn {
    pub lease_epoch: i64,
    pub turn_id: Option<String>,
    pub driver: GuardedPlugin,
    pub seen_requests: HashSet<String>,
}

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
    fn on_turn_finished(&self, notice: &TurnFinishedNotice, idle_driver: Option<&GuardedPlugin>);
}

/// 同一会话的命令、超时处理和观察者切换共享一把锁。
pub struct SessionService {
    runtime: PluginRuntimeFacade,
    gates: Mutex<HashMap<String, Weak<Mutex<()>>>>,
}

impl SessionService {
    /// 使用插件运行时门面构造会话服务。
    pub fn new(runtime: PluginRuntimeFacade) -> Self {
        Self {
            runtime,
            gates: Mutex::default(),
        }
    }

    pub(crate) fn gate(&self, id: &str) -> Arc<Mutex<()>> {
        let mut gates = self.gates.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(gate) = gates.get(id).and_then(Weak::upgrade) {
            return gate;
        }
        gates.retain(|_, v| v.strong_count() > 0);
        let gate = Arc::new(Mutex::new(()));
        gates.insert(id.into(), Arc::downgrade(&gate));
        gate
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
