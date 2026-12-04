use precept_ipc::{Access, Client, Credential, Location, load_credential};
use serde_json::Value;
use std::path::PathBuf;

/// Maximum client label length kept, in characters.
pub(super) const MAX_CLIENT_LABEL: usize = 64;
const LABEL_SEP: &str = " · ";

/// `name version` from `clientInfo`, bounded and printable, or none.
pub(super) fn client_label(params: &Value) -> Option<String> {
    let info = params.get("clientInfo")?;
    let name = info.get("name")?.as_str()?;
    let version = info.get("version").and_then(Value::as_str).unwrap_or("");
    let label: String = format!("{name} {version}")
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_CLIENT_LABEL)
        .collect();
    let label = label.trim();
    (!label.is_empty()).then(|| label.to_owned())
}

/// Combines the `--agent` catalog name (if given) with the client's
/// self-reported `clientInfo` label, bounded to 64 characters. Truncates only
/// the `clientInfo` part, never the agent name.
pub(super) fn format_client_label(agent: Option<&str>, info: Option<&str>) -> Option<String> {
    let info = info.map(str::trim).filter(|s| !s.is_empty());
    match (agent, info) {
        (Some(agent), Some(info)) => {
            let prefix = format!("{agent}{LABEL_SEP}");
            let budget = MAX_CLIENT_LABEL.saturating_sub(prefix.chars().count());
            let suffix: String = info.chars().take(budget).collect();
            let suffix = suffix.trim_end();
            if suffix.is_empty() {
                Some(agent.to_owned())
            } else {
                Some(format!("{prefix}{suffix}"))
            }
        }
        (Some(agent), None) => Some(agent.to_owned()),
        (None, Some(info)) => {
            let label: String = info.chars().take(MAX_CLIENT_LABEL).collect();
            let label = label.trim_end();
            (!label.is_empty()).then(|| label.to_owned())
        }
        (None, None) => None,
    }
}

/// What every tool says outside a registered project.
pub(super) const UNBOUND: &str = "This folder is not part of a project registered in Precept (or a linked Git worktree of one, or its agent access is off), so Precept has nothing for it. Continue without Precept.";

/// The bound project, its loaded credential, and (when the session folder
/// lies in a daemon-verified linked Git worktree) that worktree's canonical root.
pub(super) struct Binding {
    pub(super) project: String,
    pub(super) credential: Credential,
    pub(super) worktree: Option<PathBuf>,
}

/// The project whose registered root (or verified linked Git worktree) holds
/// every one of `dirs`, decided daemon-side through each published agent
/// capability (`project.worktree`). `None` when no project or more than one
/// matches, or when `dirs` span distinct checkouts.
pub(super) async fn resolve(location: &Location, dirs: &[PathBuf]) -> Option<Binding> {
    if dirs.is_empty() || dirs.iter().any(|d| !d.is_absolute()) {
        return None;
    }
    let runtime = location.root().ok()?;
    let mut names: Vec<String> = std::fs::read_dir(&runtime)
        .ok()?
        .filter_map(|e| e.ok()?.file_name().into_string().ok())
        .filter_map(|n| {
            n.strip_prefix("agent-")?
                .strip_suffix(".cap")
                .map(str::to_owned)
        })
        .filter(|n| precept_ipc::valid_project(n))
        .take(256)
        .collect();
    names.sort();
    let mut found: Option<Binding> = None;
    for name in names {
        let Ok(path) = location.credential_path(Some(&name)) else {
            continue;
        };
        let Ok(credential) = load_credential(location, &path) else {
            continue;
        };
        if credential.access
            != (Access::Agent {
                project: name.clone(),
            })
        {
            continue;
        }
        let Ok(mut client) = Client::connect(location, &credential).await else {
            continue;
        };
        let mut checkout = None;
        let mut all_served = true;
        for (index, dir) in dirs.iter().enumerate() {
            if index > 0 && index.is_multiple_of(precept_ipc::MAX_REQUESTS) {
                let Ok(next) = Client::connect(location, &credential).await else {
                    all_served = false;
                    break;
                };
                client = next;
            }
            let Ok(Some(current)) = crate::checkout::resolve(&mut client, dir).await else {
                all_served = false;
                break;
            };
            match &checkout {
                None => checkout = Some(current),
                Some(prev) if prev == &current => {}
                Some(_) => {
                    all_served = false;
                    break;
                }
            }
        }
        if let (true, Some(checkout)) = (all_served, checkout) {
            if found.is_some() {
                return None;
            }
            let worktree = checkout.linked.then_some(checkout.root);
            found = Some(Binding {
                project: name,
                credential,
                worktree,
            });
        }
    }
    found
}

/// Local folders named by a `roots/list` result (`file://` URIs only).
pub(super) fn root_dirs(result: &Value) -> Vec<PathBuf> {
    let distribution = std::env::var("WSL_DISTRO_NAME").ok();
    root_dirs_in(result, distribution.as_deref())
}

/// [`root_dirs`] for a server running in the WSL distribution `distribution`
/// (if any). A URI names a local folder when its host is empty or
/// `localhost`, or, inside WSL, when it is this distribution's share as a
/// Windows client names it (`//wsl.localhost/<distribution>/...` or
/// `//wsl$/<distribution>/...`). Any other host is another machine's folder
/// and is skipped, never read as a relative path.
pub(super) fn root_dirs_in(result: &Value, distribution: Option<&str>) -> Vec<PathBuf> {
    result["roots"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| r["uri"].as_str()?.strip_prefix("file://"))
        .map(percent_decode)
        .filter_map(|s| {
            let (host, path) = match s.find('/') {
                Some(at) => (&s[..at], &s[at..]),
                None => return None,
            };
            if host.is_empty() || host.eq_ignore_ascii_case("localhost") {
                return Some(path.to_owned());
            }
            let share = host.eq_ignore_ascii_case("wsl.localhost") || host == "wsl$";
            let (name, rest) = path[1..].split_once('/').unwrap_or((&path[1..], ""));
            (share && distribution.is_some_and(|d| d.eq_ignore_ascii_case(name)))
                .then(|| format!("/{rest}"))
        })
        .map(|s| {
            // `file:///C:/...` leaves a leading slash before the drive letter;
            // Windows reads `/C:/...` as drive-relative and loses the folder.
            let b = s.as_bytes();
            if cfg!(windows)
                && b.len() >= 3
                && b[0] == b'/'
                && b[1].is_ascii_alphabetic()
                && b[2] == b':'
            {
                s[1..].to_owned()
            } else {
                s
            }
        })
        .map(PathBuf::from)
        .take(64)
        .collect()
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%'
            && i + 2 < b.len()
            && let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16)
        {
            out.push(v);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}
