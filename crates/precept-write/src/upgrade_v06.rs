//! Single-module predecessor reader and atomic upgrader for 0.6 (`user_version = 1`) Profiles.
//!
//! The next release line replaces only this module with its own predecessor.
//! Source files are always opened strictly read-only and never modified; backups
//! keep their exact original bytes.
use crate::{Binding, Error, Receipt, RecordVersion, Result, files, profile::random_id};
use precept_core::operator::{
    AppliesTo, Channel, Enforcement, Origin, PRIORITY_MAX, PRIORITY_MIN, RuleOptions, Scope,
    UpgradeStep, canonical_note, proposal_digest, tags_canonical, tags_json,
};
use precept_store::{SqliteStore, native, profile};
use rusqlite::{Connection, OpenFlags, params, types::Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    time::Duration,
};

const V06_USER_VERSION: i64 = 1;
const UPGRADE_NOTE: &str = "Upgraded from 0.6";
const RECEIPT_BATCH: usize = 50;

const V06_PROFILE: &str = r#"CREATE TABLE acp_profile (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
    profile_id TEXT NOT NULL
      CHECK (length(profile_id) = 32 AND profile_id NOT GLOB '*[^0-9a-f]*'),
    generation TEXT NOT NULL
      CHECK (length(generation) = 32 AND generation NOT GLOB '*[^0-9a-f]*'),
    owner_epoch INTEGER NOT NULL CHECK (owner_epoch >= 0),
    next_preference_id INTEGER NOT NULL CHECK (next_preference_id > 0),
    commit_sequence INTEGER NOT NULL CHECK (commit_sequence >= 0),
    next_review_id INTEGER NOT NULL CHECK (next_review_id > 0)
)"#;
const V06_PROJECTS: &str = r#"CREATE TABLE projects (
    name TEXT NOT NULL PRIMARY KEY CHECK (length(name) BETWEEN 1 AND 64),
    root TEXT NOT NULL UNIQUE,
    revision INTEGER NOT NULL CHECK (revision > 0),
    created_at TEXT NOT NULL
)"#;
const V06_PREFERENCES: &str = r#"CREATE TABLE preferences (
    id INTEGER PRIMARY KEY CHECK (id > 0),
    scope TEXT NOT NULL CHECK (scope IN ('global', 'project')),
    project TEXT REFERENCES projects(name) ON DELETE RESTRICT,
    pref_key TEXT NOT NULL CHECK (length(pref_key) BETWEEN 1 AND 120),
    value TEXT NOT NULL CHECK (length(value) BETWEEN 1 AND 4096),
    status TEXT NOT NULL DEFAULT 'suggested'
      CHECK (status IN ('suggested', 'confirmed', 'rejected', 'deprecated')),
    tags TEXT NOT NULL CHECK (length(tags) BETWEEN 4 AND 1024),
    revision INTEGER NOT NULL CHECK (revision > 0),
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    origin TEXT NOT NULL
      CHECK (origin IN ('operator', 'agent')),
    proposal_digest BLOB NOT NULL CHECK (length(proposal_digest) = 32),
    applies_to TEXT NOT NULL CHECK (length(applies_to) BETWEEN 2 AND 16384),
    priority INTEGER NOT NULL CHECK (priority BETWEEN -100 AND 100),
    enforcement TEXT NOT NULL CHECK (enforcement IN ('advisory', 'verify', 'hard')),
    enabled INTEGER NOT NULL CHECK (enabled IN (0, 1)),
    CHECK (
      (scope = 'global' AND project IS NULL) OR
      (scope = 'project' AND project IS NOT NULL)
    )
)"#;
const V06_PREFS_LOOKUP: &str = r#"CREATE INDEX prefs_lookup
    ON preferences(scope, project, status, pref_key)"#;
const V06_HANDOFFS: &str = r#"CREATE TABLE handoffs (
    project TEXT NOT NULL REFERENCES projects(name) ON DELETE RESTRICT,
    task_id TEXT NOT NULL CHECK (length(task_id) BETWEEN 1 AND 120),
    objective TEXT NOT NULL CHECK (length(objective) BETWEEN 1 AND 4000),
    base_sha TEXT NOT NULL,
    branch TEXT NOT NULL,
    worktree_state TEXT NOT NULL,
    worktree_fingerprint TEXT,
    completed TEXT NOT NULL CHECK (length(completed) <= 8000),
    next_action TEXT NOT NULL CHECK (length(next_action) BETWEEN 1 AND 4000),
    validation_json TEXT NOT NULL CHECK (length(validation_json) <= 16000),
    revision INTEGER NOT NULL CHECK (revision > 0),
    updated_at TEXT NOT NULL,
    PRIMARY KEY (project, task_id)
)"#;
const V06_RECEIPTS: &str = r#"CREATE TABLE acp_receipts (
    operation_id TEXT NOT NULL PRIMARY KEY
      CHECK (length(operation_id) BETWEEN 1 AND 64),
    generation TEXT NOT NULL
      CHECK (length(generation) = 32 AND generation NOT GLOB '*[^0-9a-f]*'),
    request_digest BLOB NOT NULL CHECK (length(request_digest) = 32),
    commit_sequence INTEGER NOT NULL UNIQUE CHECK (commit_sequence > 0),
    result_json TEXT NOT NULL
      CHECK (length(result_json) BETWEEN 1 AND 65536)
)"#;
const V06_REVIEW_DECISIONS: &str = r#"CREATE TABLE acp_review_decisions (
    id INTEGER PRIMARY KEY CHECK (id > 0),
    scope TEXT NOT NULL CHECK (scope IN ('global', 'project')),
    project TEXT REFERENCES projects(name) ON DELETE RESTRICT,
    preference_id INTEGER NOT NULL CHECK (preference_id > 0),
    action TEXT NOT NULL
      CHECK (action IN ('confirm', 'reject', 'deprecate', 'demote', 'delete', 'enable', 'disable', 'replace')),
    from_revision INTEGER NOT NULL CHECK (from_revision > 0),
    to_revision INTEGER NOT NULL CHECK (to_revision > 0),
    proposal_digest BLOB NOT NULL CHECK (length(proposal_digest) = 32),
    receipt_commit_sequence INTEGER NOT NULL CHECK (receipt_commit_sequence > 0),
    channel TEXT NOT NULL CHECK (channel IN ('cli', 'desktop')),
    decided_at TEXT NOT NULL,
    note TEXT CHECK (note IS NULL OR length(note) BETWEEN 1 AND 500),
    replaced_by INTEGER CHECK (replaced_by IS NULL OR replaced_by > preference_id),
    CHECK ((action = 'replace') = (replaced_by IS NOT NULL)),
    CHECK (note IS NULL OR action IN ('confirm', 'reject', 'deprecate', 'replace')),
    CHECK (
      (scope = 'global' AND project IS NULL) OR
      (scope = 'project' AND project IS NOT NULL)
    )
)"#;
const V06_REVIEW_LOOKUP: &str = r#"CREATE INDEX review_lookup
    ON acp_review_decisions(scope, project, preference_id, id)"#;
