//! Every agent harness Precept connects, as data: its wire name, the files
//! its hooks and MCP entry live in, how those files are edited and what its
//! hooks accept. The daemon, `precept-hook`, the CLI and the Desktop all read
//! this one list. A new client is a new entry here; only a configuration
//! format no entry uses yet needs code of its own.

/// How an MCP stdio session bound to its project, with no folder recorded.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BindingSource {
    Roots,
    Cwd,
    Config,
}

impl BindingSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Roots => "roots",
            Self::Cwd => "cwd",
            Self::Config => "config",
        }
    }
}

/// How Precept edits the harness's hook configuration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HookFormat {
    /// JSON `hooks.<Event>` groups of handlers (Claude Code's shape).
    Grouped,
    /// JSON whose top-level keys name hooks; Precept owns `precept-<project>`
    /// (Antigravity).
    Named,
    /// TOML `[[hooks]]` tables with `event`, `matcher` and `command` (Kimi Code).
    KimiToml,
}

/// What the harness reads back from a hook.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HookOutput {
    /// `hookSpecificOutput` with `additionalContext` / `permissionDecision`.
    Claude,
    /// `injectSteps` and `{decision, reason}` (Antigravity).
    Antigravity,
}

/// How Precept edits the harness's MCP configuration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum McpFormat {
    /// `mcpServers` in `~/.claude.json`, as `claude mcp add --scope user`
    /// writes it (`type`, `env`).
    ClaudeJson,
    /// `[mcp_servers.precept]` in Codex's TOML.
    CodexToml,
    /// A plain `mcpServers` JSON object.
    ServersJson,
    /// A project-local `.qoder/settings.local.json` entry with `cwd`, shared by
    /// every client of this format; the user file named in the entry only
    /// holds old user-level entries to migrate.
    QoderProject,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Agent {
    /// The wire name: `--vendor`, IPC fields, doctor ids.
    pub name: &'static str,
    /// The product name people see.
    pub label: &'static str,
    /// The caller name in the activity log (`<activity> hook`).
    pub activity: &'static str,
    /// `clientInfo.name` values this agent's MCP client is known to send;
    /// used only to recognize labels that lack an explicit `--agent` prefix.
    pub mcp_clients: &'static [&'static str],
    /// The hook configuration: home-relative directory and file name.
    pub hook_dir: &'static str,
    pub hook_file: &'static str,
    pub hooks: HookFormat,
    pub output: HookOutput,
    /// Accepts the post-read warning, pre-compaction reminder and prompt
    /// correction reminder in Claude Code's full hook shape.
    pub full_events: bool,
    /// Documents a Stop event whose feedback can continue the agent with a
    /// visible reason (the exact desktop WorkBuddy contract is not established).
    pub session_end: bool,
    /// The pre-tool gate's matcher: shell commands and file writes, in the
    /// harness's own tool names.
    pub tool_matcher: &'static str,
    /// The MCP configuration, home-relative.
    pub mcp_file: &'static str,
    pub mcp: McpFormat,
}

const CLAUDE_TOOLS: &str = "Bash|Write|Edit|MultiEdit|NotebookEdit";

