//! Operator app state, presentation and i18n. Pure: no I/O, framework, SQLite or
//! transport; native IPC and the WSL bridge live in `precept-ui-client`.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::BTreeMap, sync::Arc};

mod model;
#[cfg(test)]
mod probe_tests;
#[cfg(test)]
mod target_tests;
#[cfg(test)]
mod tests;

/// The agent harnesses Precept connects (`precept_core::agents`).
pub use precept_core::agents;
pub use precept_core::build_identity;
/// Curated built-in rules (`precept_core::builtins`).
pub use precept_core::builtins;
pub mod activity;
pub mod appearance;
pub mod assess;
pub mod connection;
pub mod doctor;
pub mod i18n;
pub mod keys;
pub mod mcp;
pub mod memory;
pub mod operator;
pub mod palette;
pub mod personal_sync;
pub mod presentation;
pub mod profile;
pub mod projects;
pub mod recommendation;
pub mod resolution;
pub mod rule_document;
pub mod rule_lint;
pub mod rule_templates;
pub mod settings;
pub mod tag_colors;
pub mod work;

pub const PAGE_SIZE: usize = 12;
/// Tags offered before any are in use: common kinds of working preference.
pub const STARTER_TAGS: &[&str] = &[
    "style", "testing", "git", "tooling", "docs", "security", "language", "review",
];
pub const MAX_ROWS: usize = 10_000;

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Health {
    pub api_version: u32,
    pub service: String,
    pub ready: bool,
    pub schema: String,
    #[serde(default)]
    pub upgrade: Option<operator::UpgradeStatus>,
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Preference {
    /// The Profile rule's number (absent in synthetic snapshots).
    #[serde(default)]
    pub id: Option<i64>,
    pub key: String,
    pub value: String,
    pub scope: String,
    /// Canonical tags of the effective record (a short classification the
    /// operator gave it; agents receive them too).
    #[serde(default)]
    pub tags: Vec<String>,
    pub status: String,
    /// Where it applies (absent = everywhere).
    #[serde(default)]
    pub applies_to: Option<precept_core::operator::AppliesTo>,
    #[serde(default)]
    pub priority: Option<i64>,
    /// `verify` or `hard` (absent = advisory).
    #[serde(default)]
    pub enforcement: Option<String>,
}
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub struct Repository {
    pub head: Option<String>,
    pub branch: Option<String>,
    pub dirty: Option<bool>,
    pub change_count: Option<u64>,
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Context {
    pub project: String,
    pub preferences: Vec<Preference>,
    pub repository: Repository,
    pub documents: Vec<Value>,
    pub warnings: Vec<String>,
    /// Committed `.precept/rules` files that apply, with their check results.
    #[serde(default)]
    pub repository_rules: Vec<RepositoryRule>,
    /// Enabled built-in rules active for this project.
    #[serde(default)]
    pub builtin_rules: Vec<BuiltinRule>,
    /// Rule files not committed yet (id, key, file).
    #[serde(default)]
    pub pending_rules: Vec<Value>,
    /// `status` and, for an invalid source, `invalid_files`.
    #[serde(default)]
    pub contract_resolution: Value,
}
/// An enabled built-in rule as agents receive it.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub struct BuiltinRule {
    pub id: String,
    pub key: String,
    pub title: String,
    pub text: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub enforcement: String,
    /// How many tool guards the rule declares.
    #[serde(default)]
    pub guards: u64,
}
/// A committed repository rule as agents receive it.
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub struct RepositoryRule {
    pub id: String,
    pub key: String,
    pub text: String,
    pub file: String,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub enforcement: Option<String>,
    #[serde(default)]
    pub priority: i64,
    #[serde(default)]
    pub allowed_values: Vec<String>,
    #[serde(default)]
    pub applies_to: Option<Value>,
    /// `status` (verified, failing, unchecked, unavailable), `passed`,
    /// `total` and the first `failure`.
    #[serde(default)]
    pub checks: Value,
    /// How many tool guards the rule declares.
    #[serde(default)]
    pub guards: u64,
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Project {
    pub name: String,
    pub context: Context,
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct Snapshot {
    pub health: Health,
    pub projects: Vec<Project>,
    /// The daemon's whole project set (`project.list`), including projects
    /// not served yet (`unregistered`), recorded by this Profile at an old root
    /// (`moved`), or not any more (`unavailable`).
    #[serde(default)]
    pub directory: Vec<ProjectEntry>,
}
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
pub struct ProjectEntry {
    pub name: String,
    /// The operator's display name (`project.label`); `None` shows the name.
    #[serde(default)]
    pub label: Option<String>,
    pub root: String,
    pub state: String,
    /// Shared with external agents (MCP); the daemon always reports it.
    #[serde(default)]
    pub agents: bool,
    /// Agents may suggest rules for it (`suggest_rule`).
    #[serde(default)]
    pub propose: bool,
    /// Agents may directly confirm new advisory project rules (`project.agent_maintain`).
    #[serde(default)]
    pub agent_maintain: bool,
    /// The pre-tool gate answers for its hard rules (`project.gate`).
    #[serde(default)]
    pub gate: bool,
    /// Effective enabled built-in ids for this workspace.
    #[serde(default)]
    pub builtins: Vec<String>,
    /// The workspace's explicit choices.
    pub overrides: BuiltinOverrides,
    /// The operator's defaults for all workspaces.
    pub defaults: Vec<String>,
}
#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub struct BuiltinOverrides {
    pub on: Vec<String>,
    pub off: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuiltinOverride {
    Inherit,
    On,
    Off,
}

impl BuiltinOverrides {
    pub fn choice(&self, id: &str) -> BuiltinOverride {
        if self.off.iter().any(|rule| rule == id) {
            BuiltinOverride::Off
        } else if self.on.iter().any(|rule| rule == id) {
            BuiltinOverride::On
        } else {
            BuiltinOverride::Inherit
        }
    }
}

impl Snapshot {
    pub fn validate(&self) -> Result<(), &'static str> {
        let mut seen = std::collections::HashSet::new();
        if self.health.api_version != 2
            || !self.health.ready
            || self.projects.len() > 256
            || self.directory.len() > 256
            || self.directory.iter().any(|e| {
                e.label
                    .as_deref()
                    .is_some_and(|l| !projects::valid_label(l))
            })
            || serde_json::to_vec(self).map_or(true, |v| v.len() > 4 * 1024 * 1024)
        {
            return Err("Unsupported snapshot");
        }
        for p in &self.projects {
            if !seen.insert(&p.name)
                || p.context.preferences.len() > MAX_ROWS
                || p.name != p.context.project
                || p.context
                    .preferences
                    .iter()
                    .any(|r| r.status != "confirmed")
            {
                return Err("Invalid project scope or unconfirmed preference");
            }
        }
        Ok(())
    }
    pub fn fixture() -> Self {
        let data: Self = serde_json::from_str(include_str!("../fixtures/dashboard.json")).unwrap();
        data.validate().unwrap();
        data
    }
}
#[derive(Clone, Debug, PartialEq)]
pub enum Phase {
    Loading,
    Ready,
    Empty,
    Error,
    Unavailable,
}
#[derive(Clone, Debug, PartialEq)]
pub struct ReadRequest {
    pub epoch: u64,
    pub project: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    Dashboard,
    Projects,
    /// Project rules: what agents receive for the project.
    Rules,
    Diagnostics,
}
impl Section {
    pub const ALL: [Self; 4] = [
        Self::Dashboard,
        Self::Projects,
        Self::Rules,
        Self::Diagnostics,
    ];
    pub fn label(self) -> &'static str {
        match self {
            Self::Dashboard => "Dashboard",
            Self::Projects => "Project management",
            Self::Rules => "Project rules",
            Self::Diagnostics => "Diagnostics",
        }
    }
}
/// Connection/Profile in Runtime checks, or the separate Workspaces page.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SetupTab {
    #[default]
    Connection,
    Profile,
    Workspaces,
}

