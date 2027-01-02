use super::Session;
use crate::kernel::approval::Pending;
use auriga_plugin_spi::direct::Activity;
use serde::Serialize;
use std::collections::HashMap;

#[derive(Clone, PartialEq, Eq)]
enum Task {
    Running,
    Writer(Vec<String>),
    Ended,
    Unconfirmed,
}

impl Task {
    fn active(&self) -> bool {
        matches!(self, Self::Running | Self::Writer(_))
    }
}

#[derive(Clone, Default, PartialEq, Eq)]
pub(crate) struct Observation {
    tracking: bool,
    gap: bool,
    tasks: HashMap<String, Task>,
}

impl Observation {
    pub(crate) fn interrupted() -> Self {
        Self {
            gap: true,
            ..Self::default()
        }
    }

    pub(crate) fn next_turn(&mut self) {
        self.tracking = false;
        self.tasks.retain(|_, state| *state != Task::Ended);
        self.tasks
            .values_mut()
            .for_each(|state| *state = Task::Unconfirmed);
    }

    pub(crate) fn running(&self) -> bool {
        self.tasks.values().any(Task::active)
    }

    pub(crate) fn allows_start(&self, action: Option<&str>) -> bool {
        self.tasks.values().all(|state| match state {
            Task::Writer(actions) => action.is_some_and(|name| actions.iter().any(|a| a == name)),
            _ => true,
        })
    }

    pub(crate) fn contains(&self, id: &str) -> bool {
        self.tasks.get(id).is_some_and(Task::active)
    }

    fn unknown(&self) -> bool {
        self.gap || self.tasks.values().any(|state| *state == Task::Unconfirmed)
    }

    pub(crate) fn settled(&self) -> bool {
        !self.running() && !self.unknown()
    }

    pub(crate) fn apply(&mut self, event: &Activity) {
        match event {
            Activity::Tracking => self.tracking = true,
            Activity::Started(id) | Activity::Writer { task_id: id, .. }
                if matches!(self.tasks.get(id), None | Some(Task::Unconfirmed)) =>
            {
                self.tracking = true;
                let task = match event {
                    Activity::Writer {
                        read_only_actions, ..
                    } => Task::Writer(read_only_actions.clone()),
                    _ => Task::Running,
                };
                self.tasks.insert(id.clone(), task);
            }
            Activity::Ended(id) if self.contains(id) => {
                self.tasks.insert(id.clone(), Task::Ended);
            }
            Activity::Lost => {
                self.gap = true;
                for task in self.tasks.values_mut() {
                    if task.active() {
                        *task = Task::Unconfirmed;
                    }
                }
            }
            _ => {}
        }
    }

    pub(crate) fn snapshot(&self, session: Session, pending: &[&Pending]) -> SessionSnapshot {
        let unknown = self.unknown() || session.state == "interrupted";
        let mut status = if session.busy() || self.running() {
            Some(Status::Running)
        } else if unknown {
            None
        } else {
            Some(Status::Idle)
        };
        for p in pending
            .iter()
            .filter(|p| p.session_id == session.session_id)
        {
            if p.scope == "tool_call" {
                status = Some(Status::WaitingApproval);
                break;
            }
            status = Some(Status::WaitingInput);
        }
        let activity = CurrentActivity {
            status,
            scope: if self.tracking { "tasks" } else { "main" },
            sync: if unknown { "unknown" } else { "current" },
        };
        SessionSnapshot { session, activity }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum Status {
    WaitingApproval,
    WaitingInput,
    Running,
    Idle,
}

#[derive(Serialize)]
struct CurrentActivity {
    status: Option<Status>,
    scope: &'static str,
    sync: &'static str,
}

#[derive(Serialize)]
pub struct SessionSnapshot {
    #[serde(flatten)]
    session: Session,
    activity: CurrentActivity,
}
