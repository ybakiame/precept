//! `precept-hook` against a real daemon: the session-start briefing in each
//! harness's shape, the compaction variant, the activity entry, and fail-open
//! on a refused credential.
#[allow(dead_code)] // Shared harness; this suite uses part of it.
mod support;
use precept_core::operator::{Channel, Origin};
use precept_ipc::Location;
use precept_write::{Command, Expected, Scope};
use serde_json::{Value, json};
use std::io::Write;
use std::process::{Command as Process, Stdio};
use support::*;

fn hook(f: &Fixture, vendor: &str, cap: &std::path::Path, stdin: &str) -> (bool, String, String) {
    hook_event(f, vendor, cap, stdin, None)
}

fn hook_event(
    f: &Fixture,
    vendor: &str,
    cap: &std::path::Path,
    stdin: &str,
    event: Option<&str>,
) -> (bool, String, String) {
    run_hook(hook_command(&f.daemon.location, vendor, cap, event), stdin)
}

fn hook_command(
    location: &Location,
    vendor: &str,
    cap: &std::path::Path,
    event: Option<&str>,
) -> Process {
    let mut cmd = Process::new(exe("precept-hook"));
    cmd.arg("--runtime-dir")
        .arg(&location.runtime_dir)
        .arg("--endpoint")
        .arg(&location.endpoint)
        .args(["--project", "alpha", "--vendor"])
        // `vendor` may carry more arguments ("claude --client qoder").
        .args(vendor.split_whitespace())
        .arg("--capability-file")
        .arg(cap);
    if let Some(event) = event {
        cmd.args(["--event", event]);
    }
    cmd
}

