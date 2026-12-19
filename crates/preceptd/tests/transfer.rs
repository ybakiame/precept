//! Profile export → import between two real daemons through the real CLI:
//! confirmed and pending preferences arrive as suggestions in the new Profile,
//! others are skipped, a repeat replays, and the file is private.
#[allow(dead_code)] // Shared harness; this suite uses part of it.
mod support;
use precept_core::operator::{Channel, Origin};
use precept_write::{Binding, Command, Expected, Scope};
use serde_json::{Value, json};
use std::fs;
use support::*;

fn cli(f: &Fixture, args: &[&str]) -> (bool, Value) {
    let output = std::process::Command::new(exe("precept"))
        .arg("--runtime-dir")
        .arg(&f.daemon.location.runtime_dir)
        .arg("--endpoint")
        .arg(&f.daemon.location.endpoint)
        .args(args)
        .output()
        .unwrap();
    assert!(output.stderr.is_empty(), "CLI errors stay on stdout");
    (
        output.status.success(),
        serde_json::from_slice(&output.stdout).expect("CLI JSON"),
    )
}

fn suggest(f: &Fixture, b: &Binding, op: &str, scope: Scope, key: &str) -> (i64, String) {
    let receipt = f
        .daemon
        .mutate(
            b,
            op,
            Command::SuggestPreference {
                // The confirmed record carries rule options; they must survive.
                rule: if key == "confirmed-key" {
                    precept_core::operator::RuleOptions {
                        applies_to: precept_core::operator::AppliesTo {
                            languages: vec!["rust".into()],
                            ..Default::default()
                        },
                        priority: 7,
                        enforcement: precept_core::operator::Enforcement::Verify,
                    }
                } else {
                    Default::default()
                },
                scope: scope.clone(),
                key: key.into(),
                value: format!("{key}-value\nsecond line"),
                tags: vec!["style".into(), "移动".into()],
                origin: Origin::Agent,
                expected: Expected::Absent,
            },
        )
        .unwrap();
    let id: i64 = receipt["affected"][0]["record_id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    let preview = f
        .daemon
        .control("profile.preferences.get", json!({"scope":scope,"id":id}))
        .unwrap();
    (
        id,
        preview["record"]["proposal_digest"]
            .as_str()
            .unwrap()
            .to_owned(),
    )
}

fn records(f: &Fixture, scope: Scope) -> Vec<Value> {
    f.daemon
        .control(
            "profile.preferences.list",
            json!({"scope":scope,"after_id":0}),
        )
        .unwrap()["records"]
        .as_array()
        .unwrap()
        .clone()
}

#[test]
fn export_then_import_confirms_confirmed_rules_keeps_suggestions_and_replays() {
    let alpha = Scope::Project {
        name: "alpha".into(),
    };
    // Source: one confirmed personal, one pending project, one rejected.
    let src = Fixture::created();
    let b = src.daemon.binding();
    src.register(&b, "alpha");
    let (id, digest) = suggest(&src, &b, "s1", Scope::Global, "confirmed-key");
    src.daemon
        .mutate(
            &b,
            "s1-confirm",
            Command::ConfirmPreference {
                id,
                scope: Scope::Global,
                proposal_digest: digest,
                channel: Channel::Desktop,
                expected: Expected::Revision(1),
                note: None,
            },
        )
        .unwrap();
    suggest(&src, &b, "s2", alpha.clone(), "pending-key");
    let (id, digest) = suggest(&src, &b, "s3", Scope::Global, "rejected-key");
    src.daemon
        .mutate(
            &b,
            "s3-reject",
            Command::RejectPreference {
                id,
                scope: Scope::Global,
                proposal_digest: digest,
                channel: Channel::Desktop,
                expected: Expected::Revision(1),
                note: None,
            },
        )
        .unwrap();

    let file = src.temp.path().join("export.json");
    let (ok, out) = cli(
        &src,
        &["profile", "export", "--out", file.to_str().unwrap()],
    );
    assert!(ok, "{out}");
    assert_eq!(out["exported"], 3);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&file).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
    // Never overwrites.
    let (ok, out) = cli(
        &src,
        &["profile", "export", "--out", file.to_str().unwrap()],
    );
    assert!(!ok);
    assert_eq!(out["error"], "Conflict");

    // Destination without alpha in projects.json (and src/alpha is not a Git
    // checkout, so automatic project registration skips it): the project record
    // is skipped with `not_served`.
    let bare_temp = precept_test_support::Builder::new()
        .prefix("precept-s2-bare-")
        .tempdir()
        .unwrap();
    let bare_state = bare_temp.path().join("daemon-state");
    precept_ipc::transport::private_dir(&bare_state, true).unwrap();
    private_bytes(
        &bare_state.join("projects.json"),
        br#"{"format":1,"projects":[]}"#,
    );
    let bare_db = bare_temp.path().join("state/profile.sqlite3");
    precept_ipc::transport::private_dir(&bare_temp.path().join("state"), true).unwrap();
    let mut bare_daemon = Daemon::relaunch(bare_temp.path(), "run-bare", Some(&bare_db));
    bare_daemon.ready();
    let bare = Fixture {
        daemon: bare_daemon,
        db: bare_db,
        temp: bare_temp,
    };
    let (ok, report) = cli(
        &bare,
        &["profile", "import", file.to_str().unwrap(), "--preflight"],
    );
    assert!(ok, "{report}");
    assert_eq!(report["preferences"][0]["action"], "confirm");
    assert_eq!(report["preferences"][1]["skip_reason"], "status");
    assert_eq!(report["preferences"][2]["skip_reason"], "not_served");
    assert_eq!(report["projects"][0]["name"], "alpha");
    assert_eq!(report["projects"][0]["action"], "skip");
    assert_eq!(report["projects"][0]["skip_reason"], "outside_home");
    assert!(records(&bare, Scope::Global).is_empty());
    let (ok, out) = cli(
        &bare,
        &[
            "profile",
            "import",
            file.to_str().unwrap(),
            "--operation-prefix",
            "move",
        ],
    );
    assert!(ok, "{out}");
    assert_eq!(out["confirmed"], 1);
    assert_eq!(out["suggested"], 0);
    assert_eq!(out["skipped"].as_array().unwrap().len(), 2);
    assert_eq!(out["projects_skipped"][0]["name"], "alpha");
    assert_eq!(out["projects_skipped"][0]["reason"], "outside_home");

    // Destination with alpha: confirmed arrives confirmed, pending stays suggested; a repeat replays.
    let dst = Fixture::created();
    let db = dst.daemon.binding();
    dst.register(&db, "alpha");
    for round in 0..2 {
        let (ok, out) = cli(
            &dst,
            &[
                "profile",
                "import",
                file.to_str().unwrap(),
                "--operation-prefix",
                "move",
            ],
        );
        assert!(ok, "{out}");
        if round == 0 {
            assert_eq!(out["confirmed"], 1);
            assert_eq!(out["suggested"], 1);
            assert_eq!(out["skipped"], json!([{"file_index":1,"reason":"status"}]));
            assert_eq!(
                out["preflight"]["source"]["format"],
                "precept-profile-export"
            );
            assert_eq!(out["preflight"]["source"]["version"], 3);
            assert_eq!(out["preflight"]["destination"]["schema"], "Version3");
            assert_eq!(
                out["preflight"]["consistency"]["preflight_rechecked_before_apply"],
                true
            );
            assert_eq!(out["preflight"]["memory"]["environment"]["omitted"], true);
            assert_eq!(out["preflight"]["preferences"][1]["file_index"], 1);
        } else {
            assert_eq!(out["confirmed"], 0, "a repeat adds nothing");
            assert_eq!(out["suggested"], 0, "a repeat adds nothing");
            assert_eq!(
                out["skipped"],
                json!([{"file_index":0,"reason":"exists"},{"file_index":1,"reason":"status"},{"file_index":2,"reason":"exists"}])
            );
        }
    }
    let global = records(&dst, Scope::Global);
    assert_eq!(global.len(), 1);
    assert_eq!(global[0]["key"], "confirmed-key");
    assert_eq!(global[0]["status"], "confirmed");
    assert_eq!(global[0]["revision"], 2);
    assert_eq!(global[0]["value"], "confirmed-key-value\nsecond line");
    assert_eq!(global[0]["tags"], json!(["style", "移动"]));
    assert_eq!(global[0]["origin"], "agent");
    let project = records(&dst, alpha);
    assert_eq!(project.len(), 1);
    assert_eq!(project[0]["key"], "pending-key");
    assert_eq!(project[0]["status"], "suggested");
    // Another prefix finds the keys taken: skipped, nothing added.
    let (ok, out) = cli(
        &dst,
        &[
            "profile",
            "import",
            file.to_str().unwrap(),
            "--operation-prefix",
            "again",
        ],
    );
    assert!(ok, "{out}");
    assert_eq!(out["confirmed"], 0);
    assert_eq!(out["suggested"], 0);
    assert_eq!(out["preflight"]["conflicts"].as_array().unwrap().len(), 3);
    assert_eq!(records(&dst, Scope::Global).len(), 1);
    assert_eq!(
        global[0]["rule"]["applies_to"]["languages"],
        json!(["rust"])
    );
    assert_eq!(global[0]["rule"]["priority"], 7);
    assert_eq!(global[0]["rule"]["enforcement"], "verify");
    // A version 1 export (before rule options) still imports, with defaults, confirmed.
    let v1 = dst.temp.path().join("v1.json");
    std::fs::write(
        &v1,
        r#"{"format":"precept-profile-export","version":1,"preferences":[{"scope":{"kind":"global"},"key":"old-key","value":"old value","tags":["legacy"],"origin":"operator","status":"confirmed"}]}"#,
    )
    .unwrap();
    let (ok, out) = cli(
        &dst,
        &[
            "profile",
            "import",
            v1.to_str().unwrap(),
            "--operation-prefix",
            "v1",
        ],
    );
    assert!(ok, "{out}");
    assert_eq!(out["confirmed"], 1);
    assert_eq!(out["suggested"], 0);
    assert_eq!(out["preflight"]["source"]["version"], 1);
    // An exported confirmed rule that was switched off keeps enabled=false at rev 3.
    let disabled = dst.temp.path().join("disabled.json");
    std::fs::write(
        &disabled,
        r#"{"format":"precept-profile-export","version":3,"preferences":[{"scope":{"kind":"global"},"key":"off-key","value":"off value","tags":["legacy"],"origin":"operator","status":"confirmed","enabled":false}]}"#,
    )
    .unwrap();
    let (ok, out) = cli(
        &dst,
        &[
            "profile",
            "import",
            disabled.to_str().unwrap(),
            "--operation-prefix",
            "off",
        ],
    );
    assert!(ok, "{out}");
    assert_eq!(out["confirmed"], 1);
    let off = records(&dst, Scope::Global)
        .into_iter()
        .find(|r| r["key"] == "off-key")
        .unwrap();
    assert_eq!(off["status"], "confirmed");
    assert_eq!(off["enabled"], false);
    assert_eq!(off["revision"], 3);
    // Malformed files, unsupported schemas and prefixes are refused.
    std::fs::write(dst.temp.path().join("bad.json"), "{}").unwrap();
    let bad = dst.temp.path().join("bad.json");
    let future = dst.temp.path().join("future.json");
    std::fs::write(
        &future,
        r#"{"format":"precept-profile-export","version":4,"preferences":[]}"#,
    )
    .unwrap();
    let (ok, out) = cli(
        &dst,
        &[
            "profile",
            "import",
            future.to_str().unwrap(),
            "--operation-prefix",
            "x",
        ],
    );
    assert!(!ok);
    assert_eq!(out["error"], "Version");
    assert!(
        !cli(
            &dst,
            &[
                "profile",
                "import",
                bad.to_str().unwrap(),
                "--operation-prefix",
                "x"
            ]
        )
        .0
    );
    assert!(
        !cli(
            &dst,
            &[
                "profile",
                "import",
                file.to_str().unwrap(),
                "--operation-prefix",
                "bad prefix"
            ]
        )
        .0
    );
}

