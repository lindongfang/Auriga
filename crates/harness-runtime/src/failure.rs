use crate::api;
use auriga_platform::{operation as op, process as p};
fn kind(v: op::Kind) -> api::Kind {
    match v {
        op::Kind::Range => api::Kind::Range,
        op::Kind::Redirect => api::Kind::Redirect,
        op::Kind::Type => api::Kind::Type,
        op::Kind::NotEmpty => api::Kind::NotEmpty,
        op::Kind::Identity => api::Kind::Identity,
        op::Kind::Permission => api::Kind::Permission,
        op::Kind::Restore => api::Kind::Restore,
        op::Kind::Query => api::Kind::Query,
        op::Kind::Unsupported => api::Kind::Unsupported,
        op::Kind::Occupied => api::Kind::Occupied,
        op::Kind::Missing => api::Kind::Missing,
        op::Kind::Exists => api::Kind::Exists,
        op::Kind::Budget => api::Kind::Budget,
        op::Kind::Io => api::Kind::Io,
    }
}
fn stage(v: op::Stage) -> api::Stage {
    match v {
        op::Stage::Validate => api::Stage::Validate,
        op::Stage::Create => api::Stage::Create,
        op::Stage::Write => api::Stage::Write,
        op::Stage::Flush => api::Stage::Flush,
        op::Stage::Verify => api::Stage::Verify,
        op::Stage::Enumerate => api::Stage::Enumerate,
        op::Stage::Remove => api::Stage::Remove,
        op::Stage::Restore => api::Stage::Restore,
    }
}
fn effect(v: op::Effect) -> api::Effect {
    match v {
        op::Effect::None => api::Effect::None,
        op::Effect::Created => api::Effect::Created,
        op::Effect::Possible => api::Effect::Possible,
        op::Effect::Unknown => api::Effect::Unknown,
    }
}
pub fn operation(f: auriga_platform::fs::controlled::Fault) -> api::OperationFailure {
    convert(f.into())
}
fn convert(f: p::OperationFailure) -> api::OperationFailure {
    api::OperationFailure {
        kind: kind(f.kind),
        stage: stage(f.stage),
        code: f.code,
        effect: effect(f.effect),
        rollback: f.rollback.map(kind),
    }
}
pub fn directory(f: auriga_platform::fs::controlled::Fault) -> api::DriverError {
    launch(p::LaunchFault::Directory(f.into()))
}
pub fn launch(f: p::LaunchFault) -> api::DriverError {
    use api::LaunchFault as A;
    use p::LaunchFault as P;
    api::DriverError::Launch(match f {
        P::ScopeClosed => A::ScopeClosed,
        P::RecoveryPending => A::RecoveryPending,
        P::SupervisorUnavailable => A::SupervisorUnavailable,
        P::SpawnFailed { code } => A::SpawnFailed { code },
        P::Directory(d) => A::Directory(convert(d)),
    })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn directory_and_staging_preserve_outcome() {
        for k in [
            op::Kind::Permission,
            op::Kind::Identity,
            op::Kind::Budget,
            op::Kind::Occupied,
            op::Kind::Io,
        ] {
            let fault = auriga_platform::fs::controlled::Fault {
                kind: k,
                stage: op::Stage::Write,
                code: Some(5),
                effect: op::Effect::Possible,
                rollback: Some(op::Kind::Restore),
            };
            let op = operation(fault);
            assert_eq!(op.kind, kind(k));
            assert_eq!(op.stage, api::Stage::Write);
            assert_eq!(op.code, Some(5));
            assert_eq!(op.effect, api::Effect::Possible);
            assert_eq!(op.rollback, Some(api::Kind::Restore));
            assert_eq!(
                directory(fault),
                api::DriverError::Launch(api::LaunchFault::Directory(op))
            );
        }
    }
    #[test]
    fn admission_causes_are_distinct() {
        use api::LaunchFault as A;
        use p::LaunchFault as P;
        for (cause, expected) in [
            (P::ScopeClosed, A::ScopeClosed),
            (P::RecoveryPending, A::RecoveryPending),
            (P::SupervisorUnavailable, A::SupervisorUnavailable),
            (
                P::SpawnFailed { code: Some(2) },
                A::SpawnFailed { code: Some(2) },
            ),
        ] {
            assert_eq!(launch(cause), api::DriverError::Launch(expected));
        }
    }
}
