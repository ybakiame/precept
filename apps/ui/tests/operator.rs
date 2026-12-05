//! Real NSH components over real daemon IPC; not native GUI/Wayland/TTY evidence.
#![cfg(feature = "native")]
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
    fn new() -> Self {
        let root = precept_test_support::Builder::new()
            .prefix("precept-s3-ui-")
            .tempdir()
            .unwrap();
        std::fs::create_dir(root.path().join("alpha")).unwrap();
        std::fs::write(root.path().join("alpha/AGENTS.md"), "Synthetic contract\n").unwrap();
        precept_ipc::transport::private_dir(&root.path().join("state"), true).unwrap();
        let runtime_dir = root.path().join("runtime");
        let endpoint = if cfg!(windows) {
            format!("s3-{}", root.path().file_name().unwrap().to_string_lossy())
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
    app.wait_until("sanitized result", patience::PATIENCE, |s| {
        s.texts().iter().any(|t| t.contains(needle))
    })
    .unwrap();
}
/// The workspace has read the Profile and its list (the list loads only after
/// the Profile reply), and writes are on: no "Writes are off" notice.
fn writes_on(app: &mut nsh_testing::Headless) {
    app.wait_until("workspace read with writes on", patience::PATIENCE, |s| {
        let t = s.texts().join("\n");
        (t.contains("No pending suggestions")
            || t.contains("No records in this exact scope")
            || t.contains("No records match this filter")
            || t.contains(" · r"))
            && !t.contains("Writes are off for this daemon run")
            && !t.contains("Waiting for Daemon acknowledgement")
    })
    .unwrap();
}
#[test]
fn real_components_profile_grant_suggestion_confirm_reject_and_disconnect() {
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
    assert_eq!(
        f.info()["write_enabled"],
        false,
        "creation never enables writes"
    );
    app.presses("Writes").unwrap();
    app.sees("Writes on").unwrap();
    assert_eq!(f.info()["write_enabled"], true);
    app.press_key("alt+o").unwrap();
    writes_on(&mut app);
    f.register();
    app.press_key("mod+r").unwrap();
    // The newly registered project becomes the current one; its reviewed rules
    // live separately from the pending Review queue.
    app.presses("Rules").unwrap();
    app.presses("Project conventions · alpha").unwrap();
    writes_on(&mut app);
    // Rules → Effective shows how rules resolve; its Project conventions tab
    // manages alpha's records, and Add convention saves a suggestion.
    app.press_key("alt+3").unwrap();
    app.sees("id:rules.filter.applies").unwrap();
    app.presses("Project conventions · alpha").unwrap();
    writes_on(&mut app);
    let add = |app: &mut nsh_testing::Headless| {
        app.presses("Add convention").unwrap();
        app.type_text("id:rule-document.key", "editor").unwrap();
        app.type_text("id:rule-document.body", "synthetic-value")
            .unwrap();
        // Tags are required: one suggestion button, one typed with a comma.
        app.presses("id:rule-document.tags.add").unwrap();
        app.sees("id:rule-document.tags").unwrap();
        app.presses("Add tag style").unwrap();
        app.type_text("id:rule-document.tags", "Tooling,").unwrap();
        app.sees("One to ten short labels, such as style or git. Press Enter or a comma to add one. · 2 of 10").unwrap();
        app.press_key("escape").unwrap();
        app.presses("id:rule-document.primary").unwrap();
        app.sees("Nothing is written until you apply it").unwrap();
    };
    add(&mut app);
    assert!(
        f.call(
            "profile.preferences.list",
            json!({"scope":{"kind":"project","name":"alpha"},"after_id":0})
        )
        .unwrap()["records"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    app.press_key("alt+shift+v").unwrap();
    contains(&mut app, "commit 2");
    // The sidebar counts the suggestion the daemon now holds, exactly.
    let waiting = |app: &mut nsh_testing::Headless, label: &'static str| {
        app.wait_until(label, patience::PATIENCE, |s| {
            s.count(&format!("role:button[{label}]")).unwrap_or(0) == 1
        })
        .unwrap();
    };
    waiting(&mut app, "Review, 1 waiting");
    // The saved suggestion opens as the exact record; confirming it is the
    // second explicit step.
    app.sees("Show full digest").unwrap();
    app.sees("#1 · editor").unwrap();
    app.press_key("alt+shift+y").unwrap();
    app.sees("Nothing is written until you apply it").unwrap();
    app.press_key("alt+shift+v").unwrap();
    contains(&mut app, "commit 3");
    // Confirmed: nothing waits, and the count leaves rather than showing 0.
    waiting(&mut app, "Review");
    // The confirmed convention reaches agents, and Rules says so: its row
    // in the list and the Effective summary both read Applies.
    contains(&mut app, "Applies");
    app.presses("Effective").unwrap();
    contains(&mut app, "Applies · 1");
    // Its row is listed too, without a manual refresh: a confirmed write
    // reads the effective context again.
    contains(&mut app, "synthetic-value");
    app.presses("Project conventions · alpha").unwrap();
    writes_on(&mut app);
    add(&mut app);
    app.press_key("alt+shift+v").unwrap();
    contains(&mut app, "commit 4");
    app.sees("#2 · editor").unwrap();
    app.press_key("alt+shift+n").unwrap();
    app.sees("Nothing is written until you apply it").unwrap();
    app.press_key("alt+shift+v").unwrap();
    contains(&mut app, "commit 5");
    let page = f
        .call(
            "profile.preferences.list",
            json!({"scope":{"kind":"project","name":"alpha"},"after_id":0}),
        )
        .unwrap();
    assert_eq!(page["records"][0]["status"], "confirmed");
    assert_eq!(page["records"][1]["status"], "rejected");
    // The UI-initiated confirm must persist a truthful Desktop channel label,
    // not a fabricated CLI attribution (D5; review moderate finding).
    let inspect = f
        .call(
            "profile.review.inspect",
            json!({"scope":{"kind":"project","name":"alpha"},"id":1,"revision":2}),
        )
        .unwrap();
    let decisions = inspect["decisions"].as_array().unwrap();
    assert!(
        decisions
            .iter()
            .any(|d| d["action"] == "confirm" && d["channel"] == "desktop"),
        "UI confirm must record channel=desktop, got {decisions:?}"
    );
    assert!(
        decisions.iter().all(|d| d["channel"] != "cli"),
        "no UI decision may be misattributed to cli"
    );
    let request: operator::Mutation = serde_json::from_value(json!({
        "version":2,"binding":f.info()["binding"],"operation_id":"headless-handoff",
        "command":{"command":"put_handoff","project":"alpha","task_id":"shared",
            "objective":"Saved synthetic history","completed":"","next_action":"Inspect current facts",
            "validation_json":"[{\"check\":\"synthetic\",\"status\":\"NOT_RUN\"}]",
            "snapshot":{"base_sha":"","branch":"","state":"unknown","fingerprint":null},
            "expected":{"kind":"absent"}}
    })).unwrap();
    tokio_runtime(|| operator::mutate(&f.location, &request)).unwrap();
    app.press_key("alt+t").unwrap();
    app.type_text("Exact saved task ID", "shared").unwrap();
    app.press_key("alt+shift+h").unwrap();
    contains(&mut app, "Saved synthetic history");
    contains(&mut app, "NOT_RUN");
    // A different task cannot retain or display the preceding saved record.
    app.type_text("Exact saved task ID", "missing").unwrap();
    app.press_key("alt+shift+h").unwrap();
    contains(&mut app, "null");
    assert!(
        !app.screen()
            .texts()
            .iter()
            .any(|t| t.contains("Saved synthetic history"))
    );
    // Writes are turned off in Runtime checks -> Profile.
    app.presses("Runtime checks").unwrap();
    app.presses("Profile").unwrap();
    assert_eq!(f.info()["write_enabled"], true);
    app.presses("Writes").unwrap();
    app.sees("Writes off").unwrap();
    assert_eq!(f.info()["write_enabled"], false);
    app.press_key("alt+o").unwrap();
    app.sees("Writes are off for this daemon run").unwrap();
    app.press_key("mod+l").unwrap();
    app.sees("本次 daemon 运行未开启写入").unwrap();
    app.press_key("Escape").unwrap();
    app.press_key("alt+3").unwrap();
    app.sees("生效 · 1").unwrap();
    f.child.kill().unwrap();
    f.child.wait().unwrap();
    let startup = f.root.path().join("daemon-state/startup.json");
    let mut saved: Value = serde_json::from_slice(&std::fs::read(&startup).unwrap()).unwrap();
    saved["generation"] = json!("0".repeat(32));
    saved["write_enabled"] = json!(true);
    std::fs::write(&startup, saved.to_string()).unwrap();
    precept_ipc::transport::private_file(&startup).unwrap();
    f.restart();
    assert_eq!(f.info()["write_enabled"], false);
    assert_eq!(f.info()["write_restore_failure"], "identity_mismatch");
    app.press_key("alt+o").unwrap();
    app.presses("id:nav.runtime-checks").unwrap();
    app.presses("Profile").unwrap();
    contains(&mut app, "保存的 Profile 身份已不匹配");
    assert!(app.screen().clipboard().is_none());
}
