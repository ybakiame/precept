//! Integrations Precept writes into a registered repository, only on an
//! explicit Operator action: the AGENTS.md pointer block and the Git exclude
//! block in `.git/info/exclude`. A request names the
//! digest of the file the operator previewed (or none for an absent file); a
//! file that changed since is refused. Writes use a private temporary file and
//! atomic same-directory publication, recheck expected bytes before replacement,
//! and keep the file's mode without serializing unrelated concurrent editors.
use precept_core::{
    git_exclude,
    marked::Malformed,
    pointer,
    repo_fs::{FileRead, Repository},
};
use precept_ipc::Error;
use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

mod kimi;

/// The current file: absent, or its UTF-8 text. Links, directories, special
/// files and oversized files are refused.
fn read(root: &Repository, relative: &str) -> Result<Option<String>, Error> {
    let raw = match root.read_file(Path::new(relative), pointer::MAX_BYTES, pointer::MAX_BYTES) {
        Ok(raw) => raw,
        Err(FileRead::Missing) => return Ok(None),
        Err(FileRead::TooLarge) => return Err(Error::TooLarge),
        Err(_) => return Err(Error::UnsafeRuntime),
    };
    String::from_utf8(raw)
        .map(Some)
        .map_err(|_| Error::InvalidRequest)
}

fn write(
    root: &Repository,
    relative: &str,
    text: &str,
    current: Option<&str>,
) -> Result<(), Error> {
    let mode = root
        .open_file(Path::new(relative))
        .ok()
        .and_then(|file| file.metadata().ok())
        .map(|metadata| metadata.permissions());
    root.write_atomic(
        Path::new(relative),
        text.as_bytes(),
        mode,
        current.map(str::as_bytes),
    )
    .map_err(|error| match error {
        precept_core::repo_fs::OpenError::Conflict => Error::Conflict,
        precept_core::repo_fs::OpenError::Unsafe => Error::UnsafeRuntime,
        _ => Error::Unavailable,
    })
}

fn digest(current: &Option<String>) -> Value {
    current
        .as_ref()
        .map_or(Value::Null, |t| json!(pointer::digest(t.as_bytes())))
}

/// What the pointer looks like now and what applying would do.
pub fn status(root: &Repository) -> Result<Value, Error> {
    let current = read(root, pointer::FILE)?;
    let state = pointer::state(current.as_deref());
    Ok(json!({
        "path": pointer::FILE,
        "exists": current.is_some(),
        "sha256": digest(&current),
        "state": state.ok(),
        "malformed": state.is_err(),
        "block": pointer::block(),
    }))
}