const V06_DDL: [&str; 8] = [
    V06_PROFILE,
    V06_PROJECTS,
    V06_PREFERENCES,
    V06_PREFS_LOOKUP,
    V06_HANDOFFS,
    V06_RECEIPTS,
    V06_REVIEW_DECISIONS,
    V06_REVIEW_LOOKUP,
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct V06Project {
    pub name: String,
    pub root: PathBuf,
    pub created_at: String,
}

#[derive(Clone, Debug)]
struct V06Preference {
    scope: String,
    project: Option<String>,
    key: String,
    value: String,
    status: String,
    tags_json: String,
    created_at: String,
    updated_at: String,
    origin: String,
    proposal_digest: Vec<u8>,
    applies_to_json: String,
    priority: i64,
    enforcement: String,
    enabled: bool,
}

#[derive(Clone, Debug)]
pub struct V06Data {
    pub profile_id: String,
    pub projects: Vec<V06Project>,
    preferences: Vec<V06Preference>,
    pub handoffs_skipped: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpgradeCounts {
    pub confirmed_rules: u64,
    pub disabled_rules: u64,
    pub suggested_rules: u64,
    pub deprecated_skipped: u64,
    pub rejected_skipped: u64,
    pub handoffs_skipped: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UpgradeOutput {
    pub binding: Binding,
    pub counts: UpgradeCounts,
    pub backup_path: PathBuf,
    pub projects: Vec<V06Project>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpgradeFault {
    None,
    #[cfg(test)]
    BeforePublish,
    #[cfg(test)]
    AfterBackupBeforeSwitch,
}

fn normalize_sql(s: &str) -> String {
    let mut quote = false;
    let mut out = String::new();
    for c in s.chars() {
        if c == '\'' {
            quote = !quote;
            out.push(c);
        } else if quote {
            out.push(c);
        } else if !c.is_whitespace() {
            out.push(c.to_ascii_lowercase());
        }
    }
    out
}

fn open_readonly(path: &Path) -> Result<(Connection, fs::File)> {
    files::validate_name(path)?;
    let parent = path.parent().ok_or(Error::UnsafeWorkspace)?;
    files::check_parent(parent)?;
    let guard = files::open_guard(path, false)?;
    files::live_sidecars(path)?;
    let canonical = path.canonicalize().map_err(|_| Error::UnsafeWorkspace)?;
    let db = Connection::open_with_flags(
        canonical,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|_| Error::IncompatibleSchema)?;
    db.busy_timeout(Duration::from_millis(100))
        .map_err(|_| Error::IncompatibleSchema)?;
    db.set_limit(rusqlite::limits::Limit::SQLITE_LIMIT_LENGTH, 256 * 1024)
        .map_err(|_| Error::IncompatibleSchema)?;
    for (name, value) in [
        ("query_only", true),
        ("foreign_keys", true),
        ("trusted_schema", false),
    ] {
        db.pragma_update(None, name, value)
            .map_err(|_| Error::IncompatibleSchema)?;
    }
    native::check(&db, &guard).map_err(|_| Error::UnsafeWorkspace)?;
    Ok((db, guard))
}

fn inspect_v06(db: &Connection) -> Result<()> {
    let version: i64 = db
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .map_err(|_| Error::IncompatibleSchema)?;
    if version != V06_USER_VERSION {
        return Err(Error::UnsupportedVersion);
    }
    let mut expected: BTreeMap<String, (String, Option<String>)> = V06_DDL
        .iter()
        .map(|ddl| {
            let mut words = ddl.split_whitespace();
            words.next();
            let kind = words.next().unwrap().to_ascii_lowercase();
            let name = words.next().unwrap().to_owned();
            (name, (kind, Some(normalize_sql(ddl))))
        })
        .collect();
    for index in [
        "sqlite_autoindex_projects_1",
        "sqlite_autoindex_projects_2",
        "sqlite_autoindex_handoffs_1",
        "sqlite_autoindex_acp_receipts_1",
        "sqlite_autoindex_acp_receipts_2",
    ] {
        expected.insert(index.into(), ("index".into(), None));
    }
    let mut stmt = db
        .prepare("SELECT name,type,sql FROM sqlite_schema")
        .map_err(|_| Error::IncompatibleSchema)?;
    let actual = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                (
                    r.get::<_, String>(1)?,
                    r.get::<_, Option<String>>(2)?.map(|s| normalize_sql(&s)),
                ),
            ))
        })
        .map_err(|_| Error::IncompatibleSchema)?
        .collect::<rusqlite::Result<BTreeMap<_, _>>>()
        .map_err(|_| Error::IncompatibleSchema)?;
    if actual != expected {
        return Err(Error::IncompatibleSchema);
    }
    Ok(())
}

/// Returns `Ok(true)` strictly when `path` is a safe regular file whose schema
/// matches the 0.6 (`user_version = 1`) Profile DDL. Files of any other schema
/// or non-SQLite contents return `Ok(false)` without touching the file.
pub fn is_v06_profile(path: &Path) -> Result<bool> {
    let Ok((db, _guard)) = open_readonly(path) else {
        // Distinguish safety refusals from incompatible/non-SQLite contents.
        files::check_parent(path.parent().ok_or(Error::UnsafeWorkspace)?)?;
        files::check_file(path)?;
        return Ok(false);
    };
    Ok(inspect_v06(&db).is_ok())
}

fn rows_capped(db: &Connection, sql: &str, cap: usize) -> Result<Vec<Vec<Value>>> {
    let mut stmt = db.prepare(sql).map_err(|_| Error::InvalidRecord)?;
    let n = stmt.column_count();
    let mut result = Vec::new();
    let mut cursor = stmt.query([]).map_err(|_| Error::InvalidRecord)?;
    while let Some(row) = cursor.next().map_err(|_| Error::InvalidRecord)? {
        if result.len() >= cap {
            return Err(Error::InvalidRecord);
        }
        result.push(
            (0..n)
                .map(|i| row.get(i))
                .collect::<rusqlite::Result<Vec<_>>>()
                .map_err(|_| Error::InvalidRecord)?,
        );
    }
    Ok(result)
}

