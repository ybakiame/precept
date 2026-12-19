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
/// the launch directory, as verified by the daemon through each project capability.
/// Ambiguous matches serve nothing.
pub(super) async fn resolve(location: &Location, dir: &std::path::Path) -> Option<Binding> {
    if !dir.is_absolute() {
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
        if let Ok(Some(checkout)) = crate::checkout::resolve(&mut client, dir).await {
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
