//! Precept's hook entries in each agent's own configuration: the session-start
//! briefing, the pre-tool gate and, for harnesses that read Claude Code's full
//! shape, the post-read warning and the pre-compaction reminder. The agent
//! catalog names each harness's file and format; this module owns the
//! commands and the guarded writes, and `json` / `kimi` edit the text.
use super::{json, kimi, program_exists, read_config, write_atomic};
use precept_core::{
    agents::{Agent, HookFormat},
    pointer,
};
use precept_ipc::Error;
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
};

/// Which harness hook an entry answers: the session-start briefing, or the
/// pre-tool gate (`--event pre-tool`, only for the tools the gate judges).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum HookEvent {
    #[default]
    SessionStart,
    PreTool,
    /// After a file read: warn when committed claims about it fail (only
    /// harnesses with the full Claude Code shape document a read hook that
    /// passes context).
    PostRead,
    /// Before the harness compacts the conversation: remind the agent to
    /// keep its work session current (the same harnesses).
    PreCompact,
    /// On a developer prompt: suggest memory upkeep when it looks like a correction.
    Prompt,
    /// When the agent tries to stop: remind it once to update or close its open
    /// work session, using the harness's documented Stop feedback.
    SessionEnd,
}
impl HookEvent {
    pub const ALL: [HookEvent; 6] = [
        HookEvent::SessionStart,
        HookEvent::PreTool,
        HookEvent::PostRead,
        HookEvent::PreCompact,
        HookEvent::Prompt,
        HookEvent::SessionEnd,
    ];
    /// Whether `agent` accepts this event's output.
    pub fn supported(self, agent: &Agent) -> bool {
        match self {
            Self::SessionStart | Self::PreTool => true,
            Self::PostRead | Self::PreCompact | Self::Prompt => agent.full_events,
            Self::SessionEnd => agent.session_end,
        }
    }
    /// The event's key in the harness configuration (the same everywhere).
    pub(super) fn key(self) -> &'static str {
        match self {
            Self::SessionStart => "SessionStart",
            Self::PreTool => "PreToolUse",
            Self::PostRead => "PostToolUse",
            Self::PreCompact => "PreCompact",
            Self::Prompt => "UserPromptSubmit",
            Self::SessionEnd => "Stop",
        }
    }
    /// The tool matcher an entry carries: the gate's shell commands and file
    /// writes in `agent`'s tool names, or the read tool.
    pub(super) fn matcher(self, agent: &Agent) -> Option<&'static str> {
        match self {
            Self::SessionStart | Self::PreCompact | Self::Prompt | Self::SessionEnd => None,
            Self::PreTool => Some(agent.tool_matcher),
            Self::PostRead => Some("Read"),
        }
    }
    /// `--event`'s value in the command.
    fn flag(self) -> &'static str {
        match self {
            Self::SessionStart => "session-start",
            Self::PreTool => "pre-tool",
            Self::PostRead => "post-read",
            Self::PreCompact => "pre-compact",
            Self::Prompt => "prompt",
            Self::SessionEnd => "session-end",
        }
    }
}

/// Everything a hook command names: the hook executable and the project's
/// launch inputs (the same as `precept-mcp`'s) plus the project root the hook
/// stays silent outside of.
pub struct HookLaunch {
    pub hook: PathBuf,
    pub runtime_dir: PathBuf,
    pub endpoint: String,
    pub capability: PathBuf,
    pub root: PathBuf,
}

/// A shell word: plain when safe, else quoted — single quotes for POSIX
/// shells, double quotes on Windows (cmd.exe does not read single quotes).
fn word(s: &str) -> String {
    let plain = !s.is_empty()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_./:=@+,".contains(&b));
    if plain {
        s.to_owned()
    } else if cfg!(windows) {
        format!("\"{}\"", s.replace('"', "\\\""))
    } else {
        format!("'{}'", s.replace('\'', "'\\''"))
    }
}

