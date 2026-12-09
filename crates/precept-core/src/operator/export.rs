use super::{Binding, Origin, RuleOptions, Scope, UnregisteredProject};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// Versioned Profile export format identifier.
pub const FORMAT: &str = "precept-profile-export";
/// The version written. Version 1 files (no rule options) still import, with
/// the defaults (everywhere, priority 0, advisory); version 3 may carry
/// project memory and projects.
pub const VERSION: u32 = 3;
/// The most preferences one export or import carries.
pub const MAX_RECORDS: usize = 10_000;
/// The largest export file read back.
pub const MAX_BYTES: u64 = 64 * 1024 * 1024;
/// Prefix for pre-update automatic export files in daemon state.
pub const EXPORT_FILE_PREFIX: &str = "profile-export-";

fn on() -> bool {
    true
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Exported {
    pub scope: Scope,
    pub key: String,
    pub value: String,
    pub tags: Vec<String>,
    pub origin: Origin,
    /// The status in the source Profile (`confirmed`, `suggested`, ...).
    pub status: String,
    /// Where it applies, priority, declared enforcement (v2).
    #[serde(default)]
    pub rule: RuleOptions,
    /// Whether it was switched on in the source Profile (v2; informative).
    #[serde(default = "on")]
    pub enabled: bool,
}

/// One project-memory note (v3).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportedNote {
    pub project: String,
    pub kind: String,
    pub title: String,
    pub body: String,
    #[serde(default)]
    pub pinned: bool,
}

/// One project named by an export file (v3).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportedProject {
    pub name: String,
    pub root: String,
}

/// Complete Profile export document.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Export {
    pub format: String,
    pub version: u32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub projects: Vec<ExportedProject>,
    pub preferences: Vec<Exported>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub memory: Vec<ExportedNote>,
    /// Indexes of records in the file whose scope no longer exists
    /// (`environment`: machine facts are project memory now); skipped.
    #[serde(skip)]
    pub dropped: Vec<usize>,
}

/// Why parsing a Profile export failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportParseError {
    InvalidFormat,
    Version,
    TooLarge,
}

/// Parses and validates a Profile export JSON payload, dropping retired `environment`
/// scope entries while preserving their original file indexes in `Export::dropped`.
pub fn parse_export(raw: &[u8]) -> Result<Export, ExportParseError> {
    if raw.len() as u64 > MAX_BYTES {
        return Err(ExportParseError::TooLarge);
    }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct File {
        format: String,
        version: u32,
        #[serde(default)]
        projects: Vec<ExportedProject>,
        preferences: Vec<Value>,
        #[serde(default)]
        memory: Vec<ExportedNote>,
    }
    let file: File = serde_json::from_slice(raw).map_err(|_| ExportParseError::InvalidFormat)?;
    if file.format != FORMAT
        || !(1..=VERSION).contains(&file.version)
        || file.projects.len() > 256
        || file.preferences.len() > MAX_RECORDS
        || file.memory.len() > MAX_RECORDS
    {
        return Err(ExportParseError::Version);
    }
    let mut preferences = Vec::with_capacity(file.preferences.len());
    let mut dropped = Vec::new();
    for (index, p) in file.preferences.into_iter().enumerate() {
        if p.pointer("/scope/kind") == Some(&json!("environment")) {
            dropped.push(index);
            continue;
        }
        preferences.push(serde_json::from_value(p).map_err(|_| ExportParseError::InvalidFormat)?);
    }
    Ok(Export {
        format: file.format,
        version: file.version,
        projects: file.projects,
        preferences,
        memory: file.memory,
        dropped,
    })
}

/// Returns the original `file_index` for every retained record in `export::preferences`.
pub fn file_indexes(export: &Export) -> Vec<usize> {
    let dropped: std::collections::BTreeSet<_> = export.dropped.iter().copied().collect();
    (0..export.preferences.len() + dropped.len())
        .filter(|index| !dropped.contains(index))
        .collect()
}

/// Parsed metadata from a pre-update Profile export filename.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportFileMeta {
    pub file: String,
    pub from_version: String,
    pub timestamp: String,
    pub created_at: String,
    pub seq: u32,
}

