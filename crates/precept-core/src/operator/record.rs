use super::{Binding, Origin, RuleOptions, Scope};
use serde::{Deserialize, Serialize};

/// Which operator trust switch permitted direct confirmation of a new
/// advisory agent rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentMaintainSwitch {
    ProjectConventions,
    PersonalPreferences,
}

impl AgentMaintainSwitch {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ProjectConventions => "project_conventions",
            Self::PersonalPreferences => "personal_preferences",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "project_conventions" => Some(Self::ProjectConventions),
            "personal_preferences" => Some(Self::PersonalPreferences),
            _ => None,
        }
    }
}

/// Provenance recorded when an agent's new advisory rule was directly
/// confirmed under an enabled "Agents maintain ..." operator switch.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgentConfirmation {
    pub agent: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub session: Option<String>,
    pub confirmed_at: String,
    pub switch: AgentMaintainSwitch,
}

/// One exact persisted preference, never inferred from effective context.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreferenceRecord {
    pub id: i64,
    pub scope: Scope,
    pub key: String,
    pub value: String,
    pub tags: Vec<String>,
    pub status: String,
    pub revision: i64,
    pub origin: Origin,
    /// Where it applies, its priority and declared enforcement (reviewed).
    #[serde(default)]
    pub rule: RuleOptions,
    /// Whether a confirmed rule is delivered (the operator's switch).
    #[serde(default = "enabled_default")]
    pub enabled: bool,
    pub proposal_digest: String,
    pub created_at: String,
    pub updated_at: String,
    /// Present when directly confirmed under an "Agents maintain ..." switch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent_confirmation: Option<AgentConfirmation>,
}
fn enabled_default() -> bool {
    true
}
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreferencePage {
    pub binding: Binding,
    pub records: Vec<PreferenceRecord>,
    pub next_after_id: Option<i64>,
}
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PreferencePreview {
    pub binding: Binding,
    pub record: PreferenceRecord,
}
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProfileInfo {
    pub selected: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub binding: Option<Binding>,
    /// The daemon's Profile file, selected or not.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    /// Why the daemon serves no Profile, as a fixed code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub failure: Option<String>,
}
