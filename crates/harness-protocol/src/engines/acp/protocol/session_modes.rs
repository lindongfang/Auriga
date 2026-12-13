//! Standard ACP session selectors, independent of permission configuration.

use super::{AcpProtocolGeneration, RawValue};
use std::collections::BTreeMap;

/// Ordered selector values observed on this connection.
#[derive(Default, PartialEq, Eq)]
pub struct SessionModes {
    /// Configuration row id, absent for legacy modes.
    pub config_id: Option<String>,
    /// Opaque id and display label in agent order.
    pub choices: Vec<(String, String)>,
    /// Current value when present among the choices.
    pub current: Option<String>,
}

impl SessionModes {
    /// Read one setup response without modifying its raw extensions.
    #[must_use]
    pub fn observe(
        version: AcpProtocolGeneration,
        extra: &BTreeMap<String, Box<RawValue>>,
    ) -> Self {
        if version != AcpProtocolGeneration::V1 {
            return Self::default();
        }
        let parse =
            |key: &str| serde_json::from_str::<serde_json::Value>(extra.get(key)?.get()).ok();
        if let Some(rows) = parse("configOptions")
            && let Some(found) = rows
                .as_array()
                .and_then(|rows| rows.iter().find_map(Self::from_row))
        {
            return found;
        }
        parse("modes")
            .map(|modes| Self::collect(&modes["availableModes"], &modes["currentModeId"], None))
            .unwrap_or_default()
    }

    fn from_row(row: &serde_json::Value) -> Option<Self> {
        if row["category"] != "mode" || row["type"] != "select" {
            return None;
        }
        let id = non_empty(&row["id"])?;
        let observed = Self::collect(&row["options"], &row["currentValue"], Some(id));
        (!observed.choices.is_empty()).then_some(observed)
    }

    fn collect(
        options: &serde_json::Value,
        current: &serde_json::Value,
        config_id: Option<&str>,
    ) -> Self {
        let mut choices = Vec::new();
        let mut seen = std::collections::HashSet::new();
        let key = if config_id.is_some() { "value" } else { "id" };
        for entry in options.as_array().into_iter().flatten() {
            let items = if config_id.is_some() && non_empty(&entry["group"]).is_some() {
                entry["options"].as_array().map_or(&[][..], Vec::as_slice)
            } else {
                std::slice::from_ref(entry)
            };
            for item in items {
                if let Some(value) = non_empty(&item[key])
                    && seen.insert(value)
                {
                    let label = non_empty(&item["name"]).unwrap_or(value);
                    choices.push((value.to_owned(), label.to_owned()));
                }
            }
        }
        Self {
            config_id: config_id.map(str::to_owned),
            choices,
            current: non_empty(current)
                .filter(|value| seen.contains(value))
                .map(str::to_owned),
        }
    }
}

fn non_empty(value: &serde_json::Value) -> Option<&str> {
    value.as_str().filter(|s| !s.trim().is_empty())
}

#[cfg(test)]
mod tests;
