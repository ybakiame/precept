//! Work sessions through a real daemon: an agent records a goal and flat,
//! structured work items, every agent of the project reads them in context and
//! briefing, and single-item CAS updates preserve parallel work.
#[path = "support/mcp.rs"]
mod mcp;
#[allow(dead_code)]
mod support;
use mcp::Mcp;
use precept_ipc::Error;
use serde_json::{Value, json};
use std::fs;
use std::io::Write;
use std::process::{Command as Process, Stdio};
use support::*;

fn briefing(f: &Fixture, vendor: &str, stdin: &str) -> String {
    let mut child = Process::new(exe("precept-hook"))
        .arg("--runtime-dir")
        .arg(&f.daemon.location.runtime_dir)
        .arg("--endpoint")
        .arg(&f.daemon.location.endpoint)
        .args([
            "--project",
            "alpha",
            "--vendor",
            vendor,
            "--capability-file",
        ])
        .arg(f.daemon.location.runtime_dir.join("agent-alpha.cap"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(stdin.as_bytes())
        .unwrap();
    String::from_utf8(child.wait_with_output().unwrap().stdout).unwrap()
}

#[test]
fn work_moves_between_agents_through_their_sessions() {
    let f = Fixture::created();
    let b = f.daemon.binding();
    f.register(&b, "alpha");
    let agent = f.daemon.credential("agent-alpha.cap");
    let call = |method: &str, params: Value| f.daemon.call(&agent, method, params);
    let start = json!({"goal":"Add import from files","conversation":"conv-1","client":"claude-code 2.1",
    "items":[
        {"id":"design","text":"Design","state":"done"},
        {"id":"implement","text":"Implement","depends_on":["design"]},
        {"id":"dialog","text":"Dialog","kind":"milestone"}
    ]});
    assert_eq!(
        call("session.start", start.clone()),
        Err(Error::Unauthorized)
    );
    f.daemon
        .control("project.propose", json!({"name":"alpha","enabled":true}))
        .unwrap();
    let s = call("session.start", start).unwrap();
    let id = s["id"].as_str().unwrap().to_owned();
    assert_eq!(s["status"], "open");
    assert_eq!(s["agent"], "claude-code 2.1");
    assert_eq!(s["items"].as_array().unwrap().len(), 3);
    let resumed = call(
        "session.start",
        json!({"id":id,"expected_rev":1,"goal":"Add bounded import from files","client":"codex 1.0"}),
    )
    .unwrap();
    assert_eq!(resumed["id"], id.as_str());
    assert_eq!(resumed["rev"], 2);
    for (method, params) in [
        ("session.start", json!({"goal":"Null","operations":null})),
        ("session.get", json!({"id":id,"client":null})),
        (
            "session.start",
            json!({"goal":"Null","items":[{"text":"Item","owner":null}]}),
        ),
        (
            "session.update",
            json!({"id":id,"expected_rev":2,"goal":"Null","items":null}),
        ),
        (
            "session.update",
            json!({"id":id,"expected_rev":2,"goal":"Null","summary":null}),
        ),
        (
            "session.close",
            json!({"id":id,"expected_rev":2,"goal":null}),
        ),
    ] {
        assert_eq!(call(method, params), Err(Error::InvalidRequest));
    }
    let updated = call(
        "session.update",
        json!({"id":id,"expected_rev":2,"client":"codex 1.0","operations":[
            {"op":"update","id":"implement","owner":"codex 1.0"},
            {"op":"start","id":"implement"}
        ]}),
    )
    .unwrap();
    assert_eq!(updated["rev"], 3);
    assert_eq!(updated["changes"].as_array().unwrap().len(), 2);
    assert!(updated.get("items").is_none());
    let current = call("session.get", json!({"id":id})).unwrap();
    assert_eq!(current["items"][1]["state"], "doing");
    assert_eq!(current["items"][1]["owner"], "codex 1.0");
    assert_eq!(
        call(
            "session.update",
            json!({"id":id,"expected_rev":1,"goal":"stale"})
        ),
        Err(Error::Conflict)
    );
    let context = call("context.get", json!({"conversation":"conv-1"})).unwrap();
    let summary = &context["work_sessions"][0];
    assert_eq!(summary["id"], id);
    assert_eq!(summary["rev"], 3);
    let items = summary["items"].as_array().unwrap();
    assert!(
        items
            .iter()
            .any(|item| item["id"] == "implement" && item["state"] == "doing")
    );
    assert!(
        items
            .iter()
            .all(|item| item["state"] != "done" && item.get("changed_on").is_none())
    );
    assert!(summary.get("started_on").is_none());
    assert!(summary.get("conversation").is_none());
    assert_eq!(current["items"][0]["state"], "done");
    let out: Value = serde_json::from_str(&briefing(
        &f,
        "codex",
        &json!({"session_id":"other"}).to_string(),
    ))
    .unwrap();
    let text = out["hookSpecificOutput"]["additionalContext"]
        .as_str()
        .unwrap();
    assert!(text.contains("## Work in progress"));
    assert!(text.contains("**Add bounded import from files** (open, claude-code 2.1"));
    assert!(text.contains("Doing:"));
    assert!(text.contains("Implement"));
    assert!(text.contains("Next:"));
    // Done with open work is refused; deferring it lets the session close.
    assert!(matches!(
        call(
            "session.close",
            json!({"id":id,"expected_rev":3,"summary":"Design complete; implementation and dialog remain."}),
        ),
        Err(Error::InvalidWorkState { field, .. }) if field == "items"
    ));
    call(
        "session.update",
        json!({"id":id,"expected_rev":3,"operations":[
            {"op":"defer","id":"implement"},{"op":"defer","id":"dialog"}
        ]}),
    )
    .unwrap();
    let closed = call(
        "session.close",
        json!({"id":id,"expected_rev":4,"summary":"Design complete; implementation and dialog remain."}),
    )
    .unwrap();
    assert_eq!(closed["status"], "closed");
    assert_eq!(
        call(
            "session.update",
            json!({"id":id,"expected_rev":4,"operations":[{"op":"add","item":{"text":"x"}}]})
        ),
        Err(Error::InvalidTransition)
    );
    assert_eq!(
        call(
            "session.update",
            json!({"id":"nope","expected_rev":1,"operations":[{"op":"add","item":{"text":"x"}}]})
        ),
        Err(Error::NotFound)
    );
    assert_eq!(
        call("sessions.list", json!({"project":"alpha"})),
        Err(Error::Unauthorized)
    );
    assert_eq!(
        f.daemon
            .control("sessions.list", json!({"project":"alpha","id":null})),
        Err(Error::InvalidRequest)
    );
    let listed = f
        .daemon
        .control("sessions.list", json!({"project":"alpha"}))
        .unwrap();
    assert_eq!(
        listed["sessions"][0]["summary"],
        "Design complete; implementation and dialog remain."
    );
    let events = f
        .daemon
        .control("activity.list", json!({"project":"alpha"}))
        .unwrap();
    assert!(
        events["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["kind"] == "session" && e["outcome"] == "ok")
    );
    f.daemon
        .control("sessions.delete", json!({"project":"alpha","id":id}))
        .unwrap();
    assert!(
        f.daemon
            .control("sessions.list", json!({"project":"alpha"}))
            .unwrap()["sessions"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert!(
        f.temp
            .path()
            .join("daemon-state/sessions-alpha.json")
            .exists()
    );
}

#[test]
fn another_session_can_resume_and_parallel_adds_conflict_without_losing_work() {
    let f = Fixture::created();
    let b = f.daemon.binding();
    f.register(&b, "alpha");
    f.daemon
        .control("project.propose", json!({"name":"alpha","enabled":true}))
        .unwrap();
    let agent = f.daemon.credential("agent-alpha.cap");
    let call = |method: &str, params: Value| f.daemon.call(&agent, method, params);
    let started = call(
        "session.start",
        json!({"goal":"Shared architecture","client":"agent-a 1.0","items":[{"id":"api","text":"API"}]}),
    )
    .unwrap();
    let id = started["id"].as_str().unwrap().to_owned();
    let resumed = call(
        "session.start",
        json!({"id":id,"expected_rev":1,"goal":"Shared architecture and UI","client":"agent-b 1.0"}),
    )
    .unwrap();
    assert_eq!(resumed["id"], id.as_str());
    assert_eq!(resumed["agent"], "agent-a 1.0");
    call(
        "session.update",
        json!({"id":id,"expected_rev":2,"client":"agent-b 1.0","operations":[
            {"op":"add","item":{"id":"ui","text":"UI","depends_on":["api"]}}
        ]}),
    )
    .unwrap();
    assert_eq!(
        call(
            "session.update",
            json!({"id":id,"expected_rev":2,"operations":[
                {"op":"add","item":{"id":"docs","text":"Docs"}}
            ]})
        ),
        Err(Error::Conflict)
    );
    let current = call("session.get", json!({"id":id})).unwrap();
    assert_eq!(current["rev"], 3);
    assert_eq!(
        call("session.get", json!({"id":id,"operations":[]})),
        Err(Error::InvalidRequest)
    );
    call(
        "session.update",
        json!({"id":id,"expected_rev":3,"operations":[
            {"op":"add","item":{"id":"docs","text":"Docs","depends_on":["ui"]}}
        ]}),
    )
    .unwrap();
    let current = call("session.get", json!({"id":id})).unwrap();
    assert_eq!(current["items"].as_array().unwrap().len(), 3);
    assert_eq!(current["items"][2]["depends_on"][0], "ui");
}

#[test]
fn mcp_structured_session_round_trip_returns_full_state_and_precise_errors() {
    let f = Fixture::created();
    let b = f.daemon.binding();
    f.register(&b, "alpha");
    f.daemon
        .control("project.propose", json!({"name":"alpha","enabled":true}))
        .unwrap();
    let mut mcp = Mcp::start(&f.daemon, "alpha");
    let note = mcp.request(
        "tools/call",
        json!({"name":"remember","arguments":{
            "kind":"lesson","title":"API fixture","body":"Use the synthetic fixture."
        }}),
    );
    assert_eq!(note["result"]["isError"], false);
    let started = mcp.request(
        "tools/call",
        json!({"name":"start_session","arguments":{
            "goal":"Structured MCP",
            "items":[{"id":"api","text":"API","kind":"milestone","state":"doing"}]
        }}),
    );
    assert_eq!(started["result"]["isError"], false);
    let text = started["result"]["content"][0]["text"].as_str().unwrap();
    assert!(
        text.contains("rev 1")
            && text.contains("\"items\"")
            && text.contains("Recall by id")
            && text.contains("API fixture"),
        "{text}"
    );
    let listed = f
        .daemon
        .control("sessions.list", json!({"project":"alpha"}))
        .unwrap();
    let id = listed["sessions"][0]["id"].as_str().unwrap().to_owned();
    let updated = mcp.request(
        "tools/call",
        json!({"name":"update_work_state","arguments":{
            "session_id":id,
            "expected_rev":1,
            "operations":[
                {"op":"add","item":{"id":"docs","text":"Docs","depends_on":["api"]}},
                {"op":"start","id":"api"}
            ]
        }}),
    );
    assert_eq!(updated["result"]["isError"], false);
    assert!(
        updated["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("rev 2")
    );
    assert!(
        updated["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("item `api` is already doing")
    );
    let bad = mcp.request(
        "tools/call",
        json!({"name":"update_work_state","arguments":{
            "session_id":id,
            "expected_rev":2,
            "operations":[{"op":"start","id":"missing"}]
        }}),
    );
    assert_eq!(bad["result"]["isError"], true);
    assert!(
        bad["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("operations[0].id")
    );
    let refused = mcp.request(
        "tools/call",
        json!({"name":"update_work_state","arguments":{
            "session_id":id, "expected_rev":2, "operations":[{"op":"start","id":"docs"}]
        }}),
    );
    assert_eq!(refused["result"]["isError"], true);
    assert!(
        refused["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("item `docs` is todo; mark dependencies api done before moving it to doing")
    );
    let current = mcp.request(
        "tools/call",
        json!({"name":"get_work_session","arguments":{"session_id":id}}),
    );
    assert_eq!(current["result"]["isError"], false);
    assert!(
        current["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("\"docs\"")
    );
    let early = mcp.request(
        "tools/call",
        json!({"name":"close_session","arguments":{
            "session_id":id,"expected_rev":2,"summary":"API remains in progress."
        }}),
    );
    assert_eq!(early["result"]["isError"], true);
    let text = early["result"]["content"][0]["text"].as_str().unwrap();
    assert!(
        text.contains("block outcome done: `api` (doing), `docs` (todo)"),
        "{text}"
    );
    let deferred = mcp.request(
        "tools/call",
        json!({"name":"update_work_state","arguments":{
            "session_id":id,"expected_rev":2,
            "operations":[{"op":"defer","id":"api"},{"op":"defer","id":"docs"}]
        }}),
    );
    assert_eq!(deferred["result"]["isError"], false);
    let recorded = mcp.request(
        "tools/call",
        json!({"name":"update_work_state","arguments":{
            "session_id":id,"expected_rev":3,
            "operations":[
                {"op":"decide","decision":{"id":"scope","text":"Ship the API later",
                    "reason":"the developer wants docs first","files":["docs/interfaces.md"],"item":"api"}},
                {"op":"claim","claim":{"check":"gates at the release commit","status":"FAIL","ran_on":"ef449ec"}}
            ]
        }}),
    );
    assert_eq!(recorded["result"]["isError"], false, "{recorded}");
    let text = recorded["result"]["content"][0]["text"].as_str().unwrap();
    assert!(
        text.starts_with(&format!("Session `{id}` (open, rev 4).")),
        "{text}"
    );
    assert!(text.contains("Ship the API later"), "{text}");
    assert!(text.contains("gates at the release commit"), "{text}");
    assert!(
        !text.contains("\"items\""),
        "update reply must stay compact: {text}"
    );
    let full = mcp.request(
        "tools/call",
        json!({"name":"get_work_session","arguments":{"session_id":id}}),
    );
    let full_text = full["result"]["content"][0]["text"].as_str().unwrap();
    assert!(full_text.contains("\"ran_on\":\"ef449ec\""), "{full_text}");
    let closed = mcp.request(
        "tools/call",
        json!({"name":"close_session","arguments":{
            "session_id":id,"expected_rev":4,"summary":"API remains in progress."
        }}),
    );
    assert_eq!(closed["result"]["isError"], false);
    assert!(
        closed["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("\"closed\"")
    );
    let refused = mcp.request(
        "tools/call",
        json!({"name":"close_session","arguments":{
            "session_id":id, "expected_rev":5
        }}),
    );
    assert_eq!(refused["result"]["isError"], true);
    let text = refused["result"]["content"][0]["text"].as_str().unwrap();
    assert!(
        text.contains("InvalidTransition")
            && text.contains("For a closed session, start a new one")
    );
}

#[test]
fn a_sessions_calls_are_kept_as_a_chain_that_survives_restart_and_shows_edits() {
    let mut f = Fixture::created();
    let b = f.daemon.binding();
    f.register(&b, "alpha");
    f.daemon
        .control("project.propose", json!({"name":"alpha","enabled":true}))
        .unwrap();
    let id = {
        let mut mcp = Mcp::start(&f.daemon, "alpha");
        let started = mcp.request(
            "tools/call",
            json!({"name":"start_session","arguments":{"goal":"Ship evidence"}}),
        );
        assert_eq!(started["result"]["isError"], false);
        mcp.context(json!({}));
        let listed = f
            .daemon
            .control("sessions.list", json!({"project":"alpha"}))
            .unwrap();
        listed["sessions"][0]["id"].as_str().unwrap().to_owned()
    };
    let activity = |f: &Fixture| {
        f.daemon
            .control("activity.list", json!({"project":"alpha"}))
            .unwrap()
    };
    let a = activity(&f);
    assert_eq!(a["chain"]["ok"], true);
    let tagged: Vec<&Value> = a["events"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|e| e["session"] == id.as_str())
        .collect();
    let kinds: Vec<&str> = tagged.iter().map(|e| e["kind"].as_str().unwrap()).collect();
    assert_eq!(
        kinds,
        ["context", "session"],
        "newest first, both of this session"
    );
    f.restart("run-b");
    assert_eq!(
        f.daemon.control("profile.info", json!({})).unwrap()["selected"],
        true,
        "the Profile verifies at start"
    );
    let a = activity(&f);
    assert_eq!(a["chain"]["ok"], true);
    assert!(a["events"].as_array().unwrap().len() >= 3);
    let path = f.temp.path().join("daemon-state/evidence-alpha.jsonl");
    let text = fs::read_to_string(&path).unwrap();
    fs::write(
        &path,
        text.replacen("\"outcome\":\"ok\"", "\"outcome\":\"Unauthorized\"", 1),
    )
    .unwrap();
    let a = activity(&f);
    assert_eq!(a["chain"]["ok"], false);
    assert_eq!(a["chain"]["broken_at"], 1);
}

#[test]
fn mcp_agent_flag_labels_activity_and_keeps_one_session_per_process() {
    let f = Fixture::created();
    let b = f.daemon.binding();
    f.register(&b, "alpha");
    f.daemon
        .control("project.propose", json!({"name":"alpha","enabled":true}))
        .unwrap();

    let mut mcp = Mcp::start_with_agent(&f.daemon, "alpha", "workbuddy");
    let init = mcp
        .send(json!({
            "jsonrpc":"2.0","id":1,"method":"initialize",
            "params":{"protocolVersion":"2025-11-25","capabilities":{},
                "clientInfo":{"name":"precept","version":"1.0.0"}}
        }))
        .unwrap();
    assert!(init["result"].is_object());
    mcp.send(json!({"jsonrpc":"2.0","method":"notifications/initialized"}));

    // Start without conversation_id: process generates and sends mcp-<16 hex>.
    let first = mcp
        .send(json!({
            "jsonrpc":"2.0","id":2,"method":"tools/call",
            "params":{"name":"start_session","arguments":{"goal":"Turn one"}}
        }))
        .unwrap();
    assert_eq!(first["result"]["isError"], false, "{first}");

    // get_effective_context sends the same conversation key and sees the open session.
    let ctx_reply = mcp
        .send(json!({
            "jsonrpc":"2.0","id":3,"method":"tools/call",
            "params":{"name":"get_effective_context","arguments":{}}
        }))
        .unwrap();
    assert_eq!(ctx_reply["result"]["isError"], false, "{ctx_reply}");
    let ctx: Value =
        serde_json::from_str(ctx_reply["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    let listed = f
        .daemon
        .control("sessions.list", json!({"project":"alpha"}))
        .unwrap();
    let sessions = listed["sessions"].as_array().unwrap();
    assert_eq!(sessions.len(), 1);
    let session_id = sessions[0]["id"].as_str().unwrap().to_owned();
    let conv = sessions[0]["conversation"].as_str().unwrap().to_owned();
    assert!(conv.starts_with("mcp-") && conv.len() == 20, "{conv}");
    assert_eq!(sessions[0]["agent"], "workbuddy · precept 1.0.0");
    assert_eq!(ctx["work_hint"]["conversation_session"]["id"], session_id);

    // Second start_session without conversation_id resumes the same session.
    let second = mcp
        .send(json!({
            "jsonrpc":"2.0","id":4,"method":"tools/call",
            "params":{"name":"start_session","arguments":{"goal":"Turn two"}}
        }))
        .unwrap();
    assert_eq!(second["result"]["isError"], false, "{second}");
    let listed = f
        .daemon
        .control("sessions.list", json!({"project":"alpha"}))
        .unwrap();
    assert_eq!(listed["sessions"].as_array().unwrap().len(), 1);
    assert_eq!(listed["sessions"][0]["id"], session_id);
    assert_eq!(listed["sessions"][0]["rev"], 2);
    assert_eq!(listed["sessions"][0]["goal"], "Turn two");

    // Explicit conversation_id passes through unchanged and opens its own session.
    let explicit = mcp
        .send(json!({
            "jsonrpc":"2.0","id":5,"method":"tools/call",
            "params":{"name":"start_session","arguments":{"goal":"Explicit","conversation_id":"custom-conv-1"}}
        }))
        .unwrap();
    assert_eq!(explicit["result"]["isError"], false, "{explicit}");
    let listed = f
        .daemon
        .control("sessions.list", json!({"project":"alpha"}))
        .unwrap();
    assert_eq!(listed["sessions"].as_array().unwrap().len(), 2);
    assert!(
        listed["sessions"]
            .as_array()
            .unwrap()
            .iter()
            .any(|s| s["conversation"] == "custom-conv-1")
    );

    // Activity records the combined label.
    let activity = f
        .daemon
        .control("activity.list", json!({"project":"alpha"}))
        .unwrap();
    assert!(
        activity["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["kind"] == "started" && e["client"] == "workbuddy · precept 1.0.0")
    );
}

#[test]
fn long_sessions_supersede_dedup_continue_and_return_compact_updates() {
    let f = Fixture::created();
    let b = f.daemon.binding();
    f.register(&b, "alpha");
    f.daemon
        .control("project.propose", json!({"name":"alpha","enabled":true}))
        .unwrap();
    let mut mcp = Mcp::start(&f.daemon, "alpha");
    let started = mcp.request(
        "tools/call",
        json!({"name":"start_session","arguments":{
            "goal":"Long refactor",
            "constraints":["keep API","no push"],
            "items":[
                {"id":"a","text":"Part A","state":"done"},
                {"id":"b","text":"Part B","state":"doing"}
            ]
        }}),
    );
    assert_eq!(started["result"]["isError"], false, "{started}");
    let start_text = started["result"]["content"][0]["text"].as_str().unwrap();
    let first: Value = serde_json::from_str(start_text.split_once('\n').unwrap().1).unwrap();
    let old_id = first["id"].as_str().unwrap().to_owned();

    // Record 23 decisions and land one (near-cap warning at 22/24) + duplicate check twice.
    let mut ops = Vec::new();
    for i in 0..23 {
        ops.push(
            json!({"op":"decide","decision":{"id":format!("d{i}"),"text":format!("Choice {i}")}}),
        );
    }
    ops.push(json!({"op":"land","id":"d1","files":["docs/product.md"]}));
    ops.push(json!({"op":"claim","claim":{"id":"unit","check":"cargo test","status":"FAIL"}}));
    ops.push(json!({"op":"claim","claim":{"check":"cargo test","status":"PASS"}}));
    let upd = mcp.request(
        "tools/call",
        json!({"name":"update_work_state","arguments":{
            "session_id": old_id, "expected_rev": 1, "operations": ops
        }}),
    );
    assert_eq!(upd["result"]["isError"], false, "{upd}");
    let upd_text = upd["result"]["content"][0]["text"].as_str().unwrap();
    assert!(
        upd_text.starts_with(&format!("Session `{old_id}` (open, rev 2).")),
        "{upd_text}"
    );
    assert!(upd_text.contains("runs: 2"), "{upd_text}");
    assert!(upd_text.contains("active decisions at 22/24"), "{upd_text}");
    assert!(
        upd_text.contains("landed `d1` in docs/product.md"),
        "{upd_text}"
    );
    assert!(
        !upd_text.contains("\"items\""),
        "compact reply must not dump JSON"
    );

    // Supersede d0 and verify via get_work_session.
    let sup = mcp.request(
        "tools/call",
        json!({"name":"update_work_state","arguments":{
            "session_id": old_id, "expected_rev": 2,
            "operations":[{"op":"decide","decision":{"id":"d0-new","text":"Revised 0","supersedes":"d0"}}]
        }}),
    );
    assert_eq!(sup["result"]["isError"], false, "{sup}");
    assert!(
        sup["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("supersedes `d0`")
    );

    // Continue into a new session with CAS protection.
    let stale_cont = mcp.request(
        "tools/call",
        json!({"name":"start_session","arguments":{
            "continues_session": old_id, "expected_rev": 2
        }}),
    );
    assert_eq!(stale_cont["result"]["isError"], true);
    let cont = mcp.request(
        "tools/call",
        json!({"name":"start_session","arguments":{
            "continues_session": old_id, "expected_rev": 3
        }}),
    );
    assert_eq!(cont["result"]["isError"], false, "{cont}");
    let cont_text = cont["result"]["content"][0]["text"].as_str().unwrap();
    let next: Value = serde_json::from_str(cont_text.split_once('\n').unwrap().1).unwrap();
    let new_id = next["id"].as_str().unwrap().to_owned();
    assert_eq!(next["continues_session"], old_id);
    assert_eq!(next["items"].as_array().unwrap().len(), 1);
    assert_eq!(next["items"][0]["continues"], format!("{old_id}/b"));
    assert_eq!(next["constraints"], json!(["keep API", "no push"]));
    // 22 active decisions carried over (d0 superseded and d1 landed are excluded).
    assert_eq!(next["decisions"].as_array().unwrap().len(), 22);

    // Old session points to new_id and is handed over.
    let old_full = mcp.request(
        "tools/call",
        json!({"name":"get_work_session","arguments":{"session_id": old_id}}),
    );
    let old_json: Value = serde_json::from_str(
        old_full["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .split_once('\n')
            .unwrap()
            .1,
    )
    .unwrap();
    assert_eq!(old_json["status"], "handover");
    assert_eq!(old_json["continued_by"], new_id);
}

#[test]
fn compact_session_updates_summarize_older_claims_and_detail_touched_claims() {
    let f = Fixture::created();
    let project = f.temp.path().join("alpha");
    let git = |args: &[&str]| {
        let output = Process::new("git")
            .args(args)
            .current_dir(&project)
            .output()
            .unwrap();
        assert!(output.status.success(), "git {args:?}: {output:?}");
        String::from_utf8(output.stdout).unwrap()
    };
    git(&["init", "--quiet"]);
    git(&["config", "user.name", "Precept test"]);
    git(&["config", "user.email", "precept@example.invalid"]);
    git(&["add", "AGENTS.md"]);
    git(&["commit", "--quiet", "-m", "initial"]);
    let old_head = git(&["rev-parse", "HEAD"]).trim().to_owned();

    let b = f.daemon.binding();
    f.register(&b, "alpha");
    f.daemon
        .control("project.propose", json!({"name":"alpha","enabled":true}))
        .unwrap();
    let mut mcp = Mcp::start(&f.daemon, "alpha");
    let started = mcp.request(
        "tools/call",
        json!({"name":"start_session","arguments":{"goal":"Compact claim warnings"}}),
    );
    let start_text = started["result"]["content"][0]["text"].as_str().unwrap();
    let session: Value = serde_json::from_str(start_text.split_once('\n').unwrap().1).unwrap();
    let id = session["id"].as_str().unwrap();
    let operations: Vec<Value> = ["first check", "second check", "third check"]
        .into_iter()
        .enumerate()
        .map(|(index, check)| {
            json!({"op":"claim","claim":{"id":format!("old-{index}"),"check":check,"status":"PASS"}})
        })
        .collect();
    let recorded = mcp.request(
        "tools/call",
        json!({"name":"update_work_state","arguments":{
            "session_id":id,"expected_rev":1,"operations":operations
        }}),
    );
    assert_eq!(recorded["result"]["isError"], false, "{recorded}");

    fs::write(project.join("next.txt"), "next commit\n").unwrap();
    git(&["add", "next.txt"]);
    git(&["commit", "--quiet", "-m", "move HEAD"]);
    let summarized = mcp.request(
        "tools/call",
        json!({"name":"update_work_state","arguments":{
            "session_id":id,"expected_rev":2,"goal":"Compact warnings after HEAD moved"
        }}),
    );
    let text = summarized["result"]["content"][0]["text"].as_str().unwrap();
    assert!(
        text.contains(
            "3 earlier claims are for an older checkout; re-run the ones this change affects"
        ),
        "{text}"
    );
    for check in ["first check", "second check", "third check"] {
        assert!(!text.contains(check), "{text}");
    }

    let touched = mcp.request(
        "tools/call",
        json!({"name":"update_work_state","arguments":{
            "session_id":id,"expected_rev":3,
            "operations":[{"op":"claim","claim":{
                "id":"after-move","check":"check recorded after HEAD moved","status":"FAIL",
                "ran_on":&old_head[..7]
            }}]
        }}),
    );
    let text = touched["result"]["content"][0]["text"].as_str().unwrap();
    let warnings = text.split_once("Warnings:\n").unwrap().1;
    assert_eq!(warnings.lines().count(), 2, "{text}");
    assert!(
        warnings.contains("3 earlier claims are for an older checkout"),
        "{text}"
    );
    assert!(
        warnings.contains("claim `after-move` (check recorded after HEAD moved) is moved"),
        "{text}"
    );
}

#[test]
fn operator_closes_only_stale_sessions_as_abandoned_through_the_cli() {
    let f = Fixture::created();
    let b = f.daemon.binding();
    f.register(&b, "alpha");
    f.daemon
        .control("project.propose", json!({"name":"alpha","enabled":true}))
        .unwrap();
    let agent = f.daemon.credential("agent-alpha.cap");
    let started = f
        .daemon
        .call(
            &agent,
            "session.start",
            json!({"goal":"Abandoned task","items":[{"id":"work","text":"Implement","state":"doing"}]}),
        )
        .unwrap();
    let id = started["id"].as_str().unwrap().to_owned();
    f.daemon
        .call(
            &agent,
            "session.update",
            json!({"id":id,"expected_rev":1,"operations":[
                {"op":"claim","claim":{"id":"unit","check":"cargo test","status":"PASS"}},
                {"op":"decide","decision":{"id":"scope","text":"Keep the session record"}}
            ]}),
        )
        .unwrap();
    assert_eq!(
        f.daemon.call(
            &agent,
            "sessions.abandon",
            json!({"project":"alpha","id":id,"expected_rev":2,"reason":"agent must not close"})
        ),
        Err(Error::Unauthorized)
    );
    let path = f.temp.path().join("daemon-state/sessions-alpha.json");
    let mut stored: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    stored["sessions"][0]["updated_ms"] = json!(0);
    fs::write(&path, serde_json::to_vec(&stored).unwrap()).unwrap();

    let output = Process::new(exe("precept"))
        .arg("--runtime-dir")
        .arg(&f.daemon.location.runtime_dir)
        .arg("--endpoint")
        .arg(&f.daemon.location.endpoint)
        .args([
            "session",
            "close-as-abandoned",
            "alpha",
            &id,
            "--expected-rev",
            "2",
            "--reason",
            "The agent stopped without a handover",
        ])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let closed: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(closed["status"], "handover");
    assert_eq!(closed["abandoned"]["by"], "operator");
    assert_eq!(
        closed["abandoned"]["reason"],
        "The agent stopped without a handover"
    );
    assert!(closed["abandoned"]["at_ms"].as_u64().unwrap() > 0);
    assert_eq!(closed["claims"].as_array().unwrap().len(), 1);
    assert_eq!(closed["decisions"].as_array().unwrap().len(), 1);
    assert!(closed["attached"].is_object());
    assert_eq!(closed["items"][0]["state"], "todo");

    let recent = f
        .daemon
        .call(&agent, "session.start", json!({"goal":"Still active"}))
        .unwrap();
    assert_eq!(
        f.daemon.control(
            "sessions.abandon",
            json!({"project":"alpha","id":recent["id"],"expected_rev":1,"reason":"not stale"})
        ),
        Err(Error::InvalidTransition)
    );

    let continued = f
        .daemon
        .call(
            &agent,
            "session.start",
            json!({"continues_session":id,"expected_rev":3}),
        )
        .unwrap();
    assert!(continued["continues_session"].is_string());
    let mut stored: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    for session in stored["sessions"].as_array_mut().unwrap() {
        if session["id"] == id {
            session["updated_ms"] = json!(0);
        }
    }
    fs::write(&path, serde_json::to_vec(&stored).unwrap()).unwrap();
    assert_eq!(
        f.daemon.control(
            "sessions.abandon",
            json!({"project":"alpha","id":id,"expected_rev":4,"reason":"continued"})
        ),
        Err(Error::InvalidTransition)
    );
    let listed = f
        .daemon
        .control("sessions.list", json!({"project":"alpha"}))
        .unwrap();
    let old = listed["sessions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|session| session["id"] == id)
        .unwrap();
    assert_eq!(old["claims"].as_array().unwrap().len(), 1);
    assert_eq!(old["decisions"].as_array().unwrap().len(), 1);
    assert_eq!(
        old["abandoned"]["reason"],
        "The agent stopped without a handover"
    );
}

#[test]
fn close_session_applies_final_operations_in_one_call() {
    let f = Fixture::created();
    let binding = f.daemon.binding();
    f.register(&binding, "alpha");
    f.daemon
        .control("project.propose", json!({"name":"alpha","enabled":true}))
        .unwrap();
    let mut mcp = Mcp::start(&f.daemon, "alpha");
    let started = mcp.request(
        "tools/call",
        json!({"name":"start_session","arguments":{
            "goal":"Close with final updates",
            "items":[{"id":"verify","text":"Run final verification","state":"doing"}]
        }}),
    );
    assert_eq!(started["result"]["isError"], false, "{started}");
    let listed = f
        .daemon
        .control("sessions.list", json!({"project":"alpha"}))
        .unwrap();
    let id = listed["sessions"][0]["id"].as_str().unwrap();
    let closed = mcp.request(
        "tools/call",
        json!({"name":"close_session","arguments":{
            "session_id":id,
            "expected_rev":1,
            "summary":"Finished and verified in one call.",
            "operations":[
                {"op":"complete","id":"verify"},
                {"op":"claim","claim":{
                    "id":"final-check","check":"final integration check","status":"PASS",
                    "item":"verify","scope":"single-call close"
                }}
            ]
        }}),
    );
    assert_eq!(closed["result"]["isError"], false, "{closed}");
    let text = closed["result"]["content"][0]["text"].as_str().unwrap();
    let session: Value = serde_json::from_str(text.split_once('\n').unwrap().1).unwrap();
    assert_eq!(session["status"], "closed");
    assert_eq!(session["rev"], 2);
    assert_eq!(session["items"][0]["state"], "done");
    assert_eq!(session["claims"].as_array().unwrap().len(), 1);
    assert_eq!(session["claims"][0]["id"], "final-check");
    assert_eq!(session["claims"][0]["status"], "PASS");
    assert!(session["attached"].is_object());

    let agent = f.daemon.credential("agent-alpha.cap");
    let handover = f
        .daemon
        .call(
            &agent,
            "session.start",
            json!({"goal":"Reconcile during handover","items":[{"id":"next","text":"Next work"}]}),
        )
        .unwrap();
    let handed_over = f
        .daemon
        .call(
            &agent,
            "session.close",
            json!({
                "id":handover["id"],"expected_rev":1,"outcome":"handover",
                "operations":[{"op":"update","id":"next","owner":"next agent"}]
            }),
        )
        .unwrap();
    assert_eq!(handed_over["status"], "handover");
    assert_eq!(handed_over["rev"], 2);
    assert_eq!(handed_over["items"][0]["owner"], "next agent");
}

#[test]
fn repeat_operations_are_idempotent_and_resume_rebinds_conversation() {
    let f = Fixture::created();
    let binding = f.daemon.binding();
    f.register(&binding, "alpha");
    f.daemon
        .control("project.propose", json!({"name":"alpha","enabled":true}))
        .unwrap();
    let agent = f.daemon.credential("agent-alpha.cap");
    let started = f
        .daemon
        .call(
            &agent,
            "session.start",
            json!({
                "goal":"Exercise harmless retries",
                "constraints":["keep scope"],
                "items":[{"id":"task","text":"Finished work","state":"done"}]
            }),
        )
        .unwrap();
    let id = started["id"].as_str().unwrap();
    let repeated = f
        .daemon
        .call(
            &agent,
            "session.update",
            json!({
                "id":id,"expected_rev":1,
                "operations":[
                    {"op":"complete","id":"task"},
                    {"op":"constrain","text":"  keep scope  "}
                ]
            }),
        )
        .unwrap();
    assert_eq!(repeated["rev"], 2);
    let warnings = repeated["warnings"].as_array().unwrap();
    assert!(warnings.iter().any(|warning| {
        warning
            .as_str()
            .is_some_and(|text| text.contains("item `task` is already done"))
    }));
    assert!(warnings.iter().all(|warning| {
        warning
            .as_str()
            .is_none_or(|text| !text.contains("constraint is already active"))
    }));
    assert!(
        repeated["changes"]
            .as_array()
            .unwrap()
            .iter()
            .any(|change| {
                change
                    .as_str()
                    .is_some_and(|text| text.contains("acknowledged Task constraint"))
            })
    );
    assert_eq!(
        f.daemon.call(
            &agent,
            "session.update",
            json!({"id":id,"expected_rev":1,"operations":[{"op":"complete","id":"task"}]})
        ),
        Err(Error::Conflict)
    );
    let current = f
        .daemon
        .call(&agent, "session.get", json!({"id":id}))
        .unwrap();
    assert_eq!(current["rev"], 2);
    assert_eq!(current["constraints"], json!(["keep scope"]));

    let waiting = f
        .daemon
        .call(
            &agent,
            "session.close",
            json!({"id":id,"expected_rev":2,"outcome":"handover"}),
        )
        .unwrap();
    assert_eq!(waiting["status"], "handover");
    let resumed = f
        .daemon
        .call(
            &agent,
            "session.start",
            json!({
                "id":id,"expected_rev":waiting["rev"],"goal":"Exercise harmless retries",
                "conversation":"resumed-conversation"
            }),
        )
        .unwrap();
    assert_eq!(resumed["status"], "open");
    assert_eq!(resumed["conversation"], "resumed-conversation");
    assert_eq!(
        resumed["takeovers"].as_array().unwrap().last().unwrap()["conversation"],
        "resumed-conversation"
    );
    let context = f
        .daemon
        .call(
            &agent,
            "context.get",
            json!({"conversation":"resumed-conversation"}),
        )
        .unwrap();
    assert_eq!(context["work_hint"]["conversation_session"]["id"], id);
}

#[test]
fn close_session_rejects_invalid_operations_without_closing() {
    let f = Fixture::created();
    let binding = f.daemon.binding();
    f.register(&binding, "alpha");
    f.daemon
        .control("project.propose", json!({"name":"alpha","enabled":true}))
        .unwrap();
    let agent = f.daemon.credential("agent-alpha.cap");
    let started = f
        .daemon
        .call(
            &agent,
            "session.start",
            json!({"goal":"Atomic close","items":[{"id":"task","text":"Finish atomically"}]}),
        )
        .unwrap();
    let id = started["id"].as_str().unwrap();
    let invalid = f.daemon.call(
        &agent,
        "session.close",
        json!({
            "id":id,"expected_rev":1,
            "operations":[
                {"op":"complete","id":"task"},
                {"op":"complete","id":"missing"}
            ]
        }),
    );
    assert!(matches!(
        invalid,
        Err(Error::InvalidWorkState { field, .. }) if field == "operations[1].id"
    ));
    let current = f
        .daemon
        .call(&agent, "session.get", json!({"id":id}))
        .unwrap();
    assert_eq!(current["status"], "open");
    assert_eq!(current["rev"], 1);
    assert_eq!(current["items"][0]["state"], "todo");
    assert!(current["claims"].as_array().is_none_or(Vec::is_empty));
    assert!(current["attached"].is_null());

    assert_eq!(
        f.daemon.call(
            &agent,
            "session.close",
            json!({
                "id":id,"expected_rev":0,
                "operations":[
                    {"op":"complete","id":"task"},
                    {"op":"claim","claim":{"check":"stale close","status":"PASS"}}
                ]
            }),
        ),
        Err(Error::Conflict)
    );
    let current = f
        .daemon
        .call(&agent, "session.get", json!({"id":id}))
        .unwrap();
    assert_eq!(current["status"], "open");
    assert_eq!(current["rev"], 1);
    assert_eq!(current["items"][0]["state"], "todo");
    assert!(current["claims"].as_array().is_none_or(Vec::is_empty));
    assert!(current["attached"].is_null());
}

#[test]
fn scoped_context_and_start_session_slice_avoid_a_second_full_read() {
    let f = Fixture::created();
    let binding = f.daemon.binding();
    f.register(&binding, "alpha");
    f.daemon
        .control("project.propose", json!({"name":"alpha","enabled":true}))
        .unwrap();
    for (operation, key, value, language) in [
        ("standing", "standing-rule", "U".repeat(1200), None),
        ("rust", "rust-rule", "R".repeat(1800), Some("rust")),
        ("python", "python-rule", "P".repeat(3500), Some("python")),
    ] {
        let mut rule = precept_core::operator::RuleOptions::default();
        rule.applies_to.languages = language.into_iter().map(str::to_owned).collect();
        f.daemon
            .mutate(
                &binding,
                operation,
                precept_write::Command::AuthorPreference {
                    scope: precept_write::Scope::Global,
                    key: key.into(),
                    value,
                    tags: vec!["test".into()],
                    rule,
                    channel: precept_core::operator::Channel::Cli,
                    note: None,
                },
            )
            .unwrap();
    }
    f.daemon
        .control(
            "project.label",
            json!({"name":"alpha","label":"Alpha\n Product"}),
        )
        .unwrap_err();
    f.daemon
        .control(
            "project.label",
            json!({"name":"alpha","label":"Alpha Product"}),
        )
        .unwrap();
    let agent = f.daemon.credential("agent-alpha.cap");
    let full = f.daemon.call(&agent, "context.get", json!({})).unwrap();
    assert_eq!(full["project"], "alpha");
    assert_eq!(full["project_label"], "Alpha Product");
    let selector = json!({"language":"rust"});
    let scoped = f
        .daemon
        .call(&agent, "context.get", json!({"selector":selector.clone()}))
        .unwrap();
    let by_key = |context: &Value, key: &str| {
        context["preferences"]
            .as_array()
            .unwrap()
            .iter()
            .find(|preference| preference["key"] == key)
            .unwrap()
            .clone()
    };
    assert_eq!(by_key(&scoped, "standing-rule")["value"], "U".repeat(1200));
    assert_eq!(by_key(&scoped, "rust-rule")["value"], "R".repeat(1800));
    let omitted = by_key(&scoped, "python-rule");
    assert_eq!(omitted["body_omitted"], true);
    assert!(omitted.get("value").is_none());
    assert_eq!(omitted["applies_to"]["languages"], json!(["python"]));
    assert!(serde_json::to_vec(&scoped).unwrap().len() < serde_json::to_vec(&full).unwrap().len());

    let started = f
        .daemon
        .call(
            &agent,
            "session.start",
            json!({
                "goal":"Scoped startup",
                "constraints":["do not push"],
                "include_context":true,
                "selector":selector,
            }),
        )
        .unwrap();
    assert_eq!(started["task"]["status"], "open");
    assert_eq!(started["task"]["constraints"][0]["text"], "do not push");
    assert_eq!(started["task"]["constraints"][0]["level"], "reported");
    assert_eq!(started["context"]["preferences"], scoped["preferences"]);
    assert_eq!(started["context"]["project_label"], "Alpha Product");
    assert_eq!(started["context"]["tasks"][0]["id"], started["task"]["id"]);
    assert!(
        serde_json::to_vec(&started["context"]).unwrap().len()
            < serde_json::to_vec(&full).unwrap().len()
    );
}

#[test]
fn close_session_validates_and_persists_optional_client_usage() {
    let mut f = Fixture::created();
    let binding = f.daemon.binding();
    f.register(&binding, "alpha");
    f.daemon
        .control("project.propose", json!({"name":"alpha","enabled":true}))
        .unwrap();
    let agent = f.daemon.credential("agent-alpha.cap");
    let started = f
        .daemon
        .call(
            &agent,
            "session.start",
            json!({"goal":"Measure delivery","conversation":"usage-conversation","client":"client-a"}),
        )
        .unwrap();
    let id = started["id"].as_str().unwrap();
    assert!(started.get("client_usage").is_none());

    for usage in [
        json!({"model":"bad\nmodel"}),
        json!({"model":"x".repeat(81)}),
        json!({"source":"x".repeat(49)}),
        json!({"source":"bad\nsource"}),
        json!({"source":"非ASCII"}),
        json!({"cost_estimated":"yes"}),
        json!({"input_tokens":-1}),
        json!({"unknown":1}),
    ] {
        assert!(
            f.daemon
                .call(
                    &agent,
                    "session.close",
                    json!({"id":id,"expected_rev":1,"client_usage":usage}),
                )
                .is_err()
        );
    }
    assert!(f
        .daemon
        .call(
            &agent,
            "session.update",
            json!({"id":id,"expected_rev":1,"goal":"Still open","client_usage":{"input_tokens":1}}),
        )
        .is_err());

    let closed = f
        .daemon
        .call(
            &agent,
            "session.close",
            json!({
                "id":id,"expected_rev":1,"summary":"Measured.",
                "client_usage":{"model":"  synthetic-model  ","input_tokens":120,
                    "cached_input_tokens":20,"output_tokens":30,"cost_usd_micros":42,
                    "source":"  claude_otel  ","cost_estimated":true}
            }),
        )
        .unwrap();
    assert_eq!(closed["client_usage"]["model"], "synthetic-model");
    assert_eq!(closed["client_usage"]["input_tokens"], 120);
    assert_eq!(closed["client_usage"]["cached_input_tokens"], 20);
    assert_eq!(closed["client_usage"]["output_tokens"], 30);
    assert_eq!(closed["client_usage"]["cost_usd_micros"], 42);
    assert_eq!(closed["client_usage"]["source"], "claude_otel");
    assert_eq!(closed["client_usage"]["cost_estimated"], true);
    for key in [
        "id",
        "task_id",
        "conversation",
        "started_ms",
        "closed_ms",
        "agent",
    ] {
        assert!(
            closed.get(key).is_some_and(|value| !value.is_null()),
            "{key}"
        );
    }

    f.restart("run-usage");
    let agent = f.daemon.credential("agent-alpha.cap");
    let persisted = f
        .daemon
        .call(&agent, "session.get", json!({"id":id}))
        .unwrap();
    assert_eq!(persisted["client_usage"], closed["client_usage"]);
}

#[test]
fn mcp_reconnect_finds_the_intended_session_and_preserves_other_open_work() {
    let f = Fixture::created();
    let b = f.daemon.binding();
    f.register(&b, "alpha");
    f.daemon
        .control("project.propose", json!({"name":"alpha","enabled":true}))
        .unwrap();
    let mut mcp = Mcp::start(&f.daemon, "alpha");
    let call = |mcp: &mut Mcp, name: &str, arguments: Value| {
        let reply = mcp.request("tools/call", json!({"name":name,"arguments":arguments}));
        reply["result"].clone()
    };
    let hint = |mcp: &mut Mcp, conversation: &str| {
        let response = call(
            mcp,
            "get_effective_context",
            json!({"compact":true,"conversation_id":conversation}),
        );
        assert_eq!(response["isError"], false);
        let context: Value =
            serde_json::from_str(response["content"][0]["text"].as_str().unwrap()).unwrap();
        context["work_hint"]["conversation_session"].clone()
    };
    for key in ["first", "second"] {
        assert_eq!(
            call(
                &mut mcp,
                "start_session",
                json!({"goal":key,"conversation_id":key})
            )["isError"],
            false
        );
    }
    let first = hint(&mut mcp, "first");
    let second = hint(&mut mcp, "second");
    assert_ne!(first["id"], second["id"]);
    let read = call(
        &mut mcp,
        "get_work_session",
        json!({"session_id":first["id"]}),
    );
    assert_eq!(read["isError"], false);
    let events = || {
        f.daemon
            .control("activity.list", json!({"project":"alpha"}))
            .unwrap()["events"]
            .clone()
    };
    assert_eq!(events()[0]["session"], first["id"]);
    let missed = call(
        &mut mcp,
        "get_work_session",
        json!({"session_id":"ffffffffffffffff"}),
    );
    assert_eq!(missed["isError"], true);
    assert!(events()[0]["session"].is_null());
    drop(mcp);
    let mut mcp = Mcp::start(&f.daemon, "alpha");
    assert!(hint(&mut mcp, "unrelated").is_null());
    assert_eq!(hint(&mut mcp, "first"), first);
    let missing = call(
        &mut mcp,
        "close_session",
        json!({"session_id":"missing","expected_rev":1}),
    );
    assert_eq!(missing["isError"], true);
    assert!(
        missing["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("get_effective_context")
    );
    let resume = |mcp: &mut Mcp, rev: u64| {
        call(
            mcp,
            "start_session",
            json!({
                "resume_session_id":first["id"],"expected_rev":rev,"conversation_id":"reconnected"
            }),
        )
    };
    assert_eq!(resume(&mut mcp, 9)["isError"], true);
    assert_eq!(hint(&mut mcp, "first"), first);
    assert_eq!(resume(&mut mcp, 1)["isError"], false);
    assert_eq!(
        hint(&mut mcp, "reconnected"),
        json!({"id":first["id"],"rev":2})
    );
    assert!(hint(&mut mcp, "first").is_null());
    assert_eq!(hint(&mut mcp, "second"), second);
    let listed = f
        .daemon
        .control("sessions.list", json!({"project":"alpha"}))
        .unwrap();
    let sessions = listed["sessions"].as_array().unwrap();
    assert_eq!(sessions.len(), 2);
    assert_eq!(
        sessions.iter().find(|s| s["id"] == first["id"]).unwrap()["goal"],
        "first"
    );
    let mut other = Mcp::start_with_agent(&f.daemon, "alpha", "workbuddy");
    assert_eq!(
        call(
            &mut other,
            "start_session",
            json!({"goal":"Different work","conversation_id":"second"})
        )["isError"],
        false
    );
    assert!(hint(&mut mcp, "second").is_null());
}

#[test]
fn inspecting_and_closing_other_work_does_not_redirect_memory_or_suggestions() {
    let f = Fixture::created();
    f.register(&f.daemon.binding(), "alpha");
    f.daemon
        .control("project.propose", json!({"name":"alpha","enabled":true}))
        .unwrap();
    let mut mcp = Mcp::start(&f.daemon, "alpha");
    let mut call = |name: &str, arguments: Value| {
        let reply = mcp.request("tools/call", json!({"name":name,"arguments":arguments}));
        assert_eq!(reply["result"]["isError"], false, "{name}");
        let activity = f
            .daemon
            .control("activity.list", json!({"project":"alpha"}))
            .unwrap();
        activity["events"][0]["session"].clone()
    };
    let other = call(
        "start_session",
        json!({"goal":"Reference","conversation_id":"reference"}),
    );
    let active = call(
        "start_session",
        json!({"goal":"Current","conversation_id":"current"}),
    );
    assert!(active.is_string() && other.is_string() && active != other);
    assert_eq!(call("get_work_session", json!({"session_id":other})), other);
    assert_eq!(
        call(
            "remember",
            json!({"kind":"lesson","title":"Fixture","body":"Check input length"})
        ),
        active
    );
    let notes = f
        .daemon
        .control("memories.list", json!({"project":"alpha"}))
        .unwrap();
    assert_eq!(notes["entries"][0]["session"], active);
    assert_eq!(
        call(
            "close_session",
            json!({"session_id":other,"expected_rev":1})
        ),
        other
    );
    assert_eq!(
        call(
            "suggest_rule",
            json!({"scope":"project","key":"length-check","value":"Check input length."})
        ),
        active
    );
    assert_eq!(
        call(
            "close_session",
            json!({"session_id":active,"expected_rev":1})
        ),
        active
    );
    assert_eq!(call("get_work_session", json!({"session_id":other})), other);
    assert!(call("recall", json!({"index":true})).is_null());
}

#[test]
fn delegated_mcp_sessions_share_one_task_without_sharing_a_conversation() {
    let f = Fixture::created();
    f.register(&f.daemon.binding(), "alpha");
    f.daemon
        .control("project.propose", json!({"name":"alpha","enabled":true}))
        .unwrap();
    let mut main = Mcp::start_with_agent(&f.daemon, "alpha", "codex");
    let mut worker = Mcp::start_with_agent(&f.daemon, "alpha", "kimi");
    let request = |client: &mut Mcp, name: &str, args: Value| {
        let response = client.request("tools/call", json!({"name":name,"arguments":args}));
        assert_eq!(response["result"]["isError"], false, "{response}");
    };
    let list = || {
        f.daemon
            .control("sessions.list", json!({"project":"alpha"}))
            .unwrap()
    };
    request(&mut main, "start_session", json!({"goal":"Review changes"}));
    let parent = &list()["sessions"][0];
    request(
        &mut worker,
        "start_session",
        json!({
            "goal":"Run checks","delegated_by":parent["id"],"task_id":parent["task_id"]
        }),
    );
    let sessions = list();
    let rows = sessions["sessions"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    let child = rows
        .iter()
        .find(|s| s["delegated_by"] == parent["id"])
        .unwrap();
    assert_eq!(child["task_id"], parent["task_id"]);
    assert_ne!(child["conversation"], parent["conversation"]);
    request(
        &mut worker,
        "close_session",
        json!({
            "session_id":child["id"],"expected_rev":1,
            "client_usage":{"model":"first","model_changes":["second"],"source":"self_reported"}
        }),
    );
    request(
        &mut main,
        "close_session",
        json!({
            "session_id":parent["id"],"expected_rev":1,"client_usage":{"model":"third"}
        }),
    );
    let stats = f
        .daemon
        .control("activity.stats", json!({"project":"alpha"}))
        .unwrap();
    assert_eq!(stats["coverage"]["delegated_sessions"], 1);
    assert_eq!(stats["coverage"]["model_switches"], 1);
    assert_eq!(stats["coverage"]["sessions_with_client_usage"], 0);
    assert_eq!(stats["workloads"]["multi_session_relay"]["tasks"], 1);
}

#[test]
fn operator_decision_pages_are_project_and_revision_bound() {
    let f = Fixture::created();
    let binding = f.daemon.binding();
    let git = |args: &[&str]| {
        assert!(
            Process::new("git")
                .current_dir(f.temp.path().join("alpha"))
                .args([
                    "-c",
                    "user.name=Fixture",
                    "-c",
                    "user.email=test@example.invalid"
                ])
                .args(args)
                .status()
                .unwrap()
                .success()
        );
    };
    git(&["init", "-q"]);
    git(&["commit", "--allow-empty", "-qm", "initial"]);
    for project in ["alpha", "beta"] {
        f.register(&binding, project);
        f.daemon
            .control("project.propose", json!({"name":project,"enabled":true}))
            .unwrap();
    }
    let agent = f.daemon.credential("agent-alpha.cap");
    let record = |project: &str, goal: &str| {
        let cap = f.daemon.credential(&format!("agent-{project}.cap"));
        let session = f
            .daemon
            .call(&cap, "session.start", json!({"goal":goal}))
            .unwrap();
        f.daemon.call(&cap,"session.close",json!({"id":session["id"],"expected_rev":1,
            "summary":"Unrelated private summary",
            "operations":[
                {"op":"decide","decision":{"id":"old","text":"Superseded option"}},
                {"op":"decide","decision":{"id":"new","text":"Defer rollout","reason":"Keyboard unavailable","supersedes":"old"}}
            ]})).unwrap();
    };
    let method = "sessions.decisions";
    let lookup = |args: Value| f.daemon.control(method, args);
    record("beta", "Foreign review");
    for _ in 0..6 {
        record("alpha", "Delivery review");
    }
    assert_eq!(
        f.daemon.call(&agent, method, json!({"project":"alpha"})),
        Err(Error::Unauthorized)
    );
    for invalid in [
        json!({"query":""}),
        json!({"query":null}),
        json!({"query":"a\nb"}),
        json!({"query":"a".repeat(121)}),
        json!({"cursor":"invalid"}),
        json!({"cursor":null}),
        json!({"older":true}),
        json!({"all_revisions":1}),
    ] {
        let mut args = invalid;
        args["project"] = json!("alpha");
        assert_eq!(lookup(args), Err(Error::InvalidRequest));
    }
    let first = lookup(json!({"project":"alpha","query":"KEYboard"})).unwrap();
    assert_eq!(first["total"], 6);
    assert_eq!(first["level"], "reported");
    assert_eq!(first["decisions"].as_array().unwrap().len(), 5);
    assert_eq!(first["decisions"][0]["revision_relation"], "same");
    assert_eq!(first["decisions"][0]["reason"], "Keyboard unavailable");
    for private in [
        "Superseded option",
        "Foreign review",
        "Unrelated private summary",
    ] {
        assert!(!first.to_string().contains(private));
    }
    let cursor = &first["next_cursor"];
    let next = json!({"project":"alpha","query":"keyboard","cursor":cursor});
    let second = lookup(next.clone()).unwrap();
    assert_eq!(second["decisions"].as_array().unwrap().len(), 1);
    assert!(second["next_cursor"].is_null());
    let last = &second["decisions"][0]["session_id"];
    assert!(
        first["decisions"]
            .as_array()
            .unwrap()
            .iter()
            .all(|d| &d["session_id"] != last)
    );
    for invalid in [
        json!({"project":"alpha","cursor":cursor}),
        json!({"project":"beta","query":"keyboard","cursor":cursor}),
        json!({"project":"alpha","query":"keyboard","cursor":cursor,"all_revisions":true}),
    ] {
        assert_eq!(lookup(invalid), Err(Error::Conflict));
    }
    // Run from a linked worktree on a different commit. Operator lookup
    // still compares against the checkout registered for alpha.
    git(&["worktree", "add", "--detach", "-q", "../linked", "HEAD"]);
    let linked = f.temp.path().join("linked");
    assert!(
        Process::new("git")
            .current_dir(&linked)
            .args([
                "-c",
                "user.name=Fixture",
                "-c",
                "user.email=test@example.invalid",
                "commit",
                "--allow-empty",
                "-qm",
                "linked"
            ])
            .status()
            .unwrap()
            .success()
    );
    let output = Process::new(exe("precept"))
        .current_dir(&linked)
        .arg("--runtime-dir")
        .arg(&f.daemon.location.runtime_dir)
        .arg("--endpoint")
        .arg(&f.daemon.location.endpoint)
        .args([
            "session",
            "decisions",
            "alpha",
            "--query",
            "keyboard",
            "--cursor",
            cursor.as_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(output.status.success());
    assert_eq!(
        serde_json::from_slice::<Value>(&output.stdout).unwrap(),
        second
    );
    f.daemon
        .control("sessions.delete", json!({"project":"alpha","id":last}))
        .unwrap();
    assert_eq!(lookup(next), Err(Error::Conflict));
    assert_eq!(
        lookup(json!({"project":"alpha","query":"rollout"})).unwrap()["total"],
        5
    );
    record("alpha", "Delivery review");
    let page = lookup(json!({"project":"alpha","query":"Delivery"})).unwrap();
    assert_eq!(page["total"], 6);
    git(&["commit", "--allow-empty", "-qm", "advance"]);
    assert_eq!(
        lookup(json!({"project":"alpha","query":"Delivery","cursor":page["next_cursor"]})),
        Err(Error::Conflict)
    );
    let current = lookup(json!({"project":"alpha"})).unwrap();
    assert_eq!(current["total"], 0);
    assert_eq!(current["excluded_revisions"], 6);
    for (project, relation, count) in [("alpha", "different", 6), ("beta", "unknown", 1)] {
        let previous = lookup(json!({"project":project,"all_revisions":true})).unwrap();
        assert_eq!(previous["total"], count);
        assert_eq!(previous["decisions"][0]["revision_relation"], relation);
    }
}

#[test]
fn operator_lookup_does_not_promote_carried_or_landed_decisions() {
    let f = Fixture::created();
    f.register(&f.daemon.binding(), "alpha");
    f.daemon
        .control("project.propose", json!({"name":"alpha","enabled":true}))
        .unwrap();
    let agent = f.daemon.credential("agent-alpha.cap");
    let call = |method: &str, params: Value| f.daemon.call(&agent, method, params).unwrap();
    let lookup = || {
        f.daemon
            .control(
                "sessions.decisions",
                json!({"project":"alpha","all_revisions":true}),
            )
            .unwrap()
    };
    let start = call("session.start", json!({"goal":"Release planning"}));
    let previous = call(
        "session.update",
        json!({"id":start["id"],"expected_rev":1,"operations":[
            {"op":"decide","decision":{"id":"carry","text":"Retest later"}}
        ]}),
    );
    assert_eq!(lookup()["total"], 0);
    let next = call(
        "session.start",
        json!({"continues_session":previous["id"],"expected_rev":previous["rev"]}),
    );
    assert_eq!(next["decisions"][0]["carried"], true);
    call(
        "session.close",
        json!({"id":next["id"],"expected_rev":next["rev"],"operations":[
            {"op":"decide","decision":{"id":"publish","text":"Document procedure","files":["AGENTS.md"]}},
            {"op":"land","id":"publish"},
            {"op":"decide","decision":{"id":"keep","text":"Wait for review"}}
        ]}),
    );
    let result = lookup();
    assert_eq!(result["total"], 1);
    assert_eq!(result["decisions"][0]["decision_id"], "keep");
    assert!(result["decisions"][0]["reason"].is_null());
}