/// Writes `text` over `path` through a new temporary file in the same
/// directory and a rename, keeping the file's mode.
pub(crate) fn write_atomic(path: &Path, text: &str) -> Result<(), Error> {
    let dir = path.parent().ok_or(Error::UnsafeRuntime)?;
    let mut nonce = [0u8; 8];
    getrandom::fill(&mut nonce).map_err(|_| Error::Unavailable)?;
    let name: String = nonce.iter().map(|b| format!("{b:02x}")).collect();
    let file = path
        .file_name()
        .and_then(|f| f.to_str())
        .unwrap_or("file")
        .trim_start_matches('.');
    let temp = dir.join(format!(".{file}.precept-{name}"));
    let mode = fs::metadata(path).ok().map(|m| m.permissions());
    let result = (|| {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)
            .map_err(|_| Error::Unavailable)?;
        file.write_all(text.as_bytes())
            .map_err(|_| Error::Unavailable)?;
        file.sync_all().map_err(|_| Error::Unavailable)?;
        if let Some(mode) = mode {
            fs::set_permissions(&temp, mode).map_err(|_| Error::Unavailable)?;
        }
        fs::rename(&temp, path).map_err(|_| Error::Unavailable)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

/// One kind of Precept-marked block in a repository file.
struct Block {
    file: &'static str,
    upsert: fn(Option<&str>) -> Result<String, Malformed>,
    remove: fn(&str) -> Result<Option<String>, Malformed>,
}

/// Adds (`enabled`) or removes `block`, if the file is still the one the
/// operator previewed (`expected` digest, `None` for absent). Answers the
/// action taken.
fn block_apply(
    root: &Repository,
    block: Block,
    enabled: bool,
    expected: Option<&str>,
) -> Result<&'static str, Error> {
    let current = read(root, block.file)?;
    let actual = current.as_ref().map(|t| pointer::digest(t.as_bytes()));
    if actual.as_deref() != expected {
        return Err(Error::Conflict);
    }
    let malformed = |_: Malformed| Error::InvalidRequest;
    Ok(if enabled {
        let next = (block.upsert)(current.as_deref()).map_err(malformed)?;
        if current.as_deref() == Some(next.as_str()) {
            "unchanged"
        } else {
            write(root, block.file, &next, current.as_deref())?;
            if current.is_some() {
                "updated"
            } else {
                "created"
            }
        }
    } else {
        match current.as_deref() {
            None => "unchanged",
            Some(text) => match (block.remove)(text).map_err(malformed)? {
                None => {
                    root.remove_file(Path::new(block.file))
                        .map_err(|_| Error::Unavailable)?;
                    "deleted"
                }
                Some(next) if next == text => "unchanged",
                Some(next) => {
                    write(root, block.file, &next, current.as_deref())?;
                    "removed"
                }
            },
        }
    })
}

/// Adds (`enabled`) or removes the pointer, if the file is still the one the
/// operator previewed (`expected` digest, `None` for absent).
pub fn apply(root: &Repository, enabled: bool, expected: Option<&str>) -> Result<Value, Error> {
    let block = Block {
        file: pointer::FILE,
        upsert: pointer::upsert,
        remove: pointer::remove,
    };
    let action = block_apply(root, block, enabled, expected)?;
    let mut out = status(root)?;
    out["action"] = json!(action);
    Ok(out)
}

/// Whether this checkout keeps its exclude file inside it (`.git` is a real
/// directory). A linked worktree's lives in the main repository: unsupported.
fn exclude_supported(root: &Repository) -> bool {
    fs::symlink_metadata(root.path().join(".git")).is_ok_and(|m| m.file_type().is_dir())
}

/// The Git exclude block, and how Git treats each machine-local file it
/// covers (`tracked`, `ignored`, `not_ignored`, or null when Git cannot say).
pub fn exclude_status(root: &Repository) -> Result<Value, Error> {
    let supported = exclude_supported(root);
    let current = if supported {
        read(root, git_exclude::FILE)?
    } else {
        None
    };
    let state = git_exclude::state(current.as_deref());
    let files: Vec<Value> = git_exclude::PATHS
        .iter()
        .map(|path| {
            json!({
                "path": path,
                "git": crate::worktree::local_file_git_state(root.path(), path),
            })
        })
        .collect();
    Ok(json!({
        "path": git_exclude::FILE,
        "supported": supported,
        "exists": current.is_some(),
        "sha256": digest(&current),
        "state": state.ok(),
        "malformed": state.is_err(),
        "block": git_exclude::block(),
        "files": files,
    }))
}

/// Adds (`enabled`) or removes the exclude block, as `apply` does the pointer.
pub fn exclude_apply(
    root: &Repository,
    enabled: bool,
    expected: Option<&str>,
) -> Result<Value, Error> {
    if !exclude_supported(root) {
        return Err(Error::InvalidRequest);
    }
    let block = Block {
        file: git_exclude::FILE,
        upsert: git_exclude::upsert,
        remove: git_exclude::remove,
    };
    let action = block_apply(root, block, enabled, expected)?;
    let mut out = exclude_status(root)?;
    out["action"] = json!(action);
    Ok(out)
}

// ---- Session-start hooks in the agents' own configuration ----------------

/// A harness whose session-start hook Precept can add to its user config.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Vendor {
    /// Claude Code: `~/.claude/settings.json`.
    Claude,
    /// Codex: `~/.codex/hooks.json` (Codex asks to approve a new hook once).
    Codex,
    /// Kimi Code: `~/.kimi-code/config.toml`, an array of `[[hooks]]` tables.
    Kimi,
    /// Antigravity: `~/.gemini/config/hooks.json`, whose top-level keys name
    /// hooks; Precept owns the one named `precept-<project>`.
    Antigravity,
    /// Qoder: `~/.qoder/settings.json`, Claude Code's hook shape. Its MCP entry
    /// is project-local in `.qoder/settings.local.json`.
    Qoder,
    /// Qoder CN: `~/.qoder-cn/settings.json`, the same hook shape as Qoder and
    /// the same project-local MCP file.
    QoderCn,
    /// WorkBuddy: `~/.workbuddy/settings.json`, Claude Code's hook shape.
    /// Its MCP entry lives in `~/.workbuddy/mcp.json`.
    #[serde(rename = "workbuddy")]
    WorkBuddy,
    /// WorkBuddy AI (international): `~/.workbuddy-ai/settings.json`, the same
    /// shape in its own data root; MCP in `~/.workbuddy-ai/mcp.json`.
    #[serde(rename = "workbuddy_ai")]
    WorkBuddyAi,
    /// CodeBuddy: `~/.codebuddy/settings.json`, Claude Code's hook shape.
    /// Its CN and international editions share this root; MCP lives in
    /// `~/.codebuddy/mcp.json`.
    #[serde(rename = "codebuddy")]
    CodeBuddy,
}
impl Vendor {
    pub const ALL: [Vendor; 9] = [
        Vendor::Claude,
        Vendor::Codex,
        Vendor::Kimi,
        Vendor::Antigravity,
        Vendor::Qoder,
        Vendor::QoderCn,
        Vendor::WorkBuddy,
        Vendor::WorkBuddyAi,
        Vendor::CodeBuddy,
    ];
    /// The harnesses that read Claude Code's full hook shape, including the
    /// post-read warning and the pre-compaction reminder.
    pub const CLAUDE_SHAPED: [Vendor; 6] = [
        Vendor::Claude,
        Vendor::Qoder,
        Vendor::QoderCn,
        Vendor::WorkBuddy,
        Vendor::WorkBuddyAi,
        Vendor::CodeBuddy,
    ];
    fn file(self) -> (&'static str, &'static str) {
        match self {
            Vendor::Claude => (".claude", "settings.json"),
            Vendor::Codex => (".codex", "hooks.json"),
            Vendor::Kimi => (".kimi-code", "config.toml"),
            Vendor::Antigravity => (".gemini/config", "hooks.json"),
            Vendor::Qoder => (".qoder", "settings.json"),
            Vendor::QoderCn => (".qoder-cn", "settings.json"),
            Vendor::WorkBuddy => (".workbuddy", "settings.json"),
            Vendor::WorkBuddyAi => (".workbuddy-ai", "settings.json"),
            Vendor::CodeBuddy => (".codebuddy", "settings.json"),
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Vendor::Claude => "claude",
            Vendor::Codex => "codex",
            Vendor::Kimi => "kimi",
            Vendor::Antigravity => "antigravity",
            Vendor::Qoder => "qoder",
            Vendor::QoderCn => "qoder_cn",
            Vendor::WorkBuddy => "workbuddy",
            Vendor::WorkBuddyAi => "workbuddy_ai",
            Vendor::CodeBuddy => "codebuddy",
        }
    }
}

