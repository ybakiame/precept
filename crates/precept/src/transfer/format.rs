pub use precept_ipc::operator::export::{
    Export, ExportParseError, Exported, ExportedNote, ExportedProject, FORMAT, MAX_BYTES,
    MAX_RECORDS, VERSION, file_indexes, parse_export,
};
use precept_ipc::{Error, Result};
use std::{io::Write, path::Path};

/// Which project memory an export carries.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MemoryChoice {
    None,
    /// Cautions, lessons and attempts.
    Notes,
    /// Those and this machine's environment notes.
    WithEnvironment,
}

/// Writes `export` to a new private file (never overwrites).
pub fn write_new(path: &Path, export: &Export) -> Result<()> {
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(path).map_err(|e| match e.kind() {
        std::io::ErrorKind::AlreadyExists => Error::Conflict,
        _ => Error::Unavailable,
    })?;
    let raw = serde_json::to_vec_pretty(export).map_err(|_| Error::Unavailable)?;
    file.write_all(&raw).map_err(|_| Error::Unavailable)?;
    file.sync_all().map_err(|_| Error::Unavailable)
}

/// Reads and validates an export file.
pub fn read(path: &Path) -> Result<Export> {
    let meta = std::fs::metadata(path).map_err(|_| Error::NotFound)?;
    if !meta.is_file() || meta.len() > MAX_BYTES {
        return Err(Error::InvalidRequest);
    }
    let raw = std::fs::read(path).map_err(|_| Error::Unavailable)?;
    parse_export(&raw).map_err(|err| match err {
        ExportParseError::InvalidFormat | ExportParseError::TooLarge => Error::InvalidRequest,
        ExportParseError::Version => Error::Version,
    })
}

/// Whether `prefix` makes valid operation ids (`<prefix>-<index>`).
pub fn valid_prefix(prefix: &str) -> bool {
    !prefix.is_empty()
        && prefix.len() <= 40
        && prefix
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
}

pub(super) fn validate_export(export: &Export) -> Result<()> {
    if export.format != FORMAT || !(1..=VERSION).contains(&export.version) {
        return Err(Error::Version);
    }
    if export.projects.len() > 256
        || export.preferences.len() > MAX_RECORDS
        || export.memory.len() > MAX_RECORDS
    {
        return Err(Error::TooLarge);
    }
    Ok(())
}
