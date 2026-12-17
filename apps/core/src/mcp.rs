//! The Agents page state for one project: the daemon's view of its harness
//! integrations (hooks, MCP entries, AGENTS.md pointer, Git exclude block) and
//! recent agent activity.
use serde::Deserialize;

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct Pointer {
    pub path: String,
    pub exists: bool,
    pub sha256: Option<String>,
    /// `absent`, `current` or `outdated`; `None` with `malformed`.
    pub state: Option<String>,
    pub malformed: bool,
    pub block: String,
    #[serde(default)]
    pub action: Option<String>,
}

/// One machine-local file the Git exclude block covers, and how Git treats it.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct ExcludeFile {
    pub path: String,
    /// `tracked`, `ignored` or `not_ignored`; `None` when Git cannot say.
    pub git: Option<String>,
}

/// The Git exclude block of a project (`integration.exclude`): Precept's
/// lines in `.git/info/exclude` that keep Qoder's project file out of commits.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct Exclude {
    pub path: String,
    /// False for a linked worktree, whose exclude file is outside the checkout.
    pub supported: bool,
    pub exists: bool,
    pub sha256: Option<String>,
    /// `absent`, `current` or `outdated`; `None` with `malformed`.
    pub state: Option<String>,
    pub malformed: bool,
    pub block: String,
    pub files: Vec<ExcludeFile>,
    #[serde(default)]
    pub action: Option<String>,
}

impl Exclude {
    /// How Git treats Qoder's project file.
    pub fn git(&self) -> Option<&str> {
        self.files.first()?.git.as_deref()
    }
}

/// One harness's session-start hook for a project (`integration.hooks`).
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct HookState {
    /// The hook vendor's name.
    pub vendor: String,
    /// Where it lives, `~/`-relative for display.
    pub file: String,
    pub exists: bool,
    pub sha256: Option<String>,
    pub malformed: bool,
    pub installed: bool,
    /// Installed exactly as this daemon would write it.
    pub current: bool,
    /// The exact command the entry runs.
    pub command: String,
    /// What is installed now (it may predate a move of the programs).
    #[serde(default)]
    pub installed_command: Option<String>,
    /// The installed entry starts a program that is gone: it cannot run.
    #[serde(default)]
    pub broken: bool,
    #[serde(default)]
    pub action: Option<String>,
}

/// Every hook of a project, or `available: false` without `precept-hook`.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct Hooks {
    pub available: bool,
    /// Session-start entries.
    pub hooks: Vec<HookState>,
    /// Pre-tool gate entries.
    #[serde(default)]
    pub gate_hooks: Vec<HookState>,
    /// Stale-document warning entries (after a file read; the Claude-shaped
    /// harnesses).
    #[serde(default)]
    pub read_hooks: Vec<HookState>,
    /// Compaction reminder entries (before the conversation is compacted).
    #[serde(default)]
    pub compact_hooks: Vec<HookState>,
    /// Correction reminder entries (on developer message submission).
    #[serde(default)]
    pub prompt_hooks: Vec<HookState>,
    /// Session-end work-session reminder entries (Stop feedback).
    #[serde(default)]
    pub end_hooks: Vec<HookState>,
    /// Whether the operator turned the gate on for the project.
    #[serde(default)]
    pub gate: bool,
}
impl Hooks {
    pub fn get(&self, vendor: &str) -> Option<&HookState> {
        self.hooks.iter().find(|h| h.vendor == vendor)
    }
    /// The entry of `vendor` for `event` (`session_start`, `pre_tool`,
    /// `post_read`, `pre_compact`, `prompt` or `session_end`).
    pub fn of(&self, vendor: &str, event: &str) -> Option<&HookState> {
        let list = match event {
            "pre_tool" => &self.gate_hooks,
            "post_read" => &self.read_hooks,
            "pre_compact" => &self.compact_hooks,
            "prompt" => &self.prompt_hooks,
            "session_end" => &self.end_hooks,
            _ => &self.hooks,
        };
        list.iter().find(|h| h.vendor == vendor)
    }
}

/// The old user-level Qoder MCP entry a project-local switch migrates.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct LegacyUserEntry {
    pub file: String,
    pub sha256: Option<String>,
    pub installed: bool,
    pub malformed: bool,
    #[serde(default)]
    pub legacy: u64,
    #[serde(default)]
    pub error: Option<String>,
}

