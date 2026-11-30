//! MCP server entries in the agents' own configuration, switched by the
//! operator: one `precept` entry per client (it serves whichever registered
//! project the session's folder is in), nothing else touched except older
//! per-project `precept-<name>` entries of `precept-mcp`, which a switch
//! removes. Qoder and Qoder CN share a project-local entry with an explicit
//! `cwd`; their old user-level entries are removed separately.
//! Like the hooks, a change names the digest of the file the operator saw; a
//! file that changed since is refused. The previous file is kept as
//! `<file>.precept.bak` and writes are atomic. Codex's TOML is edited as text
//! (only Precept's own table goes or comes) and checked by parsing the result.
use crate::integration::{read_config, write_atomic};
use crate::ojson::{self, J};
use precept_core::{
    pointer,
    repo_fs::{FileRead, Repository},
};
use precept_ipc::Error;
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs, path::Path};

/// An MCP client whose user configuration Precept can add its server to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Client {
    /// Claude Code: `~/.claude.json`, `mcpServers` (user scope).
    Claude,
    /// Codex: `~/.codex/config.toml`, `[mcp_servers.<name>]`.
    Codex,
    /// Kimi Code: `~/.kimi-code/mcp.json`, `mcpServers`.
    Kimi,
    /// Antigravity: `~/.gemini/config/mcp_config.json`, `mcpServers`.
    Antigravity,
    /// Qoder: `~/.qoder/settings.json` holds hooks; MCP is project-local in
    /// `.qoder/settings.local.json`.
    Qoder,
    /// Qoder CN: `~/.qoder-cn/settings.json` holds hooks; MCP shares Qoder's
    /// project-local `.qoder/settings.local.json`.
    QoderCn,
    /// WorkBuddy: `~/.workbuddy/mcp.json`, `mcpServers`.
    #[serde(rename = "workbuddy")]
    WorkBuddy,
    /// WorkBuddy AI (international): `~/.workbuddy-ai/mcp.json`, `mcpServers`.
    #[serde(rename = "workbuddy_ai")]
    WorkBuddyAi,
    /// CodeBuddy: `~/.codebuddy/mcp.json`, `mcpServers` (both editions).
    #[serde(rename = "codebuddy")]
    CodeBuddy,
}
impl Client {
    pub const ALL: [Client; 9] = [
        Client::Claude,
        Client::Codex,
        Client::Kimi,
        Client::Antigravity,
        Client::Qoder,
        Client::QoderCn,
        Client::WorkBuddy,
        Client::WorkBuddyAi,
        Client::CodeBuddy,
    ];
    fn file(self) -> &'static str {
        match self {
            Client::Claude => ".claude.json",
            Client::Codex => ".codex/config.toml",
            Client::Kimi => ".kimi-code/mcp.json",
            Client::Antigravity => ".gemini/config/mcp_config.json",
            Client::Qoder => ".qoder/settings.json",
            Client::QoderCn => ".qoder-cn/settings.json",
            Client::WorkBuddy => ".workbuddy/mcp.json",
            Client::WorkBuddyAi => ".workbuddy-ai/mcp.json",
            Client::CodeBuddy => ".codebuddy/mcp.json",
        }
    }
    pub(crate) fn config_path(self, home: &Path) -> std::path::PathBuf {
        home.join(self.file())
    }
    pub(crate) fn project_local(self) -> bool {
        matches!(self, Client::Qoder | Client::QoderCn)
    }
    pub(crate) fn name(self) -> &'static str {
        match self {
            Client::Claude => "claude",
            Client::Codex => "codex",
            Client::Kimi => "kimi",
            Client::Antigravity => "antigravity",
            Client::Qoder => "qoder",
            Client::QoderCn => "qoder_cn",
            Client::WorkBuddy => "workbuddy",
            Client::WorkBuddyAi => "workbuddy_ai",
            Client::CodeBuddy => "codebuddy",
        }
    }
}

/// Qoder and Qoder CN share this project-local MCP file.
pub const PROJECT_FILE: &str = ".qoder/settings.local.json";

/// How the client starts `precept-mcp` for the project.
#[derive(Clone)]
pub struct Launch {
    pub command: String,
    pub args: Vec<String>,
    /// Qoder's project-local entry starts the server in the registered root.
    pub cwd: Option<String>,
}

/// The one server name Precept writes.
pub const SERVER: &str = "precept";

/// Older per-project entries: `precept-<name>` launching `precept-mcp`.
fn legacy(client: Client, text: Option<&str>) -> Vec<String> {
    let Some(text) = text.filter(|t| !t.trim().is_empty()) else {
        return vec![];
    };
    let mcp = |c: &str| c.trim_end_matches(".exe").ends_with("precept-mcp");
    let names: Vec<(String, String)> = match client {
        Client::Codex => toml::from_str::<toml::Table>(text)
            .ok()
            .and_then(|t| t.get("mcp_servers")?.as_table().cloned())
            .map(|servers| {
                servers
                    .iter()
                    .filter_map(|(k, v)| Some((k.clone(), v.get("command")?.as_str()?.to_owned())))
                    .collect()
            })
            .unwrap_or_default(),
        _ => match ojson::parse(text)
            .as_ref()
            .and_then(|c| c.get("mcpServers"))
        {
            Some(J::Obj(entries)) => entries
                .iter()
                .filter_map(|(k, v)| Some((k.clone(), v.get("command")?.as_str()?.to_owned())))
                .collect(),
            _ => vec![],
        },
    };
    names
        .into_iter()
        .filter(|(k, c)| k.starts_with("precept-") && mcp(c))
        .map(|(k, _)| k)
        .collect()
}

