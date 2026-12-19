//! Agent activity: real daemon, real `precept-mcp`, real operator read. The log
//! names the MCP client, counts what it read and never carries values.
#[allow(dead_code)]
#[path = "support/mcp.rs"]
mod mcp;
#[allow(dead_code)]
mod support;
use mcp::Mcp;
use precept_core::operator::{Channel, Origin};
use precept_ipc::{Credential, Error};
use precept_write::{Command, Expected, Scope};
use serde_json::{Value, json};
use std::process::Command as Process;
use support::*;

const SECRET: &str = "ACTIVITY_PRIVATE_VALUE";

fn events(f: &Fixture, params: Value) -> Vec<Value> {
    f.daemon.control("activity.list", params).unwrap()["events"]
        .as_array()
        .unwrap()
        .clone()
}

#[test]
fn mcp_starts_reads_and_refusals_are_logged_by_count_for_the_operator_only() {
    let f = Fixture::created();
    let b = f.daemon.binding();
    f.register(&b, "alpha");
    f.register(&b, "beta");
    let receipt = f
        .daemon
        .mutate(
            &b,
            "activity-suggest",
            Command::SuggestPreference {
                rule: Default::default(),
                scope: Scope::Global,
                key: "style".into(),
                value: SECRET.into(),
                tags: vec!["style".into()],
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
            "activity-confirm",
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
    // Nothing yet: an empty log, with the daemon's start time.
    let empty = f.daemon.control("activity.list", json!({})).unwrap();
    assert_eq!(empty["events"], json!([]));
    assert!(empty["daemon_started_ms"].as_u64().unwrap() > 0);

    // A client that initializes the classic way names itself.
    let mut mcp = Mcp::start(&f.daemon, "alpha");
    let init = mcp
        .send(
            json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{
            "protocolVersion":"2025-11-25","capabilities":{},
            "clientInfo":{"name":"synthetic-client\n","version":"9.1"}}}),
        )
        .unwrap();
    assert!(init["result"].is_object());
    mcp.send(json!({"jsonrpc":"2.0","method":"notifications/initialized"}));
    let reply = mcp
        .send(
            json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{
            "name":"get_effective_context","arguments":{}}}),
        )
        .unwrap();
    assert_eq!(reply["result"]["isError"], false);
    drop(mcp);

    // A stale credential is refused at the handshake and logged without a project.
    // Events of one millisecond have no knowable order (the list sorts by
    // time); let the refusal land in a later one.
    std::thread::sleep(std::time::Duration::from_millis(5));
    let stale: Credential = {
        let mut c = serde_json::to_value(f.daemon.credential("agent-beta.cap")).unwrap();
        c["token"] = match &c["token"] {
            Value::String(s) => json!("0".repeat(s.len())),
            Value::Array(a) => json!(vec![0; a.len()]),
            other => panic!("unexpected token shape {other}"),
        };
        serde_json::from_value(c).unwrap()
    };
    assert!(f.daemon.client(&stale).is_err());

    let alpha = events(&f, json!({"project":"alpha"}));
    let kinds: Vec<&str> = alpha.iter().map(|e| e["kind"].as_str().unwrap()).collect();
    assert_eq!(kinds, ["refused", "context", "started"]);
    assert_eq!(alpha[0]["project"], Value::Null);
    assert_eq!(alpha[0]["outcome"], "Unauthorized");
    let context = &alpha[1];
    assert_eq!(context["client"], "synthetic-client 9.1");
    assert_eq!(context["via"], "mcp");
    assert_eq!(context["outcome"], "ok");
    assert_eq!(context["counts"]["preferences"], 1);
    assert_eq!(context["counts"]["contract_status"], "not_configured");
    // "started" is recorded once the client has named itself.
    assert_eq!(alpha[2]["client"], "synthetic-client 9.1");
    assert_eq!(alpha[2]["binding_source"], "cwd");
    assert!(events(&f, json!({"project":"beta"})).len() == 1);
    let all = f.daemon.control("activity.list", json!({})).unwrap();
    let text = all.to_string();
    assert!(!text.contains(SECRET) && !text.contains("missing-task"));
    assert!(!text.contains(f.temp.path().to_str().unwrap()));
    let before = alpha[1]["id"].as_u64().unwrap();
    let older = events(&f, json!({"project":"alpha","before":before}));
    assert_eq!(older.len(), 1);

    // Agents cannot read the log; malformed reads are refused.
    let agent = f.daemon.credential("agent-alpha.cap");
    assert_eq!(
        f.daemon.call(&agent, "activity.list", json!({})),
        Err(Error::Unauthorized)
    );
    for bad in [json!({"project":"../x"}), json!({"limit":5})] {
        assert_eq!(
            f.daemon.control("activity.list", bad),
            Err(Error::InvalidRequest)
        );
    }
}