fn string(v: &Value) -> Result<&str> {
    if let Value::Text(s) = v {
        Ok(s)
    } else {
        Err(Error::InvalidRecord)
    }
}

fn integer(v: &Value) -> Result<i64> {
    if let Value::Integer(n) = v {
        Ok(*n)
    } else {
        Err(Error::InvalidRecord)
    }
}

fn positive(v: &Value) -> Result<i64> {
    let n = integer(v)?;
    if n <= 0 {
        Err(Error::InvalidRecord)
    } else {
        Ok(n)
    }
}

fn valid(ok: bool) -> Result<()> {
    if ok {
        Ok(())
    } else {
        Err(Error::InvalidRecord)
    }
}

fn str_valid(v: &Value, max: usize, required: bool) -> Result<&str> {
    let s = string(v)?;
    valid(profile::text(s, max, required))?;
    Ok(s)
}

fn timestamp_valid(s: &str) -> bool {
    if s.len() != 20
        || !s.is_ascii()
        || &s[4..5] != "-"
        || &s[7..8] != "-"
        || &s[10..11] != "T"
        || &s[13..14] != ":"
        || &s[16..17] != ":"
        || &s[19..] != "Z"
    {
        return false;
    }
    let fields = [
        &s[..4],
        &s[5..7],
        &s[8..10],
        &s[11..13],
        &s[14..16],
        &s[17..19],
    ];
    if fields
        .iter()
        .any(|s| !s.bytes().all(|b| b.is_ascii_digit()))
    {
        return false;
    }
    let v: Vec<u32> = fields
        .iter()
        .map(|s| s.parse().unwrap_or(u32::MAX))
        .collect();
    let (y, m, d) = (v[0], v[1], v[2]);
    let leap = y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
    let max = match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if leap {
                29
            } else {
                28
            }
        }
        _ => 0,
    };
    (1970..=9999).contains(&y) && d > 0 && d <= max && v[3] < 24 && v[4] < 60 && v[5] < 60
}

fn stored_tags(raw: &str) -> Option<Vec<String>> {
    let tags: Vec<String> = serde_json::from_str(raw).ok()?;
    (tags_canonical(&tags) && tags_json(&tags) == raw).then_some(tags)
}

fn stored_rule(applies_to: &str, priority: i64, enforcement: &str) -> Option<RuleOptions> {
    let applies: AppliesTo = serde_json::from_str(applies_to).ok()?;
    let rule = RuleOptions {
        priority,
        enforcement: Enforcement::parse(enforcement)?,
        applies_to: applies,
    };
    (rule.applies_to.is_canonical()
        && rule.applies_to.json() == applies_to
        && (PRIORITY_MIN..=PRIORITY_MAX).contains(&priority))
    .then_some(rule)
}

/// Opens and strictly validates a 0.6 Profile read-only.
pub fn read_v06(path: &Path) -> Result<V06Data> {
    let (db, guard) = open_readonly(path)?;
    let tx = db
        .unchecked_transaction()
        .map_err(|_| Error::IncompatibleSchema)?;
    inspect_v06(&tx)?;
    valid(rows_capped(&tx, "PRAGMA integrity_check", 16)? == vec![vec![Value::Text("ok".into())]])?;
    valid(rows_capped(&tx, "PRAGMA foreign_key_check", 16)?.is_empty())?;
    let meta = rows_capped(
        &tx,
        "SELECT singleton,profile_id,generation,owner_epoch,next_preference_id,commit_sequence,next_review_id FROM acp_profile",
        2,
    )?;
    valid(meta.len() == 1)?;
    let m = &meta[0];
    valid(integer(&m[0])? == 1)?;
    let profile_id = string(&m[1])?.to_owned();
    let generation = string(&m[2])?;
    valid(profile::hex(&profile_id, 32) && profile::hex(generation, 32))?;
    let epoch = integer(&m[3])?;
    let next_pref = positive(&m[4])?;
    let seq = integer(&m[5])?;
    let next_review = positive(&m[6])?;
    valid(epoch >= 0 && (0..=4096).contains(&seq))?;

    let mut projects = Vec::new();
    let mut project_names = BTreeSet::new();
    for r in rows_capped(
        &tx,
        "SELECT name,root,revision,created_at FROM projects ORDER BY name",
        4096,
    )? {
        let name = string(&r[0])?;
        valid(profile::name_valid(name))?;
        let root_str = str_valid(&r[1], 128 * 1024, true)?;
        let root = PathBuf::from(root_str);
        valid(root.is_absolute())?;
        positive(&r[2])?;
        let created_at = string(&r[3])?;
        valid(timestamp_valid(created_at))?;
        project_names.insert(name.to_owned());
        projects.push(V06Project {
            name: name.to_owned(),
            root,
            created_at: created_at.to_owned(),
        });
    }

    let mut preferences = Vec::new();
    let mut pref_ids = BTreeMap::new();
    for r in rows_capped(
        &tx,
        "SELECT id,scope,project,pref_key,value,status,tags,revision,created_at,updated_at,origin,proposal_digest,applies_to,priority,enforcement,enabled FROM preferences ORDER BY id",
        4096,
    )? {
        let id = positive(&r[0])?;
        valid(id < next_pref)?;
        let scope = string(&r[1])?;
        let project = match &r[2] {
            Value::Null => {
                valid(scope == "global")?;
                None
            }
            Value::Text(p) => {
                valid(scope == "project" && profile::name_valid(p) && project_names.contains(p))?;
                Some(p.clone())
            }
            _ => return Err(Error::InvalidRecord),
        };
        let key = str_valid(&r[3], 120, true)?.to_owned();
        let value = str_valid(&r[4], 4096, true)?.to_owned();
        let status = string(&r[5])?.to_owned();
        valid(["suggested", "confirmed", "rejected", "deprecated"].contains(&status.as_str()))?;
        let tags_raw = str_valid(&r[6], 1024, true)?.to_owned();
        let tags = stored_tags(&tags_raw).ok_or(Error::InvalidRecord)?;
        positive(&r[7])?;
        let created_at = string(&r[8])?.to_owned();
        let updated_at = string(&r[9])?.to_owned();
        valid(timestamp_valid(&created_at) && timestamp_valid(&updated_at))?;
        let origin = string(&r[10])?.to_owned();
        let origin_enum = Origin::parse(&origin).ok_or(Error::InvalidRecord)?;
        let digest = match &r[11] {
            Value::Blob(b) if b.len() == 32 => b.clone(),
            _ => return Err(Error::InvalidRecord),
        };
        let applies_to_raw = str_valid(&r[12], 16384, true)?.to_owned();
        let priority = integer(&r[13])?;
        let enforcement = string(&r[14])?.to_owned();
        let rule =
            stored_rule(&applies_to_raw, priority, &enforcement).ok_or(Error::InvalidRecord)?;
        let enabled = match integer(&r[15])? {
            0 => false,
            1 => true,
            _ => return Err(Error::InvalidRecord),
        };
        let scope_enum = match scope {
            "global" => Scope::Global,
            "project" => Scope::Project {
                name: project.clone().unwrap_or_default(),
            },
            _ => return Err(Error::InvalidRecord),
        };
        let expected = proposal_digest(
            &scope_enum,
            scope_enum.project(),
            &key,
            &value,
            origin_enum,
            &tags,
            &rule,
        );
        valid(digest == expected)?;
        pref_ids.insert(id, status.clone());
        preferences.push(V06Preference {
            scope: scope.to_owned(),
            project,
            key,
            value,
            status,
            tags_json: tags_raw,
            created_at,
            updated_at,
            origin,
            proposal_digest: digest,
            applies_to_json: applies_to_raw,
            priority,
            enforcement,
            enabled,
        });
    }

    let decisions = rows_capped(
        &tx,
        "SELECT id,preference_id,action,from_revision,to_revision,receipt_commit_sequence,channel,decided_at FROM acp_review_decisions ORDER BY id",
        8192,
    )?;
    for r in decisions {
        let did = positive(&r[0])?;
        valid(did < next_review)?;
        let pid = positive(&r[1])?;
        valid(pref_ids.contains_key(&pid))?;
        let action = string(&r[2])?;
        valid(
            [
                "confirm",
                "reject",
                "deprecate",
                "demote",
                "delete",
                "enable",
                "disable",
                "replace",
            ]
            .contains(&action),
        )?;
        let from = positive(&r[3])?;
        let to = positive(&r[4])?;
        valid(to == from + 1)?;
        let rseq = positive(&r[5])?;
        valid(rseq <= seq)?;
        valid(["cli", "desktop"].contains(&string(&r[6])?))?;
        valid(timestamp_valid(string(&r[7])?))?;
    }

    let handoffs_count = tx
        .query_row("SELECT COUNT(*) FROM handoffs", [], |r| r.get::<_, i64>(0))
        .map_err(|_| Error::InvalidRecord)?;
    valid(handoffs_count >= 0)?;

    native::check(&tx, &guard).map_err(|_| Error::UnsafeWorkspace)?;
    drop(tx);
    db.close().map_err(|_| Error::IoFailure)?;
    drop(guard);

    Ok(V06Data {
        profile_id,
        projects,
        preferences,
        handoffs_skipped: handoffs_count as u64,
    })
}

