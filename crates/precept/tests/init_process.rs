use precept_ipc::{Access, Client, Location, load_credential};
use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

struct Fixture {
    _temp: precept_test_support::TempDir,
    home: PathBuf,
    checkout: PathBuf,
    profile: PathBuf,
    location: Location,
    daemon: Child,
}

impl Fixture {
    fn new() -> Self {
        let temp = precept_test_support::Builder::new()
            .prefix("precept-setup-")
            .tempdir()
            .unwrap();
        let home = temp.path().join("home");
        let checkout = home.join("checkout");
        let profile_dir = home.join("profile");
        let runtime = home.join(".local/state/precept/runtime");
        let state = home.join(".local/state/precept/daemon-state");
        fs::create_dir_all(&checkout).unwrap();
        precept_ipc::transport::private_dir(&profile_dir, true).unwrap();
        for directory in [
            home.join(".local"),
            home.join(".local/state"),
            home.join(".local/state/precept"),
            state.clone(),
        ] {
            precept_ipc::transport::private_dir(&directory, true).unwrap();
        }
        let mut projects =
            precept_ipc::transport::new_private(&state.join("projects.json")).unwrap();
        projects
            .write_all(br#"{"format":1,"projects":[]}"#)
            .unwrap();
        let endpoint = if cfg!(windows) {
            format!(
                "control-{}",
                temp.path().file_name().unwrap().to_string_lossy()
            )
        } else {
            runtime.join("control.sock").to_string_lossy().into_owned()
        };
        let location = Location {
            runtime_dir: runtime,
            endpoint,
        };
        let profile = profile_dir.join("context.sqlite3");
        let daemon = Self::launch(&home, &location, &state, &profile);
        let fixture = Self {
            _temp: temp,
            home,
            checkout,
            profile,
            location,
            daemon,
        };
        fixture.ready();
        fixture
    }
    fn launch(home: &Path, location: &Location, state: &Path, profile: &Path) -> Child {
        Command::new(product_exe("preceptd"))
            .arg("--runtime-dir")
            .arg(&location.runtime_dir)
            .arg("--endpoint")
            .arg(&location.endpoint)
            .arg("--state-dir")
            .arg(state)
            .arg("--profile")
            .arg(profile)
            .env("HOME", home)
            .env("USERPROFILE", home)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("build workspace binaries before setup process tests")
    }
    fn ready(&self) {
        let deadline = Instant::now() + Duration::from_secs(12);
        while Instant::now() < deadline {
            let path = self.location.runtime_dir.join("operator.cap");
            if path.exists()
                && let Ok(credential) = load_credential(&self.location, &path)
                && credential.access == Access::Operator
            {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .unwrap();
                let connected = runtime.block_on(async {
                    let mut client = Client::connect(&self.location, &credential).await?;
                    client.request("daemon.health", json!({})).await
                });
                if connected.is_ok() {
                    return;
                }
            }
            thread::sleep(Duration::from_millis(20));
        }
        panic!("synthetic daemon readiness deadline");
    }
    fn precept(&self) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_precept"));
        command
            .arg("--runtime-dir")
            .arg(&self.location.runtime_dir)
            .arg("--endpoint")
            .arg(&self.location.endpoint)
            .env("HOME", &self.home)
            .env("USERPROFILE", &self.home);
        command
    }
    /// `precept init` in the fixture checkout with `arguments`, answering
    /// with `input`.
    fn init(&self, arguments: &[&str], input: &str) -> std::process::Output {
        let mut child = self
            .precept()
            .arg("init")
            .args(arguments)
            .current_dir(&self.checkout)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(input.as_bytes())
            .unwrap();
        child.wait_with_output().unwrap()
    }
    fn git(&self, arguments: &[&str]) {
        assert!(
            Command::new("git")
                .args(arguments)
                .current_dir(&self.checkout)
                .env("HOME", &self.home)
                .env("USERPROFILE", &self.home)
                .status()
                .unwrap()
                .success()
        );
    }
    fn json(&self, arguments: &[&str]) -> Value {
        let output = self.precept().args(arguments).output().unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stdout)
        );
        serde_json::from_slice(&output.stdout).unwrap()
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = self.daemon.kill();
        let _ = self.daemon.wait();
    }
}

