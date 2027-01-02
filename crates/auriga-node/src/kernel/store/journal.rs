use super::AccessStore;
use crate::kernel::events::EventHub;
use anyhow::Result;
use rusqlite::{Transaction, params};
use tokio::sync::watch;

pub(super) enum Change {
    Devices,
    Session(String),
    Activity { session: String, settled: bool },
}

impl AccessStore {
    pub fn events(&self) -> &EventHub {
        &self.events
    }

    pub fn updates(&self) -> watch::Receiver<()> {
        self.changed.subscribe()
    }

    pub(super) fn write<T>(
        &mut self,
        apply: impl FnOnce(&Transaction<'_>) -> Result<(T, Option<Change>)>,
    ) -> Result<T> {
        let tx = self.db.transaction()?;
        let (value, change) = apply(&tx)?;
        let Some(change) = change else {
            tx.commit()?;
            return Ok(value);
        };
        let (topic, session_id): (&str, Option<&str>) = match &change {
            Change::Devices => ("devices", None),
            Change::Session(id) => ("session", Some(id)),
            Change::Activity { session, settled } => (
                if *settled {
                    "tasks_settled"
                } else {
                    "tasks_open"
                },
                Some(session),
            ),
        };
        let cursor = self.events.cursor();
        let sequence = cursor.node_sequence + 1;
        tx.execute(
            "INSERT INTO control_events VALUES (?1, ?2, ?3, ?4)",
            params![cursor.node_boot_id, sequence, topic, session_id],
        )?;
        tx.commit()?;
        let topic = if session_id.is_some() {
            "session"
        } else {
            topic
        };
        let data = serde_json::json!({"type":"changed","topic":topic,"session_id":session_id});
        self.events.publish_control(data.to_string());
        self.changed.send_replace(());
        Ok(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_journal_insert_rolls_back_the_device_and_publishes_nothing() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut store = AccessStore::open(dir.path(), None)?;
        let events = store.updates();
        store.db.execute_batch("CREATE TEMP TRIGGER reject_change BEFORE INSERT ON control_events BEGIN SELECT RAISE(ABORT,'test'); END;")?;
        assert!(store.pair("rollback", 1).is_err());
        assert!(store.devices()?.is_empty());
        assert!(!events.has_changed()?);
        assert_eq!(store.events().cursor().node_sequence, 0);
        store.db.execute_batch("DROP TRIGGER reject_change")?;
        let pair = store.pair("committed", 1)?;
        assert!(store.revoke(&pair.device_id)?);
        assert!(!store.revoke(&pair.device_id)?);
        assert_eq!(store.events().cursor().node_sequence, 2);
        assert!(events.has_changed()?);
        Ok(())
    }
}