/// The command, arguments and optional working directory of a JSON server entry.
#[derive(Clone, Debug, PartialEq, Eq)]
struct JsonLaunch {
    command: String,
    args: Vec<String>,
    cwd: Option<String>,
}

fn json_launch(entry: &J) -> Option<JsonLaunch> {
    let command = entry.get("command")?.as_str()?.to_owned();
    let J::Arr(args) = entry.get("args")? else {
        return None;
    };
    let args = args
        .iter()
        .map(|a| a.as_str().map(str::to_owned))
        .collect::<Option<Vec<_>>>()?;
    let cwd = match entry.get("cwd") {
        None => None,
        Some(J::Str(cwd)) => Some(cwd.clone()),
        Some(_) => return None,
    };
    Some(JsonLaunch { command, args, cwd })
}

fn json_entry(client: Client, launch: &Launch) -> J {
    let args = J::Arr(launch.args.iter().map(|a| J::str(a.as_str())).collect());
    let mut fields = vec![
        ("command".into(), J::str(launch.command.as_str())),
        ("args".into(), args),
    ];
    if let Some(cwd) = launch.cwd.as_deref() {
        fields.push(("cwd".into(), J::str(cwd)));
    }
    match client {
        // What `claude mcp add --scope user` writes.
        Client::Claude => {
            fields.insert(0, ("type".into(), J::str("stdio")));
            fields.push(("env".into(), J::Obj(vec![])));
            J::Obj(fields)
        }
        _ => J::Obj(fields),
    }
}

/// What the file holds for `name`: `None` when unreadable as the client's
/// format; else whether the entry exists and its launch.
type Found = Option<Option<Option<JsonLaunch>>>;

fn exact(found: &Found, launch: &Launch) -> bool {
    matches!(found, Some(Some(Some(entry)))
        if entry.command == launch.command
            && entry.args == launch.args
            && entry.cwd == launch.cwd)
}

fn found(client: Client, text: Option<&str>, name: &str) -> Found {
    let Some(text) = text.filter(|t| !t.trim().is_empty()) else {
        return Some(None);
    };
    match client {
        Client::Codex => {
            let table: toml::Table = toml::from_str(text).ok()?;
            let Some(servers) = table.get("mcp_servers") else {
                return Some(None);
            };
            let entry = servers.as_table()?.get(name);
            Some(entry.map(|e| {
                let command = e.get("command")?.as_str()?.to_owned();
                let args = e
                    .get("args")?
                    .as_array()?
                    .iter()
                    .map(|a| a.as_str().map(str::to_owned))
                    .collect::<Option<Vec<_>>>()?;
                Some(JsonLaunch {
                    command,
                    args,
                    cwd: None,
                })
            }))
        }
        _ => {
            let config = ojson::parse(text)?;
            if !matches!(config, J::Obj(_)) {
                return None;
            }
            let Some(servers) = config.get("mcpServers") else {
                return Some(None);
            };
            if !matches!(servers, J::Obj(_)) {
                return None;
            }
            Some(servers.get(name).map(json_launch))
        }
    }
}

/// The JSON text with only Precept's entries changed.
fn json_edit(
    client: Client,
    current: Option<&str>,
    launch: &Launch,
    enabled: bool,
) -> Result<String, Error> {
    let mut config = match current {
        Some(t) if !t.trim().is_empty() => ojson::parse(t).ok_or(Error::InvalidRequest)?,
        _ => J::Obj(vec![]),
    };
    let servers = config
        .entry("mcpServers", J::Obj(vec![]))
        .ok_or(Error::InvalidRequest)?;
    let J::Obj(entries) = servers else {
        return Err(Error::InvalidRequest);
    };
    let old = legacy(client, current);
    let entry = json_entry(client, launch);
    entries.retain(|(k, _)| !old.contains(k));
    match entries.iter_mut().find(|(k, _)| *k == SERVER) {
        Some((_, v)) if enabled => *v = entry,
        _ if enabled => entries.push((SERVER.to_owned(), entry)),
        _ => entries.retain(|(k, _)| *k != SERVER),
    }
    Ok(ojson::pretty(&config))
}

/// `text` without the client's user-level `precept` entry and older
/// per-project entries, or `None` when it has neither.
pub(crate) fn strip_user_entries(client: Client, text: &str) -> Result<Option<String>, Error> {
    let state = found(client, Some(text), SERVER).ok_or(Error::InvalidRequest)?;
    if !matches!(state, Some(Some(_))) && legacy(client, Some(text)).is_empty() {
        return Ok(None);
    }
    let none = Launch {
        command: String::new(),
        args: vec![],
        cwd: None,
    };
    json_edit(client, Some(text), &none, false).map(Some)
}

