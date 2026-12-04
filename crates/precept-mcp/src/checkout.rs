use precept_ipc::{Client, Error, Result};
use serde_json::json;
use std::path::{Path, PathBuf};

#[derive(PartialEq, Eq)]
pub(super) struct Checkout {
    pub(super) root: PathBuf,
    pub(super) linked: bool,
}

/// Ask the daemon to authorize the path. Recover the root from the path we
/// already have and the authorized depth, without a private path in the reply.
pub(super) async fn resolve(client: &mut Client, path: &Path) -> Result<Option<Checkout>> {
    let answer = client
        .request("project.worktree", json!({"path": path}))
        .await?;
    if answer["served"] == json!(false) {
        return Ok(None);
    }
    let linked = match answer["kind"].as_str() {
        Some("main") => false,
        Some("worktree") => true,
        _ => return Err(Error::InvalidRequest),
    };
    let depth = answer["root_depth"]
        .as_u64()
        .and_then(|depth| usize::try_from(depth).ok())
        .ok_or(Error::InvalidRequest)?;
    let path = path.canonicalize().map_err(|_| Error::ScopeMismatch)?;
    let root = path.ancestors().nth(depth).ok_or(Error::InvalidRequest)?;
    Ok(Some(Checkout {
        root: root.to_path_buf(),
        linked,
    }))
}
