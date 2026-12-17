//! The Workspace page over a real daemon: check, add and remove a project.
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
fn contains(app: &mut nsh_testing::Headless, needle: &str) {
    app.wait_until("sanitized result", patience::PATIENCE, |s| {
        s.texts().iter().any(|t| t.contains(needle))
    })
    .unwrap();
}
#[test]
fn workspace_adds_a_checked_repository_and_removes_a_project_with_confirmation() {
    let f = Fixture::new();
    let gamma = f.root.path().join("gamma");
    std::fs::create_dir_all(gamma.join(".git")).unwrap();
    std::fs::write(gamma.join("AGENTS.md"), "Synthetic contract.\n").unwrap();
    // A fresh daemon serves the Profile it created; everything below is the GUI.
    assert_eq!(f.info()["selected"], true);
    precept_ui::INPUTS
        .set(precept_ui_client::native::Inputs {
            runtime_dir: Some(f.location.runtime_dir.clone()),
            endpoint: Some(f.location.endpoint.clone()),
            ..Default::default()
        })
        .ok()
        .unwrap();
    let mut cfg = EngineConfig::new(Root::of::<precept_ui::App>());
    cfg.viewport = Size::new(px(1080.0), px(900.0));
    let mut app = nsh_testing::Headless::start(cfg).unwrap();
    // A fresh daemon has no usable project yet: Dashboard shows onboarding and
    // Daemon status, and Workspaces is reachable under Runtime checks (alt+2).
    app.sees("Daemon status").unwrap();
    let switch_checked = |app: &mut nsh_testing::Headless, selector: &str, want: bool| {
        let target = if want {
            Some(nsh_core::Checked::True)
        } else {
            Some(nsh_core::Checked::False)
        };
        app.wait_until(
            &format!("{selector} checked={want}"),
            patience::PATIENCE,
            |s| {
                s.accessibility_state(selector)
                    .ok()
                    .is_some_and(|st| st.checked == target)
            },
        )
        .unwrap();
    };
    // User MCP entries can be previewed and changed before adding a project.
    app.presses("id:nav.agents").unwrap();
    usable(&mut app, "id:agents.mcp.claude");
    assert!(
        app.screen()
            .accessibility_state("id:agents.session.claude")
            .unwrap()
            .disabled
    );
    app.presses("id:agents.add.qoder").unwrap();
    app.sees("id:agents.mcp.qoder").unwrap();
    assert!(
        app.screen()
            .accessibility_state("id:agents.mcp.qoder")
            .unwrap()
            .disabled
    );
    for enabled in [true, false] {
        app.presses("id:agents.mcp.claude").unwrap();
        app.sees("id:agents.preview.apply").unwrap();
        contains(&mut app, "User MCP");
        app.presses("id:agents.preview.apply").unwrap();
        switch_checked(&mut app, "id:agents.mcp.claude", enabled);
    }
    app.press_key("alt+2").unwrap();
    app.sees("Registered projects").unwrap();
    // No legacy bottom summary card on Workspaces.
    assert!(
        !app.screen()
            .shows("Only the daemon's projects; switching clears the task lookup.")
    );
    app.sees("Add project…").unwrap();
    app.presses("id:workspace.add-page").unwrap();
    // A folder that is not a repository root is refused by the daemon.
    app.type_text("Folder", f.root.path().to_str().unwrap())
        .unwrap();
    app.presses("Check").unwrap();
    contains(
        &mut app,
        "Choose a repository inside your home, not the home itself.",
    );
    app.clear("Folder").unwrap();
    app.type_text("Folder", gamma.canonicalize().unwrap().to_str().unwrap())
        .unwrap();
    app.presses("Check").unwrap();
    contains(&mut app, "This folder can be added.");
    assert_eq!(app.screen().input_text("Name").unwrap(), Some("gamma"));
    app.presses("Add").unwrap();
    // The daemon's list now has gamma, ready, and its agent credential.
    contains(&mut app, "gamma");
    let start = Instant::now();
    while !f.location.runtime_dir.join("agent-gamma.cap").exists() {
        assert!(start.elapsed() < patience::PATIENCE);
        std::thread::sleep(Duration::from_millis(20));
    }
    // alpha came from the daemon's set, not this new Profile: one click
    // records it here, and only its row offers that.
    contains(&mut app, "Not in this Profile");
    assert!(!app.screen().shows("Register in this Profile: gamma"));
    app.presses("Actions for alpha").unwrap();
    app.presses("Register in this Profile: alpha").unwrap();
    let start = Instant::now();
    while f.call("project.list", json!({})).unwrap()[0]["state"] != "ready" {
        assert!(start.elapsed() < patience::PATIENCE);
        std::thread::sleep(Duration::from_millis(20));
    }
    contains(&mut app, "Registered in this Profile: alpha");
    // Each row's Remove names its project for screen readers.
    app.presses("Actions for alpha").unwrap();
    app.presses("Remove alpha").unwrap();
    app.sees("Remove this project?").unwrap();
    app.presses("Remove").unwrap();
    let start = Instant::now();
    while f.location.runtime_dir.join("agent-alpha.cap").exists() {
        assert!(start.elapsed() < patience::PATIENCE);
        std::thread::sleep(Duration::from_millis(20));
    }
    let listed = f
        .call(
            "project.check",
            json!({"root":gamma.canonicalize().unwrap()}),
        )
        .unwrap();
    assert_eq!(
        listed["ok"], false,
        "gamma is now a project: it overlaps itself"
    );
    // Agents: the harness matrix shows each agent's supported switches.
    app.presses("id:nav.agents").unwrap();
    app.sees("Claude Code").unwrap();
    app.sees("Codex").unwrap();
    app.sees("Kimi Code").unwrap();
    app.sees("Antigravity").unwrap();
    app.sees("Qoder").unwrap();
    app.sees("Qoder CN").unwrap();
    app.sees("WorkBuddy").unwrap();
    app.sees("WorkBuddy AI").unwrap();
    app.sees("CodeBuddy").unwrap();
    contains(&mut app, "Session briefing");
    let token = std::fs::read_to_string(f.location.runtime_dir.join("agent-gamma.cap")).unwrap();
    assert!(
        !app.screen()
            .texts()
            .iter()
            .any(|t| t.contains(token.trim())),
        "never a token on screen"
    );
    app.presses("id:agents.project-access").unwrap();
    app.presses("Share gamma with agents").unwrap();
    let start = Instant::now();
    while f.location.runtime_dir.join("agent-gamma.cap").exists() {
        assert!(start.elapsed() < patience::PATIENCE);
        std::thread::sleep(Duration::from_millis(20));
    }
    app.presses("Share gamma with agents").unwrap();
    let start = Instant::now();
    while !f.location.runtime_dir.join("agent-gamma.cap").exists() {
        assert!(start.elapsed() < patience::PATIENCE);
        std::thread::sleep(Duration::from_millis(20));
    }
    // Agent activity lives under Activity → Sessions now: empty until a client starts
    // precept-mcp and reads; the Agents page has setup only.
    assert!(!app.screen().shows("Recent agent activity"));
    app.presses("Activity").unwrap();
    contains(&mut app, "No agent has used this project yet");
    {
        use std::io::{BufRead, BufReader, Write};
        let mut mcp = Command::new(bin("precept-mcp"))
            .arg("--runtime-dir")
            .arg(&f.location.runtime_dir)
            .arg("--endpoint")
            .arg(&f.location.endpoint)
            // Started in gamma's folder, as a client opened there.
            .current_dir(&gamma)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut input = mcp.stdin.take().unwrap();
        let mut output = BufReader::new(mcp.stdout.take().unwrap());
        let mut line = String::new();
        for message in [
            json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"headless-agent","version":"2.0"}}}),
            json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
            json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"get_effective_context","arguments":{}}}),
        ] {
            writeln!(input, "{message}").unwrap();
            if message.get("id").is_some() {
                line.clear();
                output.read_line(&mut line).unwrap();
            }
        }
        assert!(line.contains("\"isError\":false"), "context read");
        let _ = mcp.kill();
        let _ = mcp.wait();
    }
    app.presses("Refresh sessions and activity").unwrap();
    contains(&mut app, "headless-agent 2.0 · MCP");
    contains(
        &mut app,
        "Read context: 0 preferences, 0 contracts, 1 documents",
    );
    contains(&mut app, "Started precept-mcp");
    contains(&mut app, "Chain intact · 2 entries");
    app.presses("id:nav.project-access").unwrap();
    // Agent suggestions: off until the operator's switch, then they land in
    // Review (writes are on in this run).
    contains(&mut app, "Agents cannot suggest rules");
    app.presses("Agents may suggest rules and record work for gamma")
        .unwrap();
    let start = Instant::now();
    let proposes = |f: &Fixture| {
        f.call("project.list", json!({}))
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["name"] == "gamma" && p["propose"] == true)
    };
    while !proposes(&f) {
        assert!(start.elapsed() < patience::PATIENCE);
        std::thread::sleep(Duration::from_millis(20));
    }
    contains(
        &mut app,
        "Agents may suggest rules (each waits for your review) and record their work sessions",
    );
    {
        use std::io::{BufRead, BufReader, Write};
        let mut mcp = Command::new(bin("precept-mcp"))
            .arg("--runtime-dir")
            .arg(&f.location.runtime_dir)
            .arg("--endpoint")
            .arg(&f.location.endpoint)
            // Started in gamma's folder, as a client opened there.
            .current_dir(&gamma)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut input = mcp.stdin.take().unwrap();
        let mut output = BufReader::new(mcp.stdout.take().unwrap());
        let mut line = String::new();
        for message in [
            json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"headless-agent","version":"2.0"}}}),
            json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
            json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"suggest_rule","arguments":{"scope":"project","key":"commit-style","value":"Use conventional commits."}}}),
        ] {
            writeln!(input, "{message}").unwrap();
            if message.get("id").is_some() {
                line.clear();
                output.read_line(&mut line).unwrap();
            }
        }
        assert!(line.contains("not active"), "suggested: {line}");
        let _ = mcp.kill();
        let _ = mcp.wait();
    }
    app.presses("Activity").unwrap();
    app.presses("Refresh sessions and activity").unwrap();
    contains(&mut app, "Suggested a rule. See To review.");
    // A second project, then switch from the ONE sidebar workspace switcher:
    // the read it starts must finish after the menu closes (never stuck Reading).
    let delta = f.root.path().join("delta");
    std::fs::create_dir_all(delta.join(".git")).unwrap();
    app.press_key("alt+2").unwrap();
    app.sees("Add project…").unwrap();
    app.presses("id:workspace.add-page").unwrap();
    // The form may still be settling from the previous add: type until the
    // field holds the path.
    let path = delta.canonicalize().unwrap().to_str().unwrap().to_owned();
    let start = Instant::now();
    while app.screen().input_text("Folder").unwrap() != Some(path.as_str()) {
        assert!(start.elapsed() < patience::PATIENCE, "folder typed");
        app.clear("Folder").unwrap();
        app.type_text("Folder", &path).unwrap();
        std::thread::sleep(Duration::from_millis(100));
    }
    app.presses("Check").unwrap();
    contains(&mut app, "This folder can be added.");
    app.presses("Add").unwrap();
    contains(&mut app, "delta");
    // Workspace list rows are not clickable project-switch buttons.
    assert_eq!(app.screen().count("role:button[delta]").unwrap(), 0);
    let settled = |app: &mut nsh_testing::Headless| {
        app.wait_until("read settled", patience::PATIENCE, |s| {
            s.accessibility(Some("id:daemon.status"))
                .ok()
                .flatten()
                .and_then(|node| node.label)
                .is_some_and(|label| label.contains("Connected · "))
        })
        .unwrap();
    };
    settled(&mut app);
    // The single sidebar switcher updates Dashboard and Agents cleanly.
    app.presses("id:nav.dashboard").unwrap();
    app.sees("What agents receive in gamma").unwrap();
    for (from, to) in [("gamma", "delta"), ("delta", "gamma")] {
        app.presses(from).unwrap();
        app.presses(to).unwrap();
        settled(&mut app);
        assert_eq!(
            app.screen()
                .texts()
                .iter()
                .filter(|t| t.starts_with("Reading"))
                .count(),
            0
        );
        app.sees(&format!("What agents receive in {to}")).unwrap();
    }
    // The Agents page follows the same sidebar workspace switcher.
    app.presses("id:nav.project-access").unwrap();
    // The project row shows the selected workspace's root.
    let root_shown = |app: &mut nsh_testing::Headless, name: &str| {
        let suffix = format!("{}{name}", std::path::MAIN_SEPARATOR);
        app.wait_until(&format!("{name} on Agents"), patience::PATIENCE, |s| {
            s.texts().iter().any(|t| t.ends_with(&suffix))
        })
        .unwrap();
    };
    root_shown(&mut app, "gamma");
    app.presses("gamma").unwrap();
    app.presses("delta").unwrap();
    settled(&mut app);
    root_shown(&mut app, "delta");
    app.presses("id:nav.agents").unwrap();
    // One switch adds the Claude Code hook to the user config (HOME is the
    // test root), another takes it out again; the rest of the file stays.
    let settings = f.root.path().join(".claude/settings.json");
    std::fs::create_dir_all(settings.parent().unwrap()).unwrap();
    std::fs::write(&settings, "{\n  \"model\": \"keep-me\"\n}\n").unwrap();
    contains(&mut app, "Session briefing");
    // The page read the file before it existed: the first switch is refused
    // and says so; the file is read again, and the second one applies.
    app.presses("Claude Code session-start hook").unwrap();
    app.presses("id:agents.preview.apply").unwrap();
    contains(&mut app, "The file changed since it was read");
    assert_eq!(
        std::fs::read_to_string(&settings).unwrap(),
        "{\n  \"model\": \"keep-me\"\n}\n"
    );

    usable(&mut app, "role:switch[Claude Code session-start hook]");
    app.presses("Claude Code session-start hook").unwrap();
    app.presses("id:agents.preview.apply").unwrap();
    switch_checked(
        &mut app,
        "role:switch[Claude Code session-start hook]",
        true,
    );
    let text = std::fs::read_to_string(&settings).unwrap();
    assert!(text.contains("keep-me") && text.contains("--vendor claude --project delta"));
    app.presses("Claude Code session-start hook").unwrap();
    app.presses("id:agents.preview.apply").unwrap();
    let start = Instant::now();
    while std::fs::read_to_string(&settings)
        .unwrap()
        .contains("precept-hook")
    {
        assert!(start.elapsed() < patience::PATIENCE);
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(
        std::fs::read_to_string(&settings)
            .unwrap()
            .contains("keep-me")
    );
    let reminder = "id:agents.prompt.claude";
    app.sees("role:switch[Claude Code correction reminder]")
        .unwrap();
    contains(
        &mut app,
        "The correction reminder checks your message inside the hook; it never reaches Precept.",
    );
    app.presses(reminder).unwrap();
    app.presses("id:agents.preview.apply").unwrap();
    switch_checked(&mut app, reminder, true);
    // The reminder alone does not count as a connection level.
    app.sees("User MCP · Not connected").unwrap();
    let current = std::fs::read_to_string(&settings).unwrap();
    let configured: Value = serde_json::from_str(&current).unwrap();
    assert_eq!(configured["model"], "keep-me");
    assert!(configured["hooks"]["UserPromptSubmit"].is_array());
    assert!(current.contains("--event prompt"));

    // Dashboard discovers an outdated command without first opening Agents.
    let outdated = current.replace(" --vendor claude", "");
    assert_ne!(outdated, current);
    std::fs::write(&settings, outdated).unwrap();
    app.presses("id:nav.dashboard").unwrap();
    app.sees("Claude Code's Precept entries are outdated")
        .unwrap();
    app.presses("id:attention.refresh-agents").unwrap();
    contains(&mut app, "1 agent entries need updating");
    app.presses("id:agents-refresh-apply").unwrap();
    app.wait_until("entries repaired", patience::PATIENCE, |s| {
        !s.shows("1 agent entries need updating")
    })
    .unwrap();
    assert!(
        std::fs::read_to_string(&settings)
            .unwrap()
            .contains(" --vendor claude")
    );
    app.presses("id:nav.dashboard").unwrap();
    app.wait_until(
        "entry repair no longer recommended",
        patience::PATIENCE,
        |s| !s.shows("Claude Code's Precept entries are outdated"),
    )
    .unwrap();
    app.presses("id:nav.agents").unwrap();
    app.presses(reminder).unwrap();
    app.presses("id:agents.preview.apply").unwrap();
    switch_checked(&mut app, reminder, false);
    assert!(
        !std::fs::read_to_string(&settings)
            .unwrap()
            .contains("UserPromptSubmit")
    );
    // The MCP switch writes only Precept's server entry into ~/.claude.json.
    let claude_json = f.root.path().join(".claude.json");
    std::fs::write(&claude_json, "{\n  \"numStartups\": 7\n}\n").unwrap();
    app.presses("Claude Code MCP server").unwrap();
    app.presses("id:agents.preview.apply").unwrap();
    contains(&mut app, "The file changed since it was read");
    usable(&mut app, "role:switch[Claude Code MCP server]");
    app.presses("Claude Code MCP server").unwrap();
    app.presses("id:agents.preview.apply").unwrap();
    switch_checked(&mut app, "role:switch[Claude Code MCP server]", true);
    let v: Value = serde_json::from_str(&std::fs::read_to_string(&claude_json).unwrap()).unwrap();
    assert_eq!(v["numStartups"], 7);
    assert_eq!(v["mcpServers"]["precept"]["type"], "stdio");
    app.presses("Claude Code MCP server").unwrap();
    app.presses("id:agents.preview.apply").unwrap();
    let start = Instant::now();
    while std::fs::read_to_string(&claude_json)
        .unwrap()
        .contains("\"precept\"")
    {
        assert!(start.elapsed() < patience::PATIENCE);
        std::thread::sleep(Duration::from_millis(20));
    }
    // Kimi Code uses its user MCP JSON and TOML hook tables.
    app.presses("id:agents.add.kimi").unwrap();
    assert!(
        !app.screen()
            .matches("role:switch[Kimi Code correction reminder]")
            .unwrap()
    );
    let kimi_mcp = f.root.path().join(".kimi-code/mcp.json");
    app.presses("Kimi Code MCP server").unwrap();
    app.presses("id:agents.preview.apply").unwrap();
    switch_checked(&mut app, "role:switch[Kimi Code MCP server]", true);
    let v: Value = serde_json::from_str(&std::fs::read_to_string(&kimi_mcp).unwrap()).unwrap();
    assert!(v["mcpServers"]["precept"]["command"].is_string());
    let kimi_hooks = f.root.path().join(".kimi-code/config.toml");
    app.presses("Kimi Code session-start hook").unwrap();
    app.presses("id:agents.preview.apply").unwrap();
    switch_checked(&mut app, "role:switch[Kimi Code session-start hook]", true);
    let hook_text = std::fs::read_to_string(&kimi_hooks).unwrap();
    assert!(hook_text.contains("event = \"SessionStart\""));
    assert!(hook_text.contains("--vendor kimi --project delta"));
    // Antigravity MCP + SessionStart switches create Precept entries under ~/.gemini/config/.
    app.presses("id:agents.add.antigravity").unwrap();
    let agy_mcp = f.root.path().join(".gemini/config/mcp_config.json");
    app.presses("Antigravity MCP server").unwrap();
    app.presses("id:agents.preview.apply").unwrap();
    switch_checked(&mut app, "role:switch[Antigravity MCP server]", true);
    let v: Value = serde_json::from_str(&std::fs::read_to_string(&agy_mcp).unwrap()).unwrap();
    assert!(v["mcpServers"]["precept"]["command"].is_string());
    let agy_hooks = f.root.path().join(".gemini/config/hooks.json");
    app.presses("Antigravity session-start hook").unwrap();
    app.presses("id:agents.preview.apply").unwrap();
    switch_checked(
        &mut app,
        "role:switch[Antigravity session-start hook]",
        true,
    );
    let hook_text = std::fs::read_to_string(&agy_hooks).unwrap();
    assert!(hook_text.contains("--vendor antigravity --project delta"));
    // Qoder editions share project-local MCP; hooks stay in user settings.
    app.presses("id:agents.add.qoder").unwrap();
    let qoder_settings = f.root.path().join(".qoder/settings.json");
    let qoder_mcp = delta.join(".qoder/settings.local.json");
    app.presses("Qoder MCP server").unwrap();
    app.presses("id:agents.preview.apply").unwrap();
    switch_checked(&mut app, "role:switch[Qoder MCP server]", true);
    let v: Value = serde_json::from_str(&std::fs::read_to_string(&qoder_mcp).unwrap()).unwrap();
    assert_eq!(
        v["mcpServers"]["precept"]["cwd"],
        delta.canonicalize().unwrap().to_string_lossy().as_ref()
    );
    app.presses("Qoder session-start hook").unwrap();
    app.presses("id:agents.preview.apply").unwrap();
    switch_checked(&mut app, "role:switch[Qoder session-start hook]", true);
    let qoder_text = std::fs::read_to_string(&qoder_settings).unwrap();
    let v: Value = serde_json::from_str(&qoder_text).unwrap();
    assert!(v["mcpServers"].is_null());
    assert!(qoder_text.contains("--vendor qoder --project delta"));
    // WorkBuddy keeps hooks and MCP in separate files inside its data root.
    app.presses("id:agents.add.workbuddy").unwrap();
    let wb_mcp = f.root.path().join(".workbuddy/mcp.json");
    app.presses("WorkBuddy MCP server").unwrap();
    app.presses("id:agents.preview.apply").unwrap();
    switch_checked(&mut app, "role:switch[WorkBuddy MCP server]", true);
    let v: Value = serde_json::from_str(&std::fs::read_to_string(&wb_mcp).unwrap()).unwrap();
    assert!(v["mcpServers"]["precept"]["command"].is_string());
    let wb_hooks = f.root.path().join(".workbuddy/settings.json");
    app.presses("WorkBuddy session-start hook").unwrap();
    app.presses("id:agents.preview.apply").unwrap();
    switch_checked(&mut app, "role:switch[WorkBuddy session-start hook]", true);
    let text = std::fs::read_to_string(&wb_hooks).unwrap();
    assert!(text.contains("--vendor workbuddy --project delta"));
    // The AGENTS.md switch: previewed before writing and removing.
    let agents_md = f.root.path().join("delta/AGENTS.md");
    assert!(!agents_md.exists());
    app.presses("id:nav.project-access").unwrap();
    app.presses("Precept section in AGENTS.md").unwrap();
    app.sees("Add the Precept section to AGENTS.md?").unwrap();
    contains(
        &mut app,
        "call `get_effective_context` on the `precept` MCP server",
    );
    app.presses("Write to AGENTS.md").unwrap();
    contains(&mut app, "In AGENTS.md · review and commit it");
    let written = std::fs::read_to_string(&agents_md).unwrap();
    assert!(written.starts_with("<!-- precept:begin v1 -->"));
    app.presses("Precept section in AGENTS.md").unwrap();
    app.sees("Remove the Precept section from AGENTS.md?")
        .unwrap();
    assert!(agents_md.exists());
    app.presses("id:agents.pointer.apply").unwrap();
    let start = Instant::now();
    while agents_md.exists() {
        assert!(start.elapsed() < patience::PATIENCE);
        std::thread::sleep(Duration::from_millis(20));
    }
    // Qoder's project file names this machine's paths: its Git exclude switch
    // previews Precept's lines, writes only between its markers, and asks
    // before removing them.
    let exclude = f.root.path().join("delta/.git/info/exclude");
    app.presses("Precept section in this clone's Git exclude file")
        .unwrap();
    app.sees("Keep Qoder's project file out of Git?").unwrap();
    contains(&mut app, "/.qoder/settings.local.json");
    app.presses("Write to .git/info/exclude").unwrap();
    contains(
        &mut app,
        "On · this clone ignores .qoder/settings.local.json",
    );
    let written = std::fs::read_to_string(&exclude).unwrap();
    assert!(written.starts_with("# precept:begin v1\n"));
    assert!(written.contains("\n/.qoder/settings.local.json\n"));
    app.presses("Precept section in this clone's Git exclude file")
        .unwrap();
    app.sees("Remove Precept's lines from .git/info/exclude?")
        .unwrap();
    app.presses("Remove").unwrap();
    let start = Instant::now();
    while exclude.exists() {
        assert!(start.elapsed() < patience::PATIENCE);
        std::thread::sleep(Duration::from_millis(20));
    }
    // Edit: a display name, then a new folder (the daemon is running, so a
    // copy stands in for a moved one). The name stays the identity.
    let moved = f.root.path().join("delta-moved");
    std::fs::create_dir_all(moved.join(".git")).unwrap();
    let moved = moved.canonicalize().unwrap().to_str().unwrap().to_owned();
    app.press_key("alt+2").unwrap();
    app.presses("Actions for delta").unwrap();
    app.presses("Edit project delta").unwrap();
    app.sees("Edit project").unwrap();
    contains(&mut app, "Its name, delta, stays the project's identity");
    app.type_text("id:project.edit.label", "Delta · 主线")
        .unwrap();
    app.clear("id:project.edit.folder").unwrap();
    app.type_text("id:project.edit.folder", &moved).unwrap();
    // A changed folder saves only once the daemon has checked it.
    assert!(!app.screen().enabled("Save").unwrap());
    app.presses("Check").unwrap();
    contains(&mut app, "The project can move to this folder.");
    app.presses("Save").unwrap();
    contains(&mut app, "Project moved: Delta · 主线");
    let start = Instant::now();
    loop {
        let list = f.call("project.list", json!({})).unwrap();
        let entry = list
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["name"] == "delta")
            .cloned()
            .unwrap();
        if entry["root"] == moved.as_str() && entry["state"] == "ready" {
            assert_eq!(entry["label"], "Delta · 主线");
            break;
        }
        assert!(start.elapsed() < patience::PATIENCE);
        std::thread::sleep(Duration::from_millis(20));
    }
    // The display name leads everywhere; the row keeps the name beside the folder.
    contains(&mut app, "delta · delta-moved");
    assert!(!app.screen().shows(&moved));
    app.sees("Delta · 主线").unwrap();
    // Clearing it shows the name again, without touching the folder.
    app.presses("Actions for Delta · 主线").unwrap();
    app.presses("Edit project Delta · 主线").unwrap();
    app.clear("id:project.edit.label").unwrap();
    app.presses("Save").unwrap();
    contains(&mut app, "Project saved: delta");
    let start = Instant::now();
    while !f.call("project.list", json!({})).unwrap()[1]["label"].is_null() {
        assert!(start.elapsed() < patience::PATIENCE);
        std::thread::sleep(Duration::from_millis(20));
    }
    // Removing the selected project must bind the next read to a live project.
    app.presses("Actions for delta").unwrap();
    app.presses("Remove delta").unwrap();
    app.presses("id:workspace.remove.confirm").unwrap();
    contains(&mut app, "Project removed: delta");
    app.presses("id:nav.project-access").unwrap();
    root_shown(&mut app, "gamma");
    settled(&mut app);
    // Removing the last project leaves a connected, empty workspace.
    app.press_key("alt+2").unwrap();
    app.presses("Actions for gamma").unwrap();
    app.presses("Remove gamma").unwrap();
    app.presses("id:workspace.remove.confirm").unwrap();
    contains(&mut app, "Project removed: gamma");
    app.wait_until("empty workspace", patience::PATIENCE, |s| {
        s.shows("Add project…") && !s.shows("gamma")
    })
    .unwrap();
    settled(&mut app);
}

/// Waits until a switch can be pressed again: after a stale-file refusal it
/// stays busy until the page has re-read the file.
fn usable(app: &mut nsh_testing::Headless, selector: &str) {
    app.wait_until(&format!("{selector} usable"), patience::PATIENCE, |s| {
        s.accessibility_state(selector)
            .ok()
            .is_some_and(|st| !st.disabled && !st.busy)
    })
    .unwrap();
}
