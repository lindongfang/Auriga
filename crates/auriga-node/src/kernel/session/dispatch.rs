use crate::kernel::{
    approval::{NativeDecision, Pending},
    store::{
        AccessStore,
        direct::{Action, Receipt, RequestKey},
    },
};
use auriga_harness::GuardedPlugin;
use auriga_plugin_spi::{
    ConfigFieldPatch, OpenSessionSpec, PluginError, TurnInput,
    direct::{DirectDriver, DriverEvent, Finish, Sink},
};

pub(crate) enum Operation {
    Start {
        spec: OpenSessionSpec,
        input: TurnInput,
    },
    Interrupt,
    Close,
    Steer(String),
    Respond {
        pending: Pending,
        decision: NativeDecision,
        device: String,
    },
}

impl Operation {
    pub(crate) fn accept(
        &self,
        db: &mut AccessStore,
        key: &RequestKey,
        id: &str,
        epoch: i64,
        driver: &GuardedPlugin,
    ) -> anyhow::Result<Receipt> {
        let action = match self {
            Self::Start { input, .. } => {
                let action = match input.config_patch.get("action") {
                    Some(ConfigFieldPatch::Set(name)) => Some(name.as_str()),
                    _ => None,
                };
                db.check_writer(id, action)?;
                Action::Start(&input.turn_id, driver)
            }
            Self::Interrupt => Action::Interrupt,
            Self::Steer(_) => Action::Steer,
            Self::Close => Action::Close,
            Self::Respond {
                pending,
                decision,
                device,
            } => Action::Decide(pending, decision, device),
        };
        db.accept(key, id, epoch, action)
    }

    // start 可以在返回前同步发送终态。调用驱动时不得持有节点存储锁。
    pub(crate) fn send(
        self,
        driver: &dyn DirectDriver,
        id: &str,
        sink: impl FnOnce() -> Sink,
    ) -> Result<(), PluginError> {
        match self {
            Self::Start { spec, input } => {
                let sink = sink();
                let result = driver.start(id, spec, input, sink.clone());
                if result.is_err() {
                    sink(DriverEvent::Finished(Finish::Failed(
                        "无法启动回合，请检查本机驱动和模型配置".into(),
                    )));
                }
                result
            }
            Self::Interrupt => driver.interrupt(id),
            Self::Steer(text) => driver.steer(id, &text),
            Self::Close => driver.close(id),
            Self::Respond {
                pending, decision, ..
            } => pending.deliver(driver, decision),
        }
    }
}