#[test]
fn evidence_names_the_release_and_the_commit_it_happened_on() {
    let f = Fixture::created();
    let b = f.daemon.binding();
    let root = f.temp.path().join("alpha");
    let git = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .arg("-C")
            .arg(&root)
            .args([
                "-c",
                "user.name=Synthetic",
                "-c",
                "user.email=synthetic@example.invalid",
            ])
            .args([
                "-c",
                "commit.gpgsign=false",
                "-c",
                "init.defaultBranch=main",
            ])
            .args(args)
            .output()
            .expect("git is installed");
        assert!(out.status.success(), "git {args:?}");
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    };
    git(&["init", "-q"]);
    git(&["add", "AGENTS.md"]);
    git(&["commit", "-q", "-m", "synthetic"]);
    git(&["pack-refs", "--all"]);
    f.register(&b, "alpha");
    let agent = f.daemon.credential("agent-alpha.cap");
    let stamp_of_last_read = || {
        f.daemon.call(&agent, "context.get", json!({})).unwrap();
        events(&f, json!({"project":"alpha"}))
            .into_iter()
            .find(|e| e["kind"] == "context")
            .unwrap()["stamp"]
            .clone()
    };
    // Packed refs: read from packed-refs, not by running Git.
    let head = git(&["rev-parse", "HEAD"]);
    let stamp = stamp_of_last_read();
    assert_eq!(stamp["release"], env!("CARGO_PKG_VERSION"));
    assert_eq!(stamp["head"], head.as_str());
    // A new commit (a loose ref) is what the next event names.
    std::fs::write(root.join("AGENTS.md"), "Synthetic contract, revised.\n").unwrap();
    git(&["commit", "-q", "-am", "revise"]);
    let next = git(&["rev-parse", "HEAD"]);
    assert_ne!(next, head);
    assert_eq!(stamp_of_last_read()["head"], next.as_str());
}

#[test]
fn mcp_binding_sources_cover_config_and_cwd_without_paths() {
    let f = Fixture::created();
    let b = f.daemon.binding();
    f.register(&b, "alpha");

    let mut configured = Mcp::start_config(&f.daemon, "alpha");
    configured.context(json!({}));
    drop(configured);
    let alpha = events(&f, json!({"project":"alpha"}));
    let started = alpha
        .iter()
        .find(|event| event["kind"] == "started")
        .unwrap();
    assert_eq!(started["binding_source"], "config");

    {
        use std::io::{BufRead, BufReader, Write};
        use std::process::Stdio;
        let mut child = std::process::Command::new(exe("precept-mcp"))
            .arg("--runtime-dir")
            .arg(&f.daemon.location.runtime_dir)
            .arg("--endpoint")
            .arg(&f.daemon.location.endpoint)
            .current_dir(f.temp.path().join("alpha"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let mut input = child.stdin.take().unwrap();
        let mut output = BufReader::new(child.stdout.take().unwrap());
        let mut next = || {
            let mut line = String::new();
            BufRead::read_line(&mut output, &mut line).unwrap();
            serde_json::from_str::<Value>(&line).unwrap()
        };
        writeln!(
            input,
            "{}",
            json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{
                "protocolVersion":"2025-11-25","capabilities":{"roots":{"listChanged":true}},
                "clientInfo":{"name":"claude-code","version":"2.1"}
            }})
        )
        .unwrap();
        next();
        writeln!(
            input,
            "{}",
            json!({"jsonrpc":"2.0","method":"notifications/initialized"})
        )
        .unwrap();
        writeln!(input, "{}", json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"get_effective_context","arguments":{}}})).unwrap();
        assert_eq!(next()["id"], 2);
        drop(input);
        let _ = child.wait();
    }

    let alpha = events(&f, json!({"project":"alpha"}));
    let started: Vec<&Value> = alpha
        .iter()
        .filter(|event| event["kind"] == "started")
        .collect();
    assert_eq!(started.len(), 2);
    assert_eq!(started[0]["binding_source"], "cwd");
    assert!(
        started
            .iter()
            .any(|event| event["binding_source"] == "config")
    );
    let serialized = serde_json::to_string(&alpha).unwrap();
    assert!(!serialized.contains(f.temp.path().to_str().unwrap()));
    assert!(
        alpha
            .iter()
            .all(|event| { event["kind"] == "started" || event["binding_source"].is_null() })
    );
}