#[test]
fn project_memory_travels_only_when_asked_and_environment_only_when_asked_too() {
    let src = Fixture::created();
    let b = src.daemon.binding();
    src.register(&b, "alpha");
    src.daemon
        .control("project.propose", json!({"name":"alpha","enabled":true}))
        .unwrap();
    let agent = src.daemon.credential("agent-alpha.cap");
    for (kind, title) in [
        ("environment", "Node"),
        ("lesson", "Run tests"),
        ("caution", "WSL"),
    ] {
        src.daemon
            .call(
                &agent,
                "memory.remember",
                json!({"kind":kind,"title":title,"body":format!("{title} body")}),
            )
            .unwrap();
    }
    let lesson = src
        .daemon
        .control("memories.list", json!({"project":"alpha"}))
        .unwrap()["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["title"] == "Run tests")
        .unwrap()["id"]
        .clone();
    let old_caution = src.daemon.call(
        &agent, "memory.remember",
        json!({"kind":"caution","title":"Earlier observation","body":"Synthetic historical observation."}),
    ).unwrap()["entry"]["id"].clone();
    let new_caution = src.daemon.call(
        &agent, "memory.remember",
        json!({"kind":"caution","title":"Later observation","body":"Synthetic observation under review.","replaces":old_caution}),
    ).unwrap()["entry"]["id"].clone();
    src.daemon
        .call(
            &agent,
            "memory.dispute",
            json!({"id":new_caution,"revision":1,"reason":"A fixture contradicts the note."}),
        )
        .unwrap();
    src.daemon
        .control(
            "memories.edit",
            json!({"project":"alpha","id":lesson,"pinned":true}),
        )
        .unwrap();
    let export = |name: &str, flags: &[&str]| {
        let file = src.temp.path().join(name);
        let mut args = vec!["profile", "export", "--out", file.to_str().unwrap()];
        args.extend_from_slice(flags);
        let (ok, out) = cli(&src, &args);
        assert!(ok, "{out}");
        (file, out)
    };
    let (_, plain) = export("plain.json", &[]);
    assert_eq!(plain["memory"], 0);
    let (notes, out) = export("notes.json", &["--with-memory"]);
    assert_eq!(out["memory"], 2, "environment stays on this machine");
    let (all_file, all) = export("all.json", &["--with-memory", "--with-environment"]);
    assert_eq!(all["memory"], 3);

    let dst = Fixture::created();
    let db = dst.daemon.binding();
    dst.register(&db, "alpha");
    for round in 0..2 {
        let (ok, out) = cli(
            &dst,
            &[
                "profile",
                "import",
                notes.to_str().unwrap(),
                "--operation-prefix",
                "mem",
            ],
        );
        assert!(ok, "{out}");
        if round == 0 {
            assert_eq!(out["memory"]["alpha"], json!({"added":2}));
            assert_eq!(out["preflight"]["memory"]["environment"]["omitted"], true);
            assert_eq!(out["preflight"]["memory"]["notes"][0]["action"], "add");
        } else {
            assert_eq!(out["memory"]["alpha"], json!({"unchanged":2}));
            assert_eq!(
                out["preflight"]["memory"]["notes"][0]["action"],
                "unchanged"
            );
        }
    }
    let entries = dst
        .daemon
        .control("memories.list", json!({"project":"alpha"}))
        .unwrap()["entries"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(entries.len(), 2);
    let pinned = entries.iter().find(|e| e["title"] == "Run tests").unwrap();
    assert_eq!(pinned["pinned"], true);
    assert_eq!(pinned["by"], "import");
    assert!(entries.iter().all(|e| e["kind"] != "environment"));
    let (ok, out) = cli(
        &dst,
        &[
            "profile",
            "import",
            all_file.to_str().unwrap(),
            "--operation-prefix",
            "env",
        ],
    );
    assert!(ok, "{out}");
    assert_eq!(out["memory"]["alpha"], json!({"added":1,"unchanged":2}));
    assert_eq!(out["preflight"]["memory"]["environment"]["included"], true);
    assert_eq!(
        out["preflight"]["memory"]["environment"]["included_count"],
        1
    );
    assert!(
        out["preflight"]["memory"]["notes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|plan| plan["action"] == "add")
    );
    // Agents cannot import memory.
    let agent = dst.daemon.credential("agent-alpha.cap");
    assert_eq!(
        dst.daemon.call(
            &agent,
            "memories.import",
            json!({"project":"alpha","entries":[]})
        ),
        Err(precept_ipc::Error::Unauthorized)
    );
}

#[test]
fn preflight_reports_every_omission_and_conflict_without_confirming() {
    let f = Fixture::created();
    let b = f.daemon.binding();
    let alpha = Scope::Project {
        name: "alpha".into(),
    };
    f.register(&b, "alpha");
    f.daemon
        .control("project.propose", json!({"name":"alpha","enabled":true}))
        .unwrap();
    // An exact duplicate in any destination status is a conflict.
    suggest(&f, &b, "existing", Scope::Global, "confirmed-key");
    let agent = f.daemon.credential("agent-alpha.cap");
    f.daemon
        .call(
            &agent,
            "memory.remember",
            json!({"kind":"lesson","title":"Existing lesson","body":"old-private-body"}),
        )
        .unwrap();
    let db =
        rusqlite::Connection::open_with_flags(&f.db, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .unwrap();
    let confirmations = || -> i64 {
        db.query_row(
            "SELECT COUNT(*) FROM acp_review_decisions WHERE action='confirm'",
            [],
            |row| row.get(0),
        )
        .unwrap()
    };
    assert_eq!(confirmations(), 0);

    let preference = |scope: Value, key: &str, status: &str| {
        json!({
            "scope":scope,
            "key":key,
            "value":format!("private-value-{key}"),
            "tags":["test"],
            "origin":"operator",
            "status":status,
            "enabled":true
        })
    };
    let mut duplicate = preference(json!({"kind":"global"}), "confirmed-key", "confirmed");
    duplicate["value"] = json!("confirmed-key-value\nsecond line");
    duplicate["tags"] = json!(["style", "移动"]);
    duplicate["origin"] = json!("agent");
    let mut bad_rule = preference(json!({"kind":"global"}), "bad-rule", "suggested");
    bad_rule["rule"] = json!({"priority":101});
    let file = f.temp.path().join("mixed.json");
    let mixed = json!({
        "format":"precept-profile-export",
        "version":3,
        "preferences":[
            {"scope":{"kind":"environment","name":"alpha"}},
            duplicate,
            preference(json!({"kind":"project","name":"alpha"}), "pending-key", "suggested"),
            preference(json!({"kind":"global"}), "rejected-key", "rejected"),
            preference(json!({"kind":"global"}), "deprecated-key", "deprecated"),
            preference(json!({"kind":"project","name":"gamma"}), "remote-key", "confirmed"),
            {"scope":{"kind":"global"},"key":"bad-tags","value":"private-value-bad-tags",
             "tags":["bad/tag"],"origin":"operator","status":"confirmed"},
            bad_rule,
            {"scope":{"kind":"global"},"key":"","value":"private-value-empty",
             "tags":["test"],"origin":"operator","status":"confirmed"},
            preference(json!({"kind":"global"}), "new-key", "confirmed"),
            preference(json!({"kind":"global"}), "new-key", "suggested")
        ],
        "memory":[
            {"project":"alpha","kind":"lesson","title":"Existing lesson",
             "body":"new-private-body","pinned":true},
            {"project":"alpha","kind":"environment","title":"Runtime",
             "body":"private-environment","pinned":false},
            {"project":"gamma","kind":"lesson","title":"Remote",
             "body":"private-remote","pinned":false}
        ]
    });
    std::fs::write(&file, serde_json::to_vec_pretty(&mixed).unwrap()).unwrap();
    let args = || {
        [
            "profile".to_owned(),
            "import".into(),
            file.to_str().unwrap().into(),
            "--operation-prefix".into(),
            "mixed".into(),
        ]
    };
    let args = args();
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    let (ok, out) = cli(&f, &refs);
    assert!(ok, "{out}");
    assert_eq!(out["confirmed"], 1);
    assert_eq!(out["suggested"], 1);
    assert_eq!(out["skipped"].as_array().unwrap().len(), 9);
    assert_eq!(out["memory"]["alpha"], json!({"corrected":1,"added":1}));
    let report = &out["preflight"];
    assert_eq!(report["destination"]["schema"], "Version3");
    assert!(report["consistency"]["watermark"].is_u64());
    assert_eq!(
        report["consistency"]["preflight_rechecked_before_apply"],
        true
    );
    assert_eq!(
        report["omitted"]["environment_scope"]["file_indexes"],
        json!([0])
    );
    assert_eq!(report["unserved_projects"], json!(["gamma"]));
    assert_eq!(report["memory"]["environment"]["included_count"], 1);
    assert_eq!(report["memory"]["notes"][0]["action"], "correct");
    assert_eq!(report["memory"]["notes"][0]["pin_change"], true);
    assert_eq!(report["memory"]["notes"][2]["skip_reason"], "not_served");
    assert_eq!(
        report["conflicts"],
        json!([
            {"file_index":0,"reason":"environment"},
            {"file_index":1,"reason":"exists"},
            {"file_index":3,"reason":"status"},
            {"file_index":4,"reason":"status"},
            {"file_index":5,"reason":"not_served"},
            {"file_index":6,"reason":"tags"},
            {"file_index":7,"reason":"invalid_record"},
            {"file_index":8,"reason":"invalid_record"},
            {"file_index":10,"reason":"source_duplicate"}
        ])
    );
    let indexes: Vec<_> = report["preferences"]
        .as_array()
        .unwrap()
        .iter()
        .map(|plan| plan["file_index"].as_u64().unwrap())
        .collect();
    assert_eq!(indexes, (0..=10).collect::<Vec<_>>());
    assert_eq!(report["preferences"][9]["action"], "confirm");
    for (index, reason) in [
        (3, "status"),
        (4, "status"),
        (5, "not_served"),
        (6, "tags"),
        (7, "invalid_record"),
        (8, "invalid_record"),
    ] {
        assert_eq!(report["preferences"][index]["skip_reason"], reason);
    }
    let redacted = serde_json::to_string(&out).unwrap();
    for private in ["private-value", "private-environment", "old-private"] {
        assert!(!redacted.contains(private), "report leaked {private}");
    }
    assert!(!redacted.contains(&f.temp.path().to_string_lossy().to_string()));
    assert_eq!(confirmations(), 1);
    assert_eq!(records(&f, Scope::Global).len(), 2);
    assert_eq!(records(&f, alpha.clone()).len(), 1);
    assert!(
        records(&f, Scope::Global)
            .iter()
            .any(|record| record["key"] == "new-key" && record["status"] == "confirmed")
    );
    assert!(
        records(&f, alpha.clone())
            .iter()
            .all(|record| record["status"] == "suggested")
    );

    // The receipt for the stable original file index cannot be reused with
    // different content, even though preflight cannot read receipts itself.
    let before = logical(&f.db);
    assert_eq!(
        f.daemon.mutate(
            &b,
            "mixed-9",
            Command::SuggestPreference {
                rule: Default::default(),
                scope: Scope::Global,
                key: "collision".into(),
                value: "different-private-value".into(),
                tags: vec!["test".into()],
                origin: Origin::Operator,
                expected: Expected::Absent,
            },
        ),
        Err(precept_ipc::Error::IdempotencyConflict)
    );
    assert_eq!(logical(&f.db), before);
    let (ok, replay) = cli(&f, &refs);
    assert!(ok, "{replay}");
    assert_eq!(replay["confirmed"], 0);
    assert_eq!(replay["suggested"], 0);
    assert_eq!(records(&f, Scope::Global).len(), 2);
    assert_eq!(confirmations(), 1);

    // Unreviewed imported suggestions still wait for an exact operator confirm.
    let queue = f
        .daemon
        .control("profile.review.queue", json!({"scope":alpha,"after_id":0}))
        .unwrap();
    let imported = queue["records"]
        .as_array()
        .unwrap()
        .iter()
        .find(|record| record["key"] == "pending-key")
        .unwrap()
        .clone();
    f.daemon
        .mutate(
            &b,
            "operator-review",
            Command::ConfirmPreference {
                id: imported["id"].as_i64().unwrap(),
                scope: alpha.clone(),
                proposal_digest: imported["proposal_digest"].as_str().unwrap().into(),
                channel: Channel::Desktop,
                expected: Expected::Revision(imported["revision"].as_i64().unwrap()),
                note: None,
            },
        )
        .unwrap();
    assert_eq!(confirmations(), 2);
    assert_eq!(records(&f, Scope::Global).len(), 2);
    assert!(
        records(&f, alpha)
            .iter()
            .any(|record| record["key"] == "pending-key" && record["status"] == "confirmed")
    );
}

#[test]
fn export_then_import_registers_projects_whose_roots_exist_and_lists_missing_ones() {
    let src = Fixture::created();
    let git_repo = src.temp.path().join("repo-one");
    fs::create_dir_all(&git_repo).unwrap();
    let status = std::process::Command::new("git")
        .args(["init", "-q"])
        .current_dir(&git_repo)
        .status()
        .unwrap();
    assert!(status.success());
    let git_repo = git_repo.canonicalize().unwrap();
    let check = src
        .daemon
        .control("project.check", json!({"root": git_repo}))
        .unwrap();
    assert_eq!(check["ok"], true);
    src.daemon
        .control(
            "project.add",
            json!({"name": "repo-one", "root": check["root"]}),
        )
        .unwrap();
    let b = src.daemon.binding();
    let repo_scope = Scope::Project {
        name: "repo-one".into(),
    };
    let (id, digest) = suggest(&src, &b, "r1", repo_scope.clone(), "repo-rule");
    src.daemon
        .mutate(
            &b,
            "r1-confirm",
            Command::ConfirmPreference {
                id,
                scope: repo_scope.clone(),
                proposal_digest: digest,
                channel: Channel::Desktop,
                expected: Expected::Revision(1),
                note: None,
            },
        )
        .unwrap();

    let file = src.temp.path().join("with-projects.json");
    let (ok, out) = cli(
        &src,
        &["profile", "export", "--out", file.to_str().unwrap()],
    );
    assert!(ok, "{out}");

    // Also include a missing project in the exported JSON to verify skipped listing.
    let mut raw: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    raw["projects"]
        .as_array_mut()
        .unwrap()
        .push(json!({"name": "missing-two", "root": src.temp.path().join("missing-two")}));
    let with_missing = src.temp.path().join("with-projects-missing.json");
    fs::write(&with_missing, serde_json::to_vec_pretty(&raw).unwrap()).unwrap();

    // Destination with empty projects.json: import registers `repo-one` automatically
    // and lists `missing-two` as skipped, without a second registration click.
    let dst_temp = precept_test_support::Builder::new()
        .prefix("precept-s2-import-proj-")
        .tempdir()
        .unwrap();
    let dst_state = dst_temp.path().join("daemon-state");
    precept_ipc::transport::private_dir(&dst_state, true).unwrap();
    private_bytes(
        &dst_state.join("projects.json"),
        br#"{"format":1,"projects":[]}"#,
    );
    // Allow dst daemon's scope check to accept src's repo-one by sharing temp root as HOME:
    let dst_runtime = dst_temp.path().join("run-dst");
    let dst_endpoint = if cfg!(windows) {
        "import-proj-dst".to_string()
    } else {
        dst_runtime
            .join("control.sock")
            .to_string_lossy()
            .into_owned()
    };
    let dst_db = dst_state.join("profile.sqlite3");
    let home_root = src.temp.path().parent().unwrap();
    let dst_child = std::process::Command::new(exe("preceptd"))
        .args([
            "--runtime-dir",
            dst_runtime.to_str().unwrap(),
            "--endpoint",
            &dst_endpoint,
            "--state-dir",
            dst_state.to_str().unwrap(),
            "--profile",
            dst_db.to_str().unwrap(),
        ])
        .env("HOME", home_root)
        .env("USERPROFILE", home_root)
        .stdout(std::process::Stdio::null())
        .stderr(std::fs::File::create(home_root.join("dst.stderr")).unwrap())
        .spawn()
        .unwrap();
    let dst_loc = precept_ipc::Location {
        runtime_dir: dst_runtime,
        endpoint: dst_endpoint,
    };
    let mut dst_daemon = Daemon {
        child: dst_child,
        stderr_path: home_root.join("dst.stderr"),
        location: dst_loc,
        runtime: tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap(),
    };
    dst_daemon.ready();
    let dst = Fixture {
        daemon: dst_daemon,
        db: dst_db,
        temp: dst_temp,
    };

    let (ok, out) = cli(
        &dst,
        &[
            "profile",
            "import",
            with_missing.to_str().unwrap(),
            "--operation-prefix",
            "auto",
        ],
    );
    assert!(ok, "{out}");
    assert_eq!(out["projects_registered"], json!(["repo-one"]));
    assert_eq!(out["projects_skipped"][0]["name"], "missing-two");
    assert_eq!(out["projects_skipped"][0]["reason"], "not_found");
    assert_eq!(out["confirmed"], 1);
    let imported_rules = records(&dst, repo_scope);
    assert_eq!(imported_rules.len(), 1);
    assert_eq!(imported_rules[0]["key"], "repo-rule");
    assert_eq!(imported_rules[0]["status"], "confirmed");
}

#[test]
fn profile_export_writes_private_versioned_file_never_overwrites_and_cli_imports_it() {
    let f = Fixture::created();
    let b = f.daemon.binding();
    f.register(&b, "alpha");

    let (gid, gdigest) = suggest(&f, &b, "g1", Scope::Global, "global-preupdate");
    f.daemon
        .mutate(
            &b,
            "g1-confirm",
            Command::ConfirmPreference {
                id: gid,
                scope: Scope::Global,
                proposal_digest: gdigest,
                channel: Channel::Desktop,
                expected: Expected::Revision(1),
                note: None,
            },
        )
        .unwrap();
    let alpha_scope = Scope::Project {
        name: "alpha".into(),
    };
    let (pid, pdigest) = suggest(&f, &b, "p1", alpha_scope.clone(), "alpha-preupdate");
    f.daemon
        .mutate(
            &b,
            "p1-confirm",
            Command::ConfirmPreference {
                id: pid,
                scope: alpha_scope,
                proposal_digest: pdigest,
                channel: Channel::Desktop,
                expected: Expected::Revision(1),
                note: None,
            },
        )
        .unwrap();

    // Agent capability must never export or import Profile exports.
    let agent_cap = f.daemon.credential("agent-alpha.cap");
    for (method, params) in [
        ("profile.export", json!({})),
        ("profile.export.pending", json!({})),
        (
            "profile.export.import",
            json!({
                "file": "profile-export-0.6.0-20261209T120000Z.json",
                "binding": b,
                "operation_id": "agent-nope",
                "selected_indexes": [0],
            }),
        ),
    ] {
        assert_eq!(
            f.daemon.call(&agent_cap, method, params).unwrap_err(),
            precept_ipc::Error::Unauthorized
        );
    }

    let first = f.daemon.control("profile.export", json!({})).unwrap();
    let second = f.daemon.control("profile.export", json!({})).unwrap();
    let file1 = first["file"].as_str().unwrap();
    let file2 = second["file"].as_str().unwrap();
    assert_ne!(file1, file2, "second export must never overwrite the first");
    assert_eq!(first["from_version"], env!("CARGO_PKG_VERSION"));
    assert_eq!(first["rules"], 2);
    assert_eq!(first["projects"], 1);

    let state_dir = f.temp.path().join("daemon-state");
    let path1 = state_dir.join(file1);
    let path2 = state_dir.join(file2);
    assert!(path1.is_file());
    assert!(path2.is_file());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for path in [&path1, &path2] {
            let mode = fs::metadata(path).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
    }

    let parsed1 = precept_core::operator::export::parse_export(&fs::read(&path1).unwrap()).unwrap();
    assert_eq!(parsed1.preferences.len(), 2);
    assert_eq!(parsed1.projects.len(), 1);
    assert_eq!(parsed1.projects[0].name, "alpha");

    // Existing CLI preflight accepts the daemon-written export file cleanly.
    let (ok, preflight) = cli(
        &f,
        &["profile", "import", path1.to_str().unwrap(), "--preflight"],
    );
    assert!(ok, "{preflight}");
    assert_eq!(preflight["source"]["format"], "precept-profile-export");
    assert_eq!(preflight["preferences"].as_array().unwrap().len(), 2);
}

#[test]
fn pending_export_offer_visibility_and_import_confirms_and_registers_projects() {
    let dst_temp = precept_test_support::Builder::new()
        .prefix("precept-pending-export-")
        .tempdir()
        .unwrap();
    let repo = dst_temp.path().join("repo-one");
    fs::create_dir(&repo).unwrap();
    let git_ok = std::process::Command::new("git")
        .args(["init", "-q"])
        .current_dir(&repo)
        .status()
        .unwrap()
        .success();
    assert!(git_ok);
    let canonical_repo = repo.canonicalize().unwrap();

    let state_dir = dst_temp.path().join("daemon-state");
    precept_ipc::transport::private_dir(&state_dir, true).unwrap();
    private_bytes(
        &state_dir.join("projects.json"),
        br#"{"format":1,"projects":[]}"#,
    );
    let db = state_dir.join("profile.sqlite3");
    let mut daemon = Daemon::relaunch(dst_temp.path(), "run-pending", Some(&db));
    daemon.ready();

    let payload = json!({
        "format": "precept-profile-export",
        "version": 3,
        "projects": [
            { "name": "repo-one", "root": canonical_repo },
            { "name": "missing-two", "root": dst_temp.path().join("missing-two") }
        ],
        "preferences": [
            {
                "scope": { "kind": "global" },
                "key": "personal-confirmed",
                "value": "Always write tests.",
                "tags": ["testing"],
                "origin": "operator",
                "status": "confirmed",
                "enabled": true
            },
            {
                "scope": { "kind": "project", "name": "repo-one" },
                "key": "repo-disabled",
                "value": "Keep disabled flag.",
                "tags": ["style"],
                "origin": "operator",
                "status": "confirmed",
                "enabled": false
            },
            {
                "scope": { "kind": "global" },
                "key": "personal-suggested",
                "value": "Suggested item.",
                "tags": ["review"],
                "origin": "agent",
                "status": "suggested",
                "enabled": true
            }
        ]
    });
    let payload_bytes = serde_json::to_vec_pretty(&payload).unwrap();

    // Same-version or newer-version exports are not offered.
    let same_name = format!(
        "profile-export-{}-20261209T120000Z.json",
        env!("CARGO_PKG_VERSION")
    );
    private_bytes(&state_dir.join(&same_name), &payload_bytes);
    private_bytes(
        &state_dir.join("profile-export-9.9.9-20261209T120001Z.json"),
        &payload_bytes,
    );
    assert_eq!(
        daemon.control("profile.export.pending", json!({})).unwrap()["export"],
        Value::Null
    );

    // An older-version export is offered when the Profile is empty.
    let older_name = "profile-export-0.6.0-20261209T120002Z.json";
    let older_path = state_dir.join(older_name);
    private_bytes(&older_path, &payload_bytes);

    let pending = daemon.control("profile.export.pending", json!({})).unwrap();
    let offer = &pending["export"];
    assert_eq!(offer["file"], older_name);
    assert_eq!(offer["from_version"], "0.6.0");
    assert_eq!(offer["total_importable"], 3);
    assert_eq!(offer["projects"][0]["name"], "repo-one");
    assert_eq!(offer["projects"][0]["action"], "add");
    assert_eq!(offer["projects"][1]["name"], "missing-two");
    assert_eq!(offer["projects"][1]["action"], "skip");

    // Path traversal and wrong binding are refused.
    let b = daemon.binding();
    assert_eq!(
        daemon
            .control(
                "profile.export.import",
                json!({
                    "file": "../escape.json",
                    "binding": b,
                    "operation_id": "bad-path",
                    "selected_indexes": [0],
                }),
            )
            .unwrap_err(),
        precept_ipc::Error::InvalidRequest
    );
    let mut wrong_binding = b.clone();
    wrong_binding.owner_epoch += 99;
    assert_eq!(
        daemon
            .control(
                "profile.export.import",
                json!({
                    "file": older_name,
                    "binding": wrong_binding,
                    "operation_id": "bad-binding",
                    "selected_indexes": [0],
                }),
            )
            .unwrap_err(),
        precept_ipc::Error::Unauthorized
    );

    // Importing confirms confirmed rules, keeps disabled flags, registers projects,
    // and never deletes the export file.
    let receipt = daemon
        .control(
            "profile.export.import",
            json!({
                "file": older_name,
                "binding": b,
                "operation_id": "import-offer",
                "selected_indexes": [0, 1, 2],
            }),
        )
        .unwrap();
    assert_eq!(receipt["file"], older_name);
    assert_eq!(receipt["confirmed"], 2);
    assert_eq!(receipt["suggested"], 1);
    assert_eq!(receipt["skipped"], 0);
    assert_eq!(receipt["projects_registered"], json!(["repo-one"]));
    assert_eq!(receipt["projects_skipped"][0]["name"], "missing-two");
    assert!(older_path.is_file(), "export file must never be deleted");

    let global_rows = daemon
        .control(
            "profile.preferences.list",
            json!({"scope":{"kind":"global"},"after_id":0}),
        )
        .unwrap();
    let global_records = global_rows["records"].as_array().unwrap();
    assert_eq!(global_records.len(), 2);
    assert_eq!(global_records[0]["key"], "personal-confirmed");
    assert_eq!(global_records[0]["status"], "confirmed");
    assert_eq!(global_records[1]["key"], "personal-suggested");
    assert_eq!(global_records[1]["status"], "suggested");

    let project_rows = daemon
        .control(
            "profile.preferences.list",
            json!({"scope":{"kind":"project","name":"repo-one"},"after_id":0}),
        )
        .unwrap();
    let project_records = project_rows["records"].as_array().unwrap();
    assert_eq!(project_records.len(), 1);
    assert_eq!(project_records[0]["key"], "repo-disabled");
    assert_eq!(project_records[0]["status"], "confirmed");
    assert_eq!(project_records[0]["enabled"], false);

    // Now that the Profile is non-empty (and not upgraded), another older export
    // with an unimported rule is NOT offered.
    let extra_payload = json!({
        "format": "precept-profile-export",
        "version": 3,
        "preferences": [{
            "scope": { "kind": "global" },
            "key": "extra-rule",
            "value": "Extra rule.",
            "tags": ["style"],
            "origin": "operator",
            "status": "confirmed"
        }]
    });
    private_bytes(
        &state_dir.join("profile-export-0.6.1-20261209T120003Z.json"),
        &serde_json::to_vec_pretty(&extra_payload).unwrap(),
    );
    assert_eq!(
        daemon.control("profile.export.pending", json!({})).unwrap()["export"],
        Value::Null
    );

    // When an upgrade summary exists (upgraded Profile), the unimported older-version
    // export IS offered.
    private_bytes(
        &state_dir.join("upgrade-0.6.json"),
        br#"{"format":1,"summary":{"from_release":"0.6","completed_at":"2026-12-09T12:00:00Z","confirmed_rules":1,"disabled_rules":0,"suggested_rules":0,"deprecated_skipped":0,"rejected_skipped":0,"handoffs_skipped":0,"projects_registered":[],"projects_unregistered":[],"backup_path":"/tmp/bak","in_place":true}}"#,
    );
    daemon.kill();
    let mut upgraded_daemon = Daemon::relaunch(dst_temp.path(), "run-upgraded", Some(&db));
    upgraded_daemon.ready();
    let upgraded_pending = upgraded_daemon
        .control("profile.export.pending", json!({}))
        .unwrap();
    assert_eq!(
        upgraded_pending["export"]["file"],
        "profile-export-0.6.1-20261209T120003Z.json"
    );
    assert_eq!(upgraded_pending["export"]["total_importable"], 1);
}
