//! The Rules page over a real daemon: built-in defaults and overrides, and
//! previewing and exporting a confirmed project convention.
//! Real NSH components and IPC; not native GUI/Wayland/TTY evidence.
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
            .prefix("precept-export-ui-")
            .tempdir()
            .unwrap();
        std::fs::create_dir(root.path().join("alpha")).unwrap();
        std::fs::write(root.path().join("alpha/AGENTS.md"), "Synthetic contract\n").unwrap();
        precept_ipc::transport::private_dir(&root.path().join("state"), true).unwrap();
        let runtime_dir = root.path().join("runtime");
        let endpoint = if cfg!(windows) {
            format!("ex-{}", root.path().file_name().unwrap().to_string_lossy())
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
            // The test's private root is the daemon user's home for scope checks.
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
    #[allow(dead_code)]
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
/// The workspace has read the Profile and its list (the list loads only after
/// the Profile reply).

#[test]
fn rules_settings_and_repository_export_apply_after_operator_actions() {
    let f = Fixture::new();
    f.register();
    let scope = operator::Scope::Project {
        name: "alpha".into(),
    };
    let binding: operator::Binding = serde_json::from_value(f.info()["binding"].clone()).unwrap();
    let suggest = operator::Mutation {
        version: 2,
        binding: binding.clone(),
        operation_id: "convention".into(),
        command: operator::Command::SuggestPreference {
            scope: scope.clone(),
            key: "commit-style".into(),
            value: "Small commits.".into(),
            tags: vec!["git".into()],
            origin: operator::Origin::Operator,
            rule: Default::default(),
            expected: operator::Expected::Absent,
        },
    };
    tokio_runtime(|| operator::mutate(&f.location, &suggest)).unwrap();
    let record = f
        .call(
            "profile.review.inspect",
            json!({"scope":scope,"id":1,"revision":1}),
        )
        .unwrap();
    let confirm = operator::Mutation {
        version: 2,
        binding,
        operation_id: "confirm".into(),
        command: operator::Command::ConfirmPreference {
            scope,
            id: 1,
            proposal_digest: record["record"]["proposal_digest"].as_str().unwrap().into(),
            channel: operator::Channel::Cli,
            expected: operator::Expected::Revision(1),
            note: None,
        },
    };
    tokio_runtime(|| operator::mutate(&f.location, &confirm)).unwrap();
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
    app.presses("id:nav.rules").unwrap();
    exercise_builtin_controls(&f, &mut app);
    app.presses("id:rules.project").unwrap();
    app.wait_until("row listed", patience::PATIENCE, |s| {
        s.count("role:button[#1 · commit-style · confirmed · r2]")
            .unwrap_or(0)
            > 0
    })
    .unwrap();
    app.presses("#1 · commit-style · confirmed · r2").unwrap();
    app.sees("Write to repository…").unwrap();
    app.presses("Write to repository…").unwrap();
    app.sees("id:rule-document.read-only").unwrap();
    app.press("id:rule-document.primary").unwrap();
    app.sees(".precept/rules/commit-style.md").unwrap();
    app.presses("Write file").unwrap();
    let file = f.root.path().join("alpha/.precept/rules/commit-style.md");
    app.wait_until("dialog closed after the write", patience::PATIENCE, |s| {
        !s.shows("Write file")
    })
    .unwrap();
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.starts_with("+++\nkey = \"commit-style\"\n"));
    assert!(text.ends_with("Small commits.\n"));
    // Writing again offers nothing to overwrite.
    app.wait_until("row listed again", patience::PATIENCE, |s| {
        s.count("role:button[#1 · commit-style · confirmed · r2]")
            .unwrap_or(0)
            > 0
    })
    .unwrap();
    app.presses("#1 · commit-style · confirmed · r2").unwrap();
    app.sees("Write to repository…").unwrap();
    app.presses("Write to repository…").unwrap();
    app.sees("id:rule-document.read-only").unwrap();
    app.press("id:rule-document.primary").unwrap();
    app.sees("This file is already in the repository with this text.")
        .unwrap();
    app.presses("Close").unwrap();
    // The file drifted from the record: the preview offers an update.
    std::fs::write(&file, text.replace("Small commits.", "Big commits.")).unwrap();
    app.presses("Write to repository…").unwrap();
    app.sees("id:rule-document.read-only").unwrap();
    app.press("id:rule-document.primary").unwrap();
    app.sees("Update file").unwrap();
    contains_text(
        &mut app,
        "The file in the repository differs; this updates it.",
    );
    app.presses("Update file").unwrap();
    app.wait_until("updated", patience::PATIENCE, |s| !s.shows("Update file"))
        .unwrap();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), text);

    // A new contract uses the same document and still requires an exact file preview.
    app.press_key("alt+3").unwrap();
    app.wait_for("id:rules.author.open").unwrap();
    app.press("id:rules.author.open").unwrap();
    app.sees("id:rule-document.editable").unwrap();
    app.type_text("id:rule-document.title", "Document changes")
        .unwrap();
    app.type_text("id:rule-document.body", "Describe the changed behavior.")
        .unwrap();
    app.press("id:rule-document.primary").unwrap();
    app.sees(".precept/rules/document-changes.md").unwrap();
    let authored = f
        .root
        .path()
        .join("alpha/.precept/rules/document-changes.md");
    assert!(!authored.exists());
    app.press("id:rule-document.primary").unwrap();
    app.wait_until("authored file written", patience::PATIENCE, |_| {
        authored.exists()
    })
    .unwrap();
    assert!(
        std::fs::read_to_string(authored)
            .unwrap()
            .ends_with("Describe the changed behavior.\n")
    );
}
fn exercise_builtin_controls(f: &Fixture, app: &mut nsh_testing::Headless) {
    const RULE: &str = "retry-memory-discipline";
    let project = || f.call("project.list", json!({})).unwrap()[0].clone();

    app.presses("id:rules.builtin").unwrap();
    app.presses("id:rules.builtin.edit-global-defaults")
        .unwrap();
    app.presses(&format!("id:rules.builtin.default.{RULE}"))
        .unwrap();
    app.wait_until("observed built-in count", patience::PATIENCE, |_| {
        project()["builtins"]
            .as_array()
            .is_some_and(|ids| ids.len() == 1)
    })
    .unwrap();
    app.presses("id:nav.rules").unwrap();
    app.presses("id:rules.builtin").unwrap();
    assert_eq!(project()["defaults"], json!([RULE]));
    assert_eq!(project()["overrides"], json!({"on":[],"off":[]}));

    app.presses(&format!("id:rules.builtin.off.{RULE}"))
        .unwrap();
    app.wait_until("observed built-in count", patience::PATIENCE, |_| {
        project()["builtins"]
            .as_array()
            .is_some_and(|ids| ids.is_empty())
    })
    .unwrap();
    app.presses("id:rules.builtin.edit-global-defaults")
        .unwrap();
    assert_eq!(project()["overrides"]["off"], json!([RULE]));

    app.presses("id:rules.builtin.enable-recommended").unwrap();
    app.sees("Enable recommended built-in rules").unwrap();
    assert_eq!(project()["defaults"], json!([RULE]));
    app.presses("Enable 3 rules").unwrap();
    app.wait_until("observed built-in count", patience::PATIENCE, |_| {
        project()["builtins"]
            .as_array()
            .is_some_and(|ids| ids.len() == 3)
    })
    .unwrap();
    app.presses("id:nav.rules").unwrap();
    app.presses("id:rules.builtin").unwrap();
    assert_eq!(project()["overrides"]["off"], json!([RULE]));
    assert_eq!(
        project()["defaults"].as_array().unwrap().len(),
        precept_core::builtins::recommended_ids().len()
    );

    app.presses(&format!("id:rules.builtin.on.{RULE}")).unwrap();
    app.wait_until("observed built-in count", patience::PATIENCE, |_| {
        project()["builtins"]
            .as_array()
            .is_some_and(|ids| ids.len() == 4)
    })
    .unwrap();
    assert_eq!(project()["overrides"], json!({"on":[RULE],"off":[]}));

    app.presses(&format!("id:rules.builtin.inherit.{RULE}"))
        .unwrap();
    app.wait_until("workspace follows Default", patience::PATIENCE, |screen| {
        screen
            .accessibility_state(&format!("id:rules.builtin.inherit.{RULE}"))
            .is_ok_and(|state| state.selected)
    })
    .unwrap();
    assert_eq!(project()["overrides"], json!({"on":[],"off":[]}));
}

fn contains_text(app: &mut nsh_testing::Headless, needle: &str) {
    app.wait_until(needle, patience::PATIENCE, |s| {
        s.texts().iter().any(|t| t.contains(needle))
    })
    .unwrap();
}