#[test]
fn project_capabilities_and_tools_list_follow_the_grant_without_activity() {
    let f = Fixture::created();
    let binding = f.daemon.binding();
    f.register(&binding, "alpha");
    let agent = f.daemon.credential("agent-alpha.cap");
    assert_eq!(
        f.daemon
            .call(&agent, "project.capabilities", json!({}))
            .unwrap(),
        json!({"propose":false})
    );
    assert_eq!(
        f.daemon.control("project.capabilities", json!({})),
        Err(Error::Unauthorized)
    );
    assert_eq!(
        f.daemon
            .call(&agent, "project.capabilities", json!({"project":"alpha"})),
        Err(Error::InvalidRequest)
    );

    let mut mcp = Mcp::start(&f.daemon, "alpha");
    let off = mcp.request("tools/list", json!({}));
    let off_tools = off["result"]["tools"].as_array().unwrap();
    let off_names: Vec<&str> = off_tools
        .iter()
        .map(|tool| tool["name"].as_str().unwrap())
        .collect();
    assert_eq!(off_names, ["get_effective_context", "explain_rule",]);

    f.daemon
        .control("project.propose", json!({"name":"alpha","enabled":true}))
        .unwrap();
    assert_eq!(
        f.daemon
            .call(&agent, "project.capabilities", json!({}))
            .unwrap(),
        json!({"propose":true})
    );
    let on = mcp.request("tools/list", json!({}));
    let on_tools = on["result"]["tools"].as_array().unwrap();
    assert_eq!(on_tools.len(), 12);
    assert_eq!(
        mcp.request("prompts/list", json!({}))["result"]["prompts"][0]["name"],
        "tidy-memory"
    );
    f.daemon
        .control("project.propose", json!({"name":"alpha","enabled":false}))
        .unwrap();
    assert_eq!(
        mcp.request("tools/list", json!({}))["result"],
        off["result"]
    );
    assert_eq!(
        mcp.request("prompts/list", json!({}))["result"]["prompts"],
        json!([])
    );
    let off_bytes = serde_json::to_vec(&off["result"]["tools"]).unwrap().len();
    let on_bytes = serde_json::to_vec(&on["result"]["tools"]).unwrap().len();
    assert!(
        off_bytes * 2 < on_bytes,
        "read-only tools/list is {off_bytes} bytes; full list is {on_bytes} bytes"
    );
    assert!(events(&f, json!({"project":"alpha"})).is_empty());
}

