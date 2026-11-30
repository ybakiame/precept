//! Integrations Precept writes for the operator, each only on an explicit
//! Operator action that names the digest of the file it previewed:
//! - `repo`: Precept-marked blocks in a registered repository (the AGENTS.md
//!   pointer and the Git exclude block);
//! - `hooks`: Precept's hook entries in each agent's own configuration, in the
//!   format the agent catalog (`precept_core::agents`) names (`json`, `kimi`);
//! - `service`: the daemon's integration requests.
use precept_core::pointer;
use precept_ipc::Error;
use std::{fs, io::Write, path::Path};

mod hooks;
mod json;
mod kimi;
mod repo;
mod service;

pub use hooks::{
    HookEvent, HookLaunch, command, config_file, hook_apply, hook_refresh, hook_status,
};
pub use repo::{apply, exclude_apply, exclude_status, status};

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

/// Whether the program a command line starts (its first word, unquoted)
/// exists as a file.
pub(crate) fn program_exists(command: &str) -> bool {
    let first = match command.chars().next() {
        Some(q @ ('\'' | '"')) => command[1..].split(q).next().unwrap_or(""),
        _ => command.split_whitespace().next().unwrap_or(""),
    };
    !first.is_empty() && Path::new(first).is_file()
}