pub const AGENTS: &[Agent] = &[
    Agent {
        name: "claude",
        label: "Claude Code",
        activity: "claude-code",
        mcp_clients: &["claude-code"],
        hook_dir: ".claude",
        hook_file: "settings.json",
        hooks: HookFormat::Grouped,
        output: HookOutput::Claude,
        full_events: true,
        session_end: true,
        tool_matcher: CLAUDE_TOOLS,
        mcp_file: ".claude.json",
        mcp: McpFormat::ClaudeJson,
    },
    Agent {
        name: "codex",
        label: "Codex",
        activity: "codex",
        mcp_clients: &["codex-mcp-client"],
        hook_dir: ".codex",
        hook_file: "hooks.json",
        hooks: HookFormat::Grouped,
        output: HookOutput::Claude,
        full_events: false,
        session_end: true,
        tool_matcher: "Bash|apply_patch",
        mcp_file: ".codex/config.toml",
        mcp: McpFormat::CodexToml,
    },
    Agent {
        name: "kimi",
        label: "Kimi Code",
        activity: "kimi",
        mcp_clients: &["kimi-code"],
        hook_dir: ".kimi-code",
        hook_file: "config.toml",
        hooks: HookFormat::KimiToml,
        output: HookOutput::Claude,
        full_events: false,
        session_end: true,
        tool_matcher: CLAUDE_TOOLS,
        mcp_file: ".kimi-code/mcp.json",
        mcp: McpFormat::ServersJson,
    },
    Agent {
        name: "antigravity",
        label: "Antigravity",
        activity: "antigravity",
        mcp_clients: &["antigravity-client"],
        hook_dir: ".gemini/config",
        hook_file: "hooks.json",
        hooks: HookFormat::Named,
        output: HookOutput::Antigravity,
        full_events: false,
        session_end: true,
        tool_matcher: "run_command|write_file|edit_file|write_to_file|replace_file_content|multi_replace_file_content",
        mcp_file: ".gemini/config/mcp_config.json",
        mcp: McpFormat::ServersJson,
    },
    Agent {
        name: "qoder",
        label: "Qoder",
        activity: "qoder",
        mcp_clients: &["qoder"],
        hook_dir: ".qoder",
        hook_file: "settings.json",
        hooks: HookFormat::Grouped,
        output: HookOutput::Claude,
        full_events: true,
        session_end: true,
        tool_matcher: "Bash|Write|Edit|NotebookEdit",
        mcp_file: ".qoder/settings.json",
        mcp: McpFormat::QoderProject,
    },
    Agent {
        name: "qoder_cn",
        label: "Qoder CN",
        activity: "qoder_cn",
        mcp_clients: &["qoderclicn"],
        hook_dir: ".qoder-cn",
        hook_file: "settings.json",
        hooks: HookFormat::Grouped,
        output: HookOutput::Claude,
        full_events: true,
        session_end: true,
        tool_matcher: "Bash|Write|Edit|NotebookEdit",
        mcp_file: ".qoder-cn/settings.json",
        mcp: McpFormat::QoderProject,
    },
    Agent {
        name: "workbuddy",
        label: "WorkBuddy",
        activity: "workbuddy",
        mcp_clients: &[],
        hook_dir: ".workbuddy",
        hook_file: "settings.json",
        hooks: HookFormat::Grouped,
        output: HookOutput::Claude,
        full_events: true,
        session_end: false,
        tool_matcher: CLAUDE_TOOLS,
        mcp_file: ".workbuddy/mcp.json",
        mcp: McpFormat::ServersJson,
    },
    Agent {
        name: "workbuddy_ai",
        label: "WorkBuddy AI",
        activity: "workbuddy_ai",
        mcp_clients: &[],
        hook_dir: ".workbuddy-ai",
        hook_file: "settings.json",
        hooks: HookFormat::Grouped,
        output: HookOutput::Claude,
        full_events: true,
        session_end: false,
        tool_matcher: CLAUDE_TOOLS,
        mcp_file: ".workbuddy-ai/mcp.json",
        mcp: McpFormat::ServersJson,
    },
    Agent {
        name: "codebuddy",
        label: "CodeBuddy",
        activity: "codebuddy",
        mcp_clients: &[],
        hook_dir: ".codebuddy",
        hook_file: "settings.json",
        hooks: HookFormat::Grouped,
        output: HookOutput::Claude,
        full_events: true,
        session_end: true,
        tool_matcher: CLAUDE_TOOLS,
        mcp_file: ".codebuddy/mcp.json",
        mcp: McpFormat::ServersJson,
    },
];

/// The agent with this wire name.
pub fn agent(name: &str) -> Option<&'static Agent> {
    AGENTS.iter().find(|agent| agent.name == name)
}

/// The agent with this wire name; for names fixed in code.
///
/// # Panics
/// When no agent has that name.
pub fn named(name: &str) -> &'static Agent {
    agent(name).unwrap_or_else(|| panic!("no agent named {name}"))
}

impl Agent {
    /// The hook configuration file, home-relative.
    pub fn hook_path(&self) -> String {
        format!("{}/{}", self.hook_dir, self.hook_file)
    }
}

impl serde::Serialize for Agent {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.name)
    }
}

impl<'de> serde::Deserialize<'de> for &'static Agent {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let name = <std::borrow::Cow<'de, str>>::deserialize(d)?;
        agent(&name).ok_or_else(|| serde::de::Error::custom("unknown agent"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_unique_wire_tokens_and_round_trip() {
        let mut names = std::collections::BTreeSet::new();
        for a in AGENTS {
            assert!(names.insert(a.name), "{} twice", a.name);
            assert!(
                a.name.bytes().all(|b| b.is_ascii_lowercase() || b == b'_'),
                "{}",
                a.name
            );
            let wire = serde_json::to_value(a).unwrap();
            assert_eq!(wire, a.name);
            let back: &'static Agent = serde_json::from_value(wire).unwrap();
            assert_eq!(back, a);
        }
        assert!(serde_json::from_value::<&'static Agent>("nobody".into()).is_err());
        assert_eq!(named("kimi").hook_path(), ".kimi-code/config.toml");
    }

    #[test]
    fn every_full_event_harness_reads_claudes_shape() {
        for a in AGENTS.iter().filter(|a| a.full_events) {
            assert_eq!(a.hooks, HookFormat::Grouped, "{}", a.name);
            assert_eq!(a.output, HookOutput::Claude, "{}", a.name);
        }
    }

    #[test]
    fn session_end_support_requires_documented_agent_feedback() {
        for a in AGENTS {
            assert_eq!(
                a.session_end,
                !matches!(a.name, "workbuddy" | "workbuddy_ai"),
                "{}",
                a.name
            );
        }
    }

    #[test]
    fn mcp_clients_are_unique_and_non_empty() {
        let mut seen = std::collections::BTreeSet::new();
        for a in AGENTS {
            for &client in a.mcp_clients {
                assert!(!client.is_empty(), "empty mcp_client for {}", a.name);
                assert!(
                    seen.insert(client),
                    "mcp_client {client:?} appears twice (again on {})",
                    a.name
                );
            }
        }
        assert!(named("workbuddy").mcp_clients.is_empty());
        assert!(named("workbuddy_ai").mcp_clients.is_empty());
        assert!(named("codebuddy").mcp_clients.is_empty());
    }
}
