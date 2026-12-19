//! The Memory page over a real daemon: agents keep notes, the operator
//! reads, restores, pins and deletes them. Real NSH components and IPC; not native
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
            .prefix("precept-memory-ui-")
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
fn agents_notes_are_shown_restored_pinned_and_deleted() {
    let f = Fixture::new();
    f.register();
    f.call("project.propose", json!({"name":"alpha","enabled":true}))
        .unwrap();
    // Agents keep notes through their own credential; the second Node note
    // corrects the first.
    let cap = f.location.runtime_dir.join("agent-alpha.cap");
    tokio_runtime(|| async {
        let credential = precept_ipc::load_credential(&f.location, &cap).unwrap();
        let mut client = precept_ipc::Client::connect(&f.location, &credential)
            .await
            .unwrap();
        for (kind, title, body) in [
            ("environment", "Node", "Node 22 via mise"),
            ("caution", "WSL paths", "Builds under /mnt/c are slow"),
            ("environment", "Node", "Node 24 via mise"),
        ] {
            let written = client
                .request(
                    "memory.remember",
                    json!({"kind":kind,"title":title,"body":body,"client":"codex 1.0"}),
                )
                .await
                .unwrap();
            if body == "Node 22 via mise" {
                client.request("memory.reaffirm",json!({"id":written["entry"]["id"],"revision":1,
                    "use_only":false,"basis":"Synthetic runtime check","scope":{"check":"runtime","toolchain":"Node 22"}})).await.unwrap();
            }
        }
    });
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
    app.presses("id:nav.memory").unwrap();
    contains(&mut app, "Environment · 1");
    contains(&mut app, "Cautions · 1");
    contains(&mut app, "Node");
    contains(&mut app, "WSL paths");
    contains(&mut app, "— Node 24 via mise");
    contains(&mut app, "Codex");
    // The detail keeps the body, author, ranking breakdown, and earlier text;
    // restoring it is the operator's correction.
    app.presses("Open memory note Node").unwrap();
    app.sees("Earlier versions").unwrap();
    contains(&mut app, "Node 24 via mise");
    contains(&mut app, "Codex 1.0");
    contains(&mut app, "Weight 100: Environment 100");
    contains(&mut app, "No reaffirmation recorded");
    contains(&mut app, "Reported basis · Synthetic runtime check");
    contains(&mut app, "Reported check · Runtime · Node 22");
    app.presses("Restore version 1").unwrap();
    let entries = |f: &Fixture| {
        f.call("memories.list", json!({"project":"alpha"})).unwrap()["entries"]
            .as_array()
            .unwrap()
            .clone()
    };
    let wait = |what: &str, ok: &dyn Fn(&[Value]) -> bool| {
        let start = Instant::now();
        while !ok(&entries(&f)) {
            assert!(start.elapsed() < patience::PATIENCE, "{what}");
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    wait("restored", &|e| {
        e.iter()
            .any(|x| x["title"] == "Node" && x["body"] == "Node 22 via mise")
    });
    contains(&mut app, "Edited by you");
    app.presses("Pinned: always in the briefing").unwrap();
    wait("pinned", &|e| {
        e.iter()
            .any(|x| x["title"] == "Node" && x["pinned"] == true)
    });
    // A note becomes a project convention to confirm; the note stays.
    app.presses("Propose as a rule…").unwrap();
    app.sees("id:rule-document.editable").unwrap();
    app.sees("id:rule-document.destination.project").unwrap();
    app.presses("id:rule-document.primary").unwrap();
    app.sees("Check before writing").unwrap();
    app.presses("Apply").unwrap();
    let start = Instant::now();
    loop {
        let page = f
            .call(
                "profile.preferences.list",
                json!({"scope":{"kind":"project","name":"alpha"},"after_id":0}),
            )
            .unwrap();
        let records = page["records"].as_array().unwrap();
        if let Some(r) = records.iter().find(|r| r["key"] == "node") {
            // The operator wrote it from the note: saved confirmed.
            assert_eq!(r["status"], "confirmed");
            assert_eq!(r["value"], "Node 22 via mise");
            assert_eq!(r["tags"], json!(["environment"]));
            break;
        }
        assert!(start.elapsed() < patience::PATIENCE, "suggested");
        std::thread::sleep(Duration::from_millis(50));
    }
    // Saving opens the confirmed record in a modal sheet.
    app.sees("Delivered to agents").unwrap();
    app.presses("Close detail").unwrap();
    app.presses("id:nav.memory").unwrap();
    app.presses("Open memory note Node").unwrap();
    app.presses("Delete…").unwrap();
    app.sees("Delete this note?").unwrap();
    app.presses("Delete").unwrap();
    wait("deleted", &|e| e.len() == 1 && e[0]["title"] == "WSL paths");
    contains(&mut app, "Cautions · 1");
    // The row leaves with the closing sheet's re-render, which a slow runner
    // may draw a frame after the counts.
    app.wait_until("deleted row gone", patience::PATIENCE, |s| {
        !s.matches("role:button[Open memory note Node]")
            .unwrap_or(true)
    })
    .unwrap();

    let _dispute_at = tokio_runtime(|| async {
        let credential = precept_ipc::load_credential(&f.location, &cap).unwrap();
        let mut agent = precept_ipc::Client::connect(&f.location, &credential)
            .await
            .unwrap();
        let mut ids = Vec::new();
        for (title, body) in [
            ("Replace me", "Old synthetic advice"),
            ("Worth keeping", "Current synthetic advice"),
            ("Forget me", "Incorrect synthetic advice"),
        ] {
            let note = agent
                .request(
                    "memory.remember",
                    json!({"kind":"lesson","title":title,"body":body}),
                )
                .await
                .unwrap();
            ids.push(note["entry"]["id"].as_str().unwrap().to_owned());
        }
        agent.request("memory.remember", json!({
            "kind":"lesson","title":"Replacement lesson","body":"New synthetic advice","replaces":ids[0]
        })).await.unwrap();
        let mut dispute_at = 0;
        for id in &ids[1..] {
            let result = agent
                .request(
                    "memory.dispute",
                    json!({
                        "id": id, "revision":1,"reason":"The fixture changed", "client":"codex 1.0"
                    }),
                )
                .await
                .unwrap();
            if dispute_at == 0 {
                dispute_at = result["entry"]["disputed"]["at_ms"].as_u64().unwrap();
            }
        }
        dispute_at
    });
    app.presses("id:nav.diagnostics").unwrap();
    contains(&mut app, "Disputed notes waiting for your decision (2)");
    app.presses("id:doctor.memory.fix").unwrap();
    contains(&mut app, "Disputed 2");
    app.presses("id:memory.state.disputed").unwrap();
    app.presses("Open memory note Worth keeping").unwrap();
    app.sees("Disputed").unwrap();
    contains(&mut app, "Disputed by Codex 1.0");
    contains(&mut app, "· The fixture changed");
    app.presses("id:memory.keep-disputed").unwrap();
    wait("dispute cleared without changing the body", &|e| {
        e.iter().any(|x| {
            x["title"] == "Worth keeping"
                && x["disputed"].is_null()
                && x["body"] == "Current synthetic advice"
        })
    });
    contains(&mut app, "Disputed 1");
    app.presses("Close detail").unwrap();
    app.presses("Open memory note Forget me").unwrap();
    app.presses("id:memory.forget-disputed").unwrap();
    app.sees("Delete this note?").unwrap();
    app.presses("Cancel").unwrap();
    assert!(
        entries(&f)
            .iter()
            .any(|e| e["title"] == "Forget me" && !e["disputed"].is_null())
    );
    app.presses("id:memory.forget-disputed").unwrap();
    app.presses("Delete").unwrap();
    wait("disputed note deleted", &|e| {
        e.iter().all(|x| x["title"] != "Forget me")
    });

    app.presses("id:memory.state.all").unwrap();
    app.sees("Open memory note Replacement lesson").unwrap();
    assert!(
        !app.screen()
            .matches("role:button[Open memory note Replace me]")
            .unwrap()
    );
    app.presses("id:memory.state.resolved").unwrap();
    app.presses("Open memory note Replace me").unwrap();
    app.sees("Replaced by Replacement lesson").unwrap();
    app.presses("id:memory.open-replacement").unwrap();
    contains(&mut app, "New synthetic advice");
}
