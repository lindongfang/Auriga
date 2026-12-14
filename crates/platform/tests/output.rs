use auriga_platform::{PlatformError, process::ManagedProcessSpec};
use std::error::Error;

const MARK: &str = "private-marker-315";
#[test]
fn spawn_output_is_safe() {
    let mut s = ManagedProcessSpec::new(MARK);
    s.args.push(MARK.into());
    s.cwd = Some(MARK.into());
    s.base_env.insert(MARK.into(), MARK.into());
    s.env_overrides.insert(MARK.into(), MARK.into());
    assert!(!format!("{s:?} {:#?}", Some(&s)).contains(MARK));
}
#[test]
fn error_chain_is_safe() {
    for e in [
        PlatformError::io(MARK, std::io::Error::other(MARK)),
        PlatformError::ProcessSpawnFailed {
            reason: MARK.into(),
        },
        PlatformError::InvalidPath { context: MARK },
    ] {
        let mut current = Some(&e as &dyn Error);
        while let Some(err) = current {
            assert!(!format!("{err} {err:?} {:#?}", [err]).contains(MARK));
            current = err.source();
        }
    }
}
#[test]
fn wrapper_has_no_format_bounds() {
    struct Secret(&'static str);
    let s = auriga_platform::redaction::Redacted::new(Secret(MARK));
    assert!(std::ptr::eq(s.expose_secret(), s.expose_secret()));
    let unchanged = s.expose_secret().0 == MARK;
    assert!(unchanged);
    for out in [format!("{s}"), format!("{s:?}"), format!("{s:#?}")] {
        assert_eq!(out, "[REDACTED]");
    }
    assert!(!format!("{:#?}", Some([s])).contains(MARK));
}
