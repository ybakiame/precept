//! Request-local observations. Only bounded categories and sizes enter evidence.
use precept_ipc::Error;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::BTreeMap, time::Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Safety,
    Status,
    Fingerprint,
    Save,
    Attach,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkError {
    Items,
    Operations,
    Claims,
    Constraints,
    Capacity,
    Revision,
    Other,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ContextSize {
    scoped: bool,
    context_bytes: u64,
    preferences_bytes: u64,
    builtin_bytes: u64,
    repository_rules_bytes: u64,
    memory_bytes: u64,
    work_bytes: u64,
}

/// Counts returned by explicit recall. No note identifiers or search terms.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecallResults {
    Bodies(usize),
    Index(usize),
    Upkeep(usize),
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Diagnostics {
    /// Transient result reused by the activity writer. Never part of the diagnostics payload.
    #[serde(skip)]
    pub memory_origin: Option<crate::memory::Origin>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    context: Option<ContextSize>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub phases: BTreeMap<Phase, u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    error: Option<WorkError>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recall: Option<RecallResults>,
}

impl Diagnostics {
    pub fn measure<T>(&mut self, phase: Phase, run: impl FnOnce() -> T) -> T {
        let start = Instant::now();
        let result = run();
        self.phases
            .insert(phase, start.elapsed().as_micros() as u64);
        result
    }

    pub fn context(&mut self, value: &Value, scoped: bool) {
        let bytes = |v: &Value| serde_json::to_vec(v).map_or(0, |b| b.len() as u64);
        let section = |key: &str| value.get(key).map_or(0, bytes);
        self.context = Some(ContextSize {
            scoped,
            context_bytes: bytes(value),
            preferences_bytes: section("preferences"),
            builtin_bytes: section("builtin_rules"),
            repository_rules_bytes: section("repository_rules"),
            memory_bytes: section("memory"),
            work_bytes: section("tasks") + section("work_sessions") + section("work_hint"),
        });
    }

    pub fn finish(mut self, result: &Result<Value, Error>) -> Option<Self> {
        self.memory_origin = None;
        if let Err(Error::InvalidWorkState { field, .. }) = result {
            self.error = Some(match field.split(['[', '.']).next().unwrap_or_default() {
                "items" => WorkError::Items,
                "operations" => WorkError::Operations,
                "claims" => WorkError::Claims,
                "constraints" => WorkError::Constraints,
                "max_sessions" | "max_items" => WorkError::Capacity,
                "expected_rev" => WorkError::Revision,
                _ => WorkError::Other,
            });
        }
        (self != Self::default()).then_some(self)
    }
}

#[derive(Default, Serialize)]
struct Timing {
    samples: u64,
    total_us: u64,
}

#[derive(Default, Serialize)]
pub struct Totals {
    contexts: u64,
    scoped: u64,
    context_bytes: u64,
    preferences_bytes: u64,
    builtin_bytes: u64,
    repository_rules_bytes: u64,
    memory_bytes: u64,
    work_bytes: u64,
    phases: BTreeMap<Phase, Timing>,
    work_errors: BTreeMap<WorkError, u64>,
}

impl Totals {
    pub fn add(&mut self, d: &Diagnostics) {
        if let Some(c) = &d.context {
            self.contexts += 1;
            self.scoped += u64::from(c.scoped);
            self.context_bytes = self.context_bytes.saturating_add(c.context_bytes);
            self.preferences_bytes = self.preferences_bytes.saturating_add(c.preferences_bytes);
            self.builtin_bytes = self.builtin_bytes.saturating_add(c.builtin_bytes);
            self.repository_rules_bytes = self
                .repository_rules_bytes
                .saturating_add(c.repository_rules_bytes);
            self.memory_bytes = self.memory_bytes.saturating_add(c.memory_bytes);
            self.work_bytes = self.work_bytes.saturating_add(c.work_bytes);
        }
        for (&phase, &us) in &d.phases {
            let timing = self.phases.entry(phase).or_default();
            timing.samples += 1;
            timing.total_us = timing.total_us.saturating_add(us);
        }
        if let Some(error) = d.error {
            *self.work_errors.entry(error).or_default() += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_retain_only_fixed_categories() {
        let mut totals = Totals::default();
        for (field, category) in [
            ("operations[3].id", "operations"),
            ("items", "items"),
            ("expected_rev", "revision"),
            ("unlisted", "other"),
        ] {
            let err = Error::InvalidWorkState {
                field: field.into(),
                reason: "synthetic reason".into(),
            };
            let sample = Diagnostics::default().finish(&Err(err)).unwrap();
            let json = serde_json::to_value(&sample).unwrap();
            assert_eq!(json, serde_json::json!({"error":category}));
            totals.add(&sample);
        }
        assert_eq!(totals.work_errors.len(), 4);
        assert!(
            Diagnostics::default()
                .finish(&Err(Error::Conflict))
                .is_none()
        );
    }
}