/// One client's `precept` MCP entry (`integration.mcp`).
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct McpEntry {
    /// The MCP client's name.
    pub client: String,
    /// The registered project for a project-local entry.
    #[serde(default)]
    pub project: Option<String>,
    /// Where it lives, `~/`-relative for user entries and project-relative for
    /// Qoder's shared local entry.
    pub file: String,
    /// Qoder's daemon-derived working directory.
    #[serde(default)]
    pub cwd: Option<String>,
    pub server: String,
    pub exists: bool,
    pub sha256: Option<String>,
    pub malformed: bool,
    pub installed: bool,
    /// Installed exactly as this daemon would write it.
    pub current: bool,
    /// The installed entry starts a program that is gone.
    #[serde(default)]
    pub broken: bool,
    /// Qoder and Qoder CN share one project-local physical entry.
    #[serde(default)]
    pub shared: bool,
    /// No project was selected, so a project-local entry was not checked.
    #[serde(default)]
    pub needs_project: bool,
    /// Both editions' old user-level entries, by client name.
    #[serde(default)]
    pub legacy_users: std::collections::BTreeMap<String, LegacyUserEntry>,
    #[serde(default)]
    pub action: Option<String>,
    /// `clean` or `pending` for Qoder's old user-entry cleanup.
    #[serde(default)]
    pub migration: Option<String>,
    #[serde(default)]
    pub migration_errors: std::collections::BTreeMap<String, String>,
    /// How Git treats Qoder's project file (`tracked`, `ignored`,
    /// `not_ignored`), when Git can say.
    #[serde(default)]
    pub git: Option<String>,
}

/// One outdated hook entry (`integration.refresh`).
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct RefreshHook {
    pub vendor: String,
    pub project: String,
    pub event: String,
    pub file: String,
    /// The installed command and the one this installation writes.
    pub from: Option<String>,
    pub to: String,
    pub broken: bool,
}
/// One outdated MCP entry.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct RefreshMcp {
    pub client: String,
    #[serde(default)]
    pub project: Option<String>,
    pub file: String,
    pub broken: bool,
    pub sha256: Option<String>,
    #[serde(default)]
    pub legacy_user_sha256: std::collections::BTreeMap<String, Option<String>>,
}
/// Every Precept entry in the agents' configuration that is not what this
/// installation writes (typically after its programs moved).
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct Refresh {
    pub hooks: Vec<RefreshHook>,
    /// Each changed hook file's digest, by vendor.
    pub hook_files: std::collections::BTreeMap<String, Option<String>>,
    pub mcp: Vec<RefreshMcp>,
}
impl Refresh {
    pub fn count(&self) -> usize {
        self.hooks.len() + self.mcp.len()
    }
    pub fn broken(&self) -> bool {
        self.hooks.iter().any(|h| h.broken) || self.mcp.iter().any(|m| m.broken)
    }
    /// The program a command starts (its first word, unquoted).
    pub fn program(command: &str) -> &str {
        match command.chars().next() {
            Some(q @ ('\'' | '"')) => command[1..].split(q).next().unwrap_or(""),
            _ => command.split_whitespace().next().unwrap_or(""),
        }
    }
}

/// Every client's entry for a project, or `available: false` without
/// `precept-mcp` beside the daemon.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq)]
pub struct McpEntries {
    pub available: bool,
    pub clients: Vec<McpEntry>,
}
impl McpEntries {
    pub fn get(&self, client: &str) -> Option<&McpEntry> {
        self.clients.iter().find(|c| c.client == client)
    }
}

/// How an agent is connected (docs/product.md, "Connecting agents").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    /// The session-start hook and MCP: the recommended setup.
    Full,
    /// The briefing only: read-only, nothing given back.
    Hooks,
    /// MCP only: the agent must call it.
    Mcp,
    None,
}
impl AgentsPage {
    /// `agent`'s level from its session-start hook and MCP entry; `None`
    /// until both were read (never guessed).
    pub fn level(&self, agent: &str) -> Option<Level> {
        let hook = self.hooks.as_ref()?;
        let hook = hook.available && hook.get(agent)?.installed;
        let mcp = self.mcp.as_ref()?;
        let mcp = mcp.available && mcp.get(agent)?.installed;
        Some(match (hook, mcp) {
            (true, true) => Level::Full,
            (true, false) => Level::Hooks,
            (false, true) => Level::Mcp,
            (false, false) => Level::None,
        })
    }

    /// Drop project-bound evidence before issuing reads for another scope.
    pub fn switch_scope(&mut self, project: Option<String>) {
        if self.project == project {
            return;
        }
        self.project = project;
        self.hooks = None;
        self.mcp = None;
        self.hooks_error = None;
        self.mcp_error = None;
        self.hook_busy = None;
        self.mcp_busy = None;
        self.pointer = None;
        self.pointer_dialog = None;
        self.pointer_error = None;
        self.pointer_busy = false;
        self.exclude = None;
        self.exclude_dialog = None;
        self.exclude_error = None;
        self.exclude_busy = false;
        self.levels_key = None;
        self.integrations_key = None;
        self.activity_key = None;
        self.next_hooks_read();
        self.next_mcp_read();
    }