/// The exact command written for `agent`, `project` and `event`.
pub fn command(launch: &HookLaunch, agent: &Agent, project: &str, event: HookEvent) -> String {
    // Windows shells (cmd and Git Bash alike) read forward slashes; Git Bash
    // cannot execute a quoted backslash path at all. The canonicalize verbatim
    // prefix goes first: it is not part of the path a shell should see.
    let path = |p: &Path| {
        let s = p.to_string_lossy().into_owned();
        if cfg!(windows) {
            let s = s.strip_prefix(r"\\?\").unwrap_or(&s);
            s.replace('\\', "/")
        } else {
            s
        }
    };
    let mut words = vec![
        word(&path(&launch.hook)),
        "--vendor".into(),
        agent.name.into(),
        "--project".into(),
        word(project),
        "--root".into(),
        word(&path(&launch.root)),
        "--runtime-dir".into(),
        word(&path(&launch.runtime_dir)),
        "--endpoint".into(),
        word(&launch.endpoint),
        "--capability-file".into(),
        word(&path(&launch.capability)),
    ];
    if event != HookEvent::SessionStart {
        words.extend(["--event".into(), event.flag().into()]);
    }
    words.join(" ")
}

/// Whether `cmd` is a Precept hook for `project` and `event` (any version
/// of the command).
pub(super) fn ours(cmd: &str, project: &str, event: HookEvent) -> bool {
    let first = cmd.split_whitespace().next().unwrap_or("");
    let first = first.trim_matches(|c| c == '\'' || c == '"');
    let first = first
        .strip_suffix(std::env::consts::EXE_SUFFIX)
        .unwrap_or(first);
    let words: Vec<&str> = cmd.split_whitespace().collect();
    let named = words
        .windows(2)
        .find(|w| w[0] == "--event")
        .map_or("session-start", |w| w[1]);
    first.ends_with("precept-hook")
        && words
            .windows(2)
            .any(|w| w[0] == "--project" && w[1].trim_matches(|c| c == '\'' || c == '"') == project)
        && named == event.flag()
}

pub fn config_file(home: &Path, agent: &Agent) -> PathBuf {
    home.join(agent.hook_dir).join(agent.hook_file)
}

fn backup_file(path: &Path, agent: &Agent) -> PathBuf {
    path.with_file_name(format!("{}.precept.bak", agent.hook_file))
}

/// Every command of `event` handlers in `text`, or `None` when the text is not
/// `agent`'s configuration format.
fn commands(agent: &Agent, text: &str, event: HookEvent) -> Option<Vec<String>> {
    match agent.hooks {
        HookFormat::Grouped | HookFormat::Named => json::commands(agent, text, event),
        HookFormat::KimiToml => kimi::commands(text, event),
    }
}

/// `current` (absent: `None`) with `project`'s entry of `event` removed (any
/// version) and, when `enabled`, `cmd` in its place.
fn edit(
    agent: &Agent,
    current: Option<&str>,
    project: &str,
    cmd: &str,
    enabled: bool,
    event: HookEvent,
) -> Result<String, Error> {
    match agent.hooks {
        HookFormat::Grouped | HookFormat::Named => {
            json::edit(agent, current, project, cmd, enabled, event)
        }
        HookFormat::KimiToml => {
            kimi::edit(agent, current.unwrap_or(""), project, cmd, enabled, event)
        }
    }
}

/// One harness's hook state for `project`.
pub fn hook_status(
    home: &Path,
    agent: &'static Agent,
    project: &str,
    expected: &str,
    event: HookEvent,
) -> Result<Value, Error> {
    let current = read_config(&config_file(home, agent))?;
    let parsed = current.as_deref().map(|text| commands(agent, text, event));
    let malformed = matches!(parsed, Some(None));
    let mine: Vec<String> = parsed
        .flatten()
        .unwrap_or_default()
        .into_iter()
        .filter(|c| ours(c, project, event))
        .collect();
    let installed = !mine.is_empty();
    Ok(json!({
        "vendor": agent,
        "event": event,
        "file": format!("~/{}", agent.hook_path()),
        "exists": current.is_some(),
        "sha256": current.as_ref().map(|t| pointer::digest(t.as_bytes())),
        "malformed": malformed,
        "installed": installed,
        "current": mine.len() == 1 && mine[0] == expected,
        "command": expected,
        // What is installed now, and whether its program is gone (a moved
        // or removed installation: the hook can no longer run at all).
        "installed_command": mine.first(),
        "broken": installed && mine.iter().any(|c| !program_exists(c)),
    }))
}

/// Rewrites, in one write of `agent`'s file, each listed Precept entry
/// (project, event, current command) to its current command, if the file
/// still has the previewed digest (`expected`). The previous file is kept as
/// `<file>.precept.bak`. With `strip_mcp`, the same write also removes that
/// client's old user-level MCP entries (Qoder's move to its project-local
/// file), so the file is written and backed up once. Returns the number of
/// entries rewritten and the file's digest afterwards.
pub fn hook_refresh(
    home: &Path,
    agent: &'static Agent,
    entries: &[(String, HookEvent, String)],
    expected: Option<&str>,
    strip_mcp: Option<&'static Agent>,
) -> Result<(usize, Option<String>), Error> {
    let path = config_file(home, agent);
    let current = read_config(&path)?;
    let actual = current.as_ref().map(|t| pointer::digest(t.as_bytes()));
    if actual.as_deref() != expected {
        return Err(Error::Conflict);
    }
    let Some(text) = current else {
        return Ok((0, None));
    };
    let mut next = text.clone();
    for (project, event, cmd) in entries {
        next = edit(agent, Some(&next), project, cmd, true, *event)?;
    }
    if let Some(client) = strip_mcp
        && let Some(stripped) = crate::mcp_config::strip_user_entries(client, &next)?
    {
        next = stripped;
    }
    if next == text {
        return Ok((0, actual));
    }
    write_atomic(&backup_file(&path, agent), &text)?;
    write_atomic(&path, &next)?;
    Ok((entries.len(), Some(pointer::digest(next.as_bytes()))))
}

/// Adds (`enabled`) or removes the Precept entry of `event` for `project`
/// if the file is still the one the status reported (`expected` digest).
/// Every other key and hook is kept in place; the previous file is kept as
/// `<file>.precept.bak`.
pub fn hook_apply(
    home: &Path,
    agent: &'static Agent,
    project: &str,
    cmd: &str,
    enabled: bool,
    expected: Option<&str>,
    event: HookEvent,
) -> Result<Value, Error> {
    let path = config_file(home, agent);
    let current = read_config(&path)?;
    let actual = current.as_ref().map(|t| pointer::digest(t.as_bytes()));
    if actual.as_deref() != expected {
        return Err(Error::Conflict);
    }
    let next = edit(agent, current.as_deref(), project, cmd, enabled, event)?;
    let action = if current.as_deref() == Some(next.as_str()) || (current.is_none() && !enabled) {
        "unchanged"
    } else {
        if let Some(dir) = path.parent()
            && !dir.exists()
        {
            fs::create_dir_all(dir).map_err(|_| Error::Unavailable)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = fs::set_permissions(dir, fs::Permissions::from_mode(0o700));
            }
        }
        if let Some(old) = &current {
            write_atomic(&backup_file(&path, agent), old)?;
        }
        write_atomic(&path, &next)?;
        #[cfg(unix)]
        if current.is_none() {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600));
        }
        if enabled { "added" } else { "removed" }
    };
    let mut out = hook_status(home, agent, project, cmd, event)?;
    out["action"] = json!(action);
    Ok(out)
}

#[cfg(test)]
mod tests;