/// Which harness hook an entry answers: the session-start briefing, or the
/// pre-tool gate (`--event pre-tool`, only for the tools the gate judges).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum HookEvent {
    #[default]
    SessionStart,
    PreTool,
    /// After a file read: warn when committed claims about it fail (the
    /// Claude-shaped harnesses; other harnesses document no read hook that
    /// passes context).
    PostRead,
    /// Before the harness compacts the conversation: remind the agent to
    /// keep its work session current (the Claude-shaped harnesses).
    PreCompact,
}
impl HookEvent {
    /// The event's key in `vendor`'s configuration.
    fn key(self, vendor: Vendor) -> &'static str {
        match (self, vendor) {
            (Self::SessionStart, _) => "SessionStart",
            (Self::PreTool, _) => "PreToolUse",
            (Self::PostRead, _) => "PostToolUse",
            (Self::PreCompact, _) => "PreCompact",
        }
    }
    /// The tool matcher a pre-tool entry carries: shell commands and file
    /// writes, in each harness's tool names.
    fn matcher(self, vendor: Vendor) -> Option<&'static str> {
        match (self, vendor) {
            (Self::SessionStart, _) => None,
            (
                Self::PreTool,
                Vendor::Claude
                | Vendor::Kimi
                | Vendor::WorkBuddy
                | Vendor::WorkBuddyAi
                | Vendor::CodeBuddy,
            ) => Some("Bash|Write|Edit|MultiEdit|NotebookEdit"),
            (Self::PreTool, Vendor::Codex) => Some("Bash|apply_patch"),
            (Self::PreTool, Vendor::Antigravity) => Some(
                "run_command|write_file|edit_file|write_to_file|replace_file_content|multi_replace_file_content",
            ),
            (Self::PreTool, Vendor::Qoder | Vendor::QoderCn) => {
                Some("Bash|Write|Edit|NotebookEdit")
            }
            (Self::PostRead, _) => Some("Read"),
            (Self::PreCompact, _) => None,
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

/// The exact command written for `vendor`, `project` and `event`.
pub fn command(launch: &HookLaunch, vendor: Vendor, project: &str, event: HookEvent) -> String {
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
        vendor.name().into(),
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
    match event {
        HookEvent::SessionStart => {}
        HookEvent::PreTool => words.extend(["--event".into(), "pre-tool".into()]),
        HookEvent::PostRead => words.extend(["--event".into(), "post-read".into()]),
        HookEvent::PreCompact => words.extend(["--event".into(), "pre-compact".into()]),
    }
    words.join(" ")
}

/// Whether `cmd` is a Precept hook for `project` and `event` (any version
/// of the command).
fn ours(cmd: &str, project: &str, event: HookEvent) -> bool {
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
    let wanted = match event {
        HookEvent::SessionStart => "session-start",
        HookEvent::PreTool => "pre-tool",
        HookEvent::PostRead => "post-read",
        HookEvent::PreCompact => "pre-compact",
    };
    first.ends_with("precept-hook")
        && words
            .windows(2)
            .any(|w| w[0] == "--project" && w[1].trim_matches(|c| c == '\'' || c == '"') == project)
        && named == wanted
}

pub(crate) fn config_file(home: &Path, vendor: Vendor) -> PathBuf {
    let (dir, file) = vendor.file();
    home.join(dir).join(file)
}

/// The commands of `event` handlers in a Claude-shaped hooks object.
fn grouped_commands(config: &crate::ojson::J, vendor: Vendor, event: HookEvent) -> Vec<String> {
    use crate::ojson::J;
    let Some(J::Arr(groups)) = config.get("hooks").and_then(|h| h.get(event.key(vendor))) else {
        return vec![];
    };
    groups
        .iter()
        .filter_map(|g| match g.get("hooks") {
            Some(J::Arr(hs)) => Some(hs),
            _ => None,
        })
        .flatten()
        .filter_map(|h| h.get("command").and_then(|c| c.as_str()).map(str::to_owned))
        .collect()
}

/// The commands of `event` handlers in Antigravity's named hooks: each
/// top-level value's event list holds handlers directly (`SessionStart`) or,
/// as tool events do, groups with `hooks` (`PreToolUse`).
fn named_commands(config: &crate::ojson::J, event: HookEvent) -> Vec<String> {
    use crate::ojson::J;
    let J::Obj(entries) = config else {
        return vec![];
    };
    let mut out = Vec::new();
    for (_, hook) in entries {
        let Some(J::Arr(items)) = hook.get(event.key(Vendor::Antigravity)) else {
            continue;
        };
        for item in items {
            if let Some(c) = item.get("command").and_then(J::as_str) {
                out.push(c.to_owned());
            }
            if let Some(J::Arr(hs)) = item.get("hooks") {
                out.extend(
                    hs.iter()
                        .filter_map(|h| h.get("command").and_then(J::as_str).map(str::to_owned)),
                );
            }
        }
    }
    out
}

/// Removes `project`'s Precept handlers of `event` from Antigravity's named
/// hooks (any version, under any name), drops what that empties, then adds
/// the handler to Precept's own named hook (`precept-<project>`) when `enabled`.
fn edit_named(
    config: &mut crate::ojson::J,
    project: &str,
    cmd: &str,
    enabled: bool,
    event: HookEvent,
) -> Result<(), Error> {
    use crate::ojson::J;
    let mine = |h: &J| {
        h.get("command")
            .and_then(J::as_str)
            .is_some_and(|c| ours(c, project, event))
    };
    let name = format!("precept-{project}");
    let key = event.key(Vendor::Antigravity);
    let J::Obj(entries) = config else {
        return Err(Error::InvalidRequest);
    };
    for (_, hook) in entries.iter_mut() {
        let J::Obj(events) = hook else {
            continue;
        };
        let Some((_, J::Arr(items))) = events.iter_mut().find(|(k, _)| k == key) else {
            continue;
        };
        let before = items.len();
        let mut touched = false;
        items.retain(|i| !mine(i));
        for i in items.iter_mut() {
            if let J::Obj(fields) = i
                && let Some((_, J::Arr(hs))) = fields.iter_mut().find(|(k, _)| k == "hooks")
            {
                let n = hs.len();
                hs.retain(|h| !mine(h));
                touched |= hs.len() != n;
            }
        }
        if touched {
            items.retain(|i| !matches!(i.get("hooks"), Some(J::Arr(hs)) if hs.is_empty()));
        }
        if (touched || items.len() != before) && items.is_empty() {
            events.retain(|(k, _)| k != key);
        }
    }
    entries.retain(|(_, hook)| !matches!(hook, J::Obj(events) if events.is_empty()));
    if enabled {
        let handler = J::Obj(vec![
            ("type".into(), J::str("command")),
            ("command".into(), J::str(cmd)),
            ("timeout".into(), J::Num(10.into())),
        ]);
        let item = match event.matcher(Vendor::Antigravity) {
            Some(m) => J::Obj(vec![
                ("matcher".into(), J::str(m)),
                ("hooks".into(), J::Arr(vec![handler])),
            ]),
            None => handler,
        };
        let entry = config
            .entry(&name, J::Obj(vec![]))
            .ok_or(Error::InvalidRequest)?;
        if !matches!(entry, J::Obj(_)) {
            return Err(Error::InvalidRequest);
        }
        let items = entry
            .entry(key, J::Arr(vec![]))
            .ok_or(Error::InvalidRequest)?;
        let J::Arr(list) = items else {
            return Err(Error::InvalidRequest);
        };
        list.push(item);
    }
    Ok(())
}

/// One harness's hook state for `project`.
pub fn hook_status(
    home: &Path,
    vendor: Vendor,
    project: &str,
    expected: &str,
    event: HookEvent,
) -> Result<Value, Error> {
    if vendor == Vendor::Kimi {
        return kimi::status(home, project, expected, event);
    }
    let (dir, file) = vendor.file();
    let current = read_config(&config_file(home, vendor))?;
    let parsed = current.as_deref().map(|t| {
        if t.trim().is_empty() {
            Some(crate::ojson::J::Obj(vec![]))
        } else {
            crate::ojson::parse(t)
        }
    });
    let malformed = match &parsed {
        Some(None) => true,
        Some(Some(j)) => !matches!(j, crate::ojson::J::Obj(_)),
        None => false,
    };
    let commands = parsed
        .flatten()
        .map(|j| match vendor {
            Vendor::Antigravity => named_commands(&j, event),
            _ => grouped_commands(&j, vendor, event),
        })
        .unwrap_or_default();
    let mine: Vec<&String> = commands
        .iter()
        .filter(|c| ours(c, project, event))
        .collect();
    let installed = !mine.is_empty();
    Ok(json!({
        "vendor": vendor,
        "event": event,
        "file": format!("~/{dir}/{file}"),
        "exists": current.is_some(),
        "sha256": digest(&current),
        "malformed": malformed,
        "installed": installed,
        "current": mine.len() == 1 && mine[0] == expected,
        "command": expected,
        // What is installed now, and whether its program is gone (a moved
        // or removed installation: the hook can no longer run at all).
        "installed_command": mine.first().map(|c| c.as_str()),
        "broken": installed && mine.iter().any(|c| !program_exists(c)),
    }))
}

/// Whether the program a command line starts (its first word, unquoted)
/// exists as a file.
pub(crate) fn program_exists(command: &str) -> bool {
    let first = match command.chars().next() {
        Some(q @ ('\'' | '"')) => command[1..].split(q).next().unwrap_or(""),
        _ => command.split_whitespace().next().unwrap_or(""),
    };
    !first.is_empty() && Path::new(first).is_file()
}

/// Rewrites, in one write of `vendor`'s file, each listed Precept entry
/// (project, event, current command) to its current command, if the file
/// still has the previewed digest (`expected`). The previous file is kept as
/// `<file>.precept.bak`. With `strip_mcp`, the same write also removes that
/// client's old user-level MCP entries (Qoder's move to its project-local
/// file), so the file is written and backed up once. Returns the number of
/// entries rewritten and the file's digest afterwards.
pub fn hook_refresh(
    home: &Path,
    vendor: Vendor,
    entries: &[(String, HookEvent, String)],
    expected: Option<&str>,
    strip_mcp: Option<crate::mcp_config::Client>,
) -> Result<(usize, Option<String>), Error> {
    use crate::ojson::J;
    let path = config_file(home, vendor);
    let current = read_config(&path)?;
    let actual = current.as_ref().map(|t| pointer::digest(t.as_bytes()));
    if actual.as_deref() != expected {
        return Err(Error::Conflict);
    }
    let Some(text) = current else {
        return Ok((0, None));
    };
    let mut next = if vendor == Vendor::Kimi {
        let mut next = text.clone();
        for (project, event, cmd) in entries {
            next = kimi::edit(&next, project, cmd, true, *event)?;
        }
        next
    } else {
        let mut config = crate::ojson::parse(&text).ok_or(Error::InvalidRequest)?;
        if !matches!(config, J::Obj(_)) {
            return Err(Error::InvalidRequest);
        }
        for (project, event, cmd) in entries {
            match vendor {
                Vendor::Antigravity => edit_named(&mut config, project, cmd, true, *event)?,
                _ => edit_grouped(&mut config, vendor, project, cmd, true, *event)?,
            }
        }
        crate::ojson::pretty(&config)
    };
    if let Some(client) = strip_mcp
        && let Some(stripped) = crate::mcp_config::strip_user_entries(client, &next)?
    {
        next = stripped;
    }
    if next == text {
        return Ok((0, actual));
    }
    let backup = path.with_file_name(format!("{}.precept.bak", vendor.file().1));
    write_atomic(&backup, &text)?;
    write_atomic(&path, &next)?;
    Ok((entries.len(), Some(pointer::digest(next.as_bytes()))))
}

/// A config file Precept may edit: absent, or bounded UTF-8 in a regular file.
pub(crate) fn read_config(path: &Path) -> Result<Option<String>, Error> {
    let meta = match fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(Error::Unavailable),
    };
    if !meta.file_type().is_file() {
        return Err(Error::UnsafeRuntime);
    }
    if meta.len() > pointer::MAX_BYTES as u64 {
        return Err(Error::TooLarge);
    }
    let raw = fs::read(path).map_err(|_| Error::Unavailable)?;
    String::from_utf8(raw)
        .map(Some)
        .map_err(|_| Error::InvalidRequest)
}

