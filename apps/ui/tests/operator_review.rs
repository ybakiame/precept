//! Real NSH components over real daemon IPC for the S2 review workspace; not
//! native GUI/Wayland/TTY evidence. A separate integration binary so its global
//! `INPUTS` grant never races the original operator integration test.
#![cfg(feature = "ipc")]
#[path = "support/patience.rs"]
mod patience;
#[path = "support/root_bins.rs"]
mod root_bins;
use nsh_core::prelude::*;
use nsh_engine::{EngineConfig, Root};
use patience::Patient;
use precept_ipc::{Location, operator};
use root_bins::bin;
use serde_json::{Value, json};
use std::{
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};
/// The daemon's state directory for a test: its projects and, when given, the
/// Profile the operator asked to select at start.
fn daemon_state(
    dir: &std::path::Path,
    projects: &[(&str, &std::path::Path)],
) -> std::path::PathBuf {
    precept_ipc::transport::private_dir(dir, true).unwrap();
    let list: Vec<serde_json::Value> = projects
        .iter()
        .map(|(n, r)| {
            let root = r.canonicalize().unwrap();
            let identity = precept_core::repo_fs::Repository::identity(&root).unwrap();
            serde_json::json!({"name":n,"root":root,"identity":identity})
        })
        .collect();
    let path = dir.join("projects.json");
    let _ = std::fs::remove_file(&path);
    let mut file = precept_ipc::transport::new_private(&path).unwrap();
    std::io::Write::write_all(
        &mut file,
        serde_json::json!({"format":1,"projects":list})
            .to_string()
            .as_bytes(),
    )
    .unwrap();
    dir.to_path_buf()
}
struct Fixture {
    child: Child,
    location: Location,
    root: precept_test_support::TempDir,
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
impl Fixture {
    /// A new daemon run on the same state: the Profile is selected again
    /// under a new owner epoch.
    fn restart(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        self.child = Command::new(bin("preceptd"))
            .arg("--runtime-dir")
            .arg(&self.location.runtime_dir)
            .arg("--endpoint")
            .arg(&self.location.endpoint)
            .arg("--state-dir")
            .arg(self.root.path().join("daemon-state"))
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let start = Instant::now();
        loop {
            if self.call("profile.info", json!({})).is_ok() {
                break;
            }
            assert!(self.child.try_wait().unwrap().is_none());
            assert!(start.elapsed() < patience::PATIENCE);
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    fn new() -> Self {
        let root = precept_test_support::Builder::new()
            .prefix("precept-s2-review-ui-")
            .tempdir()
            .unwrap();
        std::fs::create_dir(root.path().join("alpha")).unwrap();
        std::fs::write(root.path().join("alpha/AGENTS.md"), "Synthetic contract\n").unwrap();
        precept_ipc::transport::private_dir(&root.path().join("state"), true).unwrap();
        let runtime_dir = root.path().join("runtime");
        let endpoint = if cfg!(windows) {
            format!("s2-{}", root.path().file_name().unwrap().to_string_lossy())
        } else {
            runtime_dir.join("control.sock").to_str().unwrap().into()
        };
        let location = Location {
            runtime_dir,
            endpoint,
        };
        let child = Command::new(bin("preceptd"))
            .arg("--runtime-dir")
            .arg(&location.runtime_dir)
            .arg("--endpoint")
            .arg(&location.endpoint)
            .arg("--state-dir")
            .arg(daemon_state(
                &root.path().join("daemon-state"),
                &[("alpha", &root.path().join("alpha"))],
            ))
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("build workspace bins before NSH process tests");
        let mut f = Self {
            child,
            location,
            root,
        };
        let start = Instant::now();
        loop {
            if f.call("profile.info", json!({})).is_ok() {
                break;
            }
            assert!(f.child.try_wait().unwrap().is_none());
            assert!(start.elapsed() < patience::PATIENCE);
            std::thread::sleep(Duration::from_millis(20));
        }
        f
    }
    fn call(&self, method: &str, params: Value) -> precept_ipc::Result<Value> {
        tokio_runtime(|| operator::control(&self.location, method, params))
    }
    fn info(&self) -> Value {
        self.call("profile.info", json!({})).unwrap()
    }
    fn inspect(&self, id: i64, revision: i64) -> Value {
        self.call(
            "profile.review.inspect",
            json!({"scope":{"kind":"project","name":"alpha"},"id":id,"revision":revision}),
        )
        .unwrap()
    }
    fn assert_decision(
        &self,
        before: &Value,
        action: &str,
        channel: &str,
        revision: i64,
        sequence: i64,
    ) -> Value {
        let id = before["record"]["id"].as_i64().unwrap();
        let after = self.inspect(id, revision);
        let decisions = after["decisions"].as_array().unwrap();
        assert_eq!(
            after["record"]["proposal_digest"],
            before["record"]["proposal_digest"]
        );
        assert_eq!(after["record"]["scope"], before["record"]["scope"]);
        let decision = decisions.iter().find(|d| d["action"] == action).unwrap();
        assert_eq!(decision["from_revision"], before["record"]["revision"]);
        assert_eq!(decision["to_revision"], revision);
        assert_eq!(
            decision["proposal_digest"],
            before["record"]["proposal_digest"]
        );
        assert_eq!(decision["channel"], channel);
        assert_eq!(decision["receipt_commit_sequence"], sequence);
        assert!(decisions.len() <= 8);
        after
    }
    fn register(&self) {
        let info = self.info();
        let b = &info["binding"];
        let result = Command::new(bin("precept"))
            .arg("--runtime-dir")
            .arg(&self.location.runtime_dir)
            .arg("--endpoint")
            .arg(&self.location.endpoint)
            .arg("project-register")
            .arg("alpha")
            .arg(self.root.path().join("alpha").canonicalize().unwrap())
            .arg("--profile-id")
            .arg(b["profile_id"].as_str().unwrap())
            .arg("--generation")
            .arg(b["generation"].as_str().unwrap())
            .arg("--owner-epoch")
            .arg(b["owner_epoch"].to_string())
            .arg("--operation-id")
            .arg("headless-register")
            .output()
            .unwrap();
        assert!(result.status.success());
    }
}
fn tokio_runtime<F, Fut, T>(f: F) -> T
where
    F: FnOnce() -> Fut,
    Fut: std::future::Future<Output = T>,
{
    // Reuse the existing shared native adapter's synchronous execution boundary.
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(f())
}
fn contains(app: &mut nsh_testing::Headless, needle: &str) {
    let label = format!("sanitized result containing {needle:?}");
    app.wait_until(&label, patience::PATIENCE, |s| {
        s.texts().iter().any(|t| t.contains(needle))
    })
    .unwrap();
}

/// Exact detail, peer demotion, all decisions and delete consent through actual
/// NSH components over a real owned daemon, headless; these are not native
/// input or visual acceptance.
/// The workspace has read the Profile and its list (the list loads only after
/// the Profile reply).
fn workspace_read(app: &mut nsh_testing::Headless) {
    app.wait_until("workspace read", patience::PATIENCE, |s| {
        let t = s.texts().join("\n");
        (t.contains("No pending suggestions")
            || t.contains("No records in this exact scope")
            || t.contains("No records match this filter")
            || t.contains(" · r"))
            && !t.contains("Waiting for Daemon acknowledgement")
    })
    .unwrap();
}
#[test]
fn real_components_review_queue_detail_history_deprecate_and_delete() {
    let mut f = Fixture::new();
    precept_ui::INPUTS
        .set(precept_ui_client::native::Inputs {
            runtime_dir: Some(f.location.runtime_dir.clone()),
            endpoint: Some(f.location.endpoint.clone()),
            operator: true,
            ..Default::default()
        })
        .ok()
        .unwrap();
    let mut cfg = EngineConfig::new(Root::of::<precept_ui::App>());
    cfg.viewport = Size::new(px(1180.0), px(780.0));
    let mut app = nsh_testing::Headless::start(cfg).unwrap();
    app.sees("No Profile selected").unwrap();
    // Profile setup lives in Runtime checks -> Profile: the daemon suggests a
    // path in its private state folder; nothing exists until the operator's click.
    app.presses("Runtime checks").unwrap();
    app.presses("Profile").unwrap();
    app.sees("Set up your Profile").unwrap();
    let suggested = app
        .screen()
        .input_text("Profile file")
        .unwrap()
        .unwrap()
        .to_owned();
    assert!(suggested.ends_with("profile.sqlite3"));
    assert!(!std::path::Path::new(&suggested).exists());
    assert_eq!(f.info()["selected"], false);
    app.presses("Create Profile").unwrap();
    app.sees("Selected at every daemon start").unwrap();
    assert_eq!(f.info()["selected"], true);
    assert_eq!(
        f.info()["remembered"],
        true,
        "select at start is on by default"
    );
    app.press_key("alt+o").unwrap();
    workspace_read(&mut app);
    f.register();
    app.press_key("mod+r").unwrap();
    // The newly registered project becomes the current one; reviewed rules
    // are a separate destination from the pending queue.
    app.presses("Rules").unwrap();
    app.presses("Project conventions · alpha").unwrap();
    workspace_read(&mut app);
    // Rules → Effective, then its Project conventions tab: alpha's records.
    manage_project(&mut app);
    // Add record #1 (editor): saved as a suggestion, then it opens to confirm.
    add(&mut app, "editor", "synthetic-value");
    app.press_key("alt+shift+v").unwrap();
    contains(&mut app, "commit 2");
    app.sees("Show full digest").unwrap();
    app.presses("Show full digest").unwrap();
    app.sees("Collapse digest").unwrap();
    // Confirm #1; it becomes a same-key confirmed peer for the next suggestion.
    let first = f.inspect(1, 1);
    app.presses("Confirm preference…").unwrap();
    app.sees("Nothing is written until you apply it").unwrap();
    assert_eq!(f.inspect(1, 1)["record"]["status"], "suggested");
    app.press_key("alt+shift+v").unwrap();
    contains(&mut app, "commit 3");
    let confirmed_first = f.assert_decision(&first, "confirm", "desktop", 2, 3);
    // Add record #2 with the same key; it opens with its exact detail.
    add(&mut app, "editor", "synthetic-value");
    app.press_key("alt+shift+v").unwrap();
    contains(&mut app, "commit 4");
    app.sees("#2 · editor").unwrap();
    app.sees("Show full digest").unwrap();
    // The peer-demotion disclosure names the authoritative total and preview ids.
    app.sees("Deprecates 1 same-key confirmed records (ids 1)")
        .unwrap();
    // History for a never-decided suggestion is empty, never an error.
    app.sees("No decisions recorded for this record").unwrap();
    // Confirm #2 (demotes #1), then read its decision history.
    let second = f.inspect(2, 1);
    app.presses("Confirm preference…").unwrap();
    app.sees("Nothing is written until you apply it").unwrap();
    app.press_key("alt+shift+v").unwrap();
    contains(&mut app, "commit 5");
    let confirmed_second = f.assert_decision(&second, "confirm", "desktop", 2, 5);
    let demoted = f.assert_decision(&confirmed_first, "demote", "desktop", 3, 5);
    assert_eq!(demoted["record"]["status"], "deprecated");
    assert!(!app.screen().shows("#1 · editor · deprecated · r2"));
    open_row(&mut app, "#2 · editor · confirmed · r2");
    app.sees("Channel is client-asserted").unwrap();
    // Deprecate the confirmed #2 with its impact disclosure.
    app.sees("Deprecation makes the record inactive in agent effective context.")
        .unwrap();
    app.presses("Deprecate preference…").unwrap();
    app.sees("Nothing is written until you apply it").unwrap();
    app.press_key("alt+shift+v").unwrap();
    contains(&mut app, "commit 6");
    let deprecated_second = f.assert_decision(&confirmed_second, "deprecate", "desktop", 3, 6);
    assert_eq!(deprecated_second["record"]["status"], "deprecated");
    // Deprecated rows stay hidden until the explicit status filter shows them.
    app.presses("Show deprecated").unwrap();
    // Delete #2 through the destructive tier: a wrong retype refuses, the exact
    // retype arms, and the receipt leaves identity-only proof.
    open_row(&mut app, "#2 · editor · deprecated · r3");
    app.press_key("alt+shift+q").unwrap();
    app.sees("Delete project alpha preference #2?").unwrap();
    app.sees("Preference ID: #2").unwrap();
    app.sees("Copy ID").unwrap();
    app.type_text("Retype the exact ID", "9").unwrap();
    app.sees("The typed ID does not match").unwrap();
    app.press_key("Enter").unwrap();
    assert!(!app.screen().shows("Nothing is written until you apply it"));
    assert_eq!(f.inspect(2, 3)["record"]["status"], "deprecated");
    app.presses("Cancel").unwrap();
    app.wait_for_gone("Delete project alpha preference #2?", patience::PATIENCE)
        .unwrap();
    app.press_key("alt+shift+q").unwrap();
    app.sees("Delete project alpha preference #2?").unwrap();
    app.type_text("Retype the exact ID", "2").unwrap();
    app.sees("Deletion armed; apply to commit").unwrap();
    app.press_key("Enter").unwrap();
    app.sees("Nothing is written until you apply it").unwrap();
    app.press_key("alt+shift+v").unwrap();
    contains(&mut app, "commit 7");
    assert_eq!(
        app.screen()
            .texts()
            .iter()
            .filter(|text| text.contains("commit 7"))
            .count(),
        1,
        "the acknowledged receipt is presented once"
    );
    // Project preference receipts deliberately use a globally allocated ID
    // (empty receipt project), not the request's project-scoped read binding.
    assert!(!app.screen().shows("Retry identical request"));
    assert!(
        f.call(
            "profile.review.inspect",
            json!({"scope":{"kind":"project","name":"alpha"},"id":2,"revision":3}),
        )
        .is_err()
    );
    app.press_key("alt+shift+v").unwrap();
    contains(
        &mut app,
        "Deleted. Content and decision history are gone; receipts remain identity-only.",
    );
    // A deleted record keeps no content or decision history snapshot.
    app.wait_for_gone("Show full digest", patience::PATIENCE)
        .unwrap();
    // To review is empty: a valid pending-review state, never "unavailable".
    app.presses("Review").unwrap();
    app.sees("No pending suggestions").unwrap();
    assert!(!app.screen().shows("Unavailable"));
    // Both locales ship the review copy.
    app.press_key("mod+l").unwrap();
    app.sees("审阅").unwrap();
    app.sees("没有待审建议").unwrap();
    drop(app);
    keyboard_review_and_restarted_delete(&mut f);
    changed_root_refuses_reviewed_apply(&f);
    f.child.kill().unwrap();
    f.child.wait().unwrap();
}

/// Rules → Effective → Project conventions, read and writable.
fn manage_project(app: &mut nsh_testing::Headless) {
    app.press_key("alt+3").unwrap();
    app.sees("id:rules.filter.applies").unwrap();
    app.presses("Project conventions · alpha").unwrap();
    workspace_read(app);
}
/// Add convention: saved as a suggestion (prepared; Apply commits it).
fn add(app: &mut nsh_testing::Headless, key: &str, value: &str) {
    app.presses("Add convention").unwrap();
    app.type_text("id:rule-document.key", key).unwrap();
    app.type_text("id:rule-document.body", value).unwrap();
    app.presses("id:rule-document.tags.add").unwrap();
    app.sees("id:rule-document.tags").unwrap();
    app.type_text("id:rule-document.tags", "review\n").unwrap();
    app.press_key("escape").unwrap();
    // Recorded as an agent's idea, it stays a suggestion to review.
    app.presses("id:rule-document.origin.agent").unwrap();
    app.presses("id:rule-document.primary").unwrap();
    app.sees("Nothing is written until you apply it").unwrap();
}
/// A record row in the scope's list opens its sheet with the exact record.
fn open_row(app: &mut nsh_testing::Headless, row: &str) {
    app.press_key("alt+shift+l").unwrap();
    // The row's full label is its title's accessible name.
    let selector = format!("role:button[{row}]");
    app.wait_until(&format!("row {row}"), patience::PATIENCE, |s| {
        s.count(&selector).unwrap_or(0) > 0
    })
    .unwrap();
    app.presses(row).unwrap();
    app.sees("Show full digest").unwrap();
}

fn keyboard_review_and_restarted_delete(f: &mut Fixture) {
    // The review shortcuts end to end, through the desktop channel.
    let mut cfg = EngineConfig::new(Root::of::<precept_ui::App>());
    cfg.viewport = Size::new(px(1180.0), px(780.0));
    let mut app = nsh_testing::Headless::start(cfg).unwrap();
    workspace_read(&mut app);
    manage_project(&mut app);
    add(&mut app, "keyboard-editor", "keyboard-value");
    app.press_key("alt+shift+v").unwrap();
    contains(&mut app, "commit 8");
    app.sees("#3 · keyboard-editor").unwrap();
    app.sees("Show full digest").unwrap();
    let third = f.inspect(3, 1);
    app.press_key("alt+shift+y").unwrap();
    app.sees("Nothing is written until you apply it").unwrap();
    assert_eq!(f.inspect(3, 1)["record"]["status"], "suggested");
    app.press_key("alt+shift+v").unwrap();
    contains(&mut app, "commit 9");
    let confirmed = f.assert_decision(&third, "confirm", "desktop", 2, 9);
    open_row(&mut app, "#3 · keyboard-editor · confirmed · r2");
    contains(&mut app, "confirm · r1→r2 · desktop");
    app.press_key("alt+shift+w").unwrap();
    app.sees("Nothing is written until you apply it").unwrap();
    assert_eq!(f.inspect(3, 2)["record"]["status"], "confirmed");
    app.press_key("alt+shift+v").unwrap();
    contains(&mut app, "commit 10");
    f.assert_decision(&confirmed, "deprecate", "desktop", 3, 10);
    add(&mut app, "keyboard-editor", "keyboard-value");
    app.press_key("alt+shift+v").unwrap();
    contains(&mut app, "commit 11");
    app.sees("#4 · keyboard-editor").unwrap();
    app.sees("Show full digest").unwrap();
    let fourth = f.inspect(4, 1);
    app.press_key("alt+shift+n").unwrap();
    app.sees("Nothing is written until you apply it").unwrap();
    app.press_key("alt+shift+v").unwrap();
    contains(&mut app, "commit 12");
    f.assert_decision(&fourth, "reject", "desktop", 2, 12);
    app.presses("Show deprecated").unwrap();
    open_row(&mut app, "#3 · keyboard-editor · deprecated · r3");
    app.press_key("alt+shift+q").unwrap();
    app.sees("Delete project alpha preference #3?").unwrap();
    app.type_text("Retype the exact ID", "3").unwrap();
    app.press_key("Enter").unwrap();
    app.sees("Nothing is written until you apply it").unwrap();
    // The exact request names the desktop channel.
    app.presses("Show request").unwrap();
    contains(&mut app, "\"channel\":\"desktop\"");
    // A daemon restart between inspection/consent and submit starts a new
    // run. The real IPC adapter/daemon must refuse the earlier binding.
    f.restart();
    app.press_key("alt+shift+v").unwrap();
    contains(&mut app, "Unauthorized");
    assert_eq!(f.inspect(3, 3)["record"]["status"], "deprecated");
    app.press_key("alt+shift+r").unwrap();
    manage_project(&mut app);
    open_row(&mut app, "#3 · keyboard-editor · deprecated · r3");
    app.press_key("alt+shift+q").unwrap();
    app.sees("Delete project alpha preference #3?").unwrap();
    // The new run must not retain the preceding exact text.
    app.sees("Type the ID exactly to arm deletion").unwrap();
    app.press_key("alt+shift+v").unwrap();
    assert_eq!(f.inspect(3, 3)["record"]["status"], "deprecated");
    app.type_text("Retype the exact ID", "3").unwrap();
    app.press_key("alt+shift+v").unwrap();
    contains(&mut app, "commit 13");
    assert!(!app.screen().shows("Retry identical request"));
    contains(
        &mut app,
        "Deleted. Content and decision history are gone; receipts remain identity-only.",
    );
    app.press_key("alt+shift+v").unwrap();
    let queue = f
        .call(
            "profile.review.queue",
            json!({"scope":{"kind":"project","name":"alpha"},"after_id":0}),
        )
        .unwrap();
    assert_eq!(queue["commit_sequence"], 13);
    assert!(queue["records"].as_array().unwrap().is_empty());
    assert!(
        f.call(
            "profile.review.inspect",
            json!({"scope":{"kind":"project","name":"alpha"},"id":3,"revision":3}),
        )
        .is_err()
    );
    drop(app);
}

fn changed_root_refuses_reviewed_apply(f: &Fixture) {
    let mut cfg = EngineConfig::new(Root::of::<precept_ui::App>());
    cfg.viewport = Size::new(px(1180.0), px(780.0));
    let mut app = nsh_testing::Headless::start(cfg).unwrap();
    workspace_read(&mut app);
    manage_project(&mut app);
    add(&mut app, "root-bound-review", "synthetic");
    app.press_key("alt+shift+v").unwrap();
    contains(&mut app, "commit 14");
    app.sees("#5 · root-bound-review").unwrap();
    app.sees("Show full digest").unwrap();
    app.press_key("alt+shift+y").unwrap();
    app.sees("Nothing is written until you apply it").unwrap();
    let root = f.root.path().join("alpha");
    let moved = f.root.path().join("alpha-moved");
    std::fs::rename(&root, &moved).unwrap();
    app.press_key("alt+shift+v").unwrap();
    contains(&mut app, "Unauthorized");
    // Restore only this fixture-owned directory before inspecting its state.
    std::fs::rename(&moved, &root).unwrap();
    let after = f.inspect(5, 1);
    assert_eq!(after["record"]["status"], "suggested");
    assert_eq!(after["commit_sequence"], 14);
    assert!(after["decisions"].as_array().unwrap().is_empty());
}
