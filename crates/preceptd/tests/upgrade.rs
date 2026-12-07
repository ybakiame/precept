#[allow(dead_code)]
#[path = "support/mod.rs"]
mod support;

use precept_core::operator::{
    AppliesTo, Enforcement, Origin, RuleOptions, Scope, proposal_digest, tags_json,
};
use precept_ipc::{Client, Error, Location, load_credential};
use precept_write::RecordVersion;
use rusqlite::{Connection, OpenFlags, params};
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs, path::Path, process::Command};
use support::{Daemon, private_bytes};

const V06_DDL: [&str; 8] = [
    r#"CREATE TABLE acp_profile (
        singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
        profile_id TEXT NOT NULL
          CHECK (length(profile_id) = 32 AND profile_id NOT GLOB '*[^0-9a-f]*'),
        generation TEXT NOT NULL
          CHECK (length(generation) = 32 AND generation NOT GLOB '*[^0-9a-f]*'),
        owner_epoch INTEGER NOT NULL CHECK (owner_epoch >= 0),
        next_preference_id INTEGER NOT NULL CHECK (next_preference_id > 0),
        commit_sequence INTEGER NOT NULL CHECK (commit_sequence >= 0),
        next_review_id INTEGER NOT NULL CHECK (next_review_id > 0)
    )"#,
    r#"CREATE TABLE projects (
        name TEXT NOT NULL PRIMARY KEY CHECK (length(name) BETWEEN 1 AND 64),
        root TEXT NOT NULL UNIQUE,
        revision INTEGER NOT NULL CHECK (revision > 0),
        created_at TEXT NOT NULL
    )"#,
    r#"CREATE TABLE preferences (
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
    )"#,
    r#"CREATE INDEX prefs_lookup ON preferences(scope, project, status, pref_key)"#,
    r#"CREATE TABLE handoffs (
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
    )"#,
    r#"CREATE TABLE acp_receipts (
        operation_id TEXT NOT NULL PRIMARY KEY
          CHECK (length(operation_id) BETWEEN 1 AND 64),
        generation TEXT NOT NULL
          CHECK (length(generation) = 32 AND generation NOT GLOB '*[^0-9a-f]*'),
        request_digest BLOB NOT NULL CHECK (length(request_digest) = 32),
        commit_sequence INTEGER NOT NULL UNIQUE CHECK (commit_sequence > 0),
        result_json TEXT NOT NULL
          CHECK (length(result_json) BETWEEN 1 AND 65536)
    )"#,
    r#"CREATE TABLE acp_review_decisions (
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
    )"#,
    r#"CREATE INDEX review_lookup ON acp_review_decisions(scope, project, preference_id, id)"#,
];

fn init_git(dir: &Path) {
    fs::create_dir_all(dir).unwrap();
    let status = Command::new("git")
        .args(["init", "-q"])
        .current_dir(dir)
        .status()
        .unwrap();
    assert!(status.success());
}

type FixtureRule<'a> = (&'a str, Option<&'a str>, &'a str, &'a str, &'a str, bool);

