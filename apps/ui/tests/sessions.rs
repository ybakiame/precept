//! The Sessions page over a real daemon: an agent records its work, the
//! operator reads and deletes it. Real NSH components and IPC; not native
//! GUI/Wayland/TTY evidence.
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
#[test]
fn an_agents_work_session_is_shown_and_deleted() {
    let f = Fixture::new();
    f.register();
    f.call("project.propose", json!({"name":"alpha","enabled":true}))
        .unwrap();
    // An agent records its work through its own credential.
    let cap = f.location.runtime_dir.join("agent-alpha.cap");
    let session = tokio_runtime(|| async {
        let credential = precept_ipc::load_credential(&f.location, &cap).unwrap();
        let mut client = precept_ipc::Client::connect(&f.location, &credential)
            .await
            .unwrap();
        client
            .request(
                "session.start",
                json!({"goal":"Add import from files","client":"claude-code 2.1",
                "items":[
                    {"id":"parser","text":"parser","state":"done"},
                    {"id":"scan","text":"daemon scan","state":"doing"},
                    {"id":"dialog","text":"app dialog","state":"todo"},
                    {"id":"audit","text":"security review","state":"blocked",
                        "blocked_reason":"Waiting for review"},
                    {"id":"later","text":"follow-up","state":"deferred"},
                    {"id":"release","text":"ship","kind":"milestone","depends_on":["parser"]}
                ]}),
            )
            .await
            .unwrap()
    });
    assert_eq!(session["status"], "open");
    precept_ui::INPUTS
        .set(precept_ui_client::native::Inputs {
            runtime_dir: Some(f.location.runtime_dir.clone()),
            endpoint: Some(f.location.endpoint.clone()),
            ..Default::default()
        })
        .ok()
        .unwrap();
    let mut cfg = EngineConfig::new(Root::of::<precept_ui::App>());
    cfg.viewport = Size::new(px(1180.0), px(780.0));
    let mut app = nsh_testing::Headless::start(cfg).unwrap();
    app.sees("Daemon status").unwrap();
    app.presses("id:nav.sessions").unwrap();
    contains(&mut app, "Add import from files");
    contains(&mut app, "Claude Code 2.1");
    contains(&mut app, "1 doing · 2 next · 1 done");
    app.presses("Add import from files").unwrap();
    app.sees("Doing").unwrap();
    contains(&mut app, "daemon scan");
    contains(&mut app, "Owner: claude-code 2.1");
    contains(&mut app, "app dialog");
    contains(&mut app, "security review");
    contains(&mut app, "Blocked: Waiting for review");
    contains(&mut app, "follow-up");
    contains(&mut app, "Milestone");
    contains(&mut app, "Depends on parser");
    let texts = app.screen().texts();
    // Item lines appear under their state group headings.
    let at = |needle: &str| {
        texts
            .iter()
            .position(|text| *text == needle || text.starts_with(&format!("{needle} · ")))
            .unwrap()
    };
    assert!(at("Deferred") < at("follow-up"));
    assert!(at("follow-up") < at("Done"));
    app.presses("Delete session…").unwrap();
    app.sees("Delete this work session?").unwrap();
    app.presses("Delete").unwrap();
    let start = Instant::now();
    while !f.call("sessions.list", json!({"project":"alpha"})).unwrap()["sessions"]
        .as_array()
        .unwrap()
        .is_empty()
    {
        assert!(start.elapsed() < patience::PATIENCE, "deleted");
        std::thread::sleep(Duration::from_millis(20));
    }
    contains(&mut app, "No work sessions yet");
    // Achieved levels: an agent hands over a session with its claims.
    let handed = tokio_runtime(|| async {
        let credential = precept_ipc::load_credential(&f.location, &cap).unwrap();
        let mut client = precept_ipc::Client::connect(&f.location, &credential)
            .await
            .unwrap();
        let s = client
            .request(
                "session.start",
                json!({"goal":"Ship claims","client":"codex 1.0","constraints":["do not push"],
                    "items":[{"id":"tests","text":"run tests"}]}),
            )
            .await
            .unwrap();
        client
            .request(
                "session.close",
                json!({"id":s["id"],"expected_rev":1,"outcome":"handover","carry_open_items":true,"claims":[
                    {"check":"cargo test","status":"PASS","item":"tests"},
                    {"check":"windows acceptance","status":"NOT_RUN","reason":"no Windows host"}
                ]}),
            )
            .await
            .unwrap()
    });
    assert_eq!(handed["status"], "handover");
    app.presses("id:activity.sessions").unwrap();
    app.presses("id:activity.refresh").unwrap();
    contains(&mut app, "Ship claims");
    app.presses("Ship claims").unwrap();
    contains(&mut app, "Waiting for pickup");
    contains(&mut app, "• do not push");
    contains(&mut app, "Achieved levels");
    contains(&mut app, "Checks the agent reported");
    contains(&mut app, "Reported, not verified by Precept.");
    contains(&mut app, "windows acceptance");
    contains(&mut app, "no Windows host");
    app.press_key("escape").unwrap();
    // Assess: each level on its own, and what is still unknown.
    app.presses("id:activity.assess").unwrap();
    contains(&mut app, "By commit");
    contains(&mut app, "Still unknown");
    // A claim status reads as a word with its own row, never as raw text.
    contains(&mut app, "Not run");
    contains(&mut app, "windows acceptance");
    contains(&mut app, "no Windows host");
    contains(&mut app, "Reported by agents");
    contains(&mut app, "Not run 1");
    contains(&mut app, "Pass 1");
    // Nothing committed to verify is said as such, never as a pass count.
    contains(&mut app, "No committed rule checks to verify");
    assert!(!app.screen().shows("0 of 0 committed rule checks pass"));
    // Work carried on in another session, a decision and a claim recorded
    // after HEAD moved; a session without claims still lists beside them.
    let (first, second) = tokio_runtime(|| async {
        let credential = precept_ipc::load_credential(&f.location, &cap).unwrap();
        let mut client = precept_ipc::Client::connect(&f.location, &credential)
            .await
            .unwrap();
        let a = client
            .request(
                "session.start",
                json!({"goal":"Polish the shell","client":"codex 1.0",
                    "items":[{"id":"a11y","text":"keyboard walk","state":"deferred"}]}),
            )
            .await
            .unwrap();
        client
            .request("session.close", json!({"id":a["id"],"expected_rev":1,"operations":(0..6).map(|i|json!({
                "op":"decide","decision":{"id":format!("d{i}"),"text":format!("Review candidate {i}"),"reason":format!("Device prerequisite {i}")}
            })).collect::<Vec<_>>()}))
            .await
            .unwrap();
        let b = client
            .request(
                "session.start",
                json!({"goal":"Release the shell","client":"codex 1.0",
                    "items":[{"id":"a11y","text":"keyboard walk",
                        "continues":format!("{}/a11y", a["id"].as_str().unwrap())}]}),
            )
            .await
            .unwrap();
        client
            .request(
                "session.update",
                json!({"id":b["id"],"expected_rev":1,"operations":[
                    {"op":"decide","decision":{"text":"Remove the Dashboard daemon card",
                        "reason":"it repeated the sidebar status","files":["docs/product-ui.md"]}},
                    {"op":"claim","claim":{"check":"gates at the release commit","status":"FAIL","ran_on":"ef449ecc6"}}
                ]}),
            )
            .await
            .unwrap();
        (
            a["id"].as_str().unwrap().to_owned(),
            b["id"].as_str().unwrap().to_owned(),
        )
    });
    app.presses("id:activity.sessions").unwrap();
    // Escape dismissed the detail, so returning shows the list directly.
    contains(&mut app, "Release the shell");
    assert!(!app.screen().shows("Close detail"));
    app.presses("Release the shell").unwrap();
    contains(&mut app, &format!("continues {}/a11y", &first[..8]));
    contains(&mut app, "Developer decisions, as the agent reported them");
    contains(&mut app, "• Remove the Dashboard daemon card");
    contains(&mut app, "Files: docs/product-ui.md");
    contains(&mut app, "ran on ef449ec");
    app.presses("Close detail").unwrap();
    app.presses("id:sessions.toggle-closed").unwrap();
    app.presses("Polish the shell").unwrap();
    contains(
        &mut app,
        &format!("continued in {}/a11y (Next)", &second[..8]),
    );
    app.presses("Close detail").unwrap();

    app.presses("id:sessions.history").unwrap();
    contains(&mut app, "No matching decisions");
    app.presses("id:history.all").unwrap();
    contains(&mut app, "1–5 of 6");
    app.presses("id:history.next").unwrap();
    contains(&mut app, "6–6 of 6");
    app.presses("id:history.previous").unwrap();
    contains(&mut app, "1–5 of 6");
    app.type_text("id:history.query", "prerequisite 3").unwrap();
    app.press_key("enter").unwrap();
    contains(&mut app, "1–1 of 1");
    app.presses("id:history.search").unwrap();
    contains(&mut app, "1–1 of 1");
    contains(&mut app, "Review candidate 3");
    assert!(!app.screen().shows("Review candidate 2"));
    app.presses("id:history.source.1").unwrap();
    contains(&mut app, "Developer decisions, as the agent reported them");
    app.presses("Close detail").unwrap();
    app.presses("id:sessions.history").unwrap();
    contains(&mut app, "Polish the shell");

    let stale = tokio_runtime(|| async {
        let credential = precept_ipc::load_credential(&f.location, &cap).unwrap();
        let mut client = precept_ipc::Client::connect(&f.location, &credential)
            .await
            .unwrap();
        let started = client
            .request(
                "session.start",
                json!({"goal":"Recover abandoned work","items":[{"id":"implement","text":"Implement","state":"doing"}]}),
            )
            .await
            .unwrap();
        client
            .request(
                "session.update",
                json!({"id":started["id"],"expected_rev":1,"operations":[
                    {"op":"claim","claim":{"id":"unit","check":"cargo test","status":"PASS"}},
                    {"op":"decide","decision":{"id":"scope","text":"Keep the record readable"}}
                ]}),
            )
            .await
            .unwrap();
        started
    });
    let path = f.root.path().join("daemon-state/sessions-alpha.json");
    let mut stored: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    for session in stored["sessions"].as_array_mut().unwrap() {
        if session["id"] == stale["id"] {
            session["updated_ms"] = json!(0);
        }
    }
    std::fs::write(&path, serde_json::to_vec(&stored).unwrap()).unwrap();
    app.presses("id:activity.refresh").unwrap();
    contains(&mut app, "Recover abandoned work");
    contains(&mut app, "Stale");
    app.presses("Recover abandoned work").unwrap();
    app.presses("id:sessions.abandon").unwrap();
    app.sees("Close this stale session as abandoned?").unwrap();
    app.type_text("id:sessions.abandon.reason", "Agent exited")
        .unwrap();
    app.presses("id:sessions.abandon.confirm").unwrap();
    let start = Instant::now();
    loop {
        let listed = f.call("sessions.list", json!({"project":"alpha"})).unwrap();
        let session = listed["sessions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|session| session["id"] == stale["id"])
            .unwrap();
        if session["status"] == "handover" && session["abandoned"].is_object() {
            assert_eq!(session["abandoned"]["by"], "operator");
            assert_eq!(session["abandoned"]["reason"], "Agent exited");
            assert_eq!(session["claims"].as_array().unwrap().len(), 1);
            assert_eq!(session["decisions"].as_array().unwrap().len(), 1);
            break;
        }
        assert!(start.elapsed() < patience::PATIENCE, "abandoned");
        std::thread::sleep(Duration::from_millis(20));
    }
    contains(&mut app, "Closed as abandoned");
    contains(&mut app, "Agent exited");
    contains(&mut app, "cargo test");
    contains(&mut app, "Keep the record readable");
    assert_eq!(session["status"], "open");
}
