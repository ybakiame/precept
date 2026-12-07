//! Independent daemon-process fault injection over the actual native listener.
//! Only the libtest executable contains this checkpoint; product builds do not.
use super::*;
use std::{fs, path::Path, process::Stdio, sync::OnceLock, thread, time::Instant};

// Reuse the existing synthetic fixture/client and owned-child cleanup. Some
// helpers are used only by the integration binaries, not this test module.
#[allow(dead_code)]
#[path = "../tests/support/mod.rs"]
mod support;
use support::{Daemon, exe};
#[allow(dead_code)]
#[path = "../tests/support/mcp.rs"]
mod mcp;

static CHECKPOINT: OnceLock<PathBuf> = OnceLock::new();

pub(super) fn before_context_finish() {
    if let Some(base) = CHECKPOINT.get() {
        checkpoint(base, "context-armed");
    }
}
fn checkpoint(base: &Path, marker: &str) {
    if fs::remove_file(base.join(marker)).is_err() {
        return;
    }
    fs::write(base.join("reached-pending"), std::process::id().to_string()).unwrap();
    fs::rename(base.join("reached-pending"), base.join("reached")).unwrap();
    let deadline = Instant::now() + Duration::from_secs(7);
    while !base.join("release").exists() {
        assert!(Instant::now() < deadline, "checkpoint release deadline");
        thread::sleep(Duration::from_millis(5));
    }
}

pub(super) fn install_checkpoint(profiles: &profiles::Profiles) {
    if let Some(base) = CHECKPOINT.get() {
        let b1 = base.clone();
        *profiles.before_begin.lock().unwrap() = Some(Arc::new(move || {
            // Arming happens only after the fixture setup has committed. The
            // existing hook runs between initial and final admission checks.
            checkpoint(&b1, "armed");
        }));
        let b2 = base.clone();
        *profiles.upgrade_hook.lock().unwrap() = Some(Arc::new(move |step| {
            if step == precept_core::operator::UpgradeStep::CopyingRules {
                checkpoint(&b2, "upgrade-armed");
            }
        }));
    }
}

fn location(base: &Path) -> Location {
    let runtime_dir = base.join("run");
    Location {
        endpoint: if cfg!(windows) {
            format!(
                "s3-checkpoint-{}",
                base.file_name().unwrap().to_string_lossy()
            )
        } else {
            runtime_dir
                .join("control.sock")
                .to_string_lossy()
                .into_owned()
        },
        runtime_dir,
    }
}

#[test]
#[ignore = "owned subprocess entry; exercised by s3_independent_daemon_admission_checkpoint"]
fn checkpoint_daemon_child() {
    let base = PathBuf::from(std::env::var_os("PRECEPT_TEST_CHECKPOINT_ROOT").unwrap());
    CHECKPOINT.set(base.clone()).unwrap();
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    runtime
        .block_on(run(Args {
            location: location(&base),
            state_dir: crate::test_state(
                &base.join("daemon-state"),
                &[("alpha", base.join("alpha").as_path())],
            ),
            profile: Some(base.join("state/profile.sqlite3")),
            mcp_executable: None,
        }))
        .unwrap();
}

