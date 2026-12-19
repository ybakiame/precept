//! One-click session-start hooks through a real daemon: the entry written to
//! the harness's user config runs, briefs inside the project only, and goes
//! away again; Operator-only, guarded by the reported digest.
#[allow(dead_code)] // Shared harness; this suite uses part of it.
mod support;
use precept_ipc::Error;
use serde_json::{Value, json};
use std::{fs, io::Write, process::Stdio};
use support::*;

#[cfg(unix)]
fn run(cmd: &str, cwd: &std::path::Path) -> String {
    run_with(cmd, &json!({"source":"startup","cwd":cwd}))
}

/// Runs the written command from an unrelated directory with `input` on stdin.
fn run_with(cmd: &str, input: &Value) -> String {
    let mut child = std::process::Command::new("sh")
        .args(["-c", cmd])
        .current_dir("/")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(input.to_string().as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    // Shown with a failing test's output: why a hook said nothing.
    eprintln!(
        "hook exit: {:?}; stderr: {}",
        out.status.code(),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).unwrap()
}

#[cfg(unix)]
#[test]
fn hooks_switch_on_brief_inside_the_project_only_and_switch_off() {
    let f = Fixture::created();
    let b = f.daemon.binding();
    f.register(&b, "alpha");
    let status = f
        .daemon
        .control("integration.hooks", json!({"project":"alpha"}))
        .unwrap();
    assert_eq!(status["available"], true);
    let claude = status["hooks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|h| h["vendor"] == "claude")
        .unwrap()
        .clone();
    assert_eq!(claude["installed"], false);
    assert_eq!(claude["file"], "~/.claude/settings.json");
    assert_eq!(
        status["hooks"].as_array().unwrap().len(),
        9,
        "Claude Code, Codex, Kimi Code, Antigravity, Qoder, Qoder CN, WorkBuddy, WorkBuddy AI and CodeBuddy"
    );

    let agent = f.daemon.credential("agent-alpha.cap");
    assert_eq!(
        f.daemon
            .call(&agent, "integration.hooks", json!({"project":"alpha"})),
        Err(Error::Unauthorized)
    );

    let on = f
        .daemon
        .control(
            "integration.hooks.apply",
            json!({"project":"alpha","vendor":"claude","enabled":true,"expected_sha256":null}),
        )
        .unwrap();
    assert_eq!(on["action"], "added");
    assert_eq!(on["installed"], true);
    // The fixture's base is the daemon user's HOME.
    let settings = f.temp.path().join(".claude/settings.json");
    let config: Value = serde_json::from_str(&fs::read_to_string(&settings).unwrap()).unwrap();
    let cmd = config["hooks"]["SessionStart"][0]["hooks"][0]["command"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(cmd, on["command"]);

    let root = f.temp.path().join("alpha");
    let inside = run(&cmd, &root);
    let v: Value = serde_json::from_str(&inside).unwrap();
    assert!(
        v["hookSpecificOutput"]["additionalContext"]
            .as_str()
            .unwrap()
            .contains("# Precept: context for alpha")
    );
    assert_eq!(
        run(&cmd, &f.temp.path().join("beta")),
        "",
        "silent elsewhere"
    );

    // A stale digest is refused; the reported one removes it.
    assert_eq!(
        f.daemon.control(
            "integration.hooks.apply",
            json!({"project":"alpha","vendor":"claude","enabled":false,"expected_sha256":null}),
        ),
        Err(Error::Conflict)
    );
    let off = f
        .daemon
        .control(
            "integration.hooks.apply",
            json!({"project":"alpha","vendor":"claude","enabled":false,"expected_sha256":on["sha256"]}),
        )
        .unwrap();
    assert_eq!(off["action"], "removed");
    assert_eq!(off["installed"], false);
    assert!(
        !fs::read_to_string(&settings)
            .unwrap()
            .contains("precept-hook")
    );
    assert!(
        f.temp
            .path()
            .join(".claude/settings.json.precept.bak")
            .exists()
    );
}

#[cfg(unix)]
#[test]
fn one_mcp_entry_per_client_serves_the_project_of_the_session_folder() {
    let f = Fixture::created();
    let b = f.daemon.binding();
    f.register(&b, "alpha");
    f.register(&b, "beta");
    // An older per-project entry is removed by the switch.
    fs::write(
        f.temp.path().join(".claude.json"),
        r#"{"mcpServers":{"precept-alpha":{"command":"/usr/bin/precept-mcp","args":[]}}}"#,
    )
    .unwrap();
    let status = f
        .daemon
        .control("integration.mcp", json!({"project":"alpha"}))
        .unwrap();
    assert_eq!(status["available"], true);
    let files: Vec<&str> = status["clients"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["file"].as_str().unwrap())
        .collect();
    assert_eq!(
        files,
        [
            "~/.claude.json",
            "~/.codex/config.toml",
            "~/.kimi-code/mcp.json",
            "~/.gemini/config/mcp_config.json",
            ".qoder/settings.local.json",
            ".qoder/settings.local.json",
            "~/.workbuddy/mcp.json",
            "~/.workbuddy-ai/mcp.json",
            "~/.codebuddy/mcp.json"
        ]
    );
    assert_eq!(status["clients"][0]["legacy"], 1);
    let agent = f.daemon.credential("agent-alpha.cap");
    assert_eq!(
        f.daemon.call(&agent, "integration.mcp", json!({})),
        Err(Error::Unauthorized)
    );
    let no_project = f.daemon.control("integration.mcp", json!({})).unwrap();
    assert_eq!(no_project["clients"][4]["needs_project"], true);
    assert_eq!(no_project["clients"][5]["needs_project"], true);
    for client in [
        "claude",
        "codex",
        "kimi",
        "antigravity",
        "workbuddy",
        "workbuddy_ai",
        "codebuddy",
    ] {
        let entry = status["clients"]
            .as_array()
            .unwrap()
            .iter()
            .find(|entry| entry["client"] == client)
            .unwrap();
        let on = f
            .daemon
            .control(
                "integration.mcp.apply",
                json!({"client":client,"project":"alpha","enabled":true,"expected_sha256":entry["sha256"]}),
            )
            .unwrap();
        assert_eq!(on["action"], "added", "{client}");
        assert_eq!(on["current"], true, "{client}");
        assert_eq!(on["server"], "precept");
    }
    let qoder = status["clients"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["client"] == "qoder")
        .unwrap();
    let legacy: serde_json::Map<_, _> = qoder["legacy_users"]
        .as_object()
        .unwrap()
        .iter()
        .map(|(name, user)| (name.clone(), user["sha256"].clone()))
        .collect();
    let on = f
        .daemon
        .control(
            "integration.mcp.apply",
            json!({"client":"qoder","project":"alpha","enabled":true,"expected_sha256":qoder["sha256"],"legacy_expected_sha256":legacy}),
        )
        .unwrap();
    assert_eq!(on["action"], "added");
    assert_eq!(on["current"], true);
    let status = f
        .daemon
        .control("integration.mcp", json!({"project":"alpha"}))
        .unwrap();
    let qoder_cn = status["clients"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["client"] == "qoder_cn")
        .unwrap();
    assert_eq!(qoder_cn["current"], true);
    let legacy: serde_json::Map<_, _> = qoder_cn["legacy_users"]
        .as_object()
        .unwrap()
        .iter()
        .map(|(name, user)| (name.clone(), user["sha256"].clone()))
        .collect();
    let same = f
        .daemon
        .control(
            "integration.mcp.apply",
            json!({"client":"qoder_cn","project":"alpha","enabled":true,"expected_sha256":qoder_cn["sha256"],"legacy_expected_sha256":legacy}),
        )
        .unwrap();
    assert_eq!(same["action"], "unchanged");
    let project: Value = serde_json::from_str(
        &fs::read_to_string(f.temp.path().join("alpha/.qoder/settings.local.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(
        project["mcpServers"]["precept"]["cwd"],
        f.temp.path().join("alpha").to_string_lossy().as_ref()
    );
    assert!(
        !project["mcpServers"]["precept"]["args"]
            .as_array()
            .unwrap()
            .iter()
            .any(|a| a == "--agent"),
        "shared Qoder project entry must not carry --agent"
    );
    let ag_mcp: Value = serde_json::from_str(
        &fs::read_to_string(f.temp.path().join(".gemini/config/mcp_config.json")).unwrap(),
    )
    .unwrap();
    assert!(
        ag_mcp["mcpServers"]["precept"]["command"]
            .as_str()
            .unwrap()
            .ends_with("precept-mcp")
    );
    assert!(
        ag_mcp["mcpServers"]["precept"]["args"]
            .as_array()
            .unwrap()
            .ends_with(&[json!("--agent"), json!("antigravity")])
    );
    let claude: Value =
        serde_json::from_str(&fs::read_to_string(f.temp.path().join(".claude.json")).unwrap())
            .unwrap();
    assert!(claude["mcpServers"].get("precept-alpha").is_none());
    assert!(
        claude["mcpServers"]["precept"]["args"]
            .as_array()
            .unwrap()
            .ends_with(&[json!("--agent"), json!("claude")])
    );
    // The Codex entry, read back with a TOML parser, starts the server.
    let text = fs::read_to_string(f.temp.path().join(".codex/config.toml")).unwrap();
    let table: toml::Table = toml::from_str(&text).unwrap();
    let entry = &table["mcp_servers"]["precept"];
    let args: Vec<String> = entry["args"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a.as_str().unwrap().to_owned())
        .collect();
    assert!(args.ends_with(&["--agent".into(), "codex".into()]));
    let command = entry["command"].as_str().unwrap().to_owned();
    // What the agent reads, started in `dir` (subfolders included).
    let read = |dir: &std::path::Path| -> String {
        let mut child = std::process::Command::new(&command)
            .args(&args)
            .current_dir(dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        {
            let mut input = child.stdin.take().unwrap();
            for m in [
                json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25"}}),
                json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
                json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"get_effective_context","arguments":{}}}),
            ] {
                writeln!(input, "{m}").unwrap();
            }
        }
        String::from_utf8(child.wait_with_output().unwrap().stdout).unwrap()
    };
    fs::create_dir_all(f.temp.path().join("beta/src")).unwrap();
    let alpha = read(&f.temp.path().join("alpha"));
    assert!(alpha.contains(r#"\"project\":\"alpha\""#), "{alpha}");
    let beta = read(&f.temp.path().join("beta/src"));
    assert!(beta.contains(r#"\"project\":\"beta\""#), "{beta}");
    let nowhere = read(f.temp.path());
    assert!(nowhere.contains("not part of a project registered in Precept"));
    assert!(!nowhere.contains("alpha") && !nowhere.contains("beta"));
    // An unsolicited roots reply cannot bind an unregistered launch directory.
    let mut child = std::process::Command::new(&command)
        .args(&args)
        .current_dir(f.temp.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut output = std::io::BufReader::new(child.stdout.take().unwrap());
    let mut next = || {
        let mut line = String::new();
        std::io::BufRead::read_line(&mut output, &mut line).unwrap();
        serde_json::from_str::<Value>(&line).unwrap()
    };
    writeln!(input, "{}", json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-11-25","capabilities":{"roots":{"listChanged":true}}}})).unwrap();
    next();
    writeln!(
        input,
        "{}",
        json!({"jsonrpc":"2.0","method":"notifications/initialized"})
    )
    .unwrap();
    writeln!(
        input,
        "{}",
        json!({"jsonrpc":"2.0","method":"notifications/roots/list_changed"})
    )
    .unwrap();
    let uri = file_uri(&f.temp.path().join("beta"));
    writeln!(
        input,
        "{}",
        json!({"jsonrpc":"2.0","id":"precept-roots","result":{"roots":[{"uri":uri}]}})
    )
    .unwrap();
    writeln!(input, "{}", json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"get_effective_context","arguments":{}}})).unwrap();
    let answer = next();
    assert_eq!(answer["id"], 3);
    assert_eq!(answer["result"]["isError"], true);
    assert!(!answer.to_string().contains("beta"));
    drop(input);
    let _ = child.wait();

    // Off again, guarded by the reported digest.
    let status = f
        .daemon
        .control("integration.mcp", json!({"project":"alpha"}))
        .unwrap();
    let codex = status["clients"][1].clone();
    assert_eq!(
        f.daemon.control(
            "integration.mcp.apply",
            json!({"client":"codex","enabled":false,"expected_sha256":null}),
        ),
        Err(Error::Conflict)
    );
    let off = f
        .daemon
        .control(
            "integration.mcp.apply",
            json!({"client":"codex","enabled":false,"expected_sha256":codex["sha256"]}),
        )
        .unwrap();
    assert_eq!(off["installed"], false);
    assert!(
        !fs::read_to_string(f.temp.path().join(".codex/config.toml"))
            .unwrap()
            .contains("[mcp_servers.\"precept\"]")
    );
}

fn git(root: &std::path::Path, args: &[&str]) {
    let hooks = root.join(".git-empty-hooks");
    fs::create_dir_all(&hooks).unwrap();
    assert!(
        std::process::Command::new("git")
            .arg("-c")
            .arg(format!("core.hooksPath={}", hooks.display()))
            .args([
                "-c",
                "init.templateDir=",
                "-c",
                "commit.gpgSign=false",
                "-c",
                "user.name=Synthetic",
                "-c",
                "user.email=synthetic@example.invalid",
            ])
            .args(args)
            .current_dir(root)
            .stdout(Stdio::null())
            .status()
            .unwrap()
            .success()
    );
}

/// The gate entry the daemon wrote for `vendor`.
#[cfg(unix)]
fn gate_command(f: &Fixture, vendor: &str) -> String {
    let on = f
        .daemon
        .control(
            "integration.hooks.apply",
            json!({"project":"alpha","vendor":vendor,"event":"pre_tool","enabled":true,
                "expected_sha256":null}),
        )
        .unwrap();
    assert_eq!(on["installed"], true);
    assert_eq!(on["event"], "pre_tool");
    on["command"].as_str().unwrap().to_owned()
}

#[cfg(unix)]
#[test]
fn the_gate_denies_calls_that_break_a_committed_hard_rule_only_while_switched_on() {
    let f = Fixture::created();
    let b = f.daemon.binding();
    f.register(&b, "alpha");
    let root = f.temp.path().join("alpha");
    git(&root, &["init", "-q"]);
    fs::create_dir_all(root.join(".precept/rules")).unwrap();
    let rule = root.join(".precept/rules/release.md");
    fs::write(
        &rule,
        "+++\nkey = \"release\"\nenforcement = \"hard\"\n[[guard]]\ntool = \"shell\"\ndeny = \"git push --force\"\n[[guard]]\ntool = \"write\"\npaths = [\"Cargo.lock\"]\n+++\nNever rewrite published history.\n",
    )
    .unwrap();
    git(&root, &["add", ".precept"]);
    git(&root, &["commit", "-q", "-m", "rules"]);
    let claude = gate_command(&f, "claude");
    let codex = gate_command(&f, "codex");
    let kimi = gate_command(&f, "kimi");
    let antigravity = gate_command(&f, "antigravity");
    let qoder = gate_command(&f, "qoder");
    let push = json!({"hook_event_name":"PreToolUse","cwd":root,"tool_name":"Bash",
        "tool_input":{"command":"git push --force origin main"}});
    // Off by default: the hook says nothing and the call proceeds.
    assert_eq!(run_with(&claude, &push), "");
    let agent = f.daemon.credential("agent-alpha.cap");
    assert_eq!(
        f.daemon.call(
            &agent,
            "project.gate",
            json!({"name":"alpha","enabled":true})
        ),
        Err(Error::Unauthorized)
    );
    f.daemon
        .control("project.gate", json!({"name":"alpha","enabled":true}))
        .unwrap();
    let denied: Value = serde_json::from_str(&run_with(&claude, &push)).unwrap();
    assert_eq!(denied["hookSpecificOutput"]["permissionDecision"], "deny");
    assert!(
        denied["hookSpecificOutput"]["permissionDecisionReason"]
            .as_str()
            .unwrap()
            .contains("Never rewrite published history.")
    );
    let fine =
        json!({"cwd":root,"tool_name":"Bash","tool_input":{"command":"git push origin main"}});
    assert_eq!(run_with(&claude, &fine), "");
    let edit = json!({"cwd":root.join("src"),"tool_name":"Edit",
        "tool_input":{"file_path":"../Cargo.lock"}});
    fs::create_dir_all(root.join("src")).unwrap();
    assert!(run_with(&claude, &edit).contains("\"deny\""));
    let v: Value = serde_json::from_str(&run_with(&codex, &push)).unwrap();
    assert_eq!(v["hookSpecificOutput"]["permissionDecision"], "deny");
    let kimi_denied: Value = serde_json::from_str(&run_with(&kimi, &push)).unwrap();
    assert_eq!(
        kimi_denied["hookSpecificOutput"]["permissionDecision"],
        "deny"
    );
    // A repeated denial of one rule (push, lock file, push) tells the agent to stop retrying.
    assert!(
        v["hookSpecificOutput"]["permissionDecisionReason"]
            .as_str()
            .unwrap()
            .contains("has now blocked 3 tool calls"),
        "{v}"
    );
    // Qoder reads Claude Code's shape: the same Bash call is denied.
    let qd: Value = serde_json::from_str(&run_with(&qoder, &push)).unwrap();
    assert_eq!(qd["hookSpecificOutput"]["permissionDecision"], "deny");
    assert!(
        qd["hookSpecificOutput"]["permissionDecisionReason"]
            .as_str()
            .unwrap()
            .contains("Never rewrite published history.")
    );
    // Antigravity toolCall shape: run_command, write_file, edit_file, write_to_file -> {"decision":"deny","reason":...}
    let ag_push = json!({"workspacePaths":[root],"toolCall":{"name":"run_command","args":{"CommandLine":"git push --force origin main"}}});
    let ag_denied: Value = serde_json::from_str(&run_with(&antigravity, &ag_push)).unwrap();
    assert_eq!(ag_denied["decision"], "deny");
    assert!(
        ag_denied["reason"]
            .as_str()
            .unwrap()
            .contains("Never rewrite published history.")
    );
    let ag_write =
        json!({"cwd":root,"toolCall":{"name":"write_file","args":{"Path":"Cargo.lock"}}});
    assert_eq!(
        serde_json::from_str::<Value>(&run_with(&antigravity, &ag_write)).unwrap()["decision"],
        "deny"
    );
    let ag_edit = json!({"cwd":root,"toolCall":{"name":"edit_file","args":{"Path":"Cargo.lock"}}});
    assert_eq!(
        serde_json::from_str::<Value>(&run_with(&antigravity, &ag_edit)).unwrap()["decision"],
        "deny"
    );
    let ag_ide =
        json!({"cwd":root,"toolCall":{"name":"write_to_file","args":{"TargetFile":"Cargo.lock"}}});
    assert_eq!(
        serde_json::from_str::<Value>(&run_with(&antigravity, &ag_ide)).unwrap()["decision"],
        "deny"
    );
    for tool in ["Write", "Edit"] {
        let input = json!({"cwd":root,"tool_name":tool,"tool_input":{"path":"Cargo.lock"}});
        let denied: Value = serde_json::from_str(&run_with(&kimi, &input)).unwrap();
        assert_eq!(denied["hookSpecificOutput"]["permissionDecision"], "deny");
    }
    // Outside the project the hook stays silent.
    let elsewhere = json!({"cwd":f.temp.path(),"tool_name":"Bash",
        "tool_input":{"command":"git push --force"}});
    assert_eq!(run_with(&claude, &elsewhere), "");
    // An uncommitted edit of the rule is not reviewed: nothing is denied.
    fs::write(
        &rule,
        fs::read_to_string(&rule)
            .unwrap()
            .replace("Never", "Do not"),
    )
    .unwrap();
    assert_eq!(run_with(&claude, &push), "");
    // Each decision is evidence; an answer while the gate was off mediated
    // nothing and is not.
    let log = f
        .daemon
        .control("activity.list", json!({"project":"alpha"}))
        .unwrap();
    let gates: Vec<&str> = log["events"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["kind"] == "gate")
        .filter_map(|e| e["outcome"].as_str())
        .collect();
    assert!(gates.contains(&"deny") && gates.contains(&"allow"));
    assert!(!gates.contains(&"off"), "{gates:?}");
    assert_eq!(log["chain"]["ok"], true);
    // The next agent's context names what was blocked, and how often.
    let context = f.daemon.call(&agent, "context.get", json!({})).unwrap();
    let denials = context["gate_denials"].as_array().unwrap();
    assert_eq!(denials[0]["rule"], "release");
    assert_eq!(denials[0]["count"], 11, "{denials:?}");
    assert_eq!(denials.len(), 1);
    // The edited rule file is not committed: explain says so.
    let why = f
        .daemon
        .call(&agent, "context.explain", json!({"key":"release"}))
        .unwrap();
    assert_eq!(why["rules"][0]["source"], "repository");
    assert_eq!(why["rules"][0]["reason"], "uncommitted", "{why}");
}

#[test]
fn reading_a_document_whose_committed_claims_fail_warns_the_agent() {
    let f = Fixture::created();
    let b = f.daemon.binding();
    f.register(&b, "alpha");
    let root = f.temp.path().join("alpha");
    git(&root, &["init", "-q"]);
    fs::create_dir_all(root.join(".precept/rules")).unwrap();
    fs::create_dir_all(root.join("docs")).unwrap();
    fs::write(root.join("docs/testing.md"), "Run `cargo test`.\n").unwrap();
    fs::write(
        root.join(".precept/rules/testing.md"),
        "+++\nkey = \"testing\"\n[[check]]\nfile = \"docs/testing.md\"\ncontains = \"cargo nextest\"\n+++\nTests run with nextest.\n",
    )
    .unwrap();
    git(&root, &["add", "."]);
    git(&root, &["commit", "-q", "-m", "rules"]);
    let on = f
        .daemon
        .control(
            "integration.hooks.apply",
            json!({"project":"alpha","vendor":"claude","event":"post_read","enabled":true,
                "expected_sha256":null}),
        )
        .unwrap();
    assert_eq!(on["installed"], true);
    let cmd = on["command"].as_str().unwrap().to_owned();
    assert!(cmd.ends_with("--event post-read"));
    let raw = fs::read_to_string(f.temp.path().join(".claude/settings.json")).unwrap();
    let v: Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(v["hooks"]["PostToolUse"][0]["matcher"], "Read");
    // Precept does not install its post-read adapter for Codex or Kimi.
    for vendor in ["codex", "kimi"] {
        assert_eq!(
            f.daemon
                .control(
                    "integration.hooks.apply",
                    json!({"project":"alpha","vendor":vendor,"event":"post_read","enabled":true,
                        "expected_sha256":null}),
                )
                .err(),
            Some(Error::Unsupported)
        );
    }
    let read = |path: &std::path::Path| {
        run_with(
            &cmd,
            &json!({"hook_event_name":"PostToolUse","cwd":root,"tool_name":"Read",
                "tool_input":{"file_path":path}}),
        )
    };
    let out: Value = serde_json::from_str(&read(&root.join("docs/testing.md"))).unwrap();
    let text = out["hookSpecificOutput"]["additionalContext"]
        .as_str()
        .unwrap();
    assert_eq!(out["hookSpecificOutput"]["hookEventName"], "PostToolUse");
    assert!(
        text.contains("`docs/testing.md` that do not hold"),
        "{text}"
    );
    assert!(text.contains(
        "rule `testing` (.precept/rules/testing.md): expected to contain \"cargo nextest\""
    ));
    // A file nothing claims about, or a claim that holds: silence.
    assert_eq!(read(&root.join(".precept/rules/testing.md")), "");
    fs::write(root.join("docs/testing.md"), "Run `cargo nextest run`.\n").unwrap();
    assert_eq!(read(&root.join("docs/testing.md")), "");
    // Outside the project: silence; agents only, and bounded paths.
    assert_eq!(read(&f.temp.path().join("x.md")), "");
    let agent = f.daemon.credential("agent-alpha.cap");
    for bad in [
        json!({"paths":[]}),
        json!({"paths":["../x"]}),
        json!({"paths":["/etc/passwd"]}),
    ] {
        assert_eq!(
            f.daemon.call(&agent, "doc.check", bad),
            Err(Error::InvalidRequest)
        );
    }
    assert_eq!(
        f.daemon
            .control("doc.check", json!({"paths":["docs/testing.md"]}))
            .err(),
        Some(Error::Unauthorized)
    );
}

#[test]
fn prompt_hook_status_apply_and_refresh_follow_the_catalog() {
    let f = Fixture::created();
    let binding = f.daemon.binding();
    f.register(&binding, "alpha");
    let status = || {
        f.daemon
            .control("integration.hooks", json!({"project":"alpha"}))
            .unwrap()
    };
    let initial = status();
    let vendors: Vec<_> = initial["prompt_hooks"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["vendor"].as_str().unwrap())
        .collect();
    assert_eq!(
        vendors,
        precept_core::agents::AGENTS
            .iter()
            .filter(|a| a.full_events)
            .map(|a| a.name)
            .collect::<Vec<_>>()
    );
    let apply = |vendor, enabled, digest| {
        f.daemon.control("integration.hooks.apply", json!({
        "project":"alpha", "vendor":vendor, "event":"prompt", "enabled":enabled, "expected_sha256":digest
    }))
    };
    assert_eq!(apply("codex", true, Value::Null), Err(Error::Unsupported));
    let installed = apply("claude", true, Value::Null).unwrap();
    assert_eq!(installed["installed"], true);
    let cmd = installed["command"].as_str().unwrap();
    assert!(cmd.ends_with("--event prompt"));
    let settings = f.temp.path().join(".claude/settings.json");
    let mut config: Value = serde_json::from_slice(&fs::read(&settings).unwrap()).unwrap();
    let group = &mut config["hooks"]["UserPromptSubmit"][0];
    assert!(group.get("matcher").is_none());
    assert_eq!(group["hooks"][0]["command"], cmd);
    let stale = "/old/usr/bin/precept-hook --vendor claude --project alpha --event prompt";
    group["hooks"][0]["command"] = json!(stale);
    fs::write(&settings, config.to_string()).unwrap();
    let preview = f.daemon.control("integration.refresh", json!({})).unwrap();
    let entries = preview["hooks"].as_array().unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0]["event"], "prompt");
    assert_eq!(entries[0]["from"], stale);
    assert_eq!(entries[0]["to"], cmd);
    f.daemon
        .control(
            "integration.refresh.apply",
            json!({"hooks":preview["hook_files"]}),
        )
        .unwrap();
    let installed = status();
    let claude = installed["prompt_hooks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["vendor"] == "claude")
        .unwrap();
    assert_eq!(claude["current"], true);
    assert_eq!(
        apply("claude", false, claude["sha256"].clone()).unwrap()["installed"],
        false
    );
}

#[cfg(windows)]
#[test]
fn integration_reads_find_the_windows_home_without_home_var() {
    use precept_write::{Command, Expected};
    let temp = precept_test_support::Builder::new()
        .prefix("precept-nohome-")
        .tempdir()
        .unwrap();
    for name in ["alpha", "beta"] {
        fs::create_dir(temp.path().join(name)).unwrap();
    }
    precept_ipc::transport::private_dir(&temp.path().join("state"), true).unwrap();
    let db = temp.path().join("state/profile.sqlite3");
    let mut daemon = Daemon::launch_without_home(temp.path(), "run-n", Some(&db));
    daemon.ready();
    let b = daemon.binding();
    daemon
        .mutate(
            &b,
            "register-alpha",
            Command::RegisterProject {
                name: "alpha".into(),
                root: temp
                    .path()
                    .join("alpha")
                    .canonicalize()
                    .unwrap()
                    .to_str()
                    .unwrap()
                    .into(),
                expected: Expected::Absent,
            },
        )
        .unwrap();
    let mcp = daemon.control("integration.mcp", json!({})).unwrap();
    assert_eq!(mcp["available"], true);
    let hooks = daemon
        .control("integration.hooks", json!({"project":"alpha"}))
        .unwrap();
    assert_eq!(hooks["available"], true);
}

#[cfg(unix)]
#[test]
fn entries_left_by_a_moved_installation_are_previewed_and_refreshed_in_one_write() {
    let f = Fixture::created();
    let b = f.daemon.binding();
    f.register(&b, "alpha");
    // An entry written by an earlier installation whose programs are gone,
    // beside a hook of another tool that must stay as it is.
    let stale = "/old/usr/bin/precept-hook --vendor claude --project alpha --root /x --runtime-dir /x --endpoint /x --capability-file /x";
    let settings = f.temp.path().join(".claude/settings.json");
    fs::create_dir_all(settings.parent().unwrap()).unwrap();
    fs::write(
        &settings,
        json!({"theme":"dark","hooks":{"SessionStart":[
            {"hooks":[{"type":"command","command":"other-tool --start","timeout":5}]},
            {"hooks":[{"type":"command","command":stale,"timeout":10}]}]}})
        .to_string(),
    )
    .unwrap();
    let preview = f.daemon.control("integration.refresh", json!({})).unwrap();
    let hooks = preview["hooks"].as_array().unwrap();
    assert_eq!(hooks.len(), 1, "{preview}");
    assert_eq!(hooks[0]["project"], "alpha");
    assert_eq!(hooks[0]["event"], "session_start");
    assert_eq!(hooks[0]["broken"], true);
    assert_eq!(hooks[0]["from"], stale);
    let to = hooks[0]["to"].as_str().unwrap().to_owned();
    // The single-entry status says the same.
    let status = f
        .daemon
        .control("integration.hooks", json!({"project":"alpha"}))
        .unwrap();
    let claude = status["hooks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|h| h["vendor"] == "claude")
        .unwrap()
        .clone();
    assert_eq!(
        (
            claude["installed"].clone(),
            claude["current"].clone(),
            claude["broken"].clone()
        ),
        (json!(true), json!(false), json!(true))
    );
    // Agents cannot; a changed file is refused.
    let agent = f.daemon.credential("agent-alpha.cap");
    assert_eq!(
        f.daemon.call(&agent, "integration.refresh", json!({})),
        Err(Error::Unauthorized)
    );
    let files = preview["hook_files"].clone();
    assert_eq!(
        f.daemon
            .control(
                "integration.refresh.apply",
                json!({"hooks":{"claude":"0".repeat(64)}})
            )
            .err(),
        Some(Error::Conflict)
    );
    let done = f
        .daemon
        .control("integration.refresh.apply", json!({"hooks":files}))
        .unwrap();
    assert_eq!(done["updated"], 1);
    let v: Value = serde_json::from_str(&fs::read_to_string(&settings).unwrap()).unwrap();
    assert_eq!(v["theme"], "dark");
    let commands: Vec<&str> = v["hooks"]["SessionStart"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|g| g["hooks"].as_array().unwrap())
        .filter_map(|h| h["command"].as_str())
        .collect();
    assert_eq!(commands, ["other-tool --start", to.as_str()]);
    assert!(
        settings
            .with_file_name("settings.json.precept.bak")
            .exists()
    );
    let again = f.daemon.control("integration.refresh", json!({})).unwrap();
    assert!(again["hooks"].as_array().unwrap().is_empty());
}

#[test]
fn qoder_refresh_never_reuses_an_unpreviewed_user_digest_after_cleanup_conflict() {
    let f = Fixture::created();
    let b = f.daemon.binding();
    f.register(&b, "alpha");
    f.register(&b, "beta");
    let settings = f.temp.path().join(".qoder/settings.json");
    fs::create_dir_all(settings.parent().unwrap()).unwrap();
    fs::write(
        &settings,
        json!({"theme":"before","mcpServers":{"precept":{"command":"/old/precept-mcp","args":[]}}})
            .to_string(),
    )
    .unwrap();
    for project in ["alpha", "beta"] {
        let file = f
            .temp
            .path()
            .join(project)
            .join(".qoder/settings.local.json");
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(
            &file,
            json!({"mcpServers":{"precept":{"command":"/old/precept-mcp","args":[],"cwd":"/old"}}})
                .to_string(),
        )
        .unwrap();
    }
    let preview = f.daemon.control("integration.refresh", json!({})).unwrap();
    let mcp = preview["mcp"].as_array().unwrap();
    assert_eq!(mcp.len(), 4, "{preview}");
    let external = json!({"theme":"external","mcpServers":{"precept":{"command":"/old/precept-mcp","args":[]}}})
        .to_string();
    fs::write(&settings, &external).unwrap();
    let request: Vec<Value> = mcp
        .iter()
        .map(|entry| {
            json!({
                "client": entry["client"],
                "project": entry["project"],
                "sha256": entry["sha256"],
                "legacy_user_sha256": entry["legacy_user_sha256"],
            })
        })
        .collect();
    let done = f
        .daemon
        .control(
            "integration.refresh.apply",
            json!({"hooks":preview["hook_files"],"mcp":request}),
        )
        .unwrap();
    assert_eq!(done["updated"], 2);
    assert_eq!(fs::read_to_string(&settings).unwrap(), external);
    for project in ["alpha", "beta"] {
        let value: Value = serde_json::from_str(
            &fs::read_to_string(
                f.temp
                    .path()
                    .join(project)
                    .join(".qoder/settings.local.json"),
            )
            .unwrap(),
        )
        .unwrap();
        let command = value["mcpServers"]["precept"]["command"].as_str().unwrap();
        assert!(command.trim_end_matches(".exe").ends_with("precept-mcp"));
    }
}

#[test]
fn qoder_refresh_retries_pending_cleanup_for_a_current_project_entry() {
    let f = Fixture::created();
    let b = f.daemon.binding();
    f.register(&b, "alpha");
    let launch = f
        .daemon
        .control("project.mcp", json!({"name":"alpha"}))
        .unwrap();
    let project_file = f.temp.path().join("alpha/.qoder/settings.local.json");
    fs::create_dir_all(project_file.parent().unwrap()).unwrap();
    fs::write(
        &project_file,
        json!({"mcpServers":{"precept":{
            "command":launch["executable"],
            "args":launch["args"],
            "cwd":launch["cwd"]
        }}})
        .to_string(),
    )
    .unwrap();
    let settings = f.temp.path().join(".qoder/settings.json");
    fs::create_dir_all(settings.parent().unwrap()).unwrap();
    fs::write(
        &settings,
        json!({"theme":"keep","mcpServers":{"precept":{"command":"/old/precept-mcp","args":[]}}})
            .to_string(),
    )
    .unwrap();
    let preview = f.daemon.control("integration.refresh", json!({})).unwrap();
    let mcp = preview["mcp"].as_array().unwrap();
    assert_eq!(mcp.len(), 2, "{preview}");
    assert!(mcp.iter().all(|entry| entry["project"] == "alpha"));
    let request: Vec<Value> = mcp
        .iter()
        .map(|entry| {
            json!({
                "client": entry["client"],
                "project": entry["project"],
                "sha256": entry["sha256"],
                "legacy_user_sha256": entry["legacy_user_sha256"],
            })
        })
        .collect();
    let done = f
        .daemon
        .control(
            "integration.refresh.apply",
            json!({"hooks":preview["hook_files"],"mcp":request}),
        )
        .unwrap();
    assert_eq!(done["updated"], 1);
    let user: Value = serde_json::from_str(&fs::read_to_string(&settings).unwrap()).unwrap();
    assert_eq!(user["theme"], "keep");
    assert!(user["mcpServers"].get("precept").is_none());
    let again = f.daemon.control("integration.refresh", json!({})).unwrap();
    assert!(again["mcp"].as_array().unwrap().is_empty());
}

#[cfg(unix)]
#[test]
fn qoder_project_mcp_migrates_user_entries_and_refreshes_without_self_conflict() {
    let f = Fixture::created();
    let b = f.daemon.binding();
    f.register(&b, "alpha");
    let stale_hook = "/old/usr/bin/precept-hook --vendor qoder --project alpha --root /x --runtime-dir /x --endpoint /x --capability-file /x";
    let settings = f.temp.path().join(".qoder/settings.json");
    fs::create_dir_all(settings.parent().unwrap()).unwrap();
    fs::write(
        &settings,
        json!({
            "theme":"dark",
            "hooks":{"SessionStart":[
                {"hooks":[{"type":"command","command":stale_hook,"timeout":10}]}]},
            "mcpServers":{"precept":{"command":"/old/precept-mcp","args":[]}}
        })
        .to_string(),
    )
    .unwrap();
    let cn_settings = f.temp.path().join(".qoder-cn/settings.json");
    fs::create_dir_all(cn_settings.parent().unwrap()).unwrap();
    fs::write(
        &cn_settings,
        json!({"theme":"cn","mcpServers":{"precept":{"command":"/old/precept-mcp","args":[]}}})
            .to_string(),
    )
    .unwrap();
    let project_file = f.temp.path().join("alpha/.qoder/settings.local.json");
    fs::create_dir_all(project_file.parent().unwrap()).unwrap();
    fs::write(
        &project_file,
        json!({"theme":"project","mcpServers":{"precept":{"command":"/old/precept-mcp","args":[],"cwd":"/old"}}})
            .to_string(),
    )
    .unwrap();
    let preview = f.daemon.control("integration.refresh", json!({})).unwrap();
    let hooks = preview["hooks"].as_array().unwrap();
    assert_eq!(hooks.len(), 1, "{preview}");
    assert_eq!(hooks[0]["vendor"], "qoder");
    assert_eq!(hooks[0]["event"], "session_start");
    let to = hooks[0]["to"].as_str().unwrap().to_owned();
    let mcp = preview["mcp"].as_array().unwrap();
    assert_eq!(mcp.len(), 2, "{preview}");
    assert_eq!(mcp[0]["client"], "qoder");
    assert_eq!(mcp[1]["client"], "qoder_cn");
    assert_eq!(mcp[0]["project"], "alpha");
    assert_eq!(mcp[0]["file"], ".qoder/settings.local.json");
    assert_eq!(mcp[0]["sha256"], mcp[1]["sha256"]);
    assert_ne!(preview["hook_files"]["qoder"], mcp[0]["sha256"]);
    let mcp_files: Vec<Value> = mcp
        .iter()
        .map(|entry| {
            json!({
                "client": entry["client"],
                "project": entry["project"],
                "sha256": entry["sha256"],
                "legacy_user_sha256": entry["legacy_user_sha256"],
            })
        })
        .collect();
    let done = f
        .daemon
        .control(
            "integration.refresh.apply",
            json!({"hooks":preview["hook_files"],"mcp":mcp_files}),
        )
        .unwrap();
    assert_eq!(done["updated"], 2);
    let v: Value = serde_json::from_str(&fs::read_to_string(&settings).unwrap()).unwrap();
    assert_eq!(v["theme"], "dark");
    assert_eq!(
        v["hooks"]["SessionStart"][0]["hooks"][0]["command"],
        to.as_str()
    );
    assert!(v["mcpServers"].get("precept").is_none());
    let cn: Value = serde_json::from_str(&fs::read_to_string(&cn_settings).unwrap()).unwrap();
    assert_eq!(cn["theme"], "cn");
    assert!(cn["mcpServers"].get("precept").is_none());
    let project: Value = serde_json::from_str(&fs::read_to_string(&project_file).unwrap()).unwrap();
    assert_eq!(project["theme"], "project");
    assert!(
        project["mcpServers"]["precept"]["command"]
            .as_str()
            .unwrap()
            .ends_with("precept-mcp")
    );
    assert_eq!(
        project["mcpServers"]["precept"]["cwd"],
        f.temp.path().join("alpha").to_string_lossy().as_ref()
    );
    // The hook rewrite and the MCP cleanup of ~/.qoder/settings.json are one
    // write, so its backup is the file as it was before the batch.
    let backup: Value = serde_json::from_str(
        &fs::read_to_string(settings.with_file_name("settings.json.precept.bak")).unwrap(),
    )
    .unwrap();
    assert_eq!(
        backup["hooks"]["SessionStart"][0]["hooks"][0]["command"],
        stale_hook
    );
    assert_eq!(
        backup["mcpServers"]["precept"]["command"],
        "/old/precept-mcp"
    );
    // The replaced project file is kept in the daemon's private state, never
    // beside it in the checkout.
    assert!(
        !project_file
            .with_file_name("settings.local.json.precept.bak")
            .exists()
    );
    let kept: Value = serde_json::from_str(
        &fs::read_to_string(
            f.temp
                .path()
                .join("daemon-state/qoder-mcp-alpha.json.precept.bak"),
        )
        .unwrap(),
    )
    .unwrap();
    assert_eq!(kept["mcpServers"]["precept"]["cwd"], "/old");
    let again = f.daemon.control("integration.refresh", json!({})).unwrap();
    assert!(again["hooks"].as_array().unwrap().is_empty());
    assert!(again["mcp"].as_array().unwrap().is_empty());
}

#[test]
fn mcp_entry_without_agent_is_reported_outdated_and_refreshed() {
    let f = Fixture::created();
    let b = f.daemon.binding();
    f.register(&b, "alpha");
    let launch = f
        .daemon
        .control("project.mcp", json!({"name":"alpha"}))
        .unwrap();
    let exe = launch["executable"].as_str().unwrap();
    let base_args: Vec<String> = launch["args"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a.as_str().unwrap().to_owned())
        .collect();

    // Entries written by an older Precept without --agent (WorkBuddy JSON and Codex TOML).
    let wb = f.temp.path().join(".workbuddy/mcp.json");
    fs::create_dir_all(wb.parent().unwrap()).unwrap();
    fs::write(
        &wb,
        json!({"mcpServers":{"precept":{"command":exe,"args":base_args}}}).to_string(),
    )
    .unwrap();
    let codex = f.temp.path().join(".codex/config.toml");
    fs::create_dir_all(codex.parent().unwrap()).unwrap();
    let quote = |s: &str| toml::Value::String(s.to_owned()).to_string();
    let toml_args: Vec<String> = base_args.iter().map(|a| quote(a)).collect();
    fs::write(
        &codex,
        format!(
            "[mcp_servers.\"precept\"]\ncommand = {}\nargs = [{}]\n",
            quote(exe),
            toml_args.join(", ")
        ),
    )
    .unwrap();

    let status = f
        .daemon
        .control("integration.mcp", json!({"project":"alpha"}))
        .unwrap();
    for client in ["codex", "workbuddy"] {
        let entry = status["clients"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["client"] == client)
            .unwrap();
        assert_eq!(entry["installed"], true, "{client}");
        assert_eq!(entry["current"], false, "{client}");
        assert_eq!(entry["broken"], false, "{client}");
    }

    let preview = f.daemon.control("integration.refresh", json!({})).unwrap();
    let mcp = preview["mcp"].as_array().unwrap();
    assert_eq!(mcp.len(), 2, "{preview}");
    let clients: Vec<&str> = mcp.iter().map(|e| e["client"].as_str().unwrap()).collect();
    assert_eq!(clients, ["codex", "workbuddy"]);

    let request: Vec<Value> = mcp
        .iter()
        .map(|entry| {
            json!({
                "client": entry["client"],
                "project": entry["project"],
                "sha256": entry["sha256"],
            })
        })
        .collect();
    let done = f
        .daemon
        .control(
            "integration.refresh.apply",
            json!({"hooks":preview["hook_files"],"mcp":request}),
        )
        .unwrap();
    assert_eq!(done["updated"], 2);

    let wb_after: Value = serde_json::from_str(&fs::read_to_string(&wb).unwrap()).unwrap();
    assert!(
        wb_after["mcpServers"]["precept"]["args"]
            .as_array()
            .unwrap()
            .ends_with(&[json!("--agent"), json!("workbuddy")])
    );
    let codex_after: toml::Table = toml::from_str(&fs::read_to_string(&codex).unwrap()).unwrap();
    let codex_args: Vec<&str> = codex_after["mcp_servers"]["precept"]["args"]
        .as_array()
        .unwrap()
        .iter()
        .map(|a| a.as_str().unwrap())
        .collect();
    assert!(codex_args.ends_with(&["--agent", "codex"]));

    let again = f.daemon.control("integration.refresh", json!({})).unwrap();
    assert!(again["mcp"].as_array().unwrap().is_empty());
}