    /// Advances the `integration.hooks` read sequence and returns it.
    pub fn next_hooks_read(&mut self) -> u64 {
        self.hooks_read = self.hooks_read.wrapping_add(1);
        self.hooks_read
    }

    /// Advances the `integration.mcp` read sequence and returns it.
    pub fn next_mcp_read(&mut self) -> u64 {
        self.mcp_read = self.mcp_read.wrapping_add(1);
        self.mcp_read
    }

    /// Applies an `integration.hooks` reply only if it matches the latest epoch,
    /// read sequence, and active Agents project.
    pub fn complete_hooks(
        &mut self,
        current_epoch: u64,
        req_epoch: u64,
        req_read: u64,
        project: &str,
        result: Result<Hooks, &'static str>,
    ) -> bool {
        if current_epoch != req_epoch
            || self.hooks_read != req_read
            || self.project.as_deref() != Some(project)
        {
            return false;
        }
        self.hook_busy = None;
        match result {
            Ok(h) => {
                self.hooks = Some(h);
                if self.mcp.is_some() {
                    self.levels_key = Some((current_epoch, project.to_owned()));
                }
            }
            Err(code) => {
                self.hooks = None;
                self.levels_key = None;
                self.hooks_error = Some(code.into());
            }
        }
        true
    }

    /// Applies an `integration.mcp` reply only if it matches the latest epoch,
    /// read sequence, and active Agents project.
    pub fn complete_mcp(
        &mut self,
        current_epoch: u64,
        req_epoch: u64,
        req_read: u64,
        project: Option<&str>,
        result: Result<McpEntries, &'static str>,
    ) -> bool {
        if current_epoch != req_epoch
            || self.mcp_read != req_read
            || self.project.as_deref() != project
        {
            return false;
        }
        self.mcp_busy = None;
        match result {
            Ok(e) => {
                self.mcp = Some(e);
                self.mcp_error = None;
                if self.hooks.is_some() {
                    self.levels_key = project.map(|p| (current_epoch, p.to_owned()));
                }
            }
            Err(code) => {
                self.mcp = None;
                self.levels_key = None;
                self.mcp_error = Some(code.into());
            }
        }
        true
    }
}