/// The grouped `hooks.<Event>` shape Claude Code, Codex, Qoder, WorkBuddy,
/// WorkBuddy AI and CodeBuddy share: groups of handlers (a tool event's group
/// names its matcher).
fn edit_grouped(
    config: &mut crate::ojson::J,
    vendor: Vendor,
    project: &str,
    cmd: &str,
    enabled: bool,
    event: HookEvent,
) -> Result<(), Error> {
    use crate::ojson::J;
    let hooks = config
        .entry("hooks", J::Obj(vec![]))
        .ok_or(Error::InvalidRequest)?;
    if !matches!(hooks, J::Obj(_)) {
        return Err(Error::InvalidRequest);
    }
    let start = hooks
        .entry(event.key(vendor), J::Arr(vec![]))
        .ok_or(Error::InvalidRequest)?;
    let J::Arr(groups) = start else {
        return Err(Error::InvalidRequest);
    };
    // Drop this project's Precept handlers (any version), then empty groups.
    for g in groups.iter_mut() {
        if let J::Obj(fields) = g
            && let Some((_, J::Arr(hs))) = fields.iter_mut().find(|(k, _)| k == "hooks")
        {
            hs.retain(|h| {
                !h.get("command")
                    .and_then(J::as_str)
                    .is_some_and(|c| ours(c, project, event))
            });
        }
    }
    groups.retain(|g| !matches!(g.get("hooks"), Some(J::Arr(hs)) if hs.is_empty()));
    if enabled {
        let mut group = vec![];
        if let Some(m) = event.matcher(vendor) {
            group.push(("matcher".into(), J::str(m)));
        }
        group.push((
            "hooks".into(),
            J::Arr(vec![J::Obj(vec![
                ("type".into(), J::str("command")),
                ("command".into(), J::str(cmd)),
                ("timeout".into(), J::Num(10.into())),
            ])]),
        ));
        groups.push(J::Obj(group));
    }
    if groups.is_empty() {
        hooks.remove(event.key(vendor));
    }
    Ok(())
}