/// The independent first-launch guide. Agent access is optional; the first
/// three steps must be observed complete before the guide can finish.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum OnboardingStep {
    #[default]
    Connection,
    Profile,
    Workspace,
    Agents,
    Complete,
}

/// Connection discovery on the connection page. Each check carries the epoch
/// it was started with; a result for an older selection is dropped.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Probe {
    #[default]
    Idle,
    Checking,
    /// The explicit `systemctl --user start` is in flight.
    Starting,
    Found(connection::Discovery),
    Failed(&'static str),
}
/// Observed daemon presence for one WSL distribution, recorded from discovery
/// checks so rows show factual state without re-probing unvisited distros.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DistributionNote {
    Daemon(String),
    NoDaemon,
}
/// Draft text inputs for the Settings work-session caps form.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionCapsDraft {
    pub max_sessions: String,
    pub max_items: String,
    pub max_claims: String,
    pub max_constraints: String,
    pub max_takeovers: String,
    pub max_decisions: String,
    pub max_inactive_decisions: String,
}

impl SessionCapsDraft {
    pub fn from_caps(caps: precept_core::operator::SessionCaps) -> Self {
        Self {
            max_sessions: caps.max_sessions.to_string(),
            max_items: caps.max_items.to_string(),
            max_claims: caps.max_claims.to_string(),
            max_constraints: caps.max_constraints.to_string(),
            max_takeovers: caps.max_takeovers.to_string(),
            max_decisions: caps.max_decisions.to_string(),
            max_inactive_decisions: caps.max_inactive_decisions.to_string(),
        }
    }