/// The Agents page state.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AgentsPage {
    /// The project whose configuration is shown.
    pub project: Option<String>,
    pub busy: bool,
    /// The last refusal (a fixed code).
    pub error: Option<String>,
    /// The project's session-start hooks (`integration.hooks`).
    pub hooks: Option<Hooks>,
    pub hooks_read: u64,
    /// The harness whose hook is being switched.
    pub hook_busy: Option<String>,
    pub hooks_error: Option<String>,
    /// The project's MCP entries (user-level, or Qoder's shared project-local
    /// `.qoder/settings.local.json`).
    pub mcp: Option<McpEntries>,
    pub mcp_read: u64,
    /// The client whose MCP entry is being switched.
    pub mcp_busy: Option<String>,
    /// Why the MCP entries could not be read (a fixed code).
    pub mcp_error: Option<String>,
    /// Outdated Precept entries across projects (`integration.refresh`).
    pub refresh: Option<Refresh>,
    pub refresh_read: u64,
    pub refresh_busy: bool,
    pub refresh_error: Option<String>,
    /// The project's AGENTS.md pointer (`integration.pointer`).
    pub pointer: Option<Pointer>,
    /// The pointer dialog: `Some(true)` add/update, `Some(false)` remove.
    pub pointer_dialog: Option<bool>,
    pub pointer_busy: bool,
    pub pointer_error: Option<String>,
    /// The project's Git exclude block (`integration.exclude`).
    pub exclude: Option<Exclude>,
    /// The exclude dialog: `Some(true)` add/update, `Some(false)` remove.
    pub exclude_dialog: Option<bool>,
    pub exclude_busy: bool,
    pub exclude_error: Option<String>,
    /// Recent agent activity for `project` (`activity.list`).
    pub activity: crate::activity::Activity,
    /// Cache keys `(epoch, project)` to avoid redundant reloads on page switches.
    pub levels_key: Option<(u64, String)>,
    pub integrations_key: Option<(u64, String)>,
    pub activity_key: Option<(u64, String)>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switching_to_user_scope_rejects_project_reads_even_after_reselecting() {
        let mut page = AgentsPage::default();
        page.switch_scope(Some("alpha".into()));
        let old = page.next_mcp_read();
        page.switch_scope(None);
        assert!(!page.complete_mcp(1, 1, old, Some("alpha"), Ok(sample_mcp("old", true))));
        let user = page.next_mcp_read();
        assert!(page.complete_mcp(1, 1, user, None, Ok(sample_mcp("user", true))));
        page.switch_scope(Some("alpha".into()));
        assert!(page.mcp.is_none());
        assert!(!page.complete_mcp(1, 1, old, Some("alpha"), Ok(sample_mcp("old", true))));
    }

    fn sample_mcp(sha: &str, installed: bool) -> McpEntries {
        McpEntries {
            available: true,
            clients: vec![McpEntry {
                client: "claude".into(),
                file: ".claude.json".into(),
                exists: true,
                sha256: Some(sha.into()),
                installed,
                current: installed,
                ..Default::default()
            }],
        }
    }

    fn sample_hooks(sha: &str, installed: bool) -> Hooks {
        Hooks {
            available: true,
            hooks: vec![HookState {
                vendor: "claude".into(),
                file: ".claude/settings.json".into(),
                exists: true,
                sha256: Some(sha.into()),
                installed,
                current: installed,
                command: "precept-hook".into(),
                ..Default::default()
            }],
            ..Default::default()
        }
    }

    #[test]
    fn stale_mcp_reply_is_ignored_and_preserves_newer_digest_and_busy_state() {
        let mut page = AgentsPage {
            project: Some("alpha".into()),
            mcp: Some(sample_mcp("digest-v1", false)),
            ..Default::default()
        };

        // An earlier read (seq 1) is superseded when a conflict-triggered re-read (seq 2) starts.
        let stale_seq = page.next_mcp_read();
        page.mcp_busy = Some("claude".into());
        let latest_seq = page.next_mcp_read();

        // Late reply from seq 1 arrives first: must be ignored and keep mcp_busy set.
        assert!(!page.complete_mcp(
            1,
            1,
            stale_seq,
            Some("alpha"),
            Ok(sample_mcp("digest-stale", false))
        ));
        assert_eq!(page.mcp_busy.as_deref(), Some("claude"));
        assert_eq!(
            page.mcp
                .as_ref()
                .and_then(|m| m.get("claude"))
                .and_then(|e| e.sha256.as_deref()),
            Some("digest-v1")
        );

        // Latest reply (seq 2) lands with the fresh digest and clears busy.
        assert!(page.complete_mcp(
            1,
            1,
            latest_seq,
            Some("alpha"),
            Ok(sample_mcp("digest-fresh", true))
        ));
        assert_eq!(page.mcp_busy, None);
        assert_eq!(
            page.mcp
                .as_ref()
                .and_then(|m| m.get("claude"))
                .and_then(|e| e.sha256.as_deref()),
            Some("digest-fresh")
        );

        // Even after seq 2 settled, an out-of-order seq 1 error or old snapshot cannot overwrite it.
        assert!(!page.complete_mcp(1, 1, stale_seq, Some("alpha"), Err("Unavailable")));
        assert_eq!(
            page.mcp
                .as_ref()
                .and_then(|m| m.get("claude"))
                .and_then(|e| e.sha256.as_deref()),
            Some("digest-fresh")
        );
        assert_eq!(page.mcp_error, None);
    }

    #[test]
    fn stale_hooks_reply_is_ignored_and_epoch_or_project_mismatch_is_ignored() {
        let mut page = AgentsPage {
            project: Some("alpha".into()),
            hooks: Some(sample_hooks("hook-v1", false)),
            hook_busy: Some("claude".into()),
            ..Default::default()
        };

        let stale_seq = page.next_hooks_read();
        let latest_seq = page.next_hooks_read();

        // Stale sequence, wrong epoch, or wrong project are all rejected without clearing busy.
        assert!(!page.complete_hooks(
            2,
            2,
            stale_seq,
            "alpha",
            Ok(sample_hooks("hook-old", false))
        ));
        assert!(!page.complete_hooks(
            3,
            2,
            latest_seq,
            "alpha",
            Ok(sample_hooks("hook-old", false))
        ));
        assert!(!page.complete_hooks(
            2,
            2,
            latest_seq,
            "beta",
            Ok(sample_hooks("hook-old", false))
        ));
        assert_eq!(page.hook_busy.as_deref(), Some("claude"));
        assert_eq!(
            page.hooks
                .as_ref()
                .and_then(|h| h.get("claude"))
                .and_then(|e| e.sha256.as_deref()),
            Some("hook-v1")
        );

        assert!(page.complete_hooks(2, 2, latest_seq, "alpha", Ok(sample_hooks("hook-v2", true))));
        assert_eq!(page.hook_busy, None);
        assert_eq!(
            page.hooks
                .as_ref()
                .and_then(|h| h.get("claude"))
                .and_then(|e| e.sha256.as_deref()),
            Some("hook-v2")
        );
    }
}