enum CarriedAction {
    Project {
        name: String,
        root: String,
        created_at: String,
    },
    Preference {
        id: i64,
        pref: Box<V06Preference>,
    },
}

fn channel_str(channel: Channel) -> &'static str {
    match channel {
        Channel::Cli => "cli",
        Channel::Desktop => "desktop",
        Channel::Agent => "cli",
    }
}

fn build_v3_stage(
    stage: &Path,
    data: &V06Data,
    project_roots: &BTreeMap<String, PathBuf>,
    channel: Channel,
) -> Result<(Binding, UpgradeCounts, Vec<V06Project>)> {
    let db = crate::profile::connect(stage, false)?;
    db.execute_batch("BEGIN IMMEDIATE")
        .map_err(crate::sql_error)?;
    for ddl in profile::DDL {
        db.execute_batch(ddl).map_err(crate::sql_error)?;
    }
    db.pragma_update(None, "user_version", profile::VERSION)
        .map_err(crate::sql_error)?;

    let generation = random_id()?;
    let now = profile::timestamp()?;
    db.execute(
        "INSERT INTO acp_profile VALUES(1,?1,?2,0,1,0,1)",
        (&data.profile_id, &generation),
    )
    .map_err(crate::sql_error)?;

    let mut counts = UpgradeCounts {
        confirmed_rules: 0,
        disabled_rules: 0,
        suggested_rules: 0,
        deprecated_skipped: 0,
        rejected_skipped: 0,
        handoffs_skipped: data.handoffs_skipped,
    };

    let mut actions = Vec::new();
    let mut final_projects = Vec::with_capacity(data.projects.len());
    for project in &data.projects {
        let resolved = project_roots
            .get(&project.name)
            .cloned()
            .unwrap_or_else(|| project.root.clone());
        let root_str = resolved.to_str().ok_or(Error::InvalidRecord)?.to_owned();
        final_projects.push(V06Project {
            name: project.name.clone(),
            root: resolved,
            created_at: project.created_at.clone(),
        });
        actions.push(CarriedAction::Project {
            name: project.name.clone(),
            root: root_str,
            created_at: project.created_at.clone(),
        });
    }

    let mut next_pref_id = 1i64;
    for pref in &data.preferences {
        match pref.status.as_str() {
            "confirmed" => {
                if pref.enabled {
                    counts.confirmed_rules += 1;
                } else {
                    counts.disabled_rules += 1;
                }
                actions.push(CarriedAction::Preference {
                    id: next_pref_id,
                    pref: Box::new(pref.clone()),
                });
                next_pref_id = next_pref_id.checked_add(1).ok_or(Error::Capacity)?;
            }
            "suggested" => {
                counts.suggested_rules += 1;
                actions.push(CarriedAction::Preference {
                    id: next_pref_id,
                    pref: Box::new(pref.clone()),
                });
                next_pref_id = next_pref_id.checked_add(1).ok_or(Error::Capacity)?;
            }
            "deprecated" => counts.deprecated_skipped += 1,
            "rejected" => counts.rejected_skipped += 1,
            _ => return Err(Error::InvalidRecord),
        }
    }

    let channel_name = channel_str(channel);
    let upgrade_note = canonical_note(Some(UPGRADE_NOTE))
        .flatten()
        .ok_or(Error::InvalidRecord)?;
    let mut seq = 0i64;
    let mut next_review_id = 1i64;

    for chunk in actions.chunks(RECEIPT_BATCH) {
        seq = seq.checked_add(1).ok_or(Error::Capacity)?;
        if seq > 4096 {
            return Err(Error::Capacity);
        }
        let mut versions: BTreeMap<(String, String, String), RecordVersion> = BTreeMap::new();
        for item in chunk {
            match item {
                CarriedAction::Project {
                    name,
                    root,
                    created_at,
                } => {
                    db.execute(
                        "INSERT INTO projects VALUES(?1,?2,1,?3)",
                        params![name, root, created_at],
                    )
                    .map_err(crate::sql_error)?;
                    versions.insert(
                        ("project".into(), String::new(), name.clone()),
                        RecordVersion {
                            kind: "project".into(),
                            project: String::new(),
                            record_id: name.clone(),
                            revision: 1,
                            deleted: false,
                        },
                    );
                }
                CarriedAction::Preference { id, pref } => {
                    let (target_revision, enabled_int) = match pref.status.as_str() {
                        "confirmed" if pref.enabled => (2i64, 1i64),
                        "confirmed" => (3i64, 0i64),
                        "suggested" => (1i64, 1i64),
                        _ => return Err(Error::InvalidRecord),
                    };
                    db.execute(
                        "INSERT INTO preferences(id,scope,project,pref_key,value,status,tags,revision,created_at,updated_at,origin,proposal_digest,applies_to,priority,enforcement,enabled) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16)",
                        params![
                            id,
                            pref.scope,
                            pref.project,
                            pref.key,
                            pref.value,
                            pref.status,
                            pref.tags_json,
                            target_revision,
                            pref.created_at,
                            pref.updated_at,
                            pref.origin,
                            pref.proposal_digest,
                            pref.applies_to_json,
                            pref.priority,
                            pref.enforcement,
                            enabled_int,
                        ],
                    )
                    .map_err(crate::sql_error)?;
                    if pref.status == "confirmed" {
                        db.execute(
                            "INSERT INTO acp_review_decisions(id,scope,project,preference_id,action,from_revision,to_revision,proposal_digest,receipt_commit_sequence,channel,decided_at,note) VALUES(?1,?2,?3,?4,'confirm',1,2,?5,?6,?7,?8,?9)",
                            params![
                                next_review_id,
                                pref.scope,
                                pref.project,
                                id,
                                pref.proposal_digest,
                                seq,
                                channel_name,
                                now,
                                upgrade_note,
                            ],
                        )
                        .map_err(crate::sql_error)?;
                        next_review_id = next_review_id.checked_add(1).ok_or(Error::Capacity)?;
                        if !pref.enabled {
                            db.execute(
                                "INSERT INTO acp_review_decisions(id,scope,project,preference_id,action,from_revision,to_revision,proposal_digest,receipt_commit_sequence,channel,decided_at) VALUES(?1,?2,?3,?4,'disable',2,3,?5,?6,?7,?8)",
                                params![
                                    next_review_id,
                                    pref.scope,
                                    pref.project,
                                    id,
                                    pref.proposal_digest,
                                    seq,
                                    channel_name,
                                    now,
                                ],
                            )
                            .map_err(crate::sql_error)?;
                            next_review_id =
                                next_review_id.checked_add(1).ok_or(Error::Capacity)?;
                        }
                    }
                    versions.insert(
                        ("preference".into(), String::new(), id.to_string()),
                        RecordVersion {
                            kind: "preference".into(),
                            project: String::new(),
                            record_id: id.to_string(),
                            revision: target_revision,
                            deleted: false,
                        },
                    );
                }
            }
        }
        let operation_id = format!("upgrade-06-{seq:04}");
        let receipt = Receipt {
            generation: generation.clone(),
            operation_id: operation_id.clone(),
            commit_sequence: seq,
            affected: versions.into_values().collect(),
        };
        let result_json = serde_json::to_string(&receipt).map_err(|_| Error::Capacity)?;
        let request_digest = Sha256::digest(result_json.as_bytes()).to_vec();
        db.execute(
            "INSERT INTO acp_receipts VALUES(?1,?2,?3,?4,?5)",
            params![operation_id, generation, request_digest, seq, result_json],
        )
        .map_err(crate::sql_error)?;
    }

    db.execute(
        "UPDATE acp_profile SET next_preference_id=?1, commit_sequence=?2, next_review_id=?3 WHERE singleton=1",
        params![next_pref_id, seq, next_review_id],
    )
    .map_err(crate::sql_error)?;

    let verified = profile::verify(&db)?;
    let expected_binding = Binding {
        profile_id: data.profile_id.clone(),
        generation,
        owner_epoch: 0,
    };
    if verified.binding != expected_binding {
        return Err(Error::Verification);
    }
    db.execute_batch("COMMIT").map_err(crate::sql_error)?;
    db.close().map_err(|_| Error::IoFailure)?;
    Ok((expected_binding, counts, final_projects))
}

