//! Shared native operator client. No SQLite or writer dependency, no automatic retry.
use crate::{Access, Client, Error, Location, Result, load_credential};
pub use precept_core::operator::*;
use serde_json::Value;

/// The Operator read/control methods any client may send: the one list the CLI,
/// the GUI client and the WSL bridge all check. The daemon still authorizes each.
pub const CONTROL_METHODS: &[&str] = &[
    "profile.info",
    "profile.preferences.list",
    "profile.preferences.get",
    "profile.review.queue",
    "profile.review.count",
    "profile.review.agent_confirmed",
    "profile.review.inspect",
    "profile.export.pending",
    "profile.sync.status",
    "profile.sync.invitation",
    "profile.sync.preview",
    "project.check",
    "project.list",
    "project.agents",
    "project.propose",
    "project.agent_maintain",
    "project.gate",
    "project.label",
    "project.mcp",
    "settings.get",
    "settings.agent_maintain_personal",
    "settings.session_caps",
    "activity.list",
    "activity.stats",
    "assess.get",
    "context.resolve",
    "integration.pointer",
    "integration.pointer.apply",
    "integration.exclude",
    "integration.exclude.apply",
    "integration.hooks",
    "integration.hooks.apply",
    "integration.mcp",
    "integration.mcp.apply",
    "integration.refresh",
    "integration.refresh.apply",
    "rules.export",
    "rules.export.apply",
    "rules.builtin.export",
    "rules.builtin.export.apply",
    "rules.author.preview",
    "rules.author.apply",
    "rules.lint",
    "import.scan",
    "sessions.list",
    "sessions.history",
    "sessions.decisions",
    "sessions.abandon",
    "memories.list",
    "memories.edit",
    "memories.restore",
    "memories.delete",
    "memories.delete_batch",
    "memories.clear",
    "memories.import",
    "memories.forgotten.list",
    "sessions.delete",
];
/// The Operator's local writes outside `profile.mutate`: project-set and
/// personal-sync changes.
pub const PROJECT_WRITES: &[&str] = &[
    "project.add",
    "project.register",
    "project.relocate",
    "project.remove",
    "project.builtins",
    "builtins.defaults",
    "profile.upgrade_from",
    "profile.upgrade.retry",
    "profile.export",
    "profile.export.import",
    "memories.forgotten.restore",
    "memories.forgotten.delete",
    "profile.sync.init",
    "profile.sync.pair",
    "profile.sync.trust",
    "profile.sync.revoke",
    "profile.sync.rotate",
    "profile.sync.reset",
    "profile.sync.export",
    "profile.sync.abort",
    "profile.sync.apply",
];

pub async fn control(location: &Location, method: &str, params: Value) -> Result<Value> {
    // Internal fixed operator surface; never a helper for shell/remote dispatch.
    if !CONTROL_METHODS.contains(&method) {
        return Err(Error::Unsupported);
    }
    operator_request(location, method, params).await
}

pub async fn mutate(location: &Location, request: &Mutation) -> Result<Value> {
    let params = serde_json::to_value(request).map_err(|_| Error::InvalidRequest)?;
    if serde_json::to_vec(&params)
        .map_err(|_| Error::InvalidRequest)?
        .len()
        > 128 * 1024
    {
        return Err(Error::TooLarge);
    }
    operator_request(location, "profile.mutate", params).await
}

pub async fn project_write(location: &Location, method: &str, params: Value) -> Result<Value> {
    if !PROJECT_WRITES.contains(&method) {
        return Err(Error::Unsupported);
    }
    operator_request(location, method, params).await
}

async fn operator_request(location: &Location, method: &str, params: Value) -> Result<Value> {
    let cap = load_credential(location, &location.credential_path(None)?)?;
    if cap.access != Access::Operator {
        return Err(Error::Unauthorized);
    }
    let mut client = Client::connect(location, &cap)
        .await
        .map_err(connect_error)?;
    client.request(method, params).await
}
/// Fresh random operation identity for an explicitly reviewed UI request only.
pub fn operation_id() -> Result<String> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|_| Error::Unavailable)?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

fn connect_error(e: Error) -> Error {
    // No request was submitted. A closed/incomplete handshake is unavailable,
    // while an explicit role or OS ownership refusal remains Unauthorized/UnsafeRuntime.
    if matches!(e, Error::InvalidRequest | Error::Timeout) {
        Error::Unavailable
    } else {
        e
    }
}