fn product_exe(name: &str) -> PathBuf {
    let current = std::env::current_exe().unwrap();
    let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    if let Some(profile) = current.ancestors().find(|path| {
        path.file_name()
            .is_some_and(|name| matches!(name.to_str(), Some("debug" | "release")))
    }) {
        let candidate = profile.join(&file);
        if candidate.exists() {
            return candidate;
        }
    }
    if let Some(deps) = current.parent()
        && let Some(target) = deps.parent()
    {
        let candidate = target.join(&file);
        if candidate.exists() {
            return candidate;
        }
    }
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/debug")
        .join(file)
}

fn stdout(output: &std::process::Output) -> Value {
    serde_json::from_slice(&output.stdout).unwrap_or_else(|error| {
        panic!(
            "invalid CLI JSON: {error}\nstdout: {}\nstderr: {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )
    })
}

/// Without location arguments `precept` reaches the daemon at this user's
/// default runtime (the fixture's daemon listens there on Unix).
#[cfg(unix)]
#[test]
fn precept_reaches_the_daemon_at_the_default_runtime_without_location_arguments() {
    let fixture = Fixture::new();
    let output = Command::new(env!("CARGO_BIN_EXE_precept"))
        .arg("health")
        .env("HOME", &fixture.home)
        .env_remove("XDG_STATE_HOME")
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let health: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(health["ready"], true);
    // An explicit runtime directory needs its endpoint too.
    let output = Command::new(env!("CARGO_BIN_EXE_precept"))
        .arg("--runtime-dir")
        .arg(&fixture.location.runtime_dir)
        .arg("health")
        .env("HOME", &fixture.home)
        .output()
        .unwrap();
    assert!(!output.status.success());
}

#[test]
fn doctor_json_reports_real_daemon_layers_without_echoing_private_paths() {
    let fixture = Fixture::new();
    let output = fixture
        .precept()
        .args(["doctor", "--json", "--project", "alpha"])
        .output()
        .unwrap();
    let text = String::from_utf8(output.stdout).unwrap();
    let report: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(report["format"], "precept-doctor");
    assert_eq!(report["version"], 1);
    assert_eq!(report["product_version"], env!("CARGO_PKG_VERSION"));
    assert!(!text.contains(&fixture.home.to_string_lossy().to_string()));
    let check = |id: &str| {
        report["checks"]
            .as_array()
            .unwrap()
            .iter()
            .find(|check| check["id"] == id)
            .unwrap()
            .clone()
    };
    assert_eq!(check("runtime.location")["status"], "ok");
    assert_eq!(check("endpoint.location")["status"], "ok");
    assert_eq!(check("daemon.health")["status"], "ok");
    assert_eq!(check("daemon.api")["status"], "ok");
    assert_eq!(check("daemon.product")["status"], "ok");
    assert_eq!(check("profile.selected")["status"], "ok");
    assert_eq!(check("project.binding")["status"], "problem");
    assert_eq!(check("project.binding")["reason"], "project_not_found");
    assert_eq!(output.status.code(), Some(2));
}

fn applied(output: std::process::Output) -> Value {
    assert!(
        output.status.success(),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    stdout(&output)
}

#[test]
fn init_applies_one_previewed_plan_for_the_harnesses_found_here() {
    let fixture = Fixture::new();
    fixture.git(&["init", "--quiet"]);
    fs::write(
        fixture.checkout.join("AGENTS.md"),
        "# Agents\n\n## Style\n\nKeep functions short.\n",
    )
    .unwrap();
    // Claude Code and Codex are installed here; no other harness is.
    fs::create_dir_all(fixture.home.join(".claude")).unwrap();
    fs::write(fixture.home.join(".claude/settings.json"), "{}").unwrap();
    fs::create_dir_all(fixture.home.join(".codex")).unwrap();
    fs::write(fixture.home.join(".codex/config.toml"), "").unwrap();

    // Step one (the project) and step two (the rest) each ask once.
    let output = fixture.init(&[], "yes\nyes\n");
    let stderr = String::from_utf8_lossy(&output.stderr).into_owned();
    let result = applied(output);
    assert_eq!(result["status"], "ready");
    assert_eq!(result["project"], "checkout");
    assert_eq!(result["enforcement_claimed"], false);
    for change in [
        "agent_propose",
        "imported_rules",
        "recommended_builtins",
        "mcp_entry",
        "hook_entry",
    ] {
        assert!(
            result["changes"]
                .as_array()
                .unwrap()
                .contains(&json!(change)),
            "{change}: {result}"
        );
    }
    // The plan was shown before it applied, and the briefing after.
    assert!(stderr.contains("Plan for project 'checkout'"));
    assert!(stderr.contains("Style"));
    assert!(stderr.contains("What an agent receives at session start"));
    let bytes = result["briefing_bytes"].as_u64().unwrap();
    assert!(bytes > 0 && bytes <= result["briefing_budget_bytes"].as_u64().unwrap());

    // Only the harnesses found here were connected.
    for file in [".claude.json", ".claude/settings.json", ".codex/hooks.json"] {
        let text = fs::read_to_string(fixture.home.join(file)).unwrap();
        assert!(text.contains("precept"), "{file}");
    }
    assert!(
        fs::read_to_string(fixture.home.join(".codex/config.toml"))
            .unwrap()
            .contains("mcp_servers")
    );
    for absent in [
        ".kimi-code",
        ".gemini",
        ".qoder",
        ".workbuddy",
        ".codebuddy",
    ] {
        assert!(!fixture.home.join(absent).exists(), "{absent}");
    }
    assert!(!fixture.checkout.join(".qoder").exists());

    // Imported instruction sections are confirmed in one step; none wait in Review.
    let queue = fixture.json(&[
        "review-queue",
        "--scope",
        "project",
        "--project",
        "checkout",
    ]);
    assert!(queue["records"].as_array().unwrap().is_empty(), "{queue}");
    let listed = fixture.json(&[
        "preferences",
        "list",
        "--scope",
        "project",
        "--project",
        "checkout",
    ]);
    let prefs = listed["records"].as_array().unwrap();
    assert_eq!(prefs.len(), 1, "{listed}");
    assert_eq!(prefs[0]["status"], "confirmed");
    assert_eq!(prefs[0]["revision"], 2);
    let context = fixture.json(&["context", "checkout"]);
    assert!(
        context["preferences"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["value"] == "Keep functions short.")
    );
    let projects = fixture.json(&["projects"]);
    assert_eq!(projects[0]["agents"], true);
    assert_eq!(projects[0]["propose"], true);
    let recommended = json!([
        "project-memory-upkeep",
        "retry-memory-discipline",
        "session-handoff-discipline",
        "suggest-lasting-preferences"
    ]);
    assert_eq!(projects[0]["defaults"], recommended);

    // Running it again has nothing left to do.
    let again = applied(fixture.init(&[], ""));
    assert_eq!(again["changes"], json!([]));

    let defaults = fixture.json(&[
        "builtins",
        "defaults",
        "--enable",
        "destructive-git-guard",
        "--recommended",
    ]);
    let mut expected = recommended.as_array().unwrap().clone();
    expected.insert(0, json!("destructive-git-guard"));
    assert_eq!(defaults["defaults"], json!(expected));

    // The gate is opt-in; its hooks share the settings files written above.
    let gated = applied(fixture.init(&["--gate", "--yes"], ""));
    assert_eq!(
        gated["changes"],
        json!(["cooperative_gate", "hook_entry", "hook_entry"])
    );
    for file in [".claude/settings.json", ".codex/hooks.json"] {
        let text = fs::read_to_string(fixture.home.join(file)).unwrap();
        assert!(
            text.contains("SessionStart") && text.contains("PreToolUse"),
            "{file}"
        );
    }

    // The MCP entry it wrote serves this project's context.
    let launch = fixture.json(&["project", "mcp", "checkout"]);
    let mut command = Command::new(launch["executable"].as_str().unwrap());
    for argument in launch["args"].as_array().unwrap() {
        command.arg(argument.as_str().unwrap());
    }
    let mut child = command
        .current_dir(&fixture.checkout)
        .env("HOME", &fixture.home)
        .env("USERPROFILE", &fixture.home)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    {
        let mut stdin = child.stdin.take().unwrap();
        writeln!(
            stdin,
            "{}",
            json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25"}})
        )
        .unwrap();
        writeln!(
            stdin,
            "{}",
            json!({"jsonrpc":"2.0","method":"notifications/initialized"})
        )
        .unwrap();
        writeln!(
            stdin,
            "{}",
            json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"get_effective_context","arguments":{}}})
        )
        .unwrap();
    }
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    let mut responses = BufReader::new(output.stdout.as_slice())
        .lines()
        .map(|line| serde_json::from_str::<Value>(&line.unwrap()).unwrap());
    let initialized = responses.next().unwrap();
    assert_eq!(initialized["id"], 1);
    assert_eq!(
        initialized["result"]["serverInfo"]["version"],
        env!("CARGO_PKG_VERSION")
    );
    let context = responses.next().unwrap();
    assert_eq!(context["id"], 2);
    assert_eq!(context["result"]["isError"], false);
    let context: Value =
        serde_json::from_str(context["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(context["project"], "checkout");
}

#[test]
fn init_previews_and_declining_either_step_changes_nothing_more() {
    let fixture = Fixture::new();
    fixture.git(&["init", "--quiet"]);
    fs::create_dir_all(fixture.home.join(".claude")).unwrap();
    fs::write(fixture.home.join(".claude/settings.json"), "{}").unwrap();

    let plan = applied(fixture.init(&["--plan", "--name", "alpha"], ""));
    assert_eq!(plan["status"], "planned");
    assert_eq!(plan["project"]["action"], "add");
    assert_eq!(fixture.json(&["projects"]), json!([]));

    // End of input is no.
    let declined = applied(fixture.init(&["--name", "alpha"], ""));
    assert_eq!(declined["status"], "declined");
    assert_eq!(fixture.json(&["projects"]), json!([]));

    // Registered, then the rest declined: only the project changed.
    let declined = applied(fixture.init(&["--name", "alpha"], "yes\nno\n"));
    assert_eq!(declined["status"], "declined");
    let projects = fixture.json(&["projects"]);
    assert_eq!(projects[0]["name"], "alpha");
    assert_eq!(projects[0]["propose"], false);
    assert_eq!(
        fs::read_to_string(fixture.home.join(".claude/settings.json")).unwrap(),
        "{}"
    );

    // Now the plan is the rest, in full.
    let plan = applied(fixture.init(&["--plan", "--name", "alpha"], ""));
    assert_eq!(plan["project"]["action"], "keep");
    assert_eq!(plan["plan"]["agent_propose"], true);
    let entries = plan["plan"]["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 2, "{plan}");
    assert!(entries.iter().all(|e| e["agent"] == "claude"));

    // With the gate, both hooks go into the one settings file in one run.
    let gated = applied(fixture.init(&["--gate", "--yes", "--name", "alpha"], ""));
    let changes = gated["changes"].as_array().unwrap();
    assert_eq!(
        changes.iter().filter(|c| *c == "hook_entry").count(),
        2,
        "{gated}"
    );
    let settings = fs::read_to_string(fixture.home.join(".claude/settings.json")).unwrap();
    assert!(settings.contains("SessionStart") && settings.contains("PreToolUse"));
}

#[test]
fn init_without_agents_registers_and_reaches_repository_context() {
    let fixture = Fixture::new();
    fs::create_dir_all(fixture.checkout.join(".precept/rules")).unwrap();
    fs::write(
        fixture.checkout.join(".precept/rules/setup.md"),
        "+++\nkey = \"setup.benchmark\"\ntitle = \"Setup benchmark\"\n+++\nUse the reviewed setup context.\n",
    )
    .unwrap();
    fixture.git(&["init", "--quiet"]);
    fixture.git(&["add", ".precept/rules/setup.md"]);
    fixture.git(&[
        "-c",
        "user.name=Precept Test",
        "-c",
        "user.email=precept-test@example.invalid",
        "commit",
        "--quiet",
        "-m",
        "Add synthetic setup contract",
    ]);
    let started = Instant::now();
    let result = applied(fixture.init(&["--yes", "--name", "alpha", "--no-agents"], ""));
    assert!(started.elapsed() < Duration::from_secs(600));
    assert_eq!(result["status"], "ready");
    assert!(
        !result["changes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c == "agent_propose" || c == "mcp_entry" || c == "hook_entry")
    );
    assert!(fixture.profile.exists());
    let projects = fixture.json(&["projects"]);
    assert_eq!(projects[0]["state"], "ready");
    assert_eq!(projects[0]["propose"], false);
    let context = fixture.json(&["context", "alpha"]);
    assert_eq!(context["repository_rules"][0]["key"], "setup.benchmark");
}