fn verify_and_sync_stage(stage: &Path, expected_binding: &Binding) -> Result<()> {
    let reader = SqliteStore::open(stage)?;
    if &reader.metadata()?.binding != expected_binding {
        return Err(Error::Verification);
    }
    drop(reader);
    files::sidecars(stage)?;
    files::check_file(stage)?;
    fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(stage)
        .map_err(|_| Error::IoFailure)?
        .sync_all()
        .map_err(|_| Error::IoFailure)?;
    Ok(())
}

fn backup_candidate(path: &Path, attempt: usize) -> Result<PathBuf> {
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or(Error::UnsafeWorkspace)?;
    let suffix = if attempt == 0 {
        format!("{name}.0.6.bak")
    } else {
        format!("{name}.0.6.bak.{}", attempt + 1)
    };
    let candidate = path.parent().ok_or(Error::UnsafeWorkspace)?.join(suffix);
    files::validate_name(&candidate)?;
    Ok(candidate)
}

fn find_free_backup_path(path: &Path) -> Result<(PathBuf, usize)> {
    for attempt in 0..10_000 {
        let candidate = backup_candidate(path, attempt)?;
        if fs::symlink_metadata(&candidate).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
        {
            return Ok((candidate, attempt));
        }
    }
    Err(Error::Collision)
}