/// One client's `precept` entry, and how many older per-project entries a
/// switch would remove.
pub fn status(home: &Path, client: Client, launch: &Launch) -> Result<Value, Error> {
    let current = read_config(&home.join(client.file()))?;
    let name = SERVER.to_owned();
    let state = found(client, current.as_deref(), &name);
    let installed = matches!(state, Some(Some(_)));
    let current_entry = exact(&state, launch);
    Ok(json!({
        "client": client,
        "file": format!("~/{}", client.file()),
        "server": name,
        "exists": current.is_some(),
        "sha256": current.as_ref().map(|t| pointer::digest(t.as_bytes())),
        "malformed": state.is_none(),
        "installed": installed,
        "current": current_entry,
        // The installed entry starts a program that is gone (a moved or
        // removed installation).
        "broken": matches!(&state, Some(Some(Some(entry))) if !Path::new(&entry.command).is_file()),
        "legacy": legacy(client, current.as_deref()).len(),
    }))
}

/// Whether a TOML table header line names `name`'s table or one inside it.
fn ours(line: &str, name: &str) -> bool {
    let t = line.trim();
    if !t.starts_with('[') || t.starts_with("[[") {
        return false;
    }
    let inner: String = t
        .trim_start_matches('[')
        .split(']')
        .next()
        .unwrap_or("")
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    [
        format!("mcp_servers.\"{name}\""),
        format!("mcp_servers.{name}"),
    ]
    .iter()
    .any(|h| inner == *h || inner.starts_with(&format!("{h}.")))
}

/// The TOML text without `name`'s tables (comments before a following table
/// stay with it), plus the new table when `launch` is given.
fn toml_edit(text: &str, name: &str, launch: Option<&Launch>) -> String {
    let mut out: Vec<&str> = Vec::new();
    let mut inside = false;
    let mut pending: Vec<&str> = Vec::new();
    for line in text.lines() {
        let t = line.trim();
        if t.starts_with('[') {
            if ours(line, name) {
                // The blank lines before the removed table go with it.
                while out.last().is_some_and(|l| l.trim().is_empty()) {
                    out.pop();
                }
                inside = true;
                pending.clear();
                continue;
            }
            if inside {
                if !out.is_empty() {
                    out.push("");
                }
                out.extend(pending.drain(..).filter(|l| !l.trim().is_empty()));
                inside = false;
            }
            out.push(line);
        } else if inside {
            if t.is_empty() || t.starts_with('#') {
                pending.push(line);
            } else {
                pending.clear();
            }
        } else {
            out.push(line);
        }
    }
    out.extend(pending.into_iter().filter(|l| !l.trim().is_empty()));
    let mut next = out.join("\n");
    let trimmed = next.trim_end().len();
    next.truncate(trimmed);
    if let Some(l) = launch {
        let quote = |s: &str| toml::Value::String(s.to_owned()).to_string();
        let args: Vec<String> = l.args.iter().map(|a| quote(a)).collect();
        if !next.is_empty() {
            next.push_str("\n\n");
        }
        next.push_str(&format!(
            "[mcp_servers.\"{name}\"]\ncommand = {}\nargs = [{}]",
            quote(&l.command),
            args.join(", ")
        ));
    }
    if !next.is_empty() {
        next.push('\n');
    }
    next
}

/// Adds (`enabled`) or removes the `precept` entry, and removes older
/// per-project entries, if the file is still the one the status reported
/// (`expected` digest, `None` for absent).
pub fn apply(
    home: &Path,
    client: Client,
    launch: &Launch,
    enabled: bool,
    expected: Option<&str>,
) -> Result<Value, Error> {
    let path = home.join(client.file());
    let current = read_config(&path)?;
    let actual = current.as_ref().map(|t| pointer::digest(t.as_bytes()));
    if actual.as_deref() != expected {
        return Err(Error::Conflict);
    }
    let name = SERVER.to_owned();
    let present = found(client, current.as_deref(), &name).ok_or(Error::InvalidRequest)?;
    let already = exact(&Some(present), launch);
    let old = legacy(client, current.as_deref());
    let next = match client {
        // Already exactly as written: nothing moves.
        _ if enabled && already && old.is_empty() => current.clone().unwrap_or_default(),
        Client::Codex => {
            let mut text = current.as_deref().unwrap_or("").to_owned();
            for n in &old {
                text = toml_edit(&text, n, None);
            }
            let next = toml_edit(&text, &name, enabled.then_some(launch));
            if !legacy(client, Some(&next)).is_empty() {
                return Err(Error::InvalidRequest);
            }
            // The edit must leave exactly the intended entry, else nothing is written.
            let wanted = enabled.then(|| {
                Some(JsonLaunch {
                    command: launch.command.clone(),
                    args: launch.args.clone(),
                    cwd: None,
                })
            });
            if found(client, Some(&next), &name) != Some(wanted) {
                return Err(Error::InvalidRequest);
            }
            next
        }
        _ => json_edit(client, current.as_deref(), launch, enabled)?,
    };
    let unchanged = current.as_deref() == Some(next.as_str()) || (current.is_none() && !enabled);
    let action = if unchanged {
        "unchanged"
    } else {
        if let Some(dir) = path.parent()
            && !dir.exists()
        {
            fs::create_dir_all(dir).map_err(|_| Error::Unavailable)?;
        }
        if let Some(old) = &current {
            let file = path.file_name().and_then(|f| f.to_str()).unwrap_or("file");
            write_atomic(&path.with_file_name(format!("{file}.precept.bak")), old)?;
        }
        write_atomic(&path, &next)?;
        #[cfg(unix)]
        if current.is_none() {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&path, fs::Permissions::from_mode(0o600));
        }
        if enabled { "added" } else { "removed" }
    };
    let mut out = status(home, client, launch)?;
    out["action"] = json!(action);
    Ok(out)
}

