use super::{HarnessCommandSpec, HarnessRegistryConfig};
use std::ffi::OsString;
use std::fmt::Debug;
use std::path::Path;

#[test]
fn dbnd_012_hint_drives_notice_and_category_without_reading_the_label() {
    use crate::harness_guardrails::{map_error_hint_to_category, safe_error_hint_notice};
    use auriga_harness_api::DriverError as Category;
    use auriga_harness_protocol::{DriverError, DriverErrorHint as Hint};
    for (code, marker, hint, expected) in [
        (
            401,
            "hdzauth",
            Hint::AuthInvalid,
            Some(Category::HarnessAuthRequired),
        ),
        (
            403,
            "hdzpolicy",
            Hint::PolicyRestricted,
            Some(Category::HarnessTosRestricted),
        ),
        (
            429,
            "hdzrate",
            Hint::RateLimited,
            Some(Category::HarnessQuotaExhausted),
        ),
        (
            402,
            "hdzquota",
            Hint::QuotaExceeded,
            Some(Category::HarnessQuotaExhausted),
        ),
        (-1, "hdzordinary", Hint::None, None),
    ] {
        let classified = DriverError::classify_code_and_text(code, marker);
        assert_eq!(classified, hint);
        let label = classified.safe_label();
        let notice = safe_error_hint_notice(classified);
        assert_eq!(map_error_hint_to_category(classified), expected);
        assert_eq!(label.is_some(), expected.is_some());
        assert_eq!(notice.is_some(), expected.is_some());
        for text in [label, notice].into_iter().flatten() {
            assert!(!text.is_empty() && !text.contains(marker));
        }
    }
}

fn summaries(value: &impl Debug, expected: &[&str]) -> Vec<String> {
    let nested = [Some(Ok::<_, ()>(value))];
    let output = vec![
        format!("{value:?}"),
        format!("{value:#?}"),
        format!("{nested:?}"),
        format!("{nested:#?}"),
    ];
    for text in &output {
        assert!(
            !text.contains("hdz") && !text.contains("xqp"),
            "startup detail exposed"
        );
        assert!(
            expected.iter().all(|field| text.contains(field)),
            "missing startup metadata"
        );
    }
    output
}

fn command(tag: &str) -> HarnessCommandSpec {
    HarnessCommandSpec {
        program: format!("{tag}program").into(),
        fixed_prefix_args: vec![format!("{tag}prefix").into()],
        args: vec!["".into(), format!(" {tag}argument 中文 ").into()],
        display_program: Some(format!("{tag}display").into()),
        env_overrides: [(format!("{tag}key"), format!("{tag}value"))].into(),
    }
}

fn check_command(spec: &HarnessCommandSpec) {
    assert!(spec.program == Path::new("hdzprogram"), "program changed");
    assert!(
        spec.display_program_path() == Path::new("hdzdisplay"),
        "display changed"
    );
    assert!(
        spec.effective_args() == ["hdzprefix", "", " hdzargument 中文 "].map(OsString::from),
        "arguments changed"
    );
    assert!(
        spec.env_overrides
            .get("hdzkey")
            .is_some_and(|value| value == "hdzvalue"),
        "override changed"
    );
}

#[test]
fn redact_command_preserves_arguments_and_display_fallback() {
    let spec = command("hdz");
    check_command(&spec);
    let fields = [
        "HarnessCommandSpec",
        "prefix_count: 1",
        "arg_count: 2",
        "env_count: 1",
        "has_display_program: true",
    ];
    assert!(
        summaries(&spec, &fields) == summaries(&command("xqp"), &fields),
        "summary depends on content"
    );
    check_command(&spec);
    let standalone = HarnessCommandSpec {
        program: "hdzstandalone".into(),
        ..Default::default()
    };
    for value in [standalone, HarnessCommandSpec::default()] {
        summaries(
            &value,
            &[
                "HarnessCommandSpec",
                "prefix_count: 0",
                "arg_count: 0",
                "env_count: 0",
                "has_display_program: false",
            ],
        );
        assert!(
            value.display_program_path() == value.program,
            "fallback changed"
        );
    }
}

#[test]
fn redact_registry_preserves_lookup_and_replacement() {
    let mut registry = HarnessRegistryConfig::new();
    registry.register(" hdzfirst ", command("xqp"));
    registry.register("hdzsecond", HarnessCommandSpec::default());
    registry.register("hdzfirst", command("hdz"));
    let check = || {
        assert!(registry.keys() == ["hdzfirst", "hdzsecond"], "keys changed");
        check_command(registry.get(" hdzfirst ").expect("registered"));
        assert!(
            registry.get("hdzsecond") == Some(&HarnessCommandSpec::default()),
            "other command changed"
        );
    };
    check();
    summaries(&registry, &["HarnessRegistryConfig", "entry_count: 2"]);
    check();
    summaries(
        &HarnessRegistryConfig::new(),
        &["HarnessRegistryConfig", "entry_count: 0"],
    );
}