fn parse_semver(raw: &str) -> Option<(u64, u64, u64)> {
    let mut parts = raw.split('.');
    let major = parse_uint(parts.next()?)?;
    let minor = parse_uint(parts.next()?)?;
    let patch = parse_uint(parts.next()?)?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

fn parse_uint(raw: &str) -> Option<u64> {
    if raw.is_empty()
        || !raw.bytes().all(|b| b.is_ascii_digit())
        || (raw.len() > 1 && raw.starts_with('0'))
    {
        return None;
    }
    raw.parse().ok()
}

fn valid_compact_utc(raw: &str) -> Option<String> {
    if raw.len() != 16 {
        return None;
    }
    let b = raw.as_bytes();
    if b[8] != b'T' || b[15] != b'Z' {
        return None;
    }
    for (i, byte) in b.iter().enumerate() {
        if i != 8 && i != 15 && !byte.is_ascii_digit() {
            return None;
        }
    }
    let year: u32 = raw[0..4].parse().ok()?;
    let month: u32 = raw[4..6].parse().ok()?;
    let day: u32 = raw[6..8].parse().ok()?;
    let hour: u32 = raw[9..11].parse().ok()?;
    let min: u32 = raw[11..13].parse().ok()?;
    let sec: u32 = raw[13..15].parse().ok()?;
    if year < 1970 || !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    if hour > 23 || min > 59 || sec > 59 {
        return None;
    }
    Some(format!(
        "{year:04}-{month:02}-{day:02}T{hour:02}:{min:02}:{sec:02}Z"
    ))
}

/// Formats `unix_secs` into `(YYYYMMDDTHHMMSSZ, YYYY-MM-DDTHH:MM:SSZ)`.
pub fn format_utc_compact(unix_secs: u64) -> (String, String) {
    let days = (unix_secs / 86_400) as i64;
    let z = days + 719_468;
    let era = z / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let mut y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    y += i64::from(m <= 2);
    let hour = (unix_secs % 86_400) / 3600;
    let min = (unix_secs % 3600) / 60;
    let sec = unix_secs % 60;
    (
        format!("{y:04}{m:02}{d:02}T{hour:02}{min:02}{sec:02}Z"),
        format!("{y:04}-{m:02}-{d:02}T{hour:02}:{min:02}:{sec:02}Z"),
    )
}

/// Builds a safe pre-update export filename (`profile-export-<version>-<ts>[-<seq>].json`).
pub fn export_filename(from_version: &str, compact_utc: &str, seq: u32) -> Option<String> {
    parse_semver(from_version)?;
    valid_compact_utc(compact_utc)?;
    if seq > 99 {
        return None;
    }
    if seq == 0 {
        Some(format!(
            "{EXPORT_FILE_PREFIX}{from_version}-{compact_utc}.json"
        ))
    } else {
        Some(format!(
            "{EXPORT_FILE_PREFIX}{from_version}-{compact_utc}-{seq}.json"
        ))
    }
}

/// Parses and strictly validates a bare pre-update export filename (rejects paths,
/// traversal, bad versions, or malformed timestamps).
pub fn parse_export_filename(name: &str) -> Option<ExportFileMeta> {
    if name.contains('/') || name.contains('\\') || name.contains('\0') || name.contains("..") {
        return None;
    }
    let stem = name
        .strip_prefix(EXPORT_FILE_PREFIX)?
        .strip_suffix(".json")?;
    let (from_version, rest) = stem.split_once('-')?;
    parse_semver(from_version)?;
    let (timestamp, seq) = match rest.split_once('-') {
        Some((ts, suffix)) => {
            let seq = parse_uint(suffix)?;
            if !(1..=99).contains(&seq) {
                return None;
            }
            (ts, seq as u32)
        }
        None => (rest, 0),
    };
    let created_at = valid_compact_utc(timestamp)?;
    Some(ExportFileMeta {
        file: name.to_owned(),
        from_version: from_version.to_owned(),
        timestamp: timestamp.to_owned(),
        created_at,
        seq,
    })
}

/// Returns true iff `from` is a strictly older semantic version than `current`.
pub fn is_older_version(from: &str, current: &str) -> bool {
    match (parse_semver(from), parse_semver(current)) {
        (Some(a), Some(b)) => a < b,
        _ => false,
    }
}

/// Receipt returned by daemon-side `profile.export`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportReceipt {
    pub file: String,
    pub from_version: String,
    pub created_at: String,
    pub rules: usize,
    pub projects: usize,
}

/// Planned action for a project referenced in a pending pre-update export.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PendingProjectAction {
    Ready,
    Register,
    Add,
    Skip,
}

/// One project listed in a pending pre-update export preview.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PendingExportProject {
    pub name: String,
    pub action: PendingProjectAction,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// One rule offered in a pending pre-update export preview.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PendingExportRule {
    pub file_index: usize,
    pub scope: Scope,
    pub key: String,
    pub value: String,
    pub tags: Vec<String>,
    pub origin: Origin,
    pub status: String,
    #[serde(default)]
    pub rule: RuleOptions,
    #[serde(default = "on")]
    pub enabled: bool,
    pub exists: bool,
}

/// One skipped record from a pending pre-update export preview.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PendingExportSkipped {
    pub file_index: usize,
    pub reason: String,
}