fn read_repo_bytes(root: &Repository, relative: &str) -> Result<Option<Vec<u8>>, Error> {
    match root.read_file(Path::new(relative), pointer::MAX_BYTES, pointer::MAX_BYTES) {
        Ok(raw) => Ok(Some(raw)),
        Err(FileRead::Missing) => Ok(None),
        Err(FileRead::TooLarge) => Err(Error::TooLarge),
        Err(_) => Err(Error::UnsafeRuntime),
    }
}

fn read_repo(root: &Repository, relative: &str) -> Result<Option<String>, Error> {
    read_repo_bytes(root, relative)?
        .map(|raw| String::from_utf8(raw).map_err(|_| Error::InvalidRequest))
        .transpose()
}

fn repo_mode(root: &Repository, relative: &str) -> Option<fs::Permissions> {
    root.open_file(Path::new(relative))
        .ok()
        .and_then(|file| file.metadata().ok())
        .map(|metadata| metadata.permissions())
}

fn repo_write(
    root: &Repository,
    relative: &str,
    text: &str,
    current: Option<&str>,
) -> Result<(), Error> {
    root.write_atomic(
        Path::new(relative),
        text.as_bytes(),
        repo_mode(root, relative),
        current.map(str::as_bytes),
    )
    .map_err(|error| match error {
        precept_core::repo_fs::OpenError::Conflict => Error::Conflict,
        precept_core::repo_fs::OpenError::Unsafe => Error::UnsafeRuntime,
        _ => Error::Unavailable,
    })
}

fn legacy_user(status: Value) -> Value {
    json!({
        "file": status["file"],
        "sha256": status["sha256"],
        "installed": status["installed"],
        "malformed": status["malformed"],
        "legacy": status["legacy"],
    })
}

/// One Qoder edition's view of the shared project-local MCP entry.
#[derive(Clone, Copy)]
pub struct ProjectTarget<'a> {
    pub client: Client,
    pub project: &'a str,
}

/// Qoder's shared project-local MCP entry and both editions' old user entries.
pub fn project_status(
    home: &Path,
    root: &Repository,
    target: ProjectTarget<'_>,
    launch: &Launch,
) -> Result<Value, Error> {
    let current = read_repo(root, PROJECT_FILE)?;
    let state = found(target.client, current.as_deref(), SERVER);
    let installed = matches!(state, Some(Some(_)));
    let mut legacy_users = serde_json::Map::new();
    let mut migration_errors = serde_json::Map::new();
    let mut migration_pending = false;
    for legacy_client in [Client::Qoder, Client::QoderCn] {
        match status(home, legacy_client, launch) {
            Ok(user) => {
                let malformed = user["malformed"] == true;
                let pending = user["installed"] == true
                    || malformed
                    || user["legacy"].as_u64().unwrap_or_default() > 0;
                migration_pending |= pending;
                if malformed {
                    migration_errors.insert(
                        legacy_client.name().into(),
                        json!(Error::InvalidRequest.to_string()),
                    );
                }
                legacy_users.insert(legacy_client.name().into(), legacy_user(user));
            }
            Err(error) => {
                migration_pending = true;
                migration_errors.insert(legacy_client.name().into(), json!(error.to_string()));
                legacy_users.insert(
                    legacy_client.name().into(),
                    json!({
                        "file": format!("~/{}", legacy_client.file()),
                        "sha256": null,
                        "installed": false,
                        "malformed": false,
                        "legacy": 0,
                        "error": error.to_string(),
                    }),
                );
            }
        }
    }
    let mut out = json!({
        "client": target.client,
        "project": target.project,
        "file": PROJECT_FILE,
        "cwd": launch.cwd,
        "server": SERVER,
        "shared": true,
        "exists": current.is_some(),
        "sha256": current.as_ref().map(|t| pointer::digest(t.as_bytes())),
        "malformed": state.is_none(),
        "installed": installed,
        "current": exact(&state, launch),
        "broken": matches!(&state, Some(Some(Some(entry))) if !Path::new(&entry.command).is_file()),
        "legacy": legacy(target.client, current.as_deref()).len(),
        "legacy_users": legacy_users,
        "migration": if migration_pending { "pending" } else { "clean" },
        // How Git treats the file: a commit must never pick it up.
        "git": crate::worktree::local_file_git_state(root.path(), PROJECT_FILE),
    });
    if !migration_errors.is_empty() {
        out["migration_errors"] = json!(migration_errors);
    }
    Ok(out)
}

/// The private state file (`StateDir`) that keeps a project's replaced
/// Qoder file: backups stay outside the checkout, so none can be committed.
pub fn backup_name(project: &str) -> String {
    format!("qoder-mcp-{project}.json.precept.bak")
}

