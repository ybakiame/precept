//! Qoder's MCP entry: one project-local `precept` entry in
//! `.qoder/settings.local.json`, shared by Qoder and Qoder CN, with the
//! registered root as `cwd` (their client offers no MCP roots), written
//! through the pinned repository writer. Applying it also removes both
//! editions' old user-level entries.
use super::{
    Launch, SERVER, apply, exact, found, json_edit, legacy, project_local, qoder_users,
    read_config, status,
};
use precept_core::{
    agents::Agent,
    pointer,
    repo_fs::{FileRead, Repository},
};
use precept_ipc::Error;
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs, path::Path};

/// Qoder and Qoder CN share this project-local MCP file.
pub const PROJECT_FILE: &str = ".qoder/settings.local.json";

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
    pub client: &'static Agent,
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
    let effective = super::project_launch(launch, target.client);
    let state = found(target.client, current.as_deref(), SERVER);
    let installed = matches!(state, Some(Some(_)));
    let mut legacy_users = serde_json::Map::new();
    let mut migration_errors = serde_json::Map::new();
    let mut migration_pending = false;
    for legacy_client in qoder_users() {
        match status(home, legacy_client, launch) {
            Ok(user) => {
                let malformed = user["malformed"] == true;
                let pending = user["installed"] == true
                    || malformed
                    || user["legacy"].as_u64().unwrap_or_default() > 0;
                migration_pending |= pending;
                if malformed {
                    migration_errors.insert(
                        legacy_client.name.into(),
                        json!(Error::InvalidRequest.to_string()),
                    );
                }
                legacy_users.insert(legacy_client.name.into(), legacy_user(user));
            }
            Err(error) => {
                migration_pending = true;
                migration_errors.insert(legacy_client.name.into(), json!(error.to_string()));
                legacy_users.insert(
                    legacy_client.name.into(),
                    json!({
                        "file": format!("~/{}", legacy_client.mcp_file),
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
        "current": exact(&state, &effective),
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
    if !project_local(target.client) {
        return Err(Error::InvalidRequest);
    }
    let current = read_repo(root, PROJECT_FILE)?;
    let actual = current.as_ref().map(|t| pointer::digest(t.as_bytes()));
    if actual.as_deref() != expected {
        return Err(Error::Conflict);
    }
    let present = found(target.client, current.as_deref(), SERVER).ok_or(Error::InvalidRequest)?;
    let effective = super::project_launch(launch, target.client);
    let already = exact(&Some(present), &effective);
    let old = legacy(target.client, current.as_deref());
    let next = if enabled && already && old.is_empty() {
        current.clone().unwrap_or_default()
    } else {
        json_edit(target.client, current.as_deref(), &effective, enabled)?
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
    for legacy_client in qoder_users() {
        let path = home.join(legacy_client.mcp_file);
        let user = match read_config(&path) {
            Ok(user) => user,
            Err(error) => {
                migration_errors.insert(legacy_client.name.into(), json!(error.to_string()));
                continue;
            }
        };
        let malformed = user.as_deref().is_some_and(|text| {
            !text.trim().is_empty() && found(legacy_client, Some(text), SERVER).is_none()
        });
        if malformed {
            migration_errors.insert(
                legacy_client.name.into(),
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
        let wanted = legacy_expected.get(legacy_client.name).cloned().flatten();
        let digest = user.as_ref().map(|text| pointer::digest(text.as_bytes()));
        if digest.as_deref() != wanted.as_deref() {
            migration_errors.insert(
                legacy_client.name.into(),
                json!(Error::Conflict.to_string()),
            );
            continue;
        }
        match apply(home, legacy_client, launch, false, wanted.as_deref()) {
            Ok(cleaned) => {
                if cleaned["action"] != "unchanged"
                    && let Some(digest) = cleaned["sha256"].as_str()
                {
                    migration_written.insert(legacy_client.name.into(), json!(digest));
                }
            }
            Err(error) => {
                migration_errors.insert(legacy_client.name.into(), json!(error.to_string()));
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