#[test]
fn s3_independent_daemon_admission_checkpoint() {
    for action in ["confirm", "reject", "deprecate", "delete"] {
        let temp = precept_test_support::Builder::new()
            .prefix("precept-s3-checkpoint-")
            .tempdir()
            .unwrap();
        let base = temp.path().canonicalize().unwrap();
        let root = base.join("alpha");
        fs::create_dir(&root).unwrap();
        precept_ipc::transport::private_dir(&base.join("state"), true).unwrap();
        let db = base.join("state/profile.sqlite3");
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--ignored",
                "--exact",
                "process_tests::checkpoint_daemon_child",
            ])
            .env("PRECEPT_TEST_CHECKPOINT_ROOT", &base)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        assert_ne!(child.id(), std::process::id());
        // This guard always terminates/reaps the exact owned child, including
        // assertion failures, before the private temporary directory is dropped.
        let mut daemon = support::Daemon {
            // stderr is not captured here.
            stderr_path: std::path::PathBuf::new(),
            child,
            location: location(&base),
            runtime: tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap(),
        };
        daemon.ready();
        let binding = daemon.binding();
        let scope = json!({"kind":"project","name":"alpha"});
        for (operation, command) in [
            (
                "register",
                json!({"command":"register_project","name":"alpha","root":root,"expected":{"kind":"absent"}}),
            ),
            (
                "suggest",
                json!({"command":"suggest_preference","scope":scope,"key":"synthetic","value":"synthetic","tags":["synthetic"],"origin":"agent","expected":{"kind":"absent"}}),
            ),
        ] {
            daemon.call(&daemon.credential("operator.cap"), "profile.mutate", json!({"version":2,"binding":binding,"operation_id":operation,"command":command})).unwrap();
        }
        let inspect = |revision| {
            daemon
                .control(
                    "profile.review.inspect",
                    json!({"scope":scope,"id":1,"revision":revision}),
                )
                .unwrap()
        };
        let digest = inspect(1)["record"]["proposal_digest"].clone();
        let request = |operation: &str, action: &str, revision| json!({"version":2,"binding":binding,"operation_id":operation,"command":{"command":format!("{action}_preference"),"scope":scope,"id":1,"proposal_digest":digest,"channel":"cli","expected":{"kind":"revision","revision":revision}}});
        let credential = daemon.credential("operator.cap");
        let revision = if action == "deprecate" {
            daemon
                .call(
                    &credential,
                    "profile.mutate",
                    request("setup-confirm", "confirm", 1),
                )
                .unwrap();
            2
        } else {
            1
        };
        let before = support::logical(&db);
        let before_bytes = fs::read(&db).unwrap();
        let before_inspect = inspect(revision);
        fs::write(base.join("armed"), []).unwrap();
        let mut client = daemon.client(&credential).unwrap();
        daemon.runtime.block_on(async {
            let mutation = client.request("profile.mutate", request("drift", action, revision));
            let move_root = async {
                let deadline = Instant::now() + Duration::from_secs(3);
                while !base.join("reached").exists() {
                    assert!(
                        Instant::now() < deadline,
                        "independent daemon checkpoint deadline"
                    );
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
                assert_eq!(
                    fs::read_to_string(base.join("reached")).unwrap(),
                    daemon.child.id().to_string()
                );
                fs::rename(&root, base.join("displaced")).unwrap();
                fs::write(base.join("release"), []).unwrap();
            };
            let (result, ()) = tokio::join!(mutation, move_root);
            assert_eq!(result, Err(Error::UnsafeRuntime));
        });
        assert_eq!(
            support::logical(&db),
            before,
            "no record, receipt or decision change"
        );
        assert_eq!(fs::read(&db).unwrap(), before_bytes);
        fs::rename(base.join("displaced"), &root).unwrap();
        assert_eq!(inspect(revision), before_inspect);
    }
}