/// Pending pre-update export returned by `profile.export.pending`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PendingExport {
    pub file: String,
    pub from_version: String,
    pub created_at: String,
    pub binding: Binding,
    pub projects: Vec<PendingExportProject>,
    pub rules: Vec<PendingExportRule>,
    #[serde(default)]
    pub skipped: Vec<PendingExportSkipped>,
    #[serde(default)]
    pub truncated: bool,
    #[serde(default)]
    pub total_importable: usize,
}

impl std::fmt::Debug for PendingExport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PendingExport")
            .field("file", &self.file)
            .field("from_version", &self.from_version)
            .field("total_importable", &self.total_importable)
            .finish_non_exhaustive()
    }
}

impl PendingExport {
    /// Number of rules in the export that do not already exist in the current Profile.
    pub fn importable_count(&self) -> usize {
        self.total_importable
            .max(self.rules.iter().filter(|r| !r.exists).count())
    }
}

/// Receipt returned by `profile.export.import`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExportImportReceipt {
    pub file: String,
    pub confirmed: usize,
    pub suggested: usize,
    pub skipped: usize,
    pub projects_registered: Vec<String>,
    pub projects_skipped: Vec<UnregisteredProject>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_filename_builds_and_parses_strictly() {
        let (ts, iso) = format_utc_compact(1_765_281_600);
        let name = export_filename("0.7.0", &ts, 0).unwrap();
        assert_eq!(name, "profile-export-0.7.0-20251209T120000Z.json");
        let parsed = parse_export_filename(&name).unwrap();
        assert_eq!(parsed.from_version, "0.7.0");
        assert_eq!(parsed.timestamp, ts);
        assert_eq!(parsed.created_at, iso);
        assert_eq!(parsed.seq, 0);

        let name_seq = export_filename("0.7.0", &ts, 3).unwrap();
        assert_eq!(name_seq, "profile-export-0.7.0-20251209T120000Z-3.json");
        let parsed_seq = parse_export_filename(&name_seq).unwrap();
        assert_eq!(parsed_seq.seq, 3);

        for invalid in [
            "../profile-export-0.7.0-20251209T120000Z.json",
            "dir/profile-export-0.7.0-20251209T120000Z.json",
            "profile-export-0.7.0-20251209T120000Z-0.json",
            "profile-export-0.7.0-20251209T120000Z-100.json",
            "profile-export-0.7-20251209T120000Z.json",
            "profile-export-0.7.0-20251309T120000Z.json",
            "profile-export-0.7.0-20251209T240000Z.json",
            "profile-export-0.7.0-20251209T120000Z.json.bak",
        ] {
            assert!(parse_export_filename(invalid).is_none(), "{invalid}");
        }
    }

    #[test]
    fn semver_comparison_is_numeric_and_strictly_older() {
        assert!(is_older_version("0.7.0", "0.7.1"));
        assert!(is_older_version("0.9.9", "0.10.0"));
        assert!(is_older_version("0.7.1", "1.0.0"));
        assert!(!is_older_version("0.7.1", "0.7.1"));
        assert!(!is_older_version("0.7.2", "0.7.1"));
        assert!(!is_older_version("0.10.0", "0.9.9"));
        assert!(!is_older_version("invalid", "0.7.1"));
    }

    #[test]
    fn parse_export_round_trips_and_drops_environment_with_original_indexes() {
        let raw = br#"{
            "format": "precept-profile-export",
            "version": 3,
            "projects": [{"name": "alpha", "root": "/tmp/alpha"}],
            "preferences": [
                {
                    "scope": {"kind": "global"},
                    "key": "k1",
                    "value": "v1",
                    "tags": ["style"],
                    "origin": "operator",
                    "status": "confirmed"
                },
                {
                    "scope": {"kind": "environment"},
                    "key": "env1",
                    "value": "v-env",
                    "tags": ["tooling"],
                    "origin": "operator",
                    "status": "confirmed"
                },
                {
                    "scope": {"kind": "project", "name": "alpha"},
                    "key": "k2",
                    "value": "v2",
                    "tags": ["git"],
                    "origin": "agent",
                    "status": "suggested",
                    "enabled": false
                }
            ]
        }"#;
        let parsed = parse_export(raw).unwrap();
        assert_eq!(parsed.dropped, vec![1]);
        assert_eq!(file_indexes(&parsed), vec![0, 2]);
        assert_eq!(parsed.preferences.len(), 2);
        assert_eq!(parsed.preferences[0].key, "k1");
        assert!(parsed.preferences[0].enabled);
        assert_eq!(parsed.preferences[1].key, "k2");
        assert!(!parsed.preferences[1].enabled);
    }
}
