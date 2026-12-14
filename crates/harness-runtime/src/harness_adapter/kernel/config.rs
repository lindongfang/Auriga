//! 只接受本次实际交付的字段。这里不持有会话状态，也不决定恢复和重试。
use auriga_harness_api::{DriverError, SessionConfigApplyError, SessionOptionPatch};

fn is_subset(sent: &SessionOptionPatch, applied: &SessionOptionPatch) -> bool {
    (applied.model.is_none() || applied.model == sent.model)
        && (applied.permission_mode.is_none() || applied.permission_mode == sent.permission_mode)
        && applied.session_options.len() <= sent.session_options.len()
        && applied
            .session_options
            .iter()
            .all(|(key, value)| sent.session_options.get(key) == Some(value))
}

pub(in crate::harness_adapter) fn checked_error(
    sent: &SessionOptionPatch,
    error: SessionConfigApplyError,
) -> SessionConfigApplyError {
    if is_subset(sent, &error.applied_patch) {
        return error;
    }
    // 混合报告不能拆分采信。空切片只表示没有可信证据，原生执行结果仍可能未知。
    tracing::warn!("driver configuration receipt mismatch");
    SessionConfigApplyError::new(DriverError::InternalUnavailable)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dcr_001_subset_uses_sent_values_without_normalizing_reports() {
        let mut sent = SessionOptionPatch {
            model: Some("模型 A".into()),
            permission_mode: Some("plan".into()),
            session_options: [("opt".into(), "é".into())].into(),
        };
        let mut report = sent.clone();
        assert!(is_subset(&sent, &report));
        assert!(is_subset(&sent, &SessionOptionPatch::default()));
        report
            .session_options
            .insert("opt".into(), "e\u{301}".into());
        assert!(!is_subset(&sent, &report));
        report.session_options.clear();
        sent.model = None;
        assert!(!is_subset(&sent, &report));
        report.model = None;
        assert!(is_subset(&sent, &report));
        report.permission_mode = Some(" plan ".into());
        assert!(!is_subset(&sent, &report));
    }
}
