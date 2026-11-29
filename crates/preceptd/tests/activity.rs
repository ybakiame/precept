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
    let b = f.daemon.enable();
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
    let reply = mcp
        .send(
            json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{
            "name":"get_handoff","arguments":{"task_id":"missing-task"}}}),
        )
        .unwrap();
    assert_eq!(reply["result"]["isError"], true);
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
    assert_eq!(kinds, ["refused", "handoff", "context", "started"]);
    assert_eq!(alpha[0]["project"], Value::Null);
    assert_eq!(alpha[0]["outcome"], "Unauthorized");
    assert_eq!(alpha[1]["outcome"], "NotFound");
    assert_eq!(alpha[1]["client"], "synthetic-client 9.1");
    let context = &alpha[2];
    assert_eq!(context["via"], "mcp");
    assert_eq!(context["outcome"], "ok");
    assert_eq!(context["counts"]["preferences"], 1);
    assert_eq!(context["counts"]["contract_status"], "not_configured");
    // "started" is recorded once the client has named itself.
    assert_eq!(alpha[3]["client"], "synthetic-client 9.1");
    assert!(events(&f, json!({"project":"beta"})).len() == 1);
    let all = f.daemon.control("activity.list", json!({})).unwrap();
    let text = all.to_string();
    assert!(!text.contains(SECRET) && !text.contains("missing-task"));
    assert!(!text.contains(f.temp.path().to_str().unwrap()));
    let before = alpha[1]["id"].as_u64().unwrap();
    let older = events(&f, json!({"project":"alpha","before":before}));
    assert_eq!(older.len(), 2);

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
    let b = f.daemon.enable();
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