    pub fn parse(&self) -> Option<precept_core::operator::SessionCaps> {
        let caps = precept_core::operator::SessionCaps {
            max_sessions: self.max_sessions.trim().parse().ok()?,
            max_items: self.max_items.trim().parse().ok()?,
            max_claims: self.max_claims.trim().parse().ok()?,
            max_constraints: self.max_constraints.trim().parse().ok()?,
            max_takeovers: self.max_takeovers.trim().parse().ok()?,
            max_decisions: self.max_decisions.trim().parse().ok()?,
            max_inactive_decisions: self.max_inactive_decisions.trim().parse().ok()?,
        };
        caps.is_valid().then_some(caps)
    }
}

impl Default for SessionCapsDraft {
    fn default() -> Self {
        Self::from_caps(precept_core::operator::SessionCaps::default())
    }
}

/// Daemon-held operator trust settings and work-session caps (`settings.get`).
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(default)]
pub struct DaemonSettings {
    pub agent_maintain_personal: bool,
    pub agent_maintained_personal_count: u64,
    pub agent_maintained_project_counts: BTreeMap<String, u64>,
    pub session_caps: precept_core::operator::SessionCaps,
    #[serde(skip)]
    pub session_caps_draft: SessionCapsDraft,
    #[serde(skip)]
    pub loaded_epoch: Option<u64>,
    #[serde(skip)]
    pub busy: bool,
    #[serde(skip)]
    pub error: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GlobalRulesTab {
    #[default]
    Personal,
    Builtins,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SettingsTab {
    #[default]
    Appearance,
    Application,
    Daemon,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Model {
    pub operator: operator::Operator,
    pub epoch: u64,
    /// The latest quiet context refresh (see `begin_context_refresh`).
    pub refresh_epoch: u64,
    /// A confirmed write waits for this refresh until Review is idle: its
    /// requests are fenced to the context snapshot they were made against.
    pub context_refresh_due: bool,
    pub connection_epoch: u64,
    pub profile_epoch: u64,
    pub profile_read_epoch: u64,
    pub connection: connection::Connection,
    pub connection_draft: connection::Connection,
    pub connection_invalid: bool,
    pub settings: bool,
    /// The Runtime checks page (Connection and Profile), or Workspaces.
    pub setup_open: bool,
    pub setup_tab: SetupTab,
    /// The independent first-launch guide; presentation state only.
    pub onboarding_open: bool,
    pub onboarding_step: OnboardingStep,
    /// Whether the operator finished or clicked "Don't show again" on the launch guide.
    pub launch_guide_dismissed: bool,
    /// Whether this launch may automatically open the guide once its project list loads.
    pub launch_guide_eligible: bool,
    /// Whether automatic launch-guide opening has already been decided for this session.
    pub launch_guide_auto_decided: bool,
    /// Profile-scoped manual personal sync.
    pub sync_open: bool,
    pub sync: personal_sync::State,
    /// The project-scoped Agents (MCP) page.
    pub agents_page: bool,
    pub project_access_page: bool,
    pub global_rules_tab: GlobalRulesTab,
    pub settings_tab: SettingsTab,
    pub rules_scope_filter: resolution::RulesScopeFilter,
    pub agents: mcp::AgentsPage,
    pub daemon_settings: DaemonSettings,
    /// The project-scoped Sessions page (agents' work sessions).
    pub sessions_page: bool,
    pub sessions: work::SessionsPage,
    /// The project-scoped Memory page (agents' project memory).
    pub memory_page: bool,
    pub memory: memory::MemoryPage,
    /// The Assess page: achieved levels by commit.
    pub assess_page: bool,
    pub assess: assess::AssessPage,
    /// How each rule of the selected project resolves (the Rules page).
    pub resolution: resolution::Resolution,
    /// Registered WSL distributions (`None` until listed on this page).
    pub distributions: Option<Result<Vec<String>, &'static str>>,
    /// Per-distribution observed daemon state from discovery checks.
    pub distribution_notes: BTreeMap<String, DistributionNote>,
    pub probe: Probe,
    pub probe_epoch: u64,
    /// Round-trip duration of the latest discovery probe, in milliseconds.
    pub probe_duration_ms: Option<u64>,
    /// Workspace page: adding a project, and the project armed for removal.
    pub project_add: projects::AddDraft,
    pub project_remove: Option<String>,
    pub project_edit: Option<projects::EditDraft>,
    /// The Profile state the Set-up pages and Workspaces read. Kept apart from
    /// `operator.info`, which fences the review workspace's own requests: a
    /// write there would make an in-flight workspace reply stale (stuck wait).
    pub profile_info: profile::Observed,
    /// Current startup upgrade progress, completion summary or failure.
    pub upgrade_status: Option<operator::UpgradeStatus>,
    /// Whether the one-time upgrade summary dialog is currently open.
    pub upgrade_summary_open: bool,
    /// `completed_at` of the upgrade summary dismissed by the operator (saved in `settings.toml`).
    pub upgrade_summary_dismissed: Option<String>,
    /// Whether the operator left the blocking failure view (e.g. Open Diagnostics).
    pub upgrade_failure_dismissed: bool,
    /// Whether a `profile.upgrade.retry` call is currently running.
    pub upgrade_retrying: bool,
    /// Pre-update export offered on startup (`profile.export.pending`).
    pub update_export: Option<precept_core::operator::export::PendingExport>,
    /// Selected `file_index` values in the pre-update export import preview.
    pub update_export_picked: Vec<usize>,
    /// Whether the pre-update export import preview dialog is open.
    pub update_export_open: bool,
    /// Whether `profile.export.import` is currently running.
    pub update_export_busy: bool,
    /// Fixed error code from `profile.export.import`.
    pub update_export_error: Option<String>,
    /// Read sequence for `profile.export.pending`.
    pub update_export_read: u64,
    /// Export filename imported or dismissed with "Not now" (saved in `settings.toml`).
    pub update_export_dismissed: Option<String>,
    /// Suggestions waiting in the personal scope plus the selected project's,
    /// as last counted by the daemon. `None`: not counted (or the daemon could
    /// not say), which is never shown as zero.
    pub review_count: Option<i64>,
    /// Suggestions waiting in the personal scope alone (`None` when unobserved).
    pub review_count_personal: Option<i64>,
    /// Suggestions waiting in the selected project alone (`None` when unobserved).
    pub review_count_project: Option<i64>,
    /// The operator's shortcut overrides (`settings.toml`).
    pub keymap: keys::Keymap,
    /// The Shortcuts panel is open.
    pub shortcuts_open: bool,
    /// The shortcut whose new keystroke is being recorded; no shortcut is
    /// bound meanwhile.
    pub shortcut_recording: Option<&'static str>,
    /// Why the last applied connection could not be saved for the next launch.
    pub save_failure: Option<&'static str>,
    pub follow_style: bool,
    pub theme: appearance::ThemeId,
    pub visual_style: appearance::VisualStyle,
    pub color_mode: appearance::ColorMode,
    pub system_language: bool,
    pub locale: i18n::Locale,
    pub last_duration_ms: Option<u64>,
    pub project_names: Vec<String>,
    pub last_read_ms: Option<u64>,
    pub section: Section,
    pub high_contrast: bool,
    /// The seeds [`appearance::ThemeId::Custom`] derives its roles from.
    pub custom_theme: appearance::CustomTheme,
    /// The window's background material and how opaque the floor is over it.
    pub material: appearance::Material,
    pub opacity: u8,
    /// Body text size in points (see [`appearance::text_size`]).
    pub text_size: u8,
    /// The sidebar is hidden (desktop; the operator's choice, saved).
    pub sidebar_collapsed: bool,
    /// Global quick-search command palette (`Ctrl+K`) state.
    pub palette_open: bool,
    pub palette_query: String,
    pub palette_index: usize,
    pub selected_preference: Option<usize>,
    /// The repository rule whose details are open (index into the project's rules).
    pub selected_rule: Option<usize>,
    /// The built-in rule whose details are open (stable built-in id).
    pub selected_builtin: Option<String>,
    /// Rules page → Built-in tab is active.
    pub rules_builtin_open: bool,
    /// Rules page → Effective state filter chip.
    pub rules_state_filter: resolution::RulesStateFilter,
    pub builtin_busy: bool,
    pub builtin_error: Option<String>,
    /// The recommended built-in IDs shown in the open preview.
    pub builtin_recommend_preview: Vec<&'static str>,
    /// The shared Desktop rule document and its file preview.
    pub rule_document: rule_document::RuleDocument,
    /// Operator-only repository diagnostics and the copy-only template dialog.
    pub rule_lint: rule_lint::RuleLintState,
    pub detail_page: usize,
    pub copied: bool,
    pub data: Option<Arc<Snapshot>>,
    pub phase: Phase,
    pub selected: usize,
    pub dark: bool,
    pub detail_focus: bool,
    pub filter: String,
    /// Tags the Preferences page narrows to; a row must carry all of them.
    pub tag_filter: Vec<String>,
    /// The Rules page's tag-filter popover is open.
    pub rules_tags_open: bool,
    /// Tag name → chosen color (see [`tag_colors`]), saved in `settings.toml`.
    pub tag_colors: BTreeMap<String, String>,
    /// The tag-colors panel is open.
    pub tag_colors_open: bool,
    pub live: bool,
    pub page: usize,
    pub permission_denied: bool,
    /// Reason of the last failed read (a fixed string, e.g. a `wsl_status` value).
    pub read_failure: Option<&'static str>,
    /// Live WSL link problem observed by the GUI watcher (`None` = healthy or not
    /// yet connected). Display only: never part of an Operator guard, so it can
    /// not invalidate an uncertain request's identical retry.
    pub wsl_link: Option<&'static str>,
    pub selected_project: Option<String>,
}
