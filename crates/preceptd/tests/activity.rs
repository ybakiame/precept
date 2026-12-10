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
fn mcp_binding_sources_cover_config_cwd_and_roots_without_paths() {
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
        let ask = next();
        assert_eq!(ask["method"], "roots/list");
        let uri = file_uri(&f.temp.path().join("alpha"));
        writeln!(
            input,
            "{}",
            json!({"jsonrpc":"2.0","id":ask["id"],"result":{"roots":[{"uri":uri}]}})
        )
        .unwrap();
        writeln!(input, "{}", json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"get_effective_context","arguments":{}}})).unwrap();
        next();
        drop(input);
        let _ = child.wait();
    }

    let alpha = events(&f, json!({"project":"alpha"}));
    let started: Vec<&Value> = alpha
        .iter()
        .filter(|event| event["kind"] == "started")
        .collect();
    assert_eq!(started[0]["binding_source"], "roots");
    assert_eq!(started[1]["binding_source"], "cwd");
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
    assert_eq!(
        off_names,
        [
            "get_effective_context",
            "explain_rule",
            "get_work_session",
            "recall"
        ]
    );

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
    let off_bytes = serde_json::to_vec(&off["result"]["tools"]).unwrap().len();
    let on_bytes = serde_json::to_vec(&on["result"]["tools"]).unwrap().len();
    assert!(
        off_bytes * 2 < on_bytes,
        "read-only tools/list is {off_bytes} bytes; full list is {on_bytes} bytes"
    );
    assert!(events(&f, json!({"project":"alpha"})).is_empty());
}