/// Atomically upgrades a 0.6 Profile in place at `path`, keeping the original
/// byte-identical as `<filename>.0.6.bak` (adding `.2`, `.3`, ... if needed so
/// an existing backup is never overwritten).
pub fn upgrade_in_place(
    path: &Path,
    project_roots: &BTreeMap<String, PathBuf>,
    channel: Channel,
    mut on_step: impl FnMut(UpgradeStep),
    fault: UpgradeFault,
) -> Result<UpgradeOutput> {
    files::validate_name(path)?;
    let parent = path.parent().ok_or(Error::UnsafeWorkspace)?;
    let parent_identity = files::check_parent(parent)?;
    let source_identity = files::check_file(path)?;

    on_step(UpgradeStep::Inspecting);
    let data = read_v06(path)?;

    on_step(UpgradeStep::CopyingRules);
    let stage = parent.join(format!(".precept-upgrade-{}", random_id()?));
    let stage_file = files::create_private(&stage)?;
    drop(stage_file);

    let outcome = (|| -> Result<UpgradeOutput> {
        let (binding, counts, projects) = build_v3_stage(&stage, &data, project_roots, channel)?;
        on_step(UpgradeStep::Verifying);
        verify_and_sync_stage(&stage, &binding)?;

        #[cfg(test)]
        if fault == UpgradeFault::BeforePublish {
            return Err(Error::BeforeCommit);
        }
        #[cfg(not(test))]
        let _ = fault;

        if files::check_parent(parent)? != parent_identity
            || files::check_file(path)? != source_identity
        {
            return Err(Error::UnsafeWorkspace);
        }
        let stage_identity = files::check_file(&stage)?;

        let (mut backup, mut attempt) = find_free_backup_path(path)?;
        loop {
            match files::publish(path, &backup) {
                Ok(()) => break,
                Err(Error::Collision) if attempt + 1 < 10_000 => {
                    attempt += 1;
                    backup = backup_candidate(path, attempt)?;
                }
                Err(e) => return Err(e),
            }
        }

        #[cfg(test)]
        if fault == UpgradeFault::AfterBackupBeforeSwitch {
            let _ = files::publish(&backup, path);
            let _ = files::flush_parent(parent);
            return Err(Error::BeforeCommit);
        }

        if let Err(err) = files::publish(&stage, path) {
            let _ = files::publish(&backup, path);
            let _ = files::flush_parent(parent);
            return Err(err);
        }

        files::flush_parent(parent)?;
        if files::check_file(path)? != stage_identity {
            return Err(Error::OutcomeUnknown);
        }
        if files::check_file(&backup)? != source_identity {
            return Err(Error::OutcomeUnknown);
        }
        let reader = SqliteStore::open(path)?;
        if reader.metadata()?.binding != binding {
            return Err(Error::Verification);
        }

        Ok(UpgradeOutput {
            binding,
            counts,
            backup_path: backup.canonicalize().unwrap_or(backup),
            projects,
        })
    })();

    if stage.exists() {
        let _ = fs::remove_file(&stage);
    }
    outcome
}

/// Reads a 0.6 Profile strictly read-only at `source` and creates a v3 Profile
/// at `destination`, leaving `source` untouched where it was.
pub fn upgrade_from_source(
    source: &Path,
    destination: &Path,
    replace_empty_existing: bool,
    project_roots: &BTreeMap<String, PathBuf>,
    channel: Channel,
    mut on_step: impl FnMut(UpgradeStep),
    fault: UpgradeFault,
) -> Result<UpgradeOutput> {
    files::validate_name(source)?;
    let source_identity = files::check_file(source)?;
    let source_canonical = source.canonicalize().map_err(|_| Error::UnsafeWorkspace)?;

    let (dest_canonical, parent_identity) = if replace_empty_existing {
        files::validate_name(destination)?;
        let parent = destination.parent().ok_or(Error::UnsafeWorkspace)?;
        let parent_identity = files::check_parent(parent)?;
        let _ = files::check_file(destination)?;
        files::sidecars(destination)?;
        let parent_canonical = parent.canonicalize().map_err(|_| Error::UnsafeWorkspace)?;
        let name = destination.file_name().ok_or(Error::UnsafeWorkspace)?;
        (parent_canonical.join(name), parent_identity)
    } else {
        files::destination(destination)?
    };
    let parent = dest_canonical.parent().ok_or(Error::UnsafeWorkspace)?;

    on_step(UpgradeStep::Inspecting);
    let data = read_v06(source)?;

    on_step(UpgradeStep::CopyingRules);
    let stage = parent.join(format!(".precept-upgrade-{}", random_id()?));
    let stage_file = files::create_private(&stage)?;
    drop(stage_file);

    let outcome = (|| -> Result<UpgradeOutput> {
        let (binding, counts, projects) = build_v3_stage(&stage, &data, project_roots, channel)?;
        on_step(UpgradeStep::Verifying);
        verify_and_sync_stage(&stage, &binding)?;

        #[cfg(test)]
        if fault == UpgradeFault::BeforePublish {
            return Err(Error::BeforeCommit);
        }
        #[cfg(not(test))]
        let _ = fault;

        if files::check_parent(parent)? != parent_identity
            || files::check_file(source)? != source_identity
        {
            return Err(Error::UnsafeWorkspace);
        }
        let stage_identity = files::check_file(&stage)?;

        if replace_empty_existing {
            let old = parent.join(format!(".precept-upgrade-old-{}", random_id()?));
            files::publish(&dest_canonical, &old)?;
            if let Err(err) = files::publish(&stage, &dest_canonical) {
                let _ = files::publish(&old, &dest_canonical);
                let _ = files::flush_parent(parent);
                return Err(err);
            }
            let _ = fs::remove_file(&old);
        } else {
            files::publish(&stage, &dest_canonical)?;
        }

        files::flush_parent(parent)?;
        if files::check_file(&dest_canonical)? != stage_identity {
            return Err(Error::OutcomeUnknown);
        }
        if files::check_file(source)? != source_identity {
            return Err(Error::OutcomeUnknown);
        }
        let reader = SqliteStore::open(&dest_canonical)?;
        if reader.metadata()?.binding != binding {
            return Err(Error::Verification);
        }

        Ok(UpgradeOutput {
            binding,
            counts,
            backup_path: source_canonical,
            projects,
        })
    })();

    if stage.exists() {
        let _ = fs::remove_file(&stage);
    }
    outcome
}

#[cfg(test)]
mod tests {
    use super::*;
    use precept_core::operator::Scope;

