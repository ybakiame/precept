//! Pre-update Profile export and first-start Desktop import offer over a real
//! daemon. Real NSH components and IPC; not native window/OS updater evidence.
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
    io::Write,
    process::{Child, Command, Stdio},
    time::{Duration, Instant},
};

struct Fixture {
    child: Child,
    location: Location,
    root: precept_test_support::TempDir,
    state_dir: std::path::PathBuf,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Fixture {
    fn new_empty_with_repo() -> Self {
        let root = precept_test_support::Builder::new()
            .prefix("precept-upd-exp-")
            .tempdir()
            .unwrap();
        let repo = root.path().join("alpha");
        std::fs::create_dir(&repo).unwrap();
        assert!(
            Command::new("git")
                .args(["init", "-q"])
                .current_dir(&repo)
                .status()
                .unwrap()
                .success()
        );
        std::fs::write(repo.join("AGENTS.md"), "Synthetic contract\n").unwrap();

        let state_dir = root.path().join("daemon-state");
        precept_ipc::transport::private_dir(&state_dir, true).unwrap();
        let projects_path = state_dir.join("projects.json");
        let mut projects_file = precept_ipc::transport::new_private(&projects_path).unwrap();
        projects_file
            .write_all(br#"{"format":1,"projects":[]}"#)
            .unwrap();
        projects_file.sync_all().unwrap();

        let runtime_dir = root.path().join("runtime");
        let endpoint = if cfg!(windows) {
            format!("ue-{}", root.path().file_name().unwrap().to_string_lossy())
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
            .arg(&state_dir)
            .env("HOME", root.path())
            .env("USERPROFILE", root.path())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("build workspace bins before NSH process tests");
        let mut f = Self {
            child,
            location,
            root,
            state_dir,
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
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(operator::control(&self.location, method, params))
    }
}

#[test]
fn pre_update_export_offer_imports_confirms_registers_projects_and_keeps_export_file() {
    let f = Fixture::new_empty_with_repo();
    let repo = f.root.path().join("alpha").canonicalize().unwrap();

    // Calling export_before_update writes a current-version export to daemon state.
    let inputs = precept_ui_client::native::Inputs {
        runtime_dir: Some(f.location.runtime_dir.clone()),
        endpoint: Some(f.location.endpoint.clone()),
        ..Default::default()
    };
    let receipt = precept_ui_client::update::export_before_update(&inputs).unwrap();
    assert_eq!(receipt.from_version, env!("CARGO_PKG_VERSION"));
    assert!(f.state_dir.join(&receipt.file).is_file());

    // Place an older-version export in daemon state for the new-release offer.
    let older_name = "profile-export-0.6.0-20261209T120000Z.json";
    let older_path = f.state_dir.join(older_name);
    let payload = json!({
        "format": "precept-profile-export",
        "version": 3,
        "projects": [{"name": "alpha", "root": repo}],
        "preferences": [
            {
                "scope": {"kind": "global"},
                "key": "global-from-update",
                "value": "Keep personal rule confirmed.",
                "tags": ["style"],
                "origin": "operator",
                "status": "confirmed",
                "enabled": true
            },
            {
                "scope": {"kind": "project", "name": "alpha"},
                "key": "alpha-from-update",
                "value": "Keep project rule confirmed.",
                "tags": ["testing"],
                "origin": "operator",
                "status": "confirmed",
                "enabled": true
            }
        ]
    });
    let mut older_file = precept_ipc::transport::new_private(&older_path).unwrap();
    older_file
        .write_all(&serde_json::to_vec_pretty(&payload).unwrap())
        .unwrap();
    older_file.sync_all().unwrap();

    precept_ui::INPUTS.set(inputs).ok().unwrap();
    let mut cfg = EngineConfig::new(Root::of::<precept_ui::App>());
    cfg.viewport = Size::new(px(1180.0), px(820.0));
    let mut app = nsh_testing::Headless::start(cfg).unwrap();

    app.sees("Import 2 rules from 0.6.0").unwrap();
    assert!(
        app.settle(),
        "Profile-driven snapshot refresh must settle before interacting"
    );
    app.presses("id:update-export.open").unwrap();
    app.sees("Import rules from Precept 0.6.0").unwrap();
    app.sees("global-from-update").unwrap();
    app.sees("alpha-from-update").unwrap();
    app.presses("id:update-export.confirm").unwrap();

    app.wait_until("import applied and offer closed", patience::PATIENCE, |s| {
        !s.shows("Import 2 rules from 0.6.0") && !s.shows("Import rules from Precept 0.6.0")
    })
    .unwrap();

    let projects = f.call("project.list", json!({})).unwrap();
    let list = projects.as_array().unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0]["name"], "alpha");
    assert_eq!(list[0]["state"], "ready");

    let global = f
        .call(
            "profile.preferences.list",
            json!({"scope":{"kind":"global"},"after_id":0}),
        )
        .unwrap();
    assert_eq!(global["records"][0]["key"], "global-from-update");
    assert_eq!(global["records"][0]["status"], "confirmed");

    let alpha = f
        .call(
            "profile.preferences.list",
            json!({"scope":{"kind":"project","name":"alpha"},"after_id":0}),
        )
        .unwrap();
    assert_eq!(alpha["records"][0]["key"], "alpha-from-update");
    assert_eq!(alpha["records"][0]["status"], "confirmed");

    assert!(older_path.is_file(), "export file must remain on disk");
}

#[test]
fn export_before_update_refuses_when_daemon_is_unreachable() {
    let temp = precept_test_support::tempdir().unwrap();
    let missing_runtime = temp.path().join("missing-runtime");
    let inputs = precept_ui_client::native::Inputs {
        runtime_dir: Some(missing_runtime.clone()),
        endpoint: Some(if cfg!(windows) {
            "missing-update-pipe".into()
        } else {
            missing_runtime
                .join("control.sock")
                .to_string_lossy()
                .into_owned()
        }),
        ..Default::default()
    };
    assert_eq!(
        precept_ui_client::update::export_before_update(&inputs),
        Err(precept_ui_client::update::UpdateError::ExportUnavailable)
    );
}