/// Writes Qoder's project-local entry first (the replaced file goes to
/// `backup`), then removes both editions' old user-level entries. The files are not one transaction; cleanup failures are
/// reported as migration pending after the project write succeeds.
// The two previewed digests and the backup writer are each part of the guard.
#[allow(clippy::too_many_arguments)]
pub fn project_apply(
    home: &Path,
    root: &Repository,
    target: ProjectTarget<'_>,
    launch: &Launch,
    enabled: bool,
    expected: Option<&str>,
    legacy_expected: &BTreeMap<String, Option<String>>,
    backup: &dyn Fn(&str) -> Result<(), Error>,
) -> Result<Value, Error> {
    if !target.client.project_local() {
        return Err(Error::InvalidRequest);
    }
    let current = read_repo(root, PROJECT_FILE)?;
    let actual = current.as_ref().map(|t| pointer::digest(t.as_bytes()));
    if actual.as_deref() != expected {
        return Err(Error::Conflict);
    }
    let present = found(target.client, current.as_deref(), SERVER).ok_or(Error::InvalidRequest)?;
    let already = exact(&Some(present), launch);
    let old = legacy(target.client, current.as_deref());
    let next = if enabled && already && old.is_empty() {
        current.clone().unwrap_or_default()
    } else {
        json_edit(target.client, current.as_deref(), launch, enabled)?
    };
    let unchanged = current.as_deref() == Some(next.as_str()) || (current.is_none() && !enabled);
    if !unchanged {
        if let Some(old) = &current {
            backup(old)?;
        }
        repo_write(root, PROJECT_FILE, &next, current.as_deref())?;
    }

    let mut migration_errors = serde_json::Map::new();
    let mut migration_written = serde_json::Map::new();
    for legacy_client in [Client::Qoder, Client::QoderCn] {
        let path = home.join(legacy_client.file());
        let user = match read_config(&path) {
            Ok(user) => user,
            Err(error) => {
                migration_errors.insert(legacy_client.name().into(), json!(error.to_string()));
                continue;
            }
        };
        let malformed = user.as_deref().is_some_and(|text| {
            !text.trim().is_empty() && found(legacy_client, Some(text), SERVER).is_none()
        });
        if malformed {
            migration_errors.insert(
                legacy_client.name().into(),
                json!(Error::InvalidRequest.to_string()),
            );
            continue;
        }
        let state = found(legacy_client, user.as_deref(), SERVER).unwrap_or(Some(None));
        let installed = matches!(state, Some(Some(_)));
        let old = legacy(legacy_client, user.as_deref());
        if !installed && old.is_empty() {
            continue;
        }
        let wanted = legacy_expected.get(legacy_client.name()).cloned().flatten();
        let digest = user.as_ref().map(|text| pointer::digest(text.as_bytes()));
        if digest.as_deref() != wanted.as_deref() {
            migration_errors.insert(
                legacy_client.name().into(),
                json!(Error::Conflict.to_string()),
            );
            continue;
        }
        match apply(home, legacy_client, launch, false, wanted.as_deref()) {
            Ok(cleaned) => {
                if cleaned["action"] != "unchanged"
                    && let Some(digest) = cleaned["sha256"].as_str()
                {
                    migration_written.insert(legacy_client.name().into(), json!(digest));
                }
            }
            Err(error) => {
                migration_errors.insert(legacy_client.name().into(), json!(error.to_string()));
            }
        }
    }

    let mut out = project_status(home, root, target, launch)?;
    let mut migration_pending = out["migration"] == "pending";
    if let Some(errors) = out
        .get("migration_errors")
        .and_then(Value::as_object)
        .cloned()
    {
        for (name, error) in errors {
            migration_errors.insert(name, error);
            migration_pending = true;
        }
    }
    migration_pending |= !migration_errors.is_empty();
    out["action"] = json!(if unchanged {
        "unchanged"
    } else if enabled {
        if current.is_some() {
            "updated"
        } else {
            "added"
        }
    } else {
        "removed"
    });
    out["migration"] = json!(if migration_pending {
        "pending"
    } else {
        "clean"
    });
    if !migration_errors.is_empty() {
        out["migration_errors"] = json!(migration_errors);
    }
    if !migration_written.is_empty() {
        out["migration_written"] = json!(migration_written);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn launch(root: &str) -> Launch {
        Launch {
            command: "/usr/bin/precept-mcp".into(),
            args: vec!["--runtime-dir".into(), root.into()],
            cwd: None,
        }
    }
    fn digest(path: &Path) -> Option<String> {
        fs::read_to_string(path)
            .ok()
            .map(|t| pointer::digest(t.as_bytes()))
    }
    fn target<'a>(project: &'a str, client: Client) -> ProjectTarget<'a> {
        ProjectTarget { client, project }
    }

    #[test]
    fn json_clients_get_one_entry_and_lose_old_per_project_ones() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path();
        let file = home.join(".claude.json");
        let theirs = r#"{"numStartups": 3, "mcpServers": {"other": {"command": "x", "args": []}, "precept-alpha": {"command": "/usr/bin/precept-mcp", "args": []}, "precept-beta": {"command": "/usr/bin/precept-mcp", "args": []}, "precept-theirs": {"command": "node", "args": []}}, "projects": {}}"#;
        fs::write(&file, theirs).unwrap();
        let l = launch("/r");
        let s = status(home, Client::Claude, &l).unwrap();
        assert_eq!(s["file"], "~/.claude.json");
        assert_eq!(s["server"], "precept");
        assert_eq!(s["installed"], false);
        assert_eq!(s["legacy"], 2);
        assert_eq!(
            apply(home, Client::Claude, &l, true, None),
            Err(Error::Conflict)
        );
        let on = apply(home, Client::Claude, &l, true, digest(&file).as_deref()).unwrap();
        assert_eq!(on["current"], true);
        assert_eq!(on["legacy"], 0);
        let v: Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(v["mcpServers"]["precept"]["type"], "stdio");
        assert!(v["mcpServers"].get("precept-alpha").is_none());
        assert!(v["mcpServers"].get("precept-beta").is_none());
        // Someone else's server that happens to share the prefix stays.
        assert_eq!(v["mcpServers"]["precept-theirs"]["command"], "node");
        assert_eq!(v["mcpServers"]["other"]["command"], "x");
        assert_eq!(v["numStartups"], 3);
        assert!(home.join(".claude.json.precept.bak").exists());
        let again = apply(home, Client::Claude, &l, true, digest(&file).as_deref()).unwrap();
        assert_eq!(again["action"], "unchanged");
        let off = apply(home, Client::Claude, &l, false, digest(&file).as_deref()).unwrap();
        assert_eq!(off["installed"], false);
        let v: Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(
            v["mcpServers"],
            json!({"other":{"command":"x","args":[]},"precept-theirs":{"command":"node","args":[]}})
        );

        // Not JSON: reported, never written.
        fs::write(&file, "{nope").unwrap();
        assert_eq!(status(home, Client::Claude, &l).unwrap()["malformed"], true);
        assert_eq!(
            apply(home, Client::Claude, &l, true, digest(&file).as_deref()),
            Err(Error::InvalidRequest)
        );
    }

    #[test]
    fn codex_toml_changes_only_precepts_tables() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path();
        fs::create_dir_all(home.join(".codex")).unwrap();
        let file = home.join(".codex/config.toml");
        let theirs = "model = \"gpt\"\n\n[mcp_servers.node]\ncommand = \"node\"\n\n[mcp_servers.\"precept-alpha\"]\ncommand = \"/usr/bin/precept-mcp\"\nargs = []\n\n# their comment\n[profiles.fast]\nmodel = \"mini\"\n";
        fs::write(&file, theirs).unwrap();
        let l = launch("/home/u/it's here");
        assert_eq!(status(home, Client::Codex, &l).unwrap()["legacy"], 1);
        let on = apply(home, Client::Codex, &l, true, digest(&file).as_deref()).unwrap();
        assert_eq!(on["current"], true);
        let text = fs::read_to_string(&file).unwrap();
        assert!(text.starts_with("model = \"gpt\"\n\n[mcp_servers.node]\ncommand = \"node\"\n\n# their comment\n[profiles.fast]\nmodel = \"mini\"\n\n[mcp_servers.\"precept\"]\n"), "{text}");
        assert!(!text.contains("precept-alpha"));
        let off = apply(home, Client::Codex, &l, false, digest(&file).as_deref()).unwrap();
        assert_eq!(off["installed"], false);
        assert_eq!(
            fs::read_to_string(&file).unwrap(),
            "model = \"gpt\"\n\n[mcp_servers.node]\ncommand = \"node\"\n\n# their comment\n[profiles.fast]\nmodel = \"mini\"\n"
        );
        // An inline table Precept cannot edit as text: refused, untouched.
        let inline = "mcp_servers = { node = { command = \"node\" } }\n";
        fs::write(&file, inline).unwrap();
        assert_eq!(
            apply(home, Client::Codex, &l, true, digest(&file).as_deref()),
            Err(Error::InvalidRequest)
        );
        assert_eq!(fs::read_to_string(&file).unwrap(), inline);
    }

    #[test]
    fn json_mcp_entries_are_written_to_each_clients_own_mcp_json() {
        for (client, file, name) in [
            (Client::Kimi, ".kimi-code/mcp.json", "kimi"),
            (Client::WorkBuddy, ".workbuddy/mcp.json", "workbuddy"),
            (
                Client::WorkBuddyAi,
                ".workbuddy-ai/mcp.json",
                "workbuddy_ai",
            ),
            (Client::CodeBuddy, ".codebuddy/mcp.json", "codebuddy"),
        ] {
            assert_eq!(serde_json::to_value(client).unwrap(), json!(name));
            let dir = tempfile::tempdir().unwrap();
            let home = dir.path();
            let path = home.join(file);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(
                &path,
                r#"{"mcpServers":{"other":{"url":"https://example.com/mcp"}},"disabledMcpServers":[]}"#,
            )
            .unwrap();
            let l = launch("/r");
            let s = status(home, client, &l).unwrap();
            assert_eq!(s["file"], format!("~/{file}"));
            assert_eq!(s["client"], name);
            assert_eq!(s["installed"], false);
            let on = apply(home, client, &l, true, digest(&path).as_deref()).unwrap();
            assert_eq!(on["action"], "added");
            assert_eq!(on["current"], true);
            let text = fs::read_to_string(&path).unwrap();
            let v: Value = serde_json::from_str(&text).unwrap();
            assert_eq!(
                v["mcpServers"]["precept"]["command"],
                "/usr/bin/precept-mcp"
            );
            assert!(v["mcpServers"]["precept"].get("type").is_none());
            assert_eq!(v["mcpServers"]["other"]["url"], "https://example.com/mcp");
            assert_eq!(v["disabledMcpServers"], json!([]));
            assert!(home.join(format!("{file}.precept.bak")).exists());
            let off = apply(home, client, &l, false, digest(&path).as_deref()).unwrap();
            assert_eq!(off["installed"], false);
            let v: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
            assert_eq!(
                v["mcpServers"],
                json!({"other": {"url": "https://example.com/mcp"}})
            );
        }
    }

    #[test]
    fn qoder_project_mcp_uses_cwd_and_migrates_both_user_files() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().join("home");
        let root = temp.path().join("checkout");
        fs::create_dir_all(&home).unwrap();
        fs::create_dir_all(&root).unwrap();
        let repository = Repository::open(&root).unwrap();
        for (dir, vendor) in [(".qoder", "qoder"), (".qoder-cn", "qoder_cn")] {
            let path = home.join(dir).join("settings.json");
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(
                &path,
                json!({
                    "theme":"dark",
                    "hooks":{"SessionStart":[{"hooks":[{"type":"command","command":format!("precept-hook --vendor {vendor}"),"timeout":10}]}]},
                    "mcpServers":{
                        "other":{"command":"node","args":[]},
                        "precept":{"command":"/old/precept-mcp","args":[]}
                    }
                })
                .to_string(),
            )
            .unwrap();
        }
        let launch = Launch {
            command: "/usr/bin/precept-mcp".into(),
            args: vec![
                "--runtime-dir".into(),
                "/run/precept".into(),
                "--endpoint".into(),
                "precept".into(),
            ],
            cwd: Some(root.to_string_lossy().into_owned()),
        };
        let status =
            project_status(&home, &repository, target("alpha", Client::Qoder), &launch).unwrap();
        assert_eq!(status["file"], PROJECT_FILE);
        assert_eq!(status["project"], "alpha");
        assert_eq!(status["cwd"], root.to_string_lossy().as_ref());
        assert_eq!(status["installed"], false);
        assert_eq!(status["migration"], "pending");
        assert_eq!(status["legacy_users"]["qoder"]["installed"], true);
        assert_eq!(status["legacy_users"]["qoder_cn"]["installed"], true);
        let legacy: BTreeMap<_, _> = status["legacy_users"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(name, user)| (name.clone(), user["sha256"].as_str().map(str::to_owned)))
            .collect();
        let on = project_apply(
            &home,
            &repository,
            target("alpha", Client::Qoder),
            &launch,
            true,
            None,
            &legacy,
            &|_: &str| Ok(()),
        )
        .unwrap();
        assert_eq!(on["action"], "added");
        assert_eq!(on["current"], true);
        assert_eq!(on["migration"], "clean");
        assert!(on["migration_written"]["qoder"].is_string());
        assert!(on["migration_written"]["qoder_cn"].is_string());
        let project: Value =
            serde_json::from_str(&fs::read_to_string(root.join(PROJECT_FILE)).unwrap()).unwrap();
        assert_eq!(
            project["mcpServers"]["precept"]["cwd"],
            root.to_string_lossy().as_ref()
        );
        assert_eq!(
            project["mcpServers"]["precept"]["command"],
            "/usr/bin/precept-mcp"
        );
        for dir in [".qoder", ".qoder-cn"] {
            let path = home.join(dir).join("settings.json");
            let user: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
            assert_eq!(user["theme"], "dark");
            assert!(user["hooks"]["SessionStart"].is_array());
            assert!(user["mcpServers"].get("precept").is_none());
            assert_eq!(user["mcpServers"]["other"]["command"], "node");
            assert!(path.with_file_name("settings.json.precept.bak").exists());
        }

        let stale = Launch {
            cwd: Some("/old/checkout".into()),
            ..launch.clone()
        };
        let current =
            project_status(&home, &repository, target("alpha", Client::Qoder), &launch).unwrap();
        let legacy: BTreeMap<_, _> = current["legacy_users"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(name, user)| (name.clone(), user["sha256"].as_str().map(str::to_owned)))
            .collect();
        project_apply(
            &home,
            &repository,
            target("alpha", Client::Qoder),
            &stale,
            true,
            current["sha256"].as_str(),
            &legacy,
            &|_: &str| Ok(()),
        )
        .unwrap();
        let status = project_status(
            &home,
            &repository,
            target("alpha", Client::QoderCn),
            &launch,
        )
        .unwrap();
        assert_eq!(status["current"], false);
        let digest = status["sha256"].as_str().unwrap().to_owned();
        let legacy: BTreeMap<_, _> = status["legacy_users"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(name, user)| (name.clone(), user["sha256"].as_str().map(str::to_owned)))
            .collect();
        let before = fs::read_to_string(root.join(PROJECT_FILE)).unwrap();
        let kept = std::cell::RefCell::new(None);
        let updated = project_apply(
            &home,
            &repository,
            target("alpha", Client::QoderCn),
            &launch,
            true,
            Some(&digest),
            &legacy,
            &|old: &str| {
                *kept.borrow_mut() = Some(old.to_owned());
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(updated["action"], "updated");
        assert_eq!(updated["current"], true);
        // The replaced file goes to the backup writer, never into the checkout.
        assert_eq!(kept.borrow().as_deref(), Some(before.as_str()));
        assert!(!root.join(format!("{PROJECT_FILE}.precept.bak")).exists());

        let status =
            project_status(&home, &repository, target("alpha", Client::Qoder), &launch).unwrap();
        let digest = status["sha256"].as_str().unwrap().to_owned();
        fs::write(root.join(PROJECT_FILE), "{}\n").unwrap();
        assert_eq!(
            project_apply(
                &home,
                &repository,
                target("alpha", Client::Qoder),
                &launch,
                true,
                Some(&digest),
                &BTreeMap::new(),
                &|_: &str| Ok(())
            ),
            Err(Error::Conflict)
        );
        fs::write(root.join(PROJECT_FILE), "{bad").unwrap();
        let malformed =
            project_status(&home, &repository, target("alpha", Client::Qoder), &launch).unwrap();
        assert_eq!(malformed["malformed"], true);
        assert_eq!(
            project_apply(
                &home,
                &repository,
                target("alpha", Client::Qoder),
                &launch,
                true,
                malformed["sha256"].as_str(),
                &BTreeMap::new(),
                &|_: &str| Ok(())
            ),
            Err(Error::InvalidRequest)
        );
    }

    #[test]
    fn qoder_project_apply_keeps_pending_when_user_cleanup_cannot_be_read() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().join("home");
        let root = temp.path().join("checkout");
        fs::create_dir_all(home.join(".qoder/settings.json")).unwrap();
        fs::create_dir_all(&root).unwrap();
        let repository = Repository::open(&root).unwrap();
        let launch = Launch {
            command: "/usr/bin/precept-mcp".into(),
            args: vec![],
            cwd: Some(root.to_string_lossy().into_owned()),
        };
        let status =
            project_status(&home, &repository, target("alpha", Client::Qoder), &launch).unwrap();
        assert_eq!(status["migration"], "pending");
        assert_eq!(
            status["legacy_users"]["qoder"]["error"],
            Error::UnsafeRuntime.to_string()
        );
        let applied = project_apply(
            &home,
            &repository,
            target("alpha", Client::Qoder),
            &launch,
            true,
            None,
            &BTreeMap::new(),
            &|_: &str| Ok(()),
        )
        .unwrap();
        assert_eq!(applied["action"], "added");
        assert_eq!(applied["migration"], "pending");
        assert_eq!(
            applied["legacy_users"]["qoder"]["error"],
            Error::UnsafeRuntime.to_string()
        );
        assert!(root.join(PROJECT_FILE).is_file());
    }

    #[test]
    fn qoder_project_mcp_is_isolated_per_registered_root() {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().join("home");
        fs::create_dir_all(&home).unwrap();
        let alpha = temp.path().join("alpha");
        let beta = temp.path().join("beta");
        fs::create_dir_all(&alpha).unwrap();
        fs::create_dir_all(&beta).unwrap();
        let alpha_repo = Repository::open(&alpha).unwrap();
        let beta_repo = Repository::open(&beta).unwrap();
        for (project, root, repository) in
            [("alpha", &alpha, &alpha_repo), ("beta", &beta, &beta_repo)]
        {
            let launch = Launch {
                command: "/usr/bin/precept-mcp".into(),
                args: vec![],
                cwd: Some(root.to_string_lossy().into_owned()),
            };
            project_apply(
                &home,
                repository,
                target(project, Client::Qoder),
                &launch,
                true,
                None,
                &BTreeMap::new(),
                &|_: &str| Ok(()),
            )
            .unwrap();
        }
        let alpha: Value =
            serde_json::from_str(&fs::read_to_string(alpha.join(PROJECT_FILE)).unwrap()).unwrap();
        let beta: Value =
            serde_json::from_str(&fs::read_to_string(beta.join(PROJECT_FILE)).unwrap()).unwrap();
        assert_ne!(
            alpha["mcpServers"]["precept"]["cwd"],
            beta["mcpServers"]["precept"]["cwd"]
        );
    }

    #[test]
    fn antigravity_json_config_adds_cleans_legacy_backs_up_and_removes() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path();
        fs::create_dir_all(home.join(".gemini/config")).unwrap();
        let file = home.join(".gemini/config/mcp_config.json");
        let theirs = r#"{"mcpServers": {"other": {"url": "https://example.com/mcp"}, "precept-alpha": {"command": "/old/precept-mcp", "args": []}}}"#;
        fs::write(&file, theirs).unwrap();
        let l = launch("/r");
        let s = status(home, Client::Antigravity, &l).unwrap();
        assert_eq!(s["file"], "~/.gemini/config/mcp_config.json");
        assert_eq!(s["installed"], false);
        assert_eq!(s["legacy"], 1);
        let on = apply(
            home,
            Client::Antigravity,
            &l,
            true,
            digest(&file).as_deref(),
        )
        .unwrap();
        assert_eq!(on["action"], "added");
        assert_eq!(on["current"], true);
        assert_eq!(on["legacy"], 0);
        assert!(
            home.join(".gemini/config/mcp_config.json.precept.bak")
                .exists()
        );
        let v: Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(
            v["mcpServers"]["precept"]["command"],
            "/usr/bin/precept-mcp"
        );
        assert!(v["mcpServers"]["precept"].get("type").is_none());
        assert!(v["mcpServers"].get("precept-alpha").is_none());
        assert_eq!(v["mcpServers"]["other"]["url"], "https://example.com/mcp");
        let again = apply(
            home,
            Client::Antigravity,
            &l,
            true,
            digest(&file).as_deref(),
        )
        .unwrap();
        assert_eq!(again["action"], "unchanged");
        let off = apply(
            home,
            Client::Antigravity,
            &l,
            false,
            digest(&file).as_deref(),
        )
        .unwrap();
        assert_eq!(off["action"], "removed");
        assert_eq!(off["installed"], false);
        let v: Value = serde_json::from_str(&fs::read_to_string(&file).unwrap()).unwrap();
        assert_eq!(
            v["mcpServers"],
            json!({"other": {"url": "https://example.com/mcp"}})
        );
    }
}