    type FixtureRule<'a> = (&'a str, Option<&'a str>, &'a str, &'a str, &'a str, bool);

    pub(crate) fn create_v06_fixture(
        path: &Path,
        projects: &[(&str, &Path)],
        rules: &[FixtureRule<'_>],
        handoffs: usize,
    ) {
        let f = files::create_private(path).unwrap();
        drop(f);
        let db = crate::profile::connect(path, false).unwrap();
        db.execute_batch("BEGIN IMMEDIATE").unwrap();
        for ddl in V06_DDL {
            db.execute_batch(ddl).unwrap();
        }
        db.pragma_update(None, "user_version", V06_USER_VERSION)
            .unwrap();
        let pid = "0123456789abcdef0123456789abcdef";
        let generation = "fedcba9876543210fedcba9876543210";
        let now = "2026-11-01T10:00:00Z";
        db.execute(
            "INSERT INTO acp_profile VALUES(1,?1,?2,2,1,0,1)",
            params![pid, generation],
        )
        .unwrap();
        let mut versions = BTreeMap::new();
        for (name, root) in projects {
            db.execute(
                "INSERT INTO projects VALUES(?1,?2,1,?3)",
                params![name, root.to_str().unwrap(), now],
            )
            .unwrap();
            versions.insert(
                ("project".to_owned(), String::new(), (*name).to_owned()),
                RecordVersion {
                    kind: "project".into(),
                    project: String::new(),
                    record_id: (*name).into(),
                    revision: 1,
                    deleted: false,
                },
            );
        }
        let mut pref_id = 1i64;
        let mut review_id = 1i64;
        let mut seq = if projects.is_empty() && rules.is_empty() {
            0i64
        } else {
            1i64
        };
        for (scope, project, key, value, status, enabled) in rules {
            let tags = vec!["style".to_owned()];
            let tags_raw = tags_json(&tags);
            let rule = RuleOptions {
                priority: 10,
                enforcement: Enforcement::Verify,
                applies_to: AppliesTo {
                    languages: vec!["rust".into()],
                    ..Default::default()
                },
            };
            let scope_enum = match *scope {
                "global" => Scope::Global,
                "project" => Scope::Project {
                    name: project.unwrap().to_owned(),
                },
                _ => panic!("bad scope"),
            };
            let digest = proposal_digest(
                &scope_enum,
                scope_enum.project(),
                key,
                value,
                Origin::Operator,
                &tags,
                &rule,
            )
            .to_vec();
            let rev = match *status {
                "suggested" => 1,
                "confirmed" if *enabled => 2,
                "confirmed" => 3,
                _ => 2,
            };
            db.execute(
                "INSERT INTO preferences VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?9,'operator',?10,?11,?12,?13,?14)",
                params![
                    pref_id,
                    scope,
                    project,
                    key,
                    value,
                    status,
                    tags_raw,
                    rev,
                    now,
                    digest,
                    rule.applies_to.json(),
                    rule.priority,
                    rule.enforcement.as_str(),
                    i64::from(*enabled),
                ],
            )
            .unwrap();
            if *status != "suggested" {
                let action = match *status {
                    "confirmed" => "confirm",
                    "deprecated" => "deprecate",
                    "rejected" => "reject",
                    _ => unreachable!(),
                };
                if *status == "deprecated" {
                    db.execute(
                        "INSERT INTO acp_review_decisions VALUES(?1,?2,?3,?4,'confirm',1,2,?5,?6,'cli',?7,NULL,NULL)",
                        params![review_id, scope, project, pref_id, digest, seq, now],
                    )
                    .unwrap();
                    review_id += 1;
                    db.execute(
                        "INSERT INTO acp_review_decisions VALUES(?1,?2,?3,?4,?5,2,3,?6,?7,'cli',?8,NULL,NULL)",
                        params![review_id, scope, project, pref_id, action, digest, seq, now],
                    )
                    .unwrap();
                    review_id += 1;
                } else {
                    db.execute(
                        "INSERT INTO acp_review_decisions VALUES(?1,?2,?3,?4,?5,1,2,?6,?7,'cli',?8,NULL,NULL)",
                        params![review_id, scope, project, pref_id, action, digest, seq, now],
                    )
                    .unwrap();
                    review_id += 1;
                }
            }
            versions.insert(
                ("preference".to_owned(), String::new(), pref_id.to_string()),
                RecordVersion {
                    kind: "preference".into(),
                    project: String::new(),
                    record_id: pref_id.to_string(),
                    revision: rev,
                    deleted: false,
                },
            );
            pref_id += 1;
        }
        if seq > 0 {
            let receipt = Receipt {
                generation: generation.into(),
                operation_id: "init-06".into(),
                commit_sequence: seq,
                affected: versions.into_values().collect(),
            };
            let raw = serde_json::to_string(&receipt).unwrap();
            db.execute(
                "INSERT INTO acp_receipts VALUES('init-06',?1,?2,?3,?4)",
                params![generation, vec![0u8; 32], seq, raw],
            )
            .unwrap();
        } else {
            seq = 0;
        }
        for i in 0..handoffs {
            let project = projects[0].0;
            db.execute(
                "INSERT INTO handoffs VALUES(?1,?2,'obj','sha','main','clean',NULL,'done','next','[]',1,?3)",
                params![project, format!("task-{i}"), now],
            )
            .unwrap();
        }
        db.execute(
            "UPDATE acp_profile SET next_preference_id=?1, commit_sequence=?2, next_review_id=?3 WHERE singleton=1",
            params![pref_id, seq, review_id],
        )
        .unwrap();
        db.execute_batch("COMMIT").unwrap();
    }

    #[test]
    fn in_place_upgrade_keeps_backup_byte_identical_and_never_overwrites() {
        let dir = precept_test_support::tempdir().unwrap();
        files::private_test_parent(dir.path());
        let db_path = dir.path().join("profile.sqlite3");
        let repo = dir.path().join("alpha");
        fs::create_dir_all(&repo).unwrap();

        create_v06_fixture(
            &db_path,
            &[("alpha", &repo)],
            &[
                (
                    "global",
                    None,
                    "style-fmt",
                    "Use rustfmt",
                    "confirmed",
                    true,
                ),
                (
                    "global",
                    None,
                    "off-rule",
                    "Paused rule",
                    "confirmed",
                    false,
                ),
                (
                    "project",
                    Some("alpha"),
                    "test-rule",
                    "Run cargo test",
                    "suggested",
                    true,
                ),
                ("global", None, "old-rule", "Retired", "deprecated", true),
                ("global", None, "bad-rule", "Rejected", "rejected", true),
            ],
            2,
        );
        let original_bytes = fs::read(&db_path).unwrap();
        assert!(is_v06_profile(&db_path).unwrap());

        // Pre-create a colliding .0.6.bak so we verify it is never overwritten.
        let existing_bak = dir.path().join("profile.sqlite3.0.6.bak");
        fs::write(&existing_bak, b"existing backup sentinel").unwrap();

        let mut steps = Vec::new();
        let output = upgrade_in_place(
            &db_path,
            &BTreeMap::new(),
            Channel::Cli,
            |s| steps.push(s),
            UpgradeFault::None,
        )
        .unwrap();

        assert_eq!(
            steps,
            vec![
                UpgradeStep::Inspecting,
                UpgradeStep::CopyingRules,
                UpgradeStep::Verifying
            ]
        );
        assert_eq!(
            output.counts,
            UpgradeCounts {
                confirmed_rules: 1,
                disabled_rules: 1,
                suggested_rules: 1,
                deprecated_skipped: 1,
                rejected_skipped: 1,
                handoffs_skipped: 2,
            }
        );
        assert_eq!(
            fs::read(&existing_bak).unwrap(),
            b"existing backup sentinel",
            "existing backup must never be overwritten"
        );
        assert!(output.backup_path.ends_with("profile.sqlite3.0.6.bak.2"));
        assert_eq!(fs::read(&output.backup_path).unwrap(), original_bytes);

        let store = SqliteStore::open(&db_path).unwrap();
        assert_eq!(store.metadata().unwrap().binding, output.binding);
        let global = store.operator_preferences(&Scope::Global, 0).unwrap();
        assert_eq!(global.records.len(), 2);
        assert_eq!(global.records[0].status, "confirmed");
        assert!(global.records[0].enabled);
        assert_eq!(global.records[0].rule.priority, 10);
        assert_eq!(global.records[0].rule.enforcement, Enforcement::Verify);
        let inspect = store
            .operator_review_inspect(&Scope::Global, global.records[0].id)
            .unwrap();
        assert_eq!(inspect.decisions[0].note.as_deref(), Some(UPGRADE_NOTE));

        assert_eq!(global.records[1].status, "confirmed");
        assert!(!global.records[1].enabled);
        assert_eq!(global.records[1].revision, 3);

        let proj = store
            .operator_preferences(
                &Scope::Project {
                    name: "alpha".into(),
                },
                0,
            )
            .unwrap();
        assert_eq!(proj.records.len(), 1);
        assert_eq!(proj.records[0].status, "suggested");
    }

    #[test]
    fn injected_atomic_failures_leave_original_untouched_with_no_half_written_profile() {
        let dir = precept_test_support::tempdir().unwrap();
        files::private_test_parent(dir.path());
        let db_path = dir.path().join("profile.sqlite3");
        create_v06_fixture(
            &db_path,
            &[],
            &[("global", None, "k", "v", "confirmed", true)],
            0,
        );
        let original = fs::read(&db_path).unwrap();

        for fault in [
            UpgradeFault::BeforePublish,
            UpgradeFault::AfterBackupBeforeSwitch,
        ] {
            let err = upgrade_in_place(&db_path, &BTreeMap::new(), Channel::Cli, |_| {}, fault)
                .unwrap_err();
            assert_eq!(err, Error::BeforeCommit);
            assert_eq!(fs::read(&db_path).unwrap(), original);
            let entries: Vec<_> = fs::read_dir(dir.path())
                .unwrap()
                .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                .collect();
            assert_eq!(entries, vec!["profile.sqlite3"]);
        }
    }

    #[test]
    fn other_schemas_and_malformed_files_are_not_v06_and_stay_untouched() {
        let dir = precept_test_support::tempdir().unwrap();
        files::private_test_parent(dir.path());
        for (name, version) in [("legacy-v2", 2i64), ("future-v99", 99i64)] {
            let p = dir.path().join(name);
            let f = files::create_private(&p).unwrap();
            drop(f);
            let db = Connection::open(&p).unwrap();
            db.execute_batch("CREATE TABLE other(x TEXT)").unwrap();
            db.pragma_update(None, "user_version", version).unwrap();
            db.close().unwrap();
            let before = fs::read(&p).unwrap();
            assert!(!is_v06_profile(&p).unwrap());
            assert_eq!(fs::read(&p).unwrap(), before);
        }
        // Synthetic v1 table with user_version=1 but wrong DDL: not 0.6!
        let fake_v1 = dir.path().join("fake-v1");
        let f = files::create_private(&fake_v1).unwrap();
        drop(f);
        let db = Connection::open(&fake_v1).unwrap();
        db.execute_batch("CREATE TABLE acp_profile(singleton INTEGER)")
            .unwrap();
        db.pragma_update(None, "user_version", 1).unwrap();
        db.close().unwrap();
        assert!(!is_v06_profile(&fake_v1).unwrap());

        // Malformed bytes
        let garbage = dir.path().join("garbage.sqlite3");
        let mut f = files::create_private(&garbage).unwrap();
        std::io::Write::write_all(&mut f, b"not a sqlite file").unwrap();
        drop(f);
        assert!(!is_v06_profile(&garbage).unwrap());
        assert_eq!(fs::read(&garbage).unwrap(), b"not a sqlite file");
    }

    #[test]
    fn upgrade_from_source_leaves_source_byte_identical() {
        let dir = precept_test_support::tempdir().unwrap();
        files::private_test_parent(dir.path());
        let source = dir.path().join("custom.sqlite3");
        let dest = dir.path().join("profile.sqlite3");
        create_v06_fixture(
            &source,
            &[],
            &[("global", None, "k1", "v1", "confirmed", true)],
            0,
        );
        let source_bytes = fs::read(&source).unwrap();
        let output = upgrade_from_source(
            &source,
            &dest,
            false,
            &BTreeMap::new(),
            Channel::Desktop,
            |_| {},
            UpgradeFault::None,
        )
        .unwrap();
        assert_eq!(fs::read(&source).unwrap(), source_bytes);
        assert_eq!(output.backup_path, source.canonicalize().unwrap());
        let store = SqliteStore::open(&dest).unwrap();
        assert_eq!(store.metadata().unwrap().binding, output.binding);
    }
}
