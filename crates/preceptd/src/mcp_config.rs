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
use precept_core::agents::{AGENTS, Agent, McpFormat};
use precept_core::pointer;
use precept_ipc::Error;
use serde_json::{Value, json};
use std::{
    fs,
    path::{Path, PathBuf},
};

/// Where `client`'s user-level MCP configuration lives.
pub(crate) fn config_path(home: &Path, client: &Agent) -> PathBuf {
    home.join(client.mcp_file)
}

/// Whether `client`'s entry is project-local (Qoder's shared file).
pub(crate) fn project_local(client: &Agent) -> bool {
    client.mcp == McpFormat::QoderProject
}

/// The clients that share Qoder's project-local entry; their user files hold
/// only old user-level entries to migrate.
pub(crate) fn qoder_users() -> impl Iterator<Item = &'static Agent> {
    AGENTS.iter().filter(|agent| project_local(agent))
}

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

/// The launch for `client`'s user-level entry: appends `--agent <name>` so
/// `precept-mcp` identifies the harness regardless of `clientInfo`. Qoder's
/// shared project-local entry is used by two editions and omits it.
fn agent_launch(launch: &Launch, client: &Agent) -> Launch {
    let mut out = launch.clone();
    if !project_local(client) {
        out.args.push("--agent".into());
        out.args.push(client.name.into());
    }
    out
}

/// Qoder's explicit project-local configuration also records that binding source.
fn project_launch(launch: &Launch, client: &Agent) -> Launch {
    let mut out = launch.clone();
    if project_local(client) {
        out.args.push("--binding-source".into());
        out.args.push("config".into());
    }
    out
}

/// Older per-project entries: `precept-<name>` launching `precept-mcp`.
fn legacy(client: &Agent, text: Option<&str>) -> Vec<String> {
    let Some(text) = text.filter(|t| !t.trim().is_empty()) else {
        return vec![];
    };
    let mcp = |c: &str| c.trim_end_matches(".exe").ends_with("precept-mcp");
    let names: Vec<(String, String)> = match client.mcp {
        McpFormat::CodexToml => toml::from_str::<toml::Table>(text)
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

fn json_entry(client: &Agent, launch: &Launch) -> J {
    let args = J::Arr(launch.args.iter().map(|a| J::str(a.as_str())).collect());
    let mut fields = vec![
        ("command".into(), J::str(launch.command.as_str())),
        ("args".into(), args),
    ];
    if let Some(cwd) = launch.cwd.as_deref() {
        fields.push(("cwd".into(), J::str(cwd)));
    }
    match client.mcp {
        // What `claude mcp add --scope user` writes.
        McpFormat::ClaudeJson => {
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

fn found(client: &Agent, text: Option<&str>, name: &str) -> Found {
    let Some(text) = text.filter(|t| !t.trim().is_empty()) else {
        return Some(None);
    };
    match client.mcp {
        McpFormat::CodexToml => {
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
    client: &Agent,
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
pub(crate) fn strip_user_entries(client: &Agent, text: &str) -> Result<Option<String>, Error> {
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
pub fn status(home: &Path, client: &Agent, launch: &Launch) -> Result<Value, Error> {
    let effective = agent_launch(launch, client);
    let current = read_config(&config_path(home, client))?;
    let name = SERVER.to_owned();
    let state = found(client, current.as_deref(), &name);
    let installed = matches!(state, Some(Some(_)));
    let current_entry = exact(&state, &effective);
    Ok(json!({
        "client": client,
        "file": format!("~/{}", client.mcp_file),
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
    client: &Agent,
    launch: &Launch,
    enabled: bool,
    expected: Option<&str>,
) -> Result<Value, Error> {
    let effective = agent_launch(launch, client);
    let path = config_path(home, client);
    let current = read_config(&path)?;
    let actual = current.as_ref().map(|t| pointer::digest(t.as_bytes()));
    if actual.as_deref() != expected {
        return Err(Error::Conflict);
    }
    let name = SERVER.to_owned();
    let present = found(client, current.as_deref(), &name).ok_or(Error::InvalidRequest)?;
    let already = exact(&Some(present), &effective);
    let old = legacy(client, current.as_deref());
    let next = match client.mcp {
        // Already exactly as written: nothing moves.
        _ if enabled && already && old.is_empty() => current.clone().unwrap_or_default(),
        McpFormat::CodexToml => {
            let mut text = current.as_deref().unwrap_or("").to_owned();
            for n in &old {
                text = toml_edit(&text, n, None);
            }
            let next = toml_edit(&text, &name, enabled.then_some(&effective));
            if !legacy(client, Some(&next)).is_empty() {
                return Err(Error::InvalidRequest);
            }
            // The edit must leave exactly the intended entry, else nothing is written.
            let wanted = enabled.then(|| {
                Some(JsonLaunch {
                    command: effective.command.clone(),
                    args: effective.args.clone(),
                    cwd: None,
                })
            });
            if found(client, Some(&next), &name) != Some(wanted) {
                return Err(Error::InvalidRequest);
            }
            next
        }
        _ => json_edit(client, current.as_deref(), &effective, enabled)?,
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

mod qoder;
#[cfg(test)]
mod tests;

pub use qoder::{PROJECT_FILE, ProjectTarget, backup_name, project_apply, project_status};