#[test]
fn n_independent_daemon_contract_source_changes_refuse_publication() {
    // Windows refuses to rename a directory that holds an open file, so the
    // displaced-root race cannot be exercised there.
    let actions: &[&str] = if cfg!(windows) {
        &["edit", "delete", "rename", "replace", "add"]
    } else {
        &["edit", "delete", "rename", "replace", "add", "root"]
    };
    for (action, use_mcp) in actions
        .iter()
        .copied()
        .flat_map(|action| [false, true].map(move |bridge| (action, bridge)))
    {
        let temp = precept_test_support::Builder::new()
            .prefix("precept-n-race-")
            .tempdir()
            .unwrap();
        let base = temp.path().canonicalize().unwrap();
        let root = base.join("alpha");
        fs::create_dir(&root).unwrap();
        precept_ipc::transport::private_dir(&base.join("state"), true).unwrap();
        let db = base.join("state/profile.sqlite3");
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--ignored",
                "--exact",
                "process_tests::checkpoint_daemon_child",
            ])
            .env("PRECEPT_TEST_CHECKPOINT_ROOT", &base)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        assert_ne!(child.id(), std::process::id());
        let mut daemon = support::Daemon {
            // stderr is not captured here.
            stderr_path: std::path::PathBuf::new(),
            child,
            location: location(&base),
            runtime: tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap(),
        };
        daemon.ready();
        let binding = daemon.binding();
        let credential = daemon.credential("operator.cap");
        for (operation, command) in [
            (
                "register",
                json!({"command":"register_project","name":"alpha","root":root,"expected":{"kind":"absent"}}),
            ),
            (
                "suggest",
                json!({"command":"suggest_preference","scope":{"kind":"global"},"key":"formatter","value":"personal","tags":["race"],"origin":"agent","expected":{"kind":"absent"}}),
            ),
        ] {
            daemon.call(&credential,"profile.mutate",json!({"version":2,"binding":binding,"operation_id":operation,"command":command})).unwrap();
        }
        let record = daemon
            .control(
                "profile.review.inspect",
                json!({"scope":{"kind":"global"},"id":1,"revision":1}),
            )
            .unwrap();
        daemon.call(&credential,"profile.mutate",json!({"version":2,"binding":binding,"operation_id":"confirm","command":{"command":"confirm_preference","scope":{"kind":"global"},"id":1,"proposal_digest":record["record"]["proposal_digest"],"channel":"cli","expected":{"kind":"revision","revision":1}}})).unwrap();
        let rules = root.join(".precept/rules");
        fs::create_dir_all(&rules).unwrap();
        let source = rules.join("fmt.md");
        let contract = "+++\nkey = \"formatter\"\nallowed = [\"rustfmt\"]\n+++\nUse rustfmt.\n";
        if action != "add" {
            fs::write(&source, contract).unwrap();
        }
        let before = support::logical(&db);
        let before_bytes = fs::read(&db).unwrap();
        fs::write(base.join("context-armed"), []).unwrap();
        let agent = daemon.credential("agent-alpha.cap");
        let mut client = daemon.client(&agent).unwrap();
        daemon.runtime.block_on(async {
            let read = async {
                if use_mcp {
                    let mut mcp = mcp::Mcp::start(&daemon, "alpha");
                    let reply = tokio::task::spawn_blocking(move || {
                        mcp.request(
                            "tools/call",
                            json!({"name":"get_effective_context","arguments":{}}),
                        )
                    })
                    .await
                    .unwrap();
                    if reply["result"]["isError"] == true {
                        Err(Error::Unavailable)
                    } else {
                        Ok(serde_json::from_str(
                            reply["result"]["content"][0]["text"].as_str().unwrap(),
                        )
                        .unwrap())
                    }
                } else {
                    client.request("context.get", json!({})).await
                }
            };
            let change = async {
                let deadline = Instant::now() + Duration::from_secs(3);
                while !base.join("reached").exists() {
                    assert!(Instant::now() < deadline, "context checkpoint deadline");
                    tokio::time::sleep(Duration::from_millis(5)).await;
                }
                assert_eq!(
                    fs::read_to_string(base.join("reached")).unwrap(),
                    daemon.child.id().to_string()
                );
                match action {
                    "edit" => fs::write(&source, contract.replace("rustfmt", "changed")).unwrap(),
                    "delete" => fs::remove_file(&source).unwrap(),
                    "rename" => fs::rename(&source, root.join("moved.md")).unwrap(),
                    "replace" => {
                        fs::write(
                            root.join("new.md"),
                            contract.replace("rustfmt", "replacement"),
                        )
                        .unwrap();
                        fs::remove_file(&source).unwrap();
                        fs::rename(root.join("new.md"), &source).unwrap();
                    }
                    "add" => fs::write(&source, contract).unwrap(),
                    "root" => fs::rename(&root, base.join("displaced")).unwrap(),
                    _ => unreachable!(),
                }
                fs::write(base.join("release"), []).unwrap();
            };
            let (result, ()) = tokio::join!(read, change);
            if action == "root" {
                assert_eq!(
                    result,
                    Err(if use_mcp {
                        Error::Unavailable
                    } else {
                        Error::UnsafeRuntime
                    })
                );
            } else {
                let result = result.unwrap();
                assert_eq!(result["contract_resolution"]["status"], "source_changed");
                assert_eq!(result["preferences"], json!([]));
                assert_eq!(result["repository_rules"], json!([]));
                assert!(!result.to_string().contains("PRIVATE_RACE_SOURCE"));
            }
        });
        assert_eq!(support::logical(&db), before);
        assert_eq!(fs::read(&db).unwrap(), before_bytes);
        if action == "root" {
            fs::rename(base.join("displaced"), &root).unwrap();
        }
    }
}