fn create_v06_db(
    path: &Path,
    projects: &[(&str, &Path)],
    rules: &[FixtureRule<'_>],
    handoffs: usize,
) {
    private_bytes(path, b"");
    let db = Connection::open(path).unwrap();
    db.execute_batch("BEGIN IMMEDIATE").unwrap();
    for ddl in V06_DDL {
        db.execute_batch(ddl).unwrap();
    }
    db.pragma_update(None, "user_version", 1).unwrap();
    let pid = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
    let generation = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    let now = "2026-11-10T12:00:00Z";
    db.execute(
        "INSERT INTO acp_profile VALUES(1,?1,?2,4,1,0,1)",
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
    let seq = if projects.is_empty() && rules.is_empty() {
        0i64
    } else {
        1i64
    };
    for (scope, project, key, value, status, enabled) in rules {
        let tags = vec!["workflow".to_owned()];
        let rule = RuleOptions {
            priority: 5,
            enforcement: Enforcement::Advisory,
            applies_to: AppliesTo::default(),
        };
        let scope_enum = match *scope {
            "global" => Scope::Global,
            "project" => Scope::Project {
                name: project.unwrap().to_owned(),
            },
            _ => unreachable!(),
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
                tags_json(&tags),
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
            db.execute(
                "INSERT INTO acp_review_decisions VALUES(?1,?2,?3,?4,?5,1,2,?6,?7,'cli',?8,NULL,NULL)",
                params![review_id, scope, project, pref_id, action, digest, seq, now],
            )
            .unwrap();
            review_id += 1;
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
        let receipt = serde_json::json!({
            "generation": generation,
            "operation_id": "init-06",
            "commit_sequence": seq,
            "affected": versions.into_values().collect::<Vec<_>>(),
        });
        db.execute(
            "INSERT INTO acp_receipts VALUES('init-06',?1,?2,?3,?4)",
            params![generation, vec![0u8; 32], seq, receipt.to_string()],
        )
        .unwrap();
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

fn wait_until_upgraded(d: &mut Daemon) -> Value {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    loop {
        let info = d.control("profile.info", json!({})).unwrap();
        let state = info["upgrade"]["state"].as_str();
        if state != Some("upgrading") {
            return info;
        }
        assert!(std::time::Instant::now() < deadline, "upgrade timed out");
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

#[test]
fn startup_upgrades_in_place_registers_existing_projects_lists_missing_and_keeps_backup() {
    let temp = precept_test_support::tempdir().unwrap();
    let base = temp.path();
    let alpha = base.join("alpha");
    init_git(&alpha);
    let alpha = alpha.canonicalize().unwrap();
    let missing_gamma = base.join("missing-gamma");

    let state_dir = base.join("daemon-state");
    precept_ipc::transport::private_dir(&state_dir, true).unwrap();
    // Preserve 0.6 per-project switches for `alpha` in projects.json; `beta` is not in projects.json yet.
    let beta = base.join("beta");
    init_git(&beta);
    let beta = beta.canonicalize().unwrap();
    let alpha_id = precept_core::repo_fs::Repository::identity(&alpha).unwrap();
    private_bytes(
        &state_dir.join("projects.json"),
        serde_json::to_vec(&json!({
            "format": 1,
            "projects": [{
                "name": "alpha",
                "root": alpha,
                "identity": alpha_id,
                "agents": true,
                "propose": true,
                "gate": true,
                "label": "Alpha 0.6"
            }]
        }))
        .unwrap()
        .as_slice(),
    );

    let db_path = state_dir.join("profile.sqlite3");
    create_v06_db(
        &db_path,
        &[
            ("alpha", &alpha),
            ("beta", &beta),
            ("gamma", &missing_gamma),
        ],
        &[
            ("global", None, "g-on", "Global enabled", "confirmed", true),
            ("global", None, "g-off", "Global paused", "confirmed", false),
            (
                "project",
                Some("beta"),
                "beta-sug",
                "Beta suggestion",
                "suggested",
                true,
            ),
            (
                "project",
                Some("gamma"),
                "gamma-rule",
                "Gamma confirmed",
                "confirmed",
                true,
            ),
            (
                "global",
                None,
                "g-dep",
                "Deprecated rule",
                "deprecated",
                true,
            ),
        ],
        1,
    );
    let original_bytes = fs::read(&db_path).unwrap();

    let mut d = Daemon::relaunch(base, "u1", None);
    d.ready();
    let info = wait_until_upgraded(&mut d);
    assert_eq!(info["selected"], true);
    assert_eq!(info["upgrade"]["state"], "completed");
    let summary = &info["upgrade"]["summary"];
    assert_eq!(summary["confirmed_rules"], 2);
    assert_eq!(summary["disabled_rules"], 1);
    assert_eq!(summary["suggested_rules"], 1);
    assert_eq!(summary["deprecated_skipped"], 1);
    assert_eq!(summary["rejected_skipped"], 0);
    assert_eq!(summary["handoffs_skipped"], 1);
    assert_eq!(summary["in_place"], true);
    let registered: Vec<String> =
        serde_json::from_value(summary["projects_registered"].clone()).unwrap();
    assert_eq!(registered, vec!["alpha".to_string(), "beta".to_string()]);
    assert_eq!(summary["projects_unregistered"][0]["name"], "gamma");
    assert_eq!(summary["projects_unregistered"][0]["reason"], "not_found");

    let backup = Path::new(summary["backup_path"].as_str().unwrap());
    assert!(backup.ends_with("profile.sqlite3.0.6.bak"));
    assert_eq!(fs::read(backup).unwrap(), original_bytes);

    // Switches from 0.6 projects.json survived, and beta received its agent credential.
    let list = d.control("project.list", json!({})).unwrap();
    let list_arr = list.as_array().unwrap();
    let alpha_entry = list_arr.iter().find(|p| p["name"] == "alpha").unwrap();
    assert_eq!(alpha_entry["state"], "ready");
    assert_eq!(alpha_entry["propose"], true);
    assert_eq!(alpha_entry["gate"], true);
    assert_eq!(alpha_entry["label"], "Alpha 0.6");
    let beta_entry = list_arr.iter().find(|p| p["name"] == "beta").unwrap();
    assert_eq!(beta_entry["state"], "ready");
    assert!(d.location.runtime_dir.join("agent-beta.cap").exists());

    // Rules for missing gamma are still present scoped to gamma in the v3 SQLite store.
    let ro = Connection::open_with_flags(&db_path, OpenFlags::SQLITE_OPEN_READ_ONLY).unwrap();
    let gamma_count: i64 = ro
        .query_row(
            "SELECT COUNT(*) FROM preferences WHERE scope='project' AND project='gamma' AND status='confirmed'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(gamma_count, 1);
    drop(ro);

    // Restarting keeps upgrade-0.6.json summary available on profile.info.
    d.kill();
    let mut d2 = Daemon::relaunch(base, "u2", None);
    d2.ready();
    let info2 = d2.control("profile.info", json!({})).unwrap();
    assert_eq!(info2["selected"], true);
    assert_eq!(info2["upgrade"]["state"], "completed");
    d2.kill();
}

#[test]
fn startup_upgrades_remembered_startup_json_path_leaving_source_untouched() {
    let temp = precept_test_support::tempdir().unwrap();
    let base = temp.path();
    let alpha = base.join("alpha");
    init_git(&alpha);
    let alpha = alpha.canonicalize().unwrap();

    let state_dir = base.join("daemon-state");
    precept_ipc::transport::private_dir(&state_dir, true).unwrap();
    private_bytes(
        &state_dir.join("projects.json"),
        br#"{"format":1,"projects":[]}"#,
    );

    let custom_dir = base.join("custom-store");
    precept_ipc::transport::private_dir(&custom_dir, true).unwrap();
    let custom_db = custom_dir.join("legacy-06.sqlite3");
    create_v06_db(
        &custom_db,
        &[("alpha", &alpha)],
        &[(
            "global",
            None,
            "remembered",
            "From startup.json",
            "confirmed",
            true,
        )],
        0,
    );
    let custom_bytes = fs::read(&custom_db).unwrap();
    private_bytes(
        &state_dir.join("startup.json"),
        serde_json::to_vec(&json!({
            "format": 1,
            "profile": custom_db,
            "write_enabled": true
        }))
        .unwrap()
        .as_slice(),
    );

    let mut d = Daemon::relaunch(base, "s1", None);
    d.ready();
    let info = wait_until_upgraded(&mut d);
    assert_eq!(info["selected"], true);
    assert_eq!(info["upgrade"]["state"], "completed");
    assert_eq!(info["upgrade"]["summary"]["in_place"], false);
    assert_eq!(info["upgrade"]["summary"]["confirmed_rules"], 1);
    assert_eq!(fs::read(&custom_db).unwrap(), custom_bytes);
    assert!(!state_dir.join("startup.json").exists());
    assert!(state_dir.join("profile.sqlite3").exists());
    d.kill();
}

#[test]
fn operator_upgrade_from_and_agent_refusal() {
    let temp = precept_test_support::tempdir().unwrap();
    let base = temp.path();
    let alpha = base.join("alpha");
    init_git(&alpha);
    let alpha = alpha.canonicalize().unwrap();

    let state_dir = base.join("daemon-state");
    precept_ipc::transport::private_dir(&state_dir, true).unwrap();
    let alpha_id = precept_core::repo_fs::Repository::identity(&alpha).unwrap();
    private_bytes(
        &state_dir.join("projects.json"),
        serde_json::to_vec(&json!({
            "format": 1,
            "projects": [{"name": "alpha", "root": alpha, "identity": alpha_id, "agents": true}]
        }))
        .unwrap()
        .as_slice(),
    );

    let custom_dir = base.join("remembered");
    precept_ipc::transport::private_dir(&custom_dir, true).unwrap();
    let source_db = custom_dir.join("old-06.sqlite3");
    create_v06_db(
        &source_db,
        &[("alpha", &alpha)],
        &[(
            "global",
            None,
            "op-upgrade",
            "Via upgrade_from",
            "confirmed",
            true,
        )],
        0,
    );
    let source_bytes = fs::read(&source_db).unwrap();

    // Daemon starts with a fresh empty v3 profile.sqlite3.
    let mut d = Daemon::relaunch(base, "o1", None);
    d.ready();
    let info = d.control("profile.info", json!({})).unwrap();
    let binding = info["binding"].clone();

    // Agent capability cannot trigger profile.upgrade_from or profile.upgrade.retry.
    let agent = d.credential("agent-alpha.cap");
    assert_eq!(
        d.call(&agent, "profile.upgrade_from", json!({"path": source_db})),
        Err(Error::Unauthorized)
    );
    assert_eq!(
        d.call(&agent, "profile.upgrade.retry", json!({})),
        Err(Error::Unauthorized)
    );

    // Wrong binding is refused for operator too.
    let mut bad_binding = binding.clone();
    bad_binding["owner_epoch"] = json!(999);
    assert_eq!(
        d.control(
            "profile.upgrade_from",
            json!({"path": source_db, "binding": bad_binding})
        ),
        Err(Error::Unauthorized)
    );

    // Valid operator upgrade_from succeeds and leaves source byte-identical.
    let upgraded = d
        .control(
            "profile.upgrade_from",
            json!({"path": source_db, "binding": binding}),
        )
        .unwrap();
    assert_eq!(upgraded["summary"]["confirmed_rules"], 1);
    assert_eq!(fs::read(&source_db).unwrap(), source_bytes);

    let prefs = d
        .control(
            "profile.preferences.list",
            json!({"scope": {"kind": "global"}, "after_id": 0}),
        )
        .unwrap();
    assert_eq!(prefs["records"].as_array().unwrap().len(), 1);
    assert_eq!(prefs["records"][0]["key"], "op-upgrade");

    // Now the Profile is non-empty (commit_sequence > 0), so a second upgrade_from is refused.
    let after_info = d.control("profile.info", json!({})).unwrap();
    assert_eq!(
        d.control(
            "profile.upgrade_from",
            json!({"path": source_db, "binding": after_info["binding"]}),
        ),
        Err(Error::Conflict)
    );
    d.kill();
}

#[test]
fn failed_startup_upgrade_preserves_source_and_can_retry() {
    let temp = precept_test_support::tempdir().unwrap();
    let base = temp.path();
    let state_dir = base.join("daemon-state");
    precept_ipc::transport::private_dir(&state_dir, true).unwrap();
    private_bytes(
        &state_dir.join("projects.json"),
        br#"{"format":1,"projects":[]}"#,
    );

    let src_dir = base.join("src");
    precept_ipc::transport::private_dir(&src_dir, true).unwrap();
    let source_db = src_dir.join("v06.sqlite3");
    create_v06_db(
        &source_db,
        &[],
        &[(
            "global",
            None,
            "retry-key",
            "Retry value",
            "confirmed",
            true,
        )],
        0,
    );
    let source_bytes = fs::read(&source_db).unwrap();
    private_bytes(
        &state_dir.join("startup.json"),
        serde_json::to_vec(&json!({"format": 1, "profile": source_db}))
            .unwrap()
            .as_slice(),
    );

    // Block destination creation with a stray -journal sidecar.
    let blocker = state_dir.join("profile.sqlite3-journal");
    private_bytes(&blocker, b"stale");

    let mut d = Daemon::relaunch(base, "f1", None);
    d.ready();
    let failed_info = wait_until_upgraded(&mut d);
    assert_eq!(failed_info["selected"], false);
    assert_eq!(failed_info["failure"], "profile_upgrade_failed");
    assert_eq!(failed_info["upgrade"]["state"], "failed");
    assert_eq!(failed_info["upgrade"]["reason"], "unsafe_path");
    assert_eq!(fs::read(&source_db).unwrap(), source_bytes);

    let health = d.control("daemon.health", json!({})).unwrap();
    assert_eq!(health["upgrade"]["state"], "failed");

    // Clear the blocker and retry via operator capability.
    fs::remove_file(&blocker).unwrap();
    let retried = d.control("profile.upgrade.retry", json!({})).unwrap();
    assert_eq!(retried["selected"], true);
    assert_eq!(retried["upgrade"]["state"], "completed");
    assert_eq!(retried["upgrade"]["summary"]["confirmed_rules"], 1);
    assert_eq!(fs::read(&source_db).unwrap(), source_bytes);

    // Also ensure CLI binary exists check isn't unused; check operator cap loads.
    let cap = load_credential(
        &Location {
            runtime_dir: d.location.runtime_dir.clone(),
            endpoint: d.location.endpoint.clone(),
        },
        &d.location.runtime_dir.join("operator.cap"),
    )
    .unwrap();
    let mut client = d
        .runtime
        .block_on(Client::connect(&d.location, &cap))
        .unwrap();
    let prefs = d
        .runtime
        .block_on(client.request(
            "profile.preferences.list",
            json!({"scope": {"kind": "global"}, "after_id": 0}),
        ))
        .unwrap();
    assert_eq!(prefs["records"][0]["key"], "retry-key");
    d.kill();
}
