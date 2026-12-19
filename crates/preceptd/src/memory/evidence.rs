//! Bounded attribution travels with the note through forgetting and deletion.
use super::model::Entry;
use precept_ipc::Error;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Check {
    Source,
    Build,
    Test,
    Runtime,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Scope {
    pub check: Check,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub toolchain: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dependency: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub platform: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Checkout {
    pub branch: Option<String>,
    pub linked: bool,
    pub revision_supplied: bool,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Report {
    pub id: String,
    #[serde(skip)]
    pub checkout: Option<Checkout>,
    pub revision: u64,
    pub use_only: bool,
    pub basis: Option<String>,
    #[serde(default, deserialize_with = "crate::sessions::model::present")]
    pub scope: Option<Scope>,
    #[serde(rename = "client")]
    pub _client: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Challenge {
    pub id: String,
    pub revision: u64,
    pub reason: String,
    pub scope: Option<Scope>,
    pub client: Option<String>,
}

fn label(value: &str) -> bool {
    !value.trim().is_empty()
        && value.len() <= 64
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b" ._@+-".contains(&b))
}

fn dependency(value: &str) -> bool {
    if label(value) {
        return true;
    }
    let Some((org, package)) = value.strip_prefix('@').and_then(|s| s.split_once('/')) else {
        return false;
    };
    value.len() <= 64
        && [org, package]
            .into_iter()
            .all(|s| s.starts_with(|c: char| c.is_ascii_alphanumeric()) && label(s))
}

impl Report {
    pub fn validate(&self) -> Result<(), Error> {
        if self.revision == 0
            || self.use_only == self.basis.is_some()
            || (self.use_only && self.scope.is_some())
        {
            return Err(Error::InvalidRequest);
        }
        if let Some(s) = &self.scope {
            let valid = [&s.toolchain, &s.platform, &s.mode]
                .into_iter()
                .flatten()
                .all(|v| label(v))
                && s.dependency.as_deref().is_none_or(dependency);
            if !valid {
                return Err(Error::InvalidRequest);
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Written,
    Index,
    Body,
    Fetch,
    Used,
    Reaffirmed,
    Disputed,
}
impl Action {
    pub(super) fn read(self) -> bool {
        matches!(self, Self::Index | Self::Body | Self::Fetch)
    }
}

#[derive(Default, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Origin {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub task_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Event {
    pub revision: u64,
    pub at_ms: u64,
    pub action: Action,
    pub origin: Origin,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Confirmation {
    pub confirmed_ms: u64,
    pub confirmed_on: Option<crate::stamp::Stamp>,
    pub basis: Option<String>,
    pub scope: Option<Scope>,
    pub checked_in: Option<Checkout>,
}

pub(super) fn first_revision() -> u64 {
    1
}

pub(super) fn initial(r: &u64) -> bool {
    *r == 1
}

impl Entry {
    pub(super) fn record(&mut self, action: Action, origin: &Origin, at_ms: u64) {
        self.events.insert(
            0,
            Event {
                action,
                revision: self.revision,
                at_ms,
                origin: origin.clone(),
            },
        );
        // Reserve four slots for writes and reports even during a search burst.
        let (mut reads, mut reports) = (0, 0);
        self.events.retain(|event| {
            let count = if event.action.read() {
                &mut reads
            } else {
                &mut reports
            };
            *count += 1;
            *count <= 4
        });
    }

    pub fn agent_view(&self, now: u64) -> serde_json::Value {
        let mut v = self.view(now);
        if let Some(obj) = v.as_object_mut() {
            obj.remove("events");
            if let Some(history) = obj.get_mut("history").and_then(|h| h.as_array_mut()) {
                for old in history {
                    if let Some(o) = old.as_object_mut() {
                        o.remove("confirmation");
                    }
                }
            }
        }
        v
    }
}