#[test]
fn activity_stats_aggregates_real_delivery_workloads_usage_and_cli_json() {
    let f = Fixture::created();
    let binding = f.daemon.binding();
    f.register(&binding, "alpha");
    f.daemon
        .control("project.propose", json!({"name":"alpha","enabled":true}))
        .unwrap();
    for (operation, key, language) in [
        ("stats-standing", "standing-rule", None),
        ("stats-rust", "rust-rule", Some("rust")),
        ("stats-python", "python-rule", Some("python")),
    ] {
        let mut rule = precept_core::operator::RuleOptions::default();
        rule.applies_to.languages = language.into_iter().map(str::to_owned).collect();
        f.daemon
            .mutate(
                &binding,
                operation,
                Command::AuthorPreference {
                    scope: Scope::Global,
                    key: key.into(),
                    value: "synthetic preference body".into(),
                    tags: vec!["test".into()],
                    rule,
                    channel: Channel::Cli,
                    note: None,
                },
            )
            .unwrap();
    }
    let agent = f.daemon.credential("agent-alpha.cap");
    let call = |method: &str, params: Value| f.daemon.call(&agent, method, params);
    call(
        "context.get",
        json!({"selector":{"language":"rust"},"client":"client-a"}),
    )
    .unwrap();

    let short = call(
        "session.start",
        json!({"goal":"Short delivery","client":"client-a","constraints":["do not push"],
            "include_context":true,"selector":{"language":"rust"}}),
    )
    .unwrap();
    let short_task = short["task_id"].as_str().unwrap().to_owned();
    call(
        "session.close",
        json!({"id":short["id"],"expected_rev":1,"client":"client-a",
            "claims":[{"check":"delivery","status":"PASS"}],
            "client_usage":{"model":"synthetic-model","input_tokens":120,
                "cached_input_tokens":20,"output_tokens":30,"cost_usd_micros":42,
                "source":"claude_otel","cost_estimated":true}}),
    )
    .unwrap();

    let relay_first = call(
        "session.start",
        json!({"goal":"Relay delivery","client":"client-a","constraints":["keep scope"]}),
    )
    .unwrap();
    let relay_task = relay_first["task_id"].as_str().unwrap().to_owned();
    assert_ne!(relay_task, short_task);
    call(
        "session.close",
        json!({"id":relay_first["id"],"expected_rev":1,"outcome":"handover",
            "client":"client-a","client_usage":{"input_tokens":10,"output_tokens":5}}),
    )
    .unwrap();
    let relay_second = call(
        "session.start",
        json!({"task_id":relay_task,"client":"client-b"}),
    )
    .unwrap();
    call(
        "session.close",
        json!({"id":relay_second["id"],"expected_rev":1,"client":"client-b",
            "claims":[{"check":"relay","status":"PASS"}],
            "client_usage":{"input_tokens":20,"cached_input_tokens":4,
                "output_tokens":8,"cost_usd_micros":7}}),
    )
    .unwrap();
    call("memory.recall", json!({"query":"none","client":"client-a"})).unwrap();
    assert_eq!(
        call("session.get", json!({"id":"missing","client":"client-a"})),
        Err(Error::NotFound)
    );
    assert_eq!(
        call("activity.stats", json!({"project":"alpha"})),
        Err(Error::Unauthorized)
    );

    let stats = f
        .daemon
        .control("activity.stats", json!({"project":"alpha"}))
        .unwrap();
    assert_eq!(stats["project"], "alpha");
    assert!(stats["since_ms"].is_null());
    let d = &stats["diagnostics"];
    assert_eq!(d["contexts"], 2);
    assert_eq!(d["scoped"], 2);
    assert!(d["preferences_bytes"].as_u64().unwrap() > 0);
    assert!(d["context_bytes"].as_u64().unwrap() > d["preferences_bytes"].as_u64().unwrap());
    assert_eq!(d["phases"]["save"]["samples"], 3);
    assert_eq!(d["phases"]["attach"]["samples"], 3);
    assert!(!d.to_string().contains("rust"));
    let health = f.daemon.control("daemon.health", json!({})).unwrap();
    let build = precept_core::build_identity::Build::current();
    assert_eq!(health["build"], serde_json::to_value(&build).unwrap());
    assert_eq!(stats["by_build"][build.label()]["calls"], 9);
    assert_eq!(stats["totals"]["calls"], 9);
    assert_eq!(stats["totals"]["ok"], 8);
    assert_eq!(stats["totals"]["errors"], 1);
    assert_eq!(stats["totals"]["error_rate_bps"], 1111);
    assert_eq!(stats["totals"]["rules_full"], 4);
    assert_eq!(stats["totals"]["rules_omitted"], 2);
    assert!(stats["totals"]["response_bytes"].as_u64().unwrap() > 0);
    assert!(stats["totals"]["request_bytes"].as_u64().unwrap() > 0);
    assert_eq!(stats["avoidable_calls"]["duplicate_context_reads"], 1);
    assert_eq!(stats["avoidable_calls"]["update_before_close"], 0);
    assert_eq!(stats["avoidable_calls"]["retry_after_error"], 0);
    assert_eq!(stats["task_history"]["retained_tasks"], 2);
    assert_eq!(stats["task_history"]["archived_tasks"], 0);
    assert_eq!(stats["memory_reuse"]["notes"], 0);
    assert_eq!(stats["coverage"]["total_sessions"], 3);
    assert_eq!(stats["coverage"]["sessions_with_client_usage"], 3);
    assert_eq!(stats["coverage"]["sessions_linked_to_task"], 3);
    assert_eq!(stats["coverage"]["total_events"], 9);
    assert_eq!(stats["coverage"]["events_with_response_bytes"], 8);
    assert_eq!(stats["coverage"]["events_with_request_bytes"], 9);
    let categorized = ["context_bytes", "session_bytes", "memory_bytes"]
        .into_iter()
        .map(|key| stats["totals"][key].as_u64().unwrap())
        .sum::<u64>();
    assert_eq!(
        categorized,
        stats["totals"]["response_bytes"].as_u64().unwrap()
    );
    assert_eq!(stats["starts_with_context"]["calls"], 1);
    assert!(
        stats["starts_with_context"]["response_bytes"]
            .as_u64()
            .unwrap()
            > 0
    );
    assert!(stats["by_method"]["session.start"]["duration_ms_p90"].is_u64());
    assert!(
        stats["by_method"]["session.start"]
            .get("durations")
            .is_none()
    );
    assert_eq!(stats["by_method"]["session.start"]["calls"], 3);
    assert_eq!(stats["by_method"]["session.close"]["calls"], 3);
    assert_eq!(stats["by_method"]["session.get"]["errors"], 1);
    assert_eq!(stats["by_method"]["session.get"]["response_bytes"], 0);
    assert!(
        stats["by_method"]["session.get"]["request_bytes"]
            .as_u64()
            .unwrap()
            > 0
    );
    assert_eq!(stats["by_client"]["client-a"]["calls"], 7);
    assert_eq!(stats["by_client"]["client-a"]["errors"], 1);
    assert_eq!(stats["by_client"]["client-b"]["calls"], 2);

    let short_stats = &stats["workloads"]["short_single_session"];
    assert_eq!(short_stats["tasks"], 1);
    assert_eq!(short_stats["sessions"], 1);
    assert_eq!(short_stats["sessions_with_client_usage"], 1);
    assert_eq!(short_stats["avg_rev_tenths"], 20);
    assert_eq!(short_stats["total_claims"], 1);
    assert_eq!(short_stats["total_constraints"], 1);
    assert!(short_stats["delivered_bytes"].as_u64().unwrap() > 0);
    assert_eq!(short_stats["calls_p50"], 2);
    assert_eq!(short_stats["calls_p90"], 2);
    assert_eq!(
        short_stats["delivered_bytes_p50"],
        short_stats["delivered_bytes"]
    );
    assert_eq!(
        short_stats["delivered_bytes_p90"],
        short_stats["delivered_bytes"]
    );
    assert_eq!(short_stats["client_usage_totals"]["input_tokens"], 120);
    assert_eq!(
        short_stats["client_usage_totals"]["cached_input_tokens"],
        20
    );
    assert_eq!(short_stats["client_usage_totals"]["output_tokens"], 30);
    assert_eq!(short_stats["client_usage_totals"]["cost_usd_micros"], 42);
    let relay_stats = &stats["workloads"]["multi_session_relay"];
    assert_eq!(relay_stats["tasks"], 1);
    assert_eq!(relay_stats["sessions"], 2);
    assert_eq!(relay_stats["sessions_with_client_usage"], 2);
    assert_eq!(relay_stats["avg_rev_tenths"], 20);
    assert_eq!(relay_stats["total_claims"], 1);
    assert_eq!(relay_stats["total_constraints"], 2);
    assert!(relay_stats["delivered_bytes"].as_u64().unwrap() > 0);
    assert_eq!(relay_stats["calls_p50"], 4);
    assert_eq!(relay_stats["calls_p90"], 4);
    assert_eq!(
        relay_stats["delivered_bytes_p50"],
        relay_stats["delivered_bytes"]
    );
    assert_eq!(
        relay_stats["delivered_bytes_p90"],
        relay_stats["delivered_bytes"]
    );
    assert_eq!(relay_stats["client_usage_totals"]["input_tokens"], 30);
    assert_eq!(relay_stats["client_usage_totals"]["cached_input_tokens"], 4);
    assert_eq!(relay_stats["client_usage_totals"]["output_tokens"], 13);
    assert_eq!(relay_stats["client_usage_totals"]["cost_usd_micros"], 7);
    assert!(!stats.to_string().contains("synthetic-model"));
    assert!(!stats.to_string().contains("claude_otel"));

    let evidence = events(&f, json!({"project":"alpha"}));
    let refused = evidence
        .iter()
        .find(|event| event["method"] == "session.get" && event["outcome"] == "NotFound")
        .unwrap();
    assert!(refused["response_bytes"].is_null());
    assert!(refused["request_bytes"].as_u64().unwrap() > 0);
    let started = evidence
        .iter()
        .find(|event| event["method"] == "session.start" && event["task_id"] == short_task.as_str())
        .unwrap();
    assert!(started["response_bytes"].as_u64().unwrap() > 0);
    assert!(started["request_bytes"].as_u64().unwrap() > 0);
    assert_eq!(started["rules_full"], 2);
    assert_eq!(started["rules_omitted"], 1);

    let empty = f
        .daemon
        .control(
            "activity.stats",
            json!({"project":"alpha","since_ms":u64::MAX}),
        )
        .unwrap();
    assert_eq!(empty["totals"]["calls"], 0);
    assert_eq!(empty["workloads"]["short_single_session"]["tasks"], 0);
    assert_eq!(empty["workloads"]["short_single_session"]["calls_p50"], 0);
    assert_eq!(
        empty["workloads"]["short_single_session"]["delivered_bytes_p90"],
        0
    );
    assert_eq!(empty["workloads"]["multi_session_relay"]["tasks"], 0);
    assert_eq!(empty["coverage"]["total_sessions"], 0);
    assert_eq!(empty["coverage"]["total_events"], 0);
    for bad in [
        json!({"project":"../alpha"}),
        json!({"project":"alpha","since_ms":null}),
        json!({"project":"alpha","other":1}),
    ] {
        assert_eq!(
            f.daemon.control("activity.stats", bad),
            Err(Error::InvalidRequest)
        );
    }

    let output = Process::new(exe("precept"))
        .arg("--runtime-dir")
        .arg(&f.daemon.location.runtime_dir)
        .arg("--endpoint")
        .arg(&f.daemon.location.endpoint)
        .args(["stats", "--project", "alpha", "--json"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
    assert_eq!(
        call("sessions.history", json!({"project":"alpha"})),
        Err(Error::Unauthorized)
    );
    assert_eq!(
        f.daemon.control(
            "sessions.history",
            json!({"project":"alpha","reason":"extra"})
        ),
        Err(Error::InvalidRequest)
    );
    let history = Process::new(exe("precept"))
        .arg("--runtime-dir")
        .arg(&f.daemon.location.runtime_dir)
        .arg("--endpoint")
        .arg(&f.daemon.location.endpoint)
        .args(["session", "history", "alpha"])
        .output()
        .unwrap();
    assert!(history.status.success());
    let view: Value = serde_json::from_slice(&history.stdout).unwrap();
    assert_eq!(view["version"], 1);
    assert_eq!(view["tasks"].as_array().unwrap().len(), 2);
    assert!(
        view["tasks"]
            .as_array()
            .unwrap()
            .iter()
            .all(|t| t.get("goal").is_none())
    );
    let cli: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(cli["project"], stats["project"]);
    assert_eq!(cli["totals"], stats["totals"]);
    assert_eq!(cli["workloads"], stats["workloads"]);
    assert_eq!(cli["coverage"], stats["coverage"]);
    assert_eq!(cli["diagnostics"], stats["diagnostics"]);
    assert_eq!(cli["avoidable_calls"], stats["avoidable_calls"]);
}

#[test]
fn work_history_reports_separate_relationships_models_and_exclusive_usage() {
    let f = Fixture::created();
    let binding = f.daemon.binding();
    f.register(&binding, "alpha");
    f.daemon
        .control("project.propose", json!({"name":"alpha","enabled":true}))
        .unwrap();
    let agent = f.daemon.credential("agent-alpha.cap");
    let call = |method: &str, params: Value| f.daemon.call(&agent, method, params);
    let parent = call(
        "session.start",
        json!({"goal":"Review","client":"client-a"}),
    )
    .unwrap();
    let other = call("session.start", json!({"goal":"Separate"})).unwrap();
    let start = json!({"task_id":parent["task_id"],"delegated_by":parent["id"],"client":"client-b","goal":"Check"});
    assert_eq!(
        call(
            "session.start",
            json!({"task_id":other["task_id"],"delegated_by":parent["id"]})
        ),
        Err(Error::NotFound)
    );
    let child = call("session.start", start.clone()).unwrap();
    assert_eq!(child["delegated_by"], parent["id"]);
    for usage in [
        json!({"model_changes":["b"]}),
        json!({"model":"a","model_changes":["b","b"]}),
        json!({"model":"a","model_changes":vec!["b";17]}),
    ] {
        assert!(
            call(
                "session.close",
                json!({"id":child["id"],"expected_rev":1,"client_usage":usage})
            )
            .is_err()
        );
    }
    call("session.close",json!({"id":child["id"],"expected_rev":1,"client_usage":{"model":"alpha-model","model_changes":["beta-model","alpha-model"],"input_tokens":10,"output_tokens":0}})).unwrap();
    call("session.close",json!({"id":parent["id"],"expected_rev":1,"client_usage":{"includes_children":true,"input_tokens":100,"cost_usd_micros":90}})).unwrap();
    assert!(call("session.start", start).is_err());
    call(
        "session.close",
        json!({"id":other["id"],"expected_rev":1,"client_usage":{"model":"gamma-model"}}),
    )
    .unwrap();
    let stats = f
        .daemon
        .control("activity.stats", json!({"project":"alpha"}))
        .unwrap();
    let c = &stats["coverage"];
    for (key, n) in [
        ("multi_model_tasks", 1),
        ("multi_client_tasks", 1),
        ("delegated_sessions", 1),
        ("sessions_with_client_usage", 1),
        ("sessions_with_model", 2),
        ("model_switches", 2),
        ("sessions_with_token_pair", 1),
        ("sessions_with_cost", 0),
        ("inclusive_reports", 1),
    ] {
        assert_eq!(c[key], n, "{key}");
    }
    assert!(!stats.to_string().contains("-model"));
    let totals = &stats["workloads"]["multi_session_relay"]["client_usage_totals"];
    assert_eq!(totals["input_tokens"], 10);
    assert_eq!(totals["output_tokens"], 0);
    assert!(totals["cost_usd_micros"].is_null());
    f.daemon
        .control(
            "sessions.delete",
            json!({"project":"alpha","id":parent["id"]}),
        )
        .unwrap();
    let persisted = call("session.get", json!({"id":child["id"]})).unwrap();
    assert!(persisted.get("delegated_by").is_none());
    assert_eq!(
        persisted["client_usage"]["model_changes"],
        json!(["beta-model", "alpha-model"])
    );
}