#[test]
fn cli_prints_upgrading_data_while_startup_upgrade_runs() {
    let temp = precept_test_support::Builder::new()
        .prefix("precept-cli-upgrading-")
        .tempdir()
        .unwrap();
    let base = temp.path().canonicalize().unwrap();
    let root = base.join("alpha");
    fs::create_dir(&root).unwrap();
    precept_ipc::transport::private_dir(&base.join("state"), true).unwrap();
    let db_path = base.join("state/profile.sqlite3");
    {
        let f = precept_ipc::transport::new_private(&db_path).unwrap();
        drop(f);
        let db = rusqlite::Connection::open(&db_path).unwrap();
        db.execute_batch(
            r#"
            CREATE TABLE acp_profile (
                singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
                profile_id TEXT NOT NULL CHECK (length(profile_id) = 32 AND profile_id NOT GLOB '*[^0-9a-f]*'),
                generation TEXT NOT NULL CHECK (length(generation) = 32 AND generation NOT GLOB '*[^0-9a-f]*'),
                owner_epoch INTEGER NOT NULL CHECK (owner_epoch >= 0),
                next_preference_id INTEGER NOT NULL CHECK (next_preference_id > 0),
                commit_sequence INTEGER NOT NULL CHECK (commit_sequence >= 0),
                next_review_id INTEGER NOT NULL CHECK (next_review_id > 0)
            );
            CREATE TABLE projects (
                name TEXT NOT NULL PRIMARY KEY CHECK (length(name) BETWEEN 1 AND 64),
                root TEXT NOT NULL UNIQUE,
                revision INTEGER NOT NULL CHECK (revision > 0),
                created_at TEXT NOT NULL
            );
            CREATE TABLE preferences (
                id INTEGER PRIMARY KEY CHECK (id > 0),
                scope TEXT NOT NULL CHECK (scope IN ('global', 'project')),
                project TEXT REFERENCES projects(name) ON DELETE RESTRICT,
                pref_key TEXT NOT NULL CHECK (length(pref_key) BETWEEN 1 AND 120),
                value TEXT NOT NULL CHECK (length(value) BETWEEN 1 AND 4096),
                status TEXT NOT NULL DEFAULT 'suggested' CHECK (status IN ('suggested', 'confirmed', 'rejected', 'deprecated')),
                tags TEXT NOT NULL CHECK (length(tags) BETWEEN 4 AND 1024),
                revision INTEGER NOT NULL CHECK (revision > 0),
                created_at TEXT NOT NULL,
                updated_at TEXT NOT NULL,
                origin TEXT NOT NULL CHECK (origin IN ('operator', 'agent')),
                proposal_digest BLOB NOT NULL CHECK (length(proposal_digest) = 32),
                applies_to TEXT NOT NULL CHECK (length(applies_to) BETWEEN 2 AND 16384),
                priority INTEGER NOT NULL CHECK (priority BETWEEN -100 AND 100),
                enforcement TEXT NOT NULL CHECK (enforcement IN ('advisory', 'verify', 'hard')),
                enabled INTEGER NOT NULL CHECK (enabled IN (0, 1)),
                CHECK ((scope = 'global' AND project IS NULL) OR (scope = 'project' AND project IS NOT NULL))
            );
            CREATE INDEX prefs_lookup ON preferences(scope, project, status, pref_key);
            CREATE TABLE handoffs (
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
            );
            CREATE TABLE acp_receipts (
                operation_id TEXT NOT NULL PRIMARY KEY CHECK (length(operation_id) BETWEEN 1 AND 64),
                generation TEXT NOT NULL CHECK (length(generation) = 32 AND generation NOT GLOB '*[^0-9a-f]*'),
                request_digest BLOB NOT NULL CHECK (length(request_digest) = 32),
                commit_sequence INTEGER NOT NULL UNIQUE CHECK (commit_sequence > 0),
                result_json TEXT NOT NULL CHECK (length(result_json) BETWEEN 1 AND 65536)
            );
            CREATE TABLE acp_review_decisions (
                id INTEGER PRIMARY KEY CHECK (id > 0),
                scope TEXT NOT NULL CHECK (scope IN ('global', 'project')),
                project TEXT REFERENCES projects(name) ON DELETE RESTRICT,
                preference_id INTEGER NOT NULL CHECK (preference_id > 0),
                action TEXT NOT NULL CHECK (action IN ('confirm', 'reject', 'deprecate', 'demote', 'delete', 'enable', 'disable', 'replace')),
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
                CHECK ((scope = 'global' AND project IS NULL) OR (scope = 'project' AND project IS NOT NULL))
            );
            CREATE INDEX review_lookup ON acp_review_decisions(scope, project, preference_id, id);
            PRAGMA user_version = 1;
            INSERT INTO acp_profile VALUES(1,'0123456789abcdef0123456789abcdef','fedcba9876543210fedcba9876543210',1,1,0,1);
            "#,
        )
        .unwrap();
    }
    fs::write(base.join("upgrade-armed"), []).unwrap();
    let child = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--ignored",
            "--exact",
            "process_tests::checkpoint_daemon_child",
        ])
        .env("PRECEPT_TEST_CHECKPOINT_ROOT", &base)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut daemon = support::Daemon {
        // stderr is not captured here.
        stderr_path: std::path::PathBuf::new(),
        child,
        location: location(&base),
        runtime: tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap(),
    };
    daemon.ready();
    let deadline = Instant::now() + Duration::from_secs(5);
    while !base.join("reached").exists() {
        assert!(Instant::now() < deadline, "upgrade checkpoint deadline");
        thread::sleep(Duration::from_millis(10));
    }

    // While upgrading: `precept projects` and `precept context alpha` print the
    // short upgrading-data line and exit cleanly instead of failing.
    for args in [&["projects"][..], &["context", "alpha"][..]] {
        let out = std::process::Command::new(exe("precept"))
            .arg("--runtime-dir")
            .arg(&daemon.location.runtime_dir)
            .arg("--endpoint")
            .arg(&daemon.location.endpoint)
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "{args:?}: {out:?}");
        assert_eq!(
            String::from_utf8_lossy(&out.stdout).trim(),
            "Upgrading Precept data from 0.6…"
        );
    }
    // `precept health` still serves the live upgrading status.
    let health = std::process::Command::new(exe("precept"))
        .arg("--runtime-dir")
        .arg(&daemon.location.runtime_dir)
        .arg("--endpoint")
        .arg(&daemon.location.endpoint)
        .arg("health")
        .output()
        .unwrap();
    assert!(health.status.success());
    let health_json: Value = serde_json::from_slice(&health.stdout).unwrap();
    assert_eq!(health_json["upgrade"]["state"], "upgrading");
    assert_eq!(health_json["upgrade"]["step"], "copying_rules");

    // Release the upgrade and verify normal CLI commands resume.
    fs::write(base.join("release"), []).unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let info = daemon.control("profile.info", json!({})).unwrap();
        if info["upgrade"]["state"] == "completed" {
            break;
        }
        assert!(Instant::now() < deadline, "upgrade completion deadline");
        thread::sleep(Duration::from_millis(10));
    }
    let after = std::process::Command::new(exe("precept"))
        .arg("--runtime-dir")
        .arg(&daemon.location.runtime_dir)
        .arg("--endpoint")
        .arg(&daemon.location.endpoint)
        .arg("projects")
        .output()
        .unwrap();
    assert!(after.status.success());
    let projects: Value = serde_json::from_slice(&after.stdout).unwrap();
    assert_eq!(projects[0]["name"], "alpha");
}