fn run_hook(mut cmd: Process, stdin: &str) -> (bool, String, String) {
    let mut child = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(stdin.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    (
        out.status.success(),
        String::from_utf8(out.stdout).unwrap(),
        String::from_utf8(out.stderr).unwrap(),
    )
}

#[test]
fn prompt_correction_matches_locally_and_sends_only_a_title_index_read() {
    use precept_ipc::{
        Client, Request, Response, RuntimeLease, accept_handshake, read_frame, transport,
        write_frame,
    };
    use std::time::Duration;

    let f = Fixture::created();
    let binding = f.daemon.binding();
    f.register(&binding, "alpha");
    f.daemon
        .control("project.propose", json!({"name":"alpha","enabled":true}))
        .unwrap();
    let cap = f.daemon.location.credential_path(Some("alpha")).unwrap();
    let agent = f.daemon.credential("agent-alpha.cap");
    let add = |kind, title| {
        f.daemon
            .call(
                &agent,
                "memory.remember",
                json!({
                    "kind":kind,"title":title,"body":"Synthetic body omitted from the index."
                }),
            )
            .unwrap()["entry"]["id"]
            .clone()
    };
    let best = add("caution", "Compiler cache");
    add("lesson", "Compiler flags");
    add("attempt", "Compiler checks");
    add("lesson", "Compiler artifacts");
    let disputed = add("caution", "Compiler cache behavior");
    f.daemon
        .call(
            &agent,
            "memory.dispute",
            json!({"id":disputed,"revision":1,"reason":"Synthetic disagreement."}),
        )
        .unwrap();
    // The hook's index remains available after note writes are switched off.
    f.daemon
        .control("project.propose", json!({"name":"alpha","enabled":false}))
        .unwrap();
    let root = f.temp.path().join("alpha");
    let marker = "fixtureprompt987543";
    let correction = format!("Actually, the compiler cache works. {marker}");
    let run = |vendor, cwd, prompt| {
        let mut cmd = hook_command(&f.daemon.location, vendor, &cap, Some("prompt"));
        cmd.arg("--root").arg(&root);
        run_hook(cmd, &json!({"cwd":cwd,"prompt":prompt}).to_string())
    };
    let log = || {
        f.daemon
            .control("activity.list", json!({"project":"alpha"}))
            .unwrap()
    };
    let before = log()["events"].as_array().unwrap().len();
    for (vendor, cwd, prompt) in [
        ("claude", root.as_path(), marker),
        ("claude", f.temp.path(), correction.as_str()),
        ("codex", root.as_path(), correction.as_str()),
    ] {
        let (ok, stdout, stderr) = run(vendor, cwd, prompt);
        assert!(ok && stdout.is_empty() && stderr.is_empty());
    }
    assert_eq!(log()["events"].as_array().unwrap().len(), before);

    // Relay the hook's complete request stream to the real daemon after checking it.
    let proxy_dir = f.temp.path().join("prompt-proxy");
    let proxy = Location {
        endpoint: if cfg!(windows) {
            format!("{}-prompt", f.daemon.location.endpoint)
        } else {
            proxy_dir.join("prompt.sock").to_string_lossy().into_owned()
        },
        runtime_dir: proxy_dir,
    };
    let mut proxy_lease = RuntimeLease::acquire(&proxy).unwrap();
    let proxy_agent = proxy_lease.issue_agent("alpha").unwrap();
    let proxy_cap = proxy.credential_path(Some("alpha")).unwrap();
    f.daemon.runtime.block_on(async {
        let mut listener = transport::Listener::bind(&proxy).await.unwrap();
        let mut cmd = hook_command(&proxy, "claude", &proxy_cap, Some("prompt"));
        cmd.arg("--root").arg(&root);
        let input = json!({"cwd":root,"prompt":correction,"session_id":marker}).to_string();
        let hook = tokio::task::spawn_blocking(move || run_hook(cmd, &input));
        let mut stream = tokio::time::timeout(Duration::from_secs(4), listener.accept())
            .await
            .unwrap()
            .unwrap();
        accept_handshake(&mut stream, std::slice::from_ref(&proxy_agent))
            .await
            .unwrap();
        let mut daemon = Client::connect(&f.daemon.location, &agent).await.unwrap();
        // First the checkout of the session folder (a path, never the prompt).
        let frame = read_frame(&mut stream).await.unwrap();
        assert!(!frame.to_string().contains(marker));
        let request: Request = serde_json::from_value(frame).unwrap();
        assert_eq!(request.method, "project.worktree");
        let checkout = daemon
            .request(&request.method, request.params)
            .await
            .unwrap();
        write_frame(&mut stream, &Response::ok(request.id, checkout))
            .await
            .unwrap();
        // Then the title index; the prompt is matched locally.
        let frame = read_frame(&mut stream).await.unwrap();
        assert!(!frame.to_string().contains(marker));
        let request: Request = serde_json::from_value(frame).unwrap();
        assert_eq!(request.method, "memory.index");
        assert_eq!(request.params, json!({"client":"claude-code hook"}));
        let index = daemon
            .request(&request.method, request.params)
            .await
            .unwrap();
        let entries = index["entries"].as_array().unwrap();
        assert_eq!(entries.len(), 4);
        assert!(entries.iter().all(|e| e.as_object().unwrap().len() == 3));
        write_frame(&mut stream, &Response::ok(request.id, index))
            .await
            .unwrap();
        let (ok, stdout, stderr) = hook.await.unwrap();
        assert!(ok && stderr.is_empty() && !stdout.contains(marker));
        assert_eq!(
            read_frame(&mut stream).await,
            Err(precept_ipc::Error::InvalidRequest)
        );
        let out: Value = serde_json::from_str(&stdout).unwrap();
        assert_eq!(
            out["hookSpecificOutput"]["hookEventName"],
            "UserPromptSubmit"
        );
        let text = out["hookSpecificOutput"]["additionalContext"]
            .as_str()
            .unwrap();
        assert!(
            text.contains("developer may be correcting")
                && text.contains("`replaces`")
                && text.contains("`dispute`")
        );
        assert!(text.contains(best.as_str().unwrap()));
        assert!(!text.contains("Compiler cache behavior") && !text.contains("Synthetic body"));
        assert_eq!(
            text.lines().filter(|line| line.starts_with("- ")).count(),
            3
        );
    });
    let activity = log();
    assert_eq!(activity["events"].as_array().unwrap().len(), before + 1);
    assert!(!activity.to_string().contains(marker));
    for file in ["evidence-alpha.jsonl", "memory-alpha.json"] {
        let text = std::fs::read_to_string(f.temp.path().join("daemon-state").join(file)).unwrap();
        assert!(!text.contains(marker));
    }
    let all = f
        .daemon
        .control("memories.list", json!({"project":"alpha"}))
        .unwrap();
    assert!(
        all["entries"]
            .as_array()
            .unwrap()
            .iter()
            .all(|entry| entry["recalls"] == 0)
    );
}

#[test]
fn session_start_briefing_reaches_each_harness_shape_and_fails_open() {
    let f = Fixture::created();
    let b = f.daemon.binding();
    f.register(&b, "alpha");
    let receipt = f
        .daemon
        .mutate(
            &b,
            "hook-suggest",
            Command::SuggestPreference {
                rule: Default::default(),
                scope: Scope::Global,
                key: "commit-style".into(),
                value: "Conventional commits, imperative mood.".into(),
                tags: vec!["git".into()],
                origin: Origin::Operator,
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
        .control(
            "profile.preferences.get",
            json!({"scope":Scope::Global,"id":id}),
        )
        .unwrap();
    f.daemon
        .mutate(
            &b,
            "hook-confirm",
            Command::ConfirmPreference {
                id,
                scope: Scope::Global,
                proposal_digest: preview["record"]["proposal_digest"]
                    .as_str()
                    .unwrap()
                    .into(),
                channel: Channel::Desktop,
                expected: Expected::Revision(1),
                note: None,
            },
        )
        .unwrap();
    let cap = f.daemon.location.runtime_dir.join("agent-alpha.cap");

    let (ok, out, _) = hook(&f, "claude", &cap, r#"{"source":"startup"}"#);
    assert!(ok);
    let v: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["hookSpecificOutput"]["hookEventName"], "SessionStart");
    let text = v["hookSpecificOutput"]["additionalContext"]
        .as_str()
        .unwrap();
    assert!(text.contains("# Precept: context for alpha"));
    assert!(text.contains("### commit-style"));
    assert!(text.contains("Conventional commits"));
    assert!(!text.contains("compacted"));

    let (ok, out, _) = hook(&f, "codex", &cap, r#"{"source":"compact"}"#);
    assert!(ok);
    let v: Value = serde_json::from_str(&out).unwrap();
    assert!(
        v["hookSpecificOutput"]["additionalContext"]
            .as_str()
            .unwrap()
            .contains("was compacted")
    );

    let (ok, out, _) = hook(&f, "kimi", &cap, r#"{"source":"startup"}"#);
    assert!(ok);
    let v: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["hookSpecificOutput"]["hookEventName"], "SessionStart");
    assert!(
        v["hookSpecificOutput"]["additionalContext"]
            .as_str()
            .unwrap()
            .contains("# Precept: context for alpha")
    );

    // A harness that reads Claude Code's shape names itself with --client.
    let (ok, out, _) = hook(
        &f,
        "claude --client cursor",
        &cap,
        r#"{"source":"startup"}"#,
    );
    assert!(ok);
    let v: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["hookSpecificOutput"]["hookEventName"], "SessionStart");
    assert!(
        v["hookSpecificOutput"]["additionalContext"]
            .as_str()
            .unwrap()
            .contains("# Precept")
    );

    // Qoder, Qoder CN, WorkBuddy, WorkBuddy AI and CodeBuddy read Claude
    // Code's shape under their own vendor.
    for vendor in [
        "qoder",
        "qoder_cn",
        "workbuddy",
        "workbuddy_ai",
        "codebuddy",
    ] {
        let (ok, out, _) = hook(&f, vendor, &cap, r#"{"source":"startup"}"#);
        assert!(ok, "{vendor}");
        let v: Value = serde_json::from_str(&out).unwrap();
        assert_eq!(v["hookSpecificOutput"]["hookEventName"], "SessionStart");
        assert!(
            v["hookSpecificOutput"]["additionalContext"]
                .as_str()
                .unwrap()
                .contains("# Precept: context for alpha"),
            "{vendor}"
        );
    }

    // Antigravity: injectSteps + systemMessage, scoped via workspacePaths.
    let root = f.temp.path().join("alpha");
    let ag_stdin = json!({"workspacePaths":[root], "conversationId":"ag-conv-1"});
    let (ok, out, _) = hook(&f, "antigravity", &cap, &ag_stdin.to_string());
    assert!(ok);
    let v: Value = serde_json::from_str(&out).unwrap();
    assert!(
        v["injectSteps"][0]["systemMessage"]["systemMessage"]
            .as_str()
            .unwrap()
            .contains("# Precept: context for alpha")
    );

    // The daemon's activity names each hook.
    let events = f
        .daemon
        .control("activity.list", json!({"project":"alpha"}))
        .unwrap()["events"]
        .clone();
    let clients: Vec<&str> = events
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|e| e["client"].as_str())
        .collect();
    assert_eq!(
        clients,
        [
            "antigravity hook",
            "codebuddy hook",
            "workbuddy_ai hook",
            "workbuddy hook",
            "qoder_cn hook",
            "qoder hook",
            "cursor hook",
            "kimi hook",
            "codex hook",
            "claude-code hook"
        ]
    );

    // Unshared project: no briefing, exit 0, one stderr line, nothing on stdout.
    f.daemon
        .control("project.agents", json!({"name":"alpha","enabled":false}))
        .unwrap();
    let (ok, out, err) = hook(&f, "claude", &cap, "{}");
    assert!(ok, "fail-open");
    assert!(out.is_empty());
    assert!(err.starts_with("precept-hook: no briefing"));
    assert!(!err.contains("Conventional"));
}

#[test]
fn pre_compact_reminds_the_agent_to_keep_its_work_session_current() {
    let f = Fixture::created();
    let b = f.daemon.binding();
    f.register(&b, "alpha");
    f.daemon
        .control("project.propose", json!({"name":"alpha","enabled":true}))
        .unwrap();
    let agent = f.daemon.credential("agent-alpha.cap");
    let session = f
        .daemon
        .call(&agent, "session.start", json!({"goal":"Ship it"}))
        .unwrap();
    let id = session["id"].as_str().unwrap();
    let cap = f.daemon.location.runtime_dir.join("agent-alpha.cap");
    let stdin = r#"{"hook_event_name":"PreCompact","trigger":"auto"}"#;
    let (ok, out, _) = hook_event(&f, "claude", &cap, stdin, Some("pre-compact"));
    assert!(ok);
    let v: Value = serde_json::from_str(&out).unwrap();
    assert_eq!(v["hookSpecificOutput"]["hookEventName"], "PreCompact");
    let text = v["hookSpecificOutput"]["additionalContext"]
        .as_str()
        .unwrap();
    assert!(text.contains(id) && text.contains("expected_rev"), "{text}");
    assert!(text.contains("get_effective_context"));
    // Precept does not install a compaction reminder for Codex or Kimi.
    for vendor in ["codex", "kimi"] {
        let (ok, out, _) = hook_event(&f, vendor, &cap, stdin, Some("pre-compact"));
        assert!(ok);
        assert!(out.is_empty());
        assert_eq!(
            f.daemon.control(
                "integration.hooks.apply",
                json!({"project":"alpha","vendor":vendor,"event":"pre_compact","enabled":true,
                    "expected_sha256":null}),
            ),
            Err(precept_ipc::Error::Unsupported)
        );
    }
    let on = f
        .daemon
        .control(
            "integration.hooks.apply",
            json!({"project":"alpha","vendor":"claude","event":"pre_compact","enabled":true,
                "expected_sha256":null}),
        )
        .unwrap();
    assert_eq!(on["installed"], true);
    assert!(
        on["command"]
            .as_str()
            .unwrap()
            .ends_with("--event pre-compact")
    );
    let status = f
        .daemon
        .control("integration.hooks", json!({"project":"alpha"}))
        .unwrap();
    // Every Claude-shaped harness offers the event; only Claude's is on.
    let compact = status["compact_hooks"].as_array().unwrap();
    assert_eq!(compact.len(), 6);
    let installed: Vec<&str> = compact
        .iter()
        .filter(|h| h["installed"] == true)
        .filter_map(|h| h["vendor"].as_str())
        .collect();
    assert_eq!(installed, ["claude"]);
}

#[test]
fn session_end_reminds_once_without_writing_and_only_where_supported() {
    let f = Fixture::created();
    let b = f.daemon.binding();
    f.register(&b, "alpha");
    f.daemon
        .control("project.propose", json!({"name":"alpha","enabled":true}))
        .unwrap();
    let cap = f.daemon.location.runtime_dir.join("agent-alpha.cap");
    let agent = f.daemon.credential("agent-alpha.cap");
    let session = f
        .daemon
        .call(
            &agent,
            "session.start",
            json!({"goal":"Finish before stopping","conversation":"stop-conv"}),
        )
        .unwrap();
    let id = session["id"].as_str().unwrap();
    let input = json!({"session_id":"stop-conv","stop_hook_active":false}).to_string();

    // A session kept current is never interrupted.
    let (ok, stdout, stderr) = hook_event(&f, "claude", &cap, &input, Some("session-end"));
    assert!(
        ok && stdout.is_empty() && stderr.is_empty(),
        "fresh: {stdout}{stderr}"
    );
    // Left an hour without an update, it earns the reminder.
    let path = f.temp.path().join("daemon-state/sessions-alpha.json");
    let mut stored: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let hour_ago = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
        - 60 * 60 * 1000;
    stored["sessions"][0]["updated_ms"] = json!(hour_ago);
    std::fs::write(&path, serde_json::to_vec(&stored).unwrap()).unwrap();

    for vendor in ["claude", "codex", "antigravity"] {
        let (ok, stdout, stderr) = hook_event(&f, vendor, &cap, &input, Some("session-end"));
        assert!(ok && stderr.is_empty(), "{vendor}: {stderr}");
        let out: Value = serde_json::from_str(&stdout).unwrap();
        let expected = if vendor == "antigravity" {
            "continue"
        } else {
            "block"
        };
        assert_eq!(out["decision"], expected, "{vendor}");
        let reason = out["reason"].as_str().unwrap();
        assert!(
            reason.contains(id) && reason.contains("expected_rev=1"),
            "{vendor}: {reason}"
        );
    }
    for vendor in ["kimi", "qoder", "qoder_cn", "codebuddy"] {
        let (ok, stdout, stderr) = hook_event(&f, vendor, &cap, &input, Some("session-end"));
        assert!(!ok && stdout.is_empty(), "{vendor}: {stdout}");
        assert!(
            stderr.contains(id) && stderr.contains("close_session"),
            "{vendor}: {stderr}"
        );
    }
    for vendor in ["workbuddy", "workbuddy_ai"] {
        let (ok, stdout, stderr) = hook_event(&f, vendor, &cap, &input, Some("session-end"));
        assert!(ok && stdout.is_empty() && stderr.is_empty(), "{vendor}");
    }
    let continued = json!({"session_id":"stop-conv","stop_hook_active":true}).to_string();
    let (ok, stdout, stderr) = hook_event(&f, "claude", &cap, &continued, Some("session-end"));
    assert!(ok && stdout.is_empty() && stderr.is_empty());
    assert_eq!(
        f.daemon
            .call(&agent, "session.get", json!({"id":id}))
            .unwrap()["rev"],
        1,
        "the hook only reads"
    );

    f.daemon
        .call(
            &agent,
            "session.close",
            json!({"id":id,"expected_rev":1,"outcome":"handover","carry_open_items":true}),
        )
        .unwrap();
    let (ok, stdout, stderr) = hook_event(&f, "claude", &cap, &input, Some("session-end"));
    assert!(ok && stdout.is_empty() && stderr.is_empty());
}