/// Adds (`enabled`) or removes the Precept entry of `event` for `project`
/// if the file is still the one the status reported (`expected` digest).
/// Every other key and hook is kept in place; the previous file is kept as
/// `<file>.precept.bak`.
pub fn hook_apply(
    home: &Path,
    vendor: Vendor,
    project: &str,
    cmd: &str,
    enabled: bool,
    expected: Option<&str>,
    event: HookEvent,
) -> Result<Value, Error> {
    use crate::ojson::J;
    let path = config_file(home, vendor);
    let current = read_config(&path)?;
    let actual = current.as_ref().map(|t| pointer::digest(t.as_bytes()));
    if actual.as_deref() != expected {
        return Err(Error::Conflict);
    }
    let next = if vendor == Vendor::Kimi {
        kimi::edit(
            current.as_deref().unwrap_or(""),
            project,
            cmd,
            enabled,
            event,
        )?
    } else {
        let mut config = match current.as_deref() {
            None => J::Obj(vec![]),
            Some(t) if t.trim().is_empty() => J::Obj(vec![]),
            Some(t) => crate::ojson::parse(t).ok_or(Error::InvalidRequest)?,
        };
        if !matches!(config, J::Obj(_)) {
            return Err(Error::InvalidRequest);
        }
        match vendor {
            Vendor::Antigravity => edit_named(&mut config, project, cmd, enabled, event)?,
            _ => edit_grouped(&mut config, vendor, project, cmd, enabled, event)?,
        }
        crate::ojson::pretty(&config)
    };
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
            let backup = path.with_file_name(format!("{}.precept.bak", vendor.file().1));
            write_atomic(&backup, old)?;
        }
        write_atomic(&path, &next)?;
        #[cfg(unix)]
        if current.is_none() {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600));
        }
        if enabled { "added" } else { "removed" }
    };
    let mut out = hook_status(home, vendor, project, cmd, event)?;
    out["action"] = json!(action);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn previewed_digest_guards_every_write_and_links_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let repository = Repository::open(root).unwrap();
        let s = status(&repository).unwrap();
        assert_eq!(s["state"], "absent");
        assert_eq!(s["sha256"], Value::Null);
        let created = apply(&repository, true, None).unwrap();
        assert_eq!(created["action"], "created");
        assert_eq!(created["state"], "current");
        let digest = created["sha256"].as_str().unwrap().to_owned();
        assert_eq!(apply(&repository, true, None), Err(Error::Conflict));
        assert_eq!(
            apply(&repository, true, Some(&digest)).unwrap()["action"],
            "unchanged"
        );
        let removed = apply(&repository, false, Some(&digest)).unwrap();
        assert_eq!(removed["action"], "deleted");
        assert!(!root.join("AGENTS.md").exists());

        fs::write(root.join("AGENTS.md"), "# Rules\n").unwrap();
        let d = pointer::digest(b"# Rules\n");
        let added = apply(&repository, true, Some(&d)).unwrap();
        assert_eq!(added["action"], "updated");
        let text = fs::read_to_string(root.join("AGENTS.md")).unwrap();
        assert!(text.starts_with("# Rules\n\n<!-- precept:begin v1 -->"));
        let d = added["sha256"].as_str().unwrap().to_owned();
        assert_eq!(
            apply(&repository, false, Some(&d)).unwrap()["action"],
            "removed"
        );
        assert_eq!(
            fs::read_to_string(root.join("AGENTS.md")).unwrap(),
            "# Rules\n"
        );
        assert!(
            fs::read_dir(root).unwrap().count() == 1,
            "no temporary file left"
        );

        #[cfg(unix)]
        {
            fs::remove_file(root.join("AGENTS.md")).unwrap();
            std::os::unix::fs::symlink("/etc/hostname", root.join("AGENTS.md")).unwrap();
            assert_eq!(status(&repository), Err(Error::UnsafeRuntime));
            assert_eq!(apply(&repository, true, None), Err(Error::UnsafeRuntime));
        }
    }

    fn launch(root: &Path) -> HookLaunch {
        HookLaunch {
            hook: "/usr/bin/precept-hook".into(),
            runtime_dir: "/run/x".into(),
            endpoint: "/run/x/control.sock".into(),
            capability: "/run/x/agent-alpha.cap".into(),
            root: root.into(),
        }
    }

    #[test]
    fn hooks_keep_other_settings_and_hooks_in_place_and_are_reversible() {
        let home = tempfile::tempdir().unwrap();
        let home = home.path();
        let cmd = command(
            &launch(Path::new("/home/u/my repo")),
            Vendor::Claude,
            "alpha",
            HookEvent::SessionStart,
        );
        assert!(cmd.starts_with(&format!(
            "/usr/bin/precept-hook --vendor claude --project alpha --root {}",
            word("/home/u/my repo")
        )));
        let s = hook_status(home, Vendor::Claude, "alpha", &cmd, HookEvent::SessionStart).unwrap();
        assert_eq!(s["installed"], false);
        assert_eq!(s["file"], "~/.claude/settings.json");
        // Absent file: created owner-only with just our entry.
        let added = hook_apply(
            home,
            Vendor::Claude,
            "alpha",
            &cmd,
            true,
            None,
            HookEvent::SessionStart,
        )
        .unwrap();
        assert_eq!(added["action"], "added");
        assert_eq!(added["current"], true);
        let file = home.join(".claude/settings.json");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(&file).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        let d = added["sha256"].as_str().unwrap().to_owned();
        assert_eq!(
            hook_apply(
                home,
                Vendor::Claude,
                "alpha",
                &cmd,
                true,
                Some(&d),
                HookEvent::SessionStart
            )
            .unwrap()["action"],
            "unchanged"
        );
        // An existing file: other keys, order and hooks stay.
        let theirs = "{\n  \"model\": \"opus\",\n  \"hooks\": {\n    \"SessionStart\": [{\"matcher\": \"startup\", \"hooks\": [{\"type\": \"command\", \"command\": \"echo hi\"}]}],\n    \"Stop\": []\n  },\n  \"theme\": \"dark\"\n}\n";
        fs::write(&file, theirs).unwrap();
        let d = pointer::digest(theirs.as_bytes());
        assert_eq!(
            hook_apply(
                home,
                Vendor::Claude,
                "alpha",
                &cmd,
                true,
                Some("0".repeat(64).as_str()),
                HookEvent::SessionStart
            ),
            Err(Error::Conflict)
        );
        let added = hook_apply(
            home,
            Vendor::Claude,
            "alpha",
            &cmd,
            true,
            Some(&d),
            HookEvent::SessionStart,
        )
        .unwrap();
        let text = fs::read_to_string(&file).unwrap();
        assert!(text.find("model").unwrap() < text.find("hooks").unwrap());
        assert!(text.find("hooks").unwrap() < text.find("theme").unwrap());
        assert!(text.contains("echo hi") && text.contains("\"Stop\""));
        assert_eq!(
            fs::read_to_string(home.join(".claude/settings.json.precept.bak")).unwrap(),
            theirs
        );
        // Another project's entry stays when alpha is removed.
        let beta = command(
            &launch(Path::new("/b")),
            Vendor::Claude,
            "beta",
            HookEvent::SessionStart,
        );
        let d = added["sha256"].as_str().unwrap().to_owned();
        let both = hook_apply(
            home,
            Vendor::Claude,
            "beta",
            &beta,
            true,
            Some(&d),
            HookEvent::SessionStart,
        )
        .unwrap();
        let d = both["sha256"].as_str().unwrap().to_owned();
        let removed = hook_apply(
            home,
            Vendor::Claude,
            "alpha",
            &cmd,
            false,
            Some(&d),
            HookEvent::SessionStart,
        )
        .unwrap();
        assert_eq!(removed["installed"], false);
        let text = fs::read_to_string(&file).unwrap();
        assert!(text.contains("--project beta") && !text.contains("--project alpha"));
        assert!(text.contains("echo hi"));
        // Not JSON: refused, untouched.
        fs::write(home.join(".codex"), "").ok();
        fs::create_dir_all(home.join(".codex2")).unwrap();
        let codex = home.join(".codex");
        let _ = fs::remove_file(&codex);
        fs::create_dir_all(&codex).unwrap();
        fs::write(codex.join("hooks.json"), "{nope").unwrap();
        let s = hook_status(home, Vendor::Codex, "alpha", &cmd, HookEvent::SessionStart).unwrap();
        assert_eq!(s["malformed"], true);
        let d = s["sha256"].as_str().unwrap().to_owned();
        assert_eq!(
            hook_apply(
                home,
                Vendor::Codex,
                "alpha",
                &cmd,
                true,
                Some(&d),
                HookEvent::SessionStart
            ),
            Err(Error::InvalidRequest)
        );
        assert_eq!(
            fs::read_to_string(codex.join("hooks.json")).unwrap(),
            "{nope"
        );
    }

    #[test]
    fn gate_entries_sit_beside_session_start_and_leave_independently() {
        for vendor in Vendor::ALL {
            let dir = tempfile::tempdir().unwrap();
            let home = dir.path();
            let l = launch(Path::new("/r"));
            let start = command(&l, vendor, "alpha", HookEvent::SessionStart);
            let gate = command(&l, vendor, "alpha", HookEvent::PreTool);
            assert!(gate.ends_with("--event pre-tool"));
            let digest = |e| {
                hook_status(home, vendor, "alpha", "", e).unwrap()["sha256"]
                    .as_str()
                    .map(str::to_owned)
            };
            hook_apply(
                home,
                vendor,
                "alpha",
                &start,
                true,
                None,
                HookEvent::SessionStart,
            )
            .unwrap();
            let d = digest(HookEvent::SessionStart);
            let added = hook_apply(
                home,
                vendor,
                "alpha",
                &gate,
                true,
                d.as_deref(),
                HookEvent::PreTool,
            )
            .unwrap();
            assert_eq!(added["installed"], true, "{vendor:?}");
            assert_eq!(added["current"], true);
            let raw = fs::read_to_string(config_file(home, vendor)).unwrap();
            assert!(
                raw.contains(HookEvent::PreTool.key(vendor))
                    && raw.contains(HookEvent::SessionStart.key(vendor))
            );
            if let Some(matcher) = HookEvent::PreTool.matcher(vendor) {
                assert!(raw.contains(matcher), "{vendor:?}");
            }
            let start_status =
                hook_status(home, vendor, "alpha", &start, HookEvent::SessionStart).unwrap();
            assert_eq!(start_status["current"], true, "{vendor:?}");
            // Removing the gate keeps the briefing.
            let d = digest(HookEvent::PreTool);
            hook_apply(
                home,
                vendor,
                "alpha",
                &gate,
                false,
                d.as_deref(),
                HookEvent::PreTool,
            )
            .unwrap();
            let raw = fs::read_to_string(config_file(home, vendor)).unwrap();
            assert!(!raw.contains(HookEvent::PreTool.key(vendor)), "{vendor:?}");
            assert!(!raw.contains("pre-tool"));
            assert_eq!(
                hook_status(home, vendor, "alpha", &start, HookEvent::SessionStart).unwrap()["current"],
                true
            );
        }
    }

    #[test]
    fn workbuddy_and_codebuddy_vendors_use_their_own_data_roots_and_claude_shape() {
        for (vendor, dir_name, name) in [
            (Vendor::WorkBuddy, ".workbuddy", "workbuddy"),
            (Vendor::WorkBuddyAi, ".workbuddy-ai", "workbuddy_ai"),
            (Vendor::CodeBuddy, ".codebuddy", "codebuddy"),
        ] {
            assert_eq!(vendor.name(), name);
            assert_eq!(serde_json::to_value(vendor).unwrap(), json!(name));
            assert_eq!(vendor.file(), (dir_name, "settings.json"));
            assert!(Vendor::CLAUDE_SHAPED.contains(&vendor));
            assert_eq!(
                HookEvent::PreTool.matcher(vendor),
                Some("Bash|Write|Edit|MultiEdit|NotebookEdit")
            );
            let dir = tempfile::tempdir().unwrap();
            let home = dir.path();
            let file = config_file(home, vendor);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(
                &file,
                r#"{"theme":"dark","hooks":{"SessionStart":[{"hooks":[{"type":"command","command":"echo other"}]}]}}"#,
            )
            .unwrap();
            let l = launch(Path::new("/r"));
            for event in [
                HookEvent::SessionStart,
                HookEvent::PreTool,
                HookEvent::PostRead,
                HookEvent::PreCompact,
            ] {
                let cmd = command(&l, vendor, "alpha", event);
                let d = hook_status(home, vendor, "alpha", &cmd, event).unwrap()["sha256"]
                    .as_str()
                    .map(str::to_owned);
                let on =
                    hook_apply(home, vendor, "alpha", &cmd, true, d.as_deref(), event).unwrap();
                assert_eq!(on["installed"], true, "{name} {event:?}");
                assert_eq!(on["file"], format!("~/{dir_name}/settings.json"));
            }
            let text = fs::read_to_string(&file).unwrap();
            let v: Value = serde_json::from_str(&text).unwrap();
            assert_eq!(v["theme"], "dark");
            assert_eq!(
                v["hooks"]["SessionStart"][0]["hooks"][0]["command"],
                "echo other"
            );
            for key in ["SessionStart", "PreToolUse", "PostToolUse", "PreCompact"] {
                assert!(v["hooks"][key].is_array(), "{name} {key}");
            }
            assert!(text.contains(&format!("--vendor {name} --project alpha")));
            assert!(
                home.join(format!("{dir_name}/settings.json.precept.bak"))
                    .exists()
            );
        }
    }

    #[test]
    fn antigravity_named_hooks_keep_other_hooks_and_separate_events() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path();
        let gemini = home.join(".gemini/config");
        fs::create_dir_all(&gemini).unwrap();
        let file = gemini.join("hooks.json");
        let theirs = "{\n  \"other-tool\": {\n    \"SessionStart\": [{\"type\": \"command\", \"command\": \"echo other\"}]\n  }\n}\n";
        fs::write(&file, theirs).unwrap();
        let l = launch(Path::new("/r"));
        let start = command(&l, Vendor::Antigravity, "alpha", HookEvent::SessionStart);
        let gate = command(&l, Vendor::Antigravity, "alpha", HookEvent::PreTool);
        let d = hook_status(
            home,
            Vendor::Antigravity,
            "alpha",
            &start,
            HookEvent::SessionStart,
        )
        .unwrap()["sha256"]
            .as_str()
            .map(str::to_owned);
        let s1 = hook_apply(
            home,
            Vendor::Antigravity,
            "alpha",
            &start,
            true,
            d.as_deref(),
            HookEvent::SessionStart,
        )
        .unwrap();
        assert_eq!(s1["action"], "added");
        assert_eq!(s1["current"], true);
        let s2 = hook_apply(
            home,
            Vendor::Antigravity,
            "alpha",
            &gate,
            true,
            s1["sha256"].as_str(),
            HookEvent::PreTool,
        )
        .unwrap();
        assert_eq!(s2["action"], "added");
        assert_eq!(s2["current"], true);
        let parsed: Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(
            parsed["other-tool"]["SessionStart"][0]["command"],
            "echo other"
        );
        assert_eq!(parsed["precept-alpha"]["SessionStart"][0]["command"], start);
        assert_eq!(
            parsed["precept-alpha"]["PreToolUse"][0]["matcher"],
            HookEvent::PreTool.matcher(Vendor::Antigravity).unwrap()
        );
        assert_eq!(
            parsed["precept-alpha"]["PreToolUse"][0]["hooks"][0]["command"],
            gate
        );
        assert!(gemini.join("hooks.json.precept.bak").exists());
        // Refresh rewrites outdated command to the current command.
        let stale_start = start.replacen("/usr/bin/precept-hook", "/old/bin/precept-hook", 1);
        let stale_text = fs::read_to_string(&file)
            .unwrap()
            .replace(&start, &stale_start);
        fs::write(&file, &stale_text).unwrap();
        let stale_sha = pointer::digest(stale_text.as_bytes());
        let refreshed = hook_refresh(
            home,
            Vendor::Antigravity,
            &[("alpha".into(), HookEvent::SessionStart, start.clone())],
            Some(&stale_sha),
            None,
        )
        .unwrap();
        assert_eq!(refreshed.0, 1);
        let after_refresh = hook_status(
            home,
            Vendor::Antigravity,
            "alpha",
            &start,
            HookEvent::SessionStart,
        )
        .unwrap();
        assert_eq!(after_refresh["current"], true);
        // Remove SessionStart keeps PreToolUse; remove PreToolUse cleans precept-alpha.
        let s3 = hook_apply(
            home,
            Vendor::Antigravity,
            "alpha",
            &start,
            false,
            after_refresh["sha256"].as_str(),
            HookEvent::SessionStart,
        )
        .unwrap();
        assert_eq!(s3["installed"], false);
        let parsed: Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
        assert!(parsed["precept-alpha"].get("SessionStart").is_none());
        assert!(parsed["precept-alpha"].get("PreToolUse").is_some());
        let s4 = hook_apply(
            home,
            Vendor::Antigravity,
            "alpha",
            &gate,
            false,
            s3["sha256"].as_str(),
            HookEvent::PreTool,
        )
        .unwrap();
        assert_eq!(s4["installed"], false);
        let parsed: Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
        assert!(parsed.get("precept-alpha").is_none());
        assert_eq!(
            parsed["other-tool"]["SessionStart"][0]["command"],
            "echo other"
        );
    }
}
