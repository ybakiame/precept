//! Project memory through a real daemon: agents keep notes only where the
//! operator allows agent writes, every agent reads them back in context and
//! in the session-start briefing (environment first), recall ranks and
//! counts, and the operator edits, pins, restores, deletes and clears them.
//! Kept outside the Profile.
#[allow(dead_code)]
#[path = "support/mcp.rs"]
mod mcp;
#[allow(dead_code)] // Shared harness; this suite uses part of it.
mod support;
use mcp::Mcp;
use precept_ipc::Error;
use serde_json::{Value, json};
use support::*;

#[test]
fn replacement_and_dispute_change_delivery_without_erasing_operator_history() {
    let f = Fixture::created();
    let binding = f.daemon.binding();
    f.register(&binding, "alpha");
    f.register(&binding, "beta");
    for name in ["alpha", "beta"] {
        f.daemon
            .control("project.propose", json!({"name":name,"enabled":true}))
            .unwrap();
    }
    let alpha = f.daemon.credential("agent-alpha.cap");
    let beta = f.daemon.credential("agent-beta.cap");
    let call = |method, params| f.daemon.call(&alpha, method, params);
    let add = |title, body| {
        call(
            "memory.remember",
            json!({"kind":"environment","title":title,"body":body}),
        )
        .unwrap()["entry"]
            .clone()
    };
    let old = add("Fixture routing", "Send results to the old worker.");
    let other = add("Fixture storage", "The writer owns the fixture.");
    let old_id = old["id"].as_str().unwrap();
    let other_id = other["id"].as_str().unwrap();
    let replacement = json!({"kind":"lesson","title":"Fixture routes to the new worker","body":"Send results to the new worker.","replaces":old_id,"client":"fixture agent"});
    for (method, params) in [
        ("memory.remember", replacement.clone()),
        (
            "memory.dispute",
            json!({"id":other_id,"revision":1,"reason":"The test contradicts it."}),
        ),
    ] {
        assert_eq!(f.daemon.call(&beta, method, params), Err(Error::NotFound));
    }
    assert_eq!(
        call(
            "memory.remember",
            json!({"kind":"environment","title":"fixture routing","body":"New routing","replaces":old_id})
        ),
        Err(Error::MemorySelfReplacement)
    );
    let new = call("memory.remember", replacement.clone()).unwrap()["entry"].clone();
    assert_eq!(
        call("memory.remember", replacement),
        Err(Error::MemoryReplaced)
    );
    let pinned = f
        .daemon
        .control(
            "memories.edit",
            json!({"project":"alpha","id":other_id,"pinned":true}),
        )
        .unwrap();
    assert_eq!(pinned["entry"]["pinned"], true);
    let dispute = json!({"id":other_id,"revision":1,"reason":"  Fixture test\n disagrees. ","client":"fixture reviewer"});
    let disputed = call("memory.dispute", dispute.clone()).unwrap();
    assert_eq!(disputed["entry"]["body"], other["body"]);
    assert_eq!(disputed["entry"]["disputed"]["by"], "fixture reviewer");
    assert_eq!(
        disputed["entry"]["disputed"]["reason"],
        "Fixture test disagrees."
    );
    assert!(disputed["entry"]["disputed"]["at_ms"].as_u64().unwrap() > 0);
    assert_eq!(
        call(
            "memory.reaffirm",
            json!({"id":other_id,"revision":1,"use_only":false,"basis":"Fresh test"})
        ),
        Err(Error::MemoryDisputed)
    );
    assert_eq!(
        call("memory.forget", json!({"id":other_id})),
        Err(Error::MemoryDisputed)
    );
    assert_eq!(
        call("memories.restore", json!({"project":"alpha","id":other_id})),
        Err(Error::Unauthorized)
    );
    for index in [false, true] {
        let hits = call("memory.recall", json!({"index":index})).unwrap();
        let hits = hits["entries"].as_array().unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0]["id"], new["id"]);
    }
    let context = call("context.get", json!({})).unwrap();
    assert_eq!(context["memory"]["environment"], json!([]));
    assert_eq!(context["memory"]["relevant"][0]["id"], new["id"]);
    let briefing =
        precept_core::briefing::render("alpha", &context, precept_core::briefing::Moment::Start);
    assert!(briefing.contains("Fixture routes to the new worker"));
    assert!(!briefing.contains("Fixture routing") && !briefing.contains("Fixture storage"));
    let archive = call("memory.get", json!({"id":old_id})).unwrap();
    assert_eq!(archive["entry"]["replaced_by"], new["id"]);
    assert_eq!(archive["entry"]["history"][0]["by"], "fixture agent");
    assert_eq!(archive["entry"]["history"][0]["replaced_by"], new["id"]);
    let list = || {
        f.daemon
            .control("memories.list", json!({"project":"alpha"}))
            .unwrap()
    };
    assert_eq!(list()["entries"].as_array().unwrap().len(), 3);
    let restored = f
        .daemon
        .control("memories.restore", json!({"project":"alpha","id":other_id}))
        .unwrap();
    assert_eq!(restored["entry"]["body"], other["body"]);
    assert!(restored["entry"]["disputed"].is_null());
    assert_eq!(
        call("context.get", json!({})).unwrap()["memory"]["environment"][0]["id"],
        other_id
    );
    call("memory.dispute", dispute).unwrap();
    f.daemon
        .control("memories.delete", json!({"project":"alpha","id":other_id}))
        .unwrap();
    assert_eq!(
        call("memory.get", json!({"id":other_id})),
        Err(Error::NotFound)
    );
    assert_eq!(list()["entries"].as_array().unwrap().len(), 2);
}

#[test]
fn session_start_suggests_titles_matching_current_work() {
    let f = Fixture::created();
    let binding = f.daemon.binding();
    f.register(&binding, "alpha");
    f.daemon
        .control("project.propose", json!({"name":"alpha","enabled":true}))
        .unwrap();
    let alpha = f.daemon.credential("agent-alpha.cap");
    let call = |method, params| f.daemon.call(&alpha, method, params).unwrap();
    let add = |kind, title, body| {
        call(
            "memory.remember",
            json!({"kind":kind,"title":title,"body":body}),
        )["entry"]["id"]
            .clone()
    };
    let ascii = add("lesson", "Compiler cache", "Use the verified fixtures.");
    let chinese = add("lesson", "构建缓存", "Use the cached artifacts.");
    let body = add(
        "caution",
        "Pipeline prerequisites",
        "Compiler cache before compiling.",
    );
    let unrelated = add("lesson", "Notes on recompiling", "Keep output short.");
    let fading = add(
        "lesson",
        "Compiler cache sizing",
        "Measure through the test runner.",
    );
    let used = add("lesson", "Compiler cache replay", "Re-run checks.");
    call("memory.recall", json!({"query":"replay"}));
    let disputed = add("caution", "Cache eviction", "The behavior is under review.");
    call(
        "memory.dispute",
        json!({"id":disputed,"revision":1,"reason":"The checks disagree."}),
    );
    let replaced = add(
        "lesson",
        "Compiler cache defaults",
        "A previous configuration.",
    );
    call(
        "memory.remember",
        json!({"kind":"lesson","title":"Current configuration","body":"Read the fixtures.","replaces":replaced}),
    );
    let resolved = add(
        "attempt",
        "Compiler cache investigation",
        "Inspect alternate methods.",
    );
    call(
        "memory.remember",
        json!({"kind":"lesson","title":"Preferred approach","body":"Use the fixtures.","resolves":resolved}),
    );

    // A search alone cannot extend the confirmation window.
    let path = f.temp.path().join("daemon-state/memory-alpha.json");
    let mut state: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    for entry in state["entries"].as_array_mut().unwrap() {
        if entry["id"] == fading || entry["id"] == used {
            entry["confirmed_ms"] =
                json!(entry["confirmed_ms"].as_u64().unwrap() - 40 * 86_400_000);
        }
    }
    std::fs::write(path, state.to_string()).unwrap();
    let starts = call(
        "session.start",
        json!({"goal":"Review Compiler, cache!", "items":[{"text":"Check compiling."}]}),
    );
    let notes = starts["relevant_notes"].as_array().unwrap();
    assert_eq!(notes.len(), 2);
    assert_eq!(notes[0]["id"], ascii);
    assert_eq!(notes[1]["id"], body);
    assert!(call("memory.get", json!({"id":unrelated}))["entry"]["recalls"] == 0);
    let starts = call("session.start", json!({"goal":"检查构建缓存行为"}));
    assert_eq!(
        starts["relevant_notes"],
        json!([{"id":chinese,"kind":"lesson","title":"构建缓存"}])
    );
    let starts = call(
        "session.start",
        json!({"goal":"Inspect output", "items":[{"text":"复核构建缓存"}]}),
    );
    assert_eq!(starts["relevant_notes"][0]["id"], chinese);
}

#[test]
fn agents_keep_project_memory_and_the_operator_governs_it() {
    let f = Fixture::created();
    let b = f.daemon.binding();
    f.register(&b, "alpha");
    let agent = f.daemon.credential("agent-alpha.cap");
    let call = |method: &str, params: Value| f.daemon.call(&agent, method, params);
    let node =
        json!({"kind":"environment","title":"Node","body":"Node 22 via mise","client":"codex 1.0"});
    // Off until the operator allows this project's agents to write.
    assert_eq!(
        call("memory.remember", node.clone()),
        Err(Error::Unauthorized)
    );
    f.daemon
        .control("project.propose", json!({"name":"alpha","enabled":true}))
        .unwrap();
    let added = call("memory.remember", node.clone()).unwrap();
    assert_eq!(added["status"], "added");
    assert_eq!(added["entry"]["by"], "codex 1.0");
    let id = added["entry"]["id"].as_str().unwrap().to_owned();
    assert_eq!(
        call("memory.remember", node).unwrap()["status"],
        "unchanged"
    );
    call(
        "memory.remember",
        json!({"kind":"caution","title":"WSL 路径","body":"/mnt/c 下构建很慢"}),
    )
    .unwrap();
    // Malformed: an unknown kind, an unknown field, a missing body.
    for bad in [
        json!({"kind":"rule","title":"x","body":"y"}),
        json!({"kind":"lesson","title":"x","body":"y","extra":1}),
        json!({"kind":"lesson","title":"x"}),
    ] {
        assert_eq!(call("memory.remember", bad), Err(Error::InvalidRequest));
    }
    // Context and briefing carry it, environment first.
    let context = call("context.get", json!({})).unwrap();
    assert_eq!(context["memory"]["counts"]["environment"], 1);
    assert_eq!(context["memory"]["environment"][0]["title"], "Node");
    assert_eq!(context["memory"]["relevant"][0]["kind"], "caution");
    assert!(context["memory"]["relevant"][0].get("body").is_none());
    assert!(context["memory"]["environment"][0].get("body").is_none());
    let hits = call("memory.recall", json!({"query":"很慢"})).unwrap();
    assert_eq!(hits["entries"].as_array().unwrap().len(), 1);
    assert_eq!(hits["entries"][0]["recalls"], 1);
    // Index mode: one line per note without the body; a fetch by id returns
    // the full note and counts no recall.
    let index = call("memory.recall", json!({"query":"很慢","index":true})).unwrap();
    assert_eq!(index["index"], true);
    let line = &index["entries"][0];
    assert!(line.get("body").is_none());
    assert!(line["weight"].as_f64().is_some());
    let note_id = line["id"].as_str().unwrap().to_owned();
    let full = call("memory.get", json!({"id":note_id})).unwrap();
    assert_eq!(full["entry"]["body"], "/mnt/c 下构建很慢");
    assert_eq!(full["entry"]["unverified_days"], 0);
    assert!(full["entry"].get("notice").is_none());
    assert_eq!(
        call("memory.get", json!({"id":"zz"})),
        Err(Error::InvalidRequest)
    );
    // A reaffirmation may state what verified the note.
    let affirmed = call(
        "memory.reaffirm",
        json!({"id":note_id,"revision":1,"use_only":false,"basis":"checked on this machine"}),
    )
    .unwrap();
    assert_eq!(affirmed["entry"]["basis"], "checked on this machine");
    // Agents cannot use the operator's methods, nor the operator an agent's.
    assert_eq!(
        call("memories.list", json!({"project":"alpha"})),
        Err(Error::Unauthorized)
    );
    assert_eq!(
        f.daemon.control("memory.recall", json!({})).err(),
        Some(Error::Unauthorized)
    );
    // The operator edits (a correction kept in history), pins and restores.
    let edited = f
        .daemon
        .control(
            "memories.edit",
            json!({"project":"alpha","id":id,"body":"Node 24 via mise","pinned":true}),
        )
        .unwrap();
    assert_eq!(edited["entry"]["edited_by_operator"], true);
    assert_eq!(edited["entry"]["pinned"], true);
    assert_eq!(edited["entry"]["history"][0]["body"], "Node 22 via mise");
    let restored = f
        .daemon
        .control(
            "memories.restore",
            json!({"project":"alpha","id":id,"index":0}),
        )
        .unwrap();
    assert_eq!(restored["entry"]["body"], "Node 22 via mise");
    let listed = f
        .daemon
        .control("memories.list", json!({"project":"alpha"}))
        .unwrap();
    assert_eq!(listed["entries"][0]["id"], id.as_str(), "pinned first");
    assert!(listed["entries"][0]["weight"].as_f64().unwrap() > 1000.0);
    assert_eq!(
        f.daemon
            .control("memories.list", json!({"project":"nope"}))
            .err(),
        Some(Error::NotFound)
    );
    // An agent cannot forget a note the operator pinned or edited; the
    // operator clears it.
    assert_eq!(
        call("memory.forget", json!({"id":id})),
        Err(Error::MemoryProtected)
    );
    assert_eq!(
        f.daemon
            .control("memories.clear", json!({"project":"alpha"}))
            .unwrap()["cleared"],
        2,
        "the protected note and the other agent note"
    );
    // Every agent call is in the project's activity.
    let events = f
        .daemon
        .control("activity.list", json!({"project":"alpha"}))
        .unwrap();
    assert!(
        events["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["kind"] == "memory" && e["outcome"] == "ok")
    );
    // Memory never touches the Profile.
    assert!(
        f.temp
            .path()
            .join("daemon-state/memory-alpha.json")
            .exists()
    );
}

#[test]
fn a_note_that_keeps_holding_is_filed_once_as_a_suggested_rule() {
    let f = Fixture::created();
    let b = f.daemon.binding();
    f.register(&b, "alpha");
    f.daemon
        .control("project.propose", json!({"name":"alpha","enabled":true}))
        .unwrap();
    let agent = f.daemon.credential("agent-alpha.cap");
    let call = |method: &str, params: Value| f.daemon.call(&agent, method, params);
    let lesson = json!({"kind":"lesson","title":"Run nextest","body":"Use cargo nextest run; cargo test misses the doctests split."});
    let id = call("memory.remember", lesson.clone()).unwrap()["entry"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let suggested = || {
        f.daemon
            .control(
                "profile.preferences.list",
                json!({"scope":{"kind":"project","name":"alpha"},"after_id":0}),
            )
            .unwrap()["records"]
            .as_array()
            .unwrap()
            .clone()
    };
    call(
        "memory.reaffirm",
        json!({"id":id,"revision":1,"use_only":false,"basis":"Fresh test"}),
    )
    .unwrap();
    assert_eq!(
        call("memory.remember", lesson.clone()).unwrap()["status"],
        "unchanged"
    );
    call(
        "memory.reaffirm",
        json!({"id":id,"revision":1,"use_only":false,"basis":"Second test"}),
    )
    .unwrap();
    assert!(suggested().is_empty(), "two confirmations are not enough");
    let third = call(
        "memory.reaffirm",
        json!({"id":id,"revision":1,"use_only":false,"basis":"Fresh test"}),
    )
    .unwrap();
    assert!(third["entry"]["proposed"].is_string());
    let records = suggested();
    assert_eq!(records.len(), 1);
    assert_eq!(records[0]["key"], "run-nextest");
    assert_eq!(records[0]["status"], "suggested");
    assert_eq!(records[0]["origin"], "agent");
    assert_eq!(records[0]["tags"], json!(["lesson", "memory"]));
    // Once: more confirmations file nothing more.
    call(
        "memory.reaffirm",
        json!({"id":id,"revision":1,"use_only":false,"basis":"Fresh test"}),
    )
    .unwrap();
    assert_eq!(suggested().len(), 1);
    // Environment notes stay memory.
    let env = json!({"kind":"environment","title":"Node","body":"Node 22"});
    let env_id = call("memory.remember", env).unwrap()["entry"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    for _ in 0..4 {
        call(
            "memory.reaffirm",
            json!({"id":env_id,"revision":1,"use_only":false,"basis":"Fresh test"}),
        )
        .unwrap();
    }
    assert_eq!(suggested().len(), 1);
}

#[test]
fn a_lesson_marks_the_attempt_it_resolves_and_recall_shows_the_counts() {
    let f = Fixture::created();
    let b = f.daemon.binding();
    f.register(&b, "alpha");
    f.daemon
        .control("project.propose", json!({"name":"alpha","enabled":true}))
        .unwrap();
    let agent = f.daemon.credential("agent-alpha.cap");
    let call = |method: &str, params: Value| f.daemon.call(&agent, method, params);
    let attempt = call(
        "memory.remember",
        json!({"kind":"attempt","title":"Linux screenshots","body":"Blocked by the dev host"}),
    )
    .unwrap()["entry"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    // Only remember names what a lesson resolves.
    assert_eq!(
        call("memory.reaffirm", json!({"id":attempt,"resolves":attempt})),
        Err(Error::InvalidRequest)
    );
    let lesson = call(
        "memory.remember",
        json!({"kind":"lesson","title":"Screenshots through Windows","body":"Use PrintWindow","resolves":attempt}),
    )
    .unwrap()["entry"]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    call(
        "memory.reaffirm",
        json!({"id":lesson,"revision":1,"use_only":false,"basis":"Fresh test"}),
    )
    .unwrap();
    let lines =
        call("memory.recall", json!({"query":"screenshots","index":true})).unwrap()["entries"]
            .clone();
    let line = |id: &str| {
        lines
            .as_array()
            .unwrap()
            .iter()
            .find(|l| l["id"] == id)
            .cloned()
            .unwrap()
    };
    assert_eq!(line(&attempt)["resolved_by"], lesson.as_str());
    assert_eq!(line(&lesson)["confirmations"], 1);
    assert_eq!(line(&lesson)["recalls"], 1, "this read counts");
    // The context carries the lesson, not the resolved attempt.
    let context = f
        .daemon
        .control("context.get", json!({"project":"alpha"}))
        .unwrap();
    let relevant = context["memory"]["relevant"].to_string();
    assert!(relevant.contains(&lesson) && !relevant.contains(&attempt));
}

#[test]
fn memory_upkeep_recoverable_forget_and_tidy_prompt_work_end_to_end() {
    let f = Fixture::created();
    let b = f.daemon.binding();
    f.register(&b, "alpha");
    f.daemon
        .control("project.propose", json!({"name":"alpha","enabled":true}))
        .unwrap();
    let mut mcp = Mcp::start_with_agent(&f.daemon, "alpha", "claude");

    // Verify prompts capability: prompts/list and prompts/get (`tidy-memory`).
    let listed_prompts = mcp.request("prompts/list", json!({}));
    assert_eq!(
        listed_prompts["result"]["prompts"][0]["name"],
        "tidy-memory"
    );
    let prompt = mcp.request("prompts/get", json!({"name": "tidy-memory"}));
    let prompt_text = prompt["result"]["messages"][0]["content"]["text"]
        .as_str()
        .unwrap();
    assert!(prompt_text.contains("upkeep"));
    assert!(prompt_text.contains("dispute"));
    let unknown_prompt = mcp.request("prompts/get", json!({"name": "no-such"}));
    assert_eq!(unknown_prompt["error"]["code"], -32602);

    // Start a work session so notes written now are attributed to this session.
    let started = mcp.request(
        "tools/call",
        json!({"name":"start_session","arguments":{"goal":"Tidy memory"}}),
    );
    assert_eq!(started["result"]["isError"], false);

    // Write notes from this agent and another agent directly via IPC.
    let r1 = mcp.request(
        "tools/call",
        json!({"name":"remember","arguments":{"kind":"caution","title":"Build cache flag","body":"Use --offline."}}),
    );
    assert_eq!(r1["result"]["isError"], false);
    let r2 = mcp.request(
        "tools/call",
        json!({"name":"remember","arguments":{"kind":"attempt","title":"Tried mirror","body":"Timed out."}}),
    );
    assert_eq!(r2["result"]["isError"], false);
    let agent_cred = f.daemon.credential("agent-alpha.cap");
    let dup = f
        .daemon
        .call(
            &agent_cred,
            "memory.remember",
            json!({"kind":"caution","title":"Build cache flags","body":"Also offline.","client":"codex"}),
        )
        .unwrap()["entry"]["id"]
        .as_str()
        .unwrap()
        .to_owned();

    // `recall` with `mine: true` returns only claude's notes.
    let mine = mcp.request(
        "tools/call",
        json!({"name":"recall","arguments":{"mine":true}}),
    );
    let mine_text = mine["result"]["content"][0]["text"].as_str().unwrap();
    assert!(mine_text.contains("Build cache flag"));
    assert!(!mine_text.contains("Build cache flags"));

    // `recall` with `upkeep: true` surfaces session notes first, then duplicate.
    let upkeep = mcp.request(
        "tools/call",
        json!({"name":"recall","arguments":{"upkeep":true}}),
    );
    let upkeep_text = upkeep["result"]["content"][0]["text"].as_str().unwrap();
    assert!(
        upkeep_text.contains("written in this session"),
        "{upkeep_text}"
    );
    assert!(
        upkeep_text.contains("possible duplicate of"),
        "{upkeep_text}"
    );
    assert!(
        upkeep_text.find("written in this session").unwrap()
            < upkeep_text.find("possible duplicate of").unwrap()
    );

    // Agent forgets the duplicate -> recoverable for 14 days; operator can list,
    // restore or permanently delete; agents cannot call operator forgotten IPC.
    let forgot = mcp.request(
        "tools/call",
        json!({"name":"forget","arguments":{"id": dup}}),
    );
    assert_eq!(forgot["result"]["isError"], false);
    assert!(
        forgot["result"]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("recoverable")
    );
    assert_eq!(
        f.daemon.call(
            &agent_cred,
            "memories.forgotten.list",
            json!({"project":"alpha"})
        ),
        Err(Error::Unauthorized)
    );
    let forgotten = f
        .daemon
        .control("memories.forgotten.list", json!({"project":"alpha"}))
        .unwrap();
    assert_eq!(forgotten["entries"].as_array().unwrap().len(), 1);
    assert_eq!(forgotten["entries"][0]["id"], dup);
    let request = json!({"project":"alpha","id":dup});
    assert_eq!(
        f.daemon
            .call(&agent_cred, "memories.forgotten.delete", request),
        Err(Error::Unauthorized)
    );

    let restored = f
        .daemon
        .call(
            &f.daemon.credential("operator.cap"),
            "memories.forgotten.restore",
            json!({"project":"alpha","id": dup}),
        )
        .unwrap();
    assert_eq!(restored["entry"]["id"], dup);
    assert!(
        f.daemon
            .control("memories.forgotten.list", json!({"project":"alpha"}))
            .unwrap()["entries"]
            .as_array()
            .unwrap()
            .is_empty()
    );

    // Forget again, then operator deletes permanently.
    mcp.request(
        "tools/call",
        json!({"name":"forget","arguments":{"id": dup}}),
    );
    f.daemon
        .call(
            &f.daemon.credential("operator.cap"),
            "memories.forgotten.delete",
            json!({"project":"alpha","id": dup}),
        )
        .unwrap();
    assert!(
        f.daemon
            .control("memories.forgotten.list", json!({"project":"alpha"}))
            .unwrap()["entries"]
            .as_array()
            .unwrap()
            .is_empty()
    );
}

#[test]
fn stats_distinguish_explicit_body_reads_from_search_matches_and_indexes() {
    let mut f = Fixture::created();
    let binding = f.daemon.binding();
    for project in ["alpha", "beta"] {
        f.register(&binding, project);
    }
    f.daemon
        .control("project.propose", json!({"name":"alpha","enabled":true}))
        .unwrap();
    let agent = f.daemon.credential("agent-alpha.cap");
    let call = |method, params| f.daemon.call(&agent, method, params);
    let stats = |project: &str, since_ms: u64| {
        f.daemon
            .control(
                "activity.stats",
                json!({"project":project,"since_ms":since_ms}),
            )
            .unwrap()
    };
    let add = |title: &str| {
        call(
            "memory.remember",
            json!({"kind":"lesson","title":title,"body":"Synthetic guidance"}),
        )
        .unwrap()["entry"]["id"]
            .clone()
    };
    let id = add("First fixture");
    add("Second fixture");
    for _ in 0..2 {
        let read = call("memory.get", json!({"id":id})).unwrap();
        assert_eq!(read["entry"]["recalls"], 0);
    }
    assert_eq!(
        call("memory.get", json!({"id":"0000000000000000"})),
        Err(Error::NotFound)
    );
    call("memory.recall", json!({"index":true})).unwrap();
    call("memory.recall", json!({"query":"unmatchedterm"})).unwrap();
    call("memory.recall", json!({"limit":1})).unwrap();
    let upkeep = call("memory.recall", json!({"upkeep":true})).unwrap();
    let s = stats("alpha", 0);
    assert_eq!(
        s["memory_reads"],
        json!({"by_id":2,"search_bodies":1,"index_entries":2,
        "upkeep_entries":upkeep["entries"].as_array().unwrap().len(),"unclassified_calls":0})
    );
    assert_eq!(s["memory_reuse"]["recalled"], 2);
    let retained = &s["memory_reuse"]["retained"];
    assert_eq!(retained["fetch"], 2);
    assert_eq!(retained["index"], 2);
    assert_eq!(retained["body"], 1);
    assert_eq!(retained["with_task"], 0);
    assert_eq!(
        stats("alpha", u64::MAX)["memory_reuse"]["retained"]["total"],
        0
    );
    assert_eq!(stats("beta", 0)["memory_reuse"]["retained"]["total"], 0);
    assert!(!s.to_string().contains(id.as_str().unwrap()));
    assert_eq!(stats("alpha", u64::MAX)["memory_reads"]["by_id"], 0);
    assert_eq!(stats("beta", 0)["memory_reads"]["search_bodies"], 0);
    assert_eq!(stats("alpha", 0)["memory_reads"], s["memory_reads"]);
    f.restart("replay-reads");
    let replay = f
        .daemon
        .control("activity.stats", json!({"project":"alpha"}))
        .unwrap();
    assert_eq!(replay["memory_reads"], s["memory_reads"]);
    assert_eq!(&replay["memory_reuse"]["retained"], retained);
    let activity = f
        .daemon
        .control("activity.list", json!({"project":"alpha"}))
        .unwrap();
    assert_eq!(activity["chain"]["ok"], true);
    for private in [
        id.as_str().unwrap(),
        "First fixture",
        "Synthetic guidance",
        "unmatchedterm",
    ] {
        assert!(!activity.to_string().contains(private));
    }
}

#[test]
fn memory_reports_bind_to_the_returned_revision_and_project_session() {
    let f = Fixture::created();
    let b = f.daemon.binding();
    for project in ["alpha", "beta"] {
        f.register(&b, project);
        f.daemon
            .control("project.propose", json!({"name":project,"enabled":true}))
            .unwrap();
    }
    let agent = f.daemon.credential("agent-alpha.cap");
    let call = |method, params| f.daemon.call(&agent, method, params);
    let current = || {
        f.daemon
            .control("memories.list", json!({"project":"alpha"}))
            .unwrap()["entries"][0]
            .clone()
    };
    let session = call("session.start", json!({"goal":"Inspect fixture"})).unwrap();
    let sid = &session["id"];
    let note = call(
        "memory.remember",
        json!({"kind":"lesson","title":"Fixture","body":"Check output","session":sid}),
    )
    .unwrap();
    let id = &note["entry"]["id"];
    assert_eq!(note["entry"]["revision"], 1);
    assert!(note["entry"]["confirmed_on"].is_null());
    assert!(note["entry"].get("events").is_none());
    assert!(session["task_id"].is_string());
    assert_eq!(
        current()["events"][0]["origin"]["task_id"],
        session["task_id"]
    );
    for index in [true, false] {
        let hit = call("memory.recall", json!({"index":index,"session":sid})).unwrap();
        assert_eq!(hit["entries"][0]["revision"], 1);
        assert!(hit["entries"][0].get("events").is_none());
    }
    call("memory.get", json!({"id":id,"session":sid})).unwrap();
    let used = call(
        "memory.reaffirm",
        json!({"id":id,"revision":1,"use_only":true,"session":sid}),
    )
    .unwrap();
    assert_eq!(used["entry"]["confirmations"], 0);
    assert_eq!(used["entry"]["weight"], note["entry"]["weight"]);
    assert_eq!(used["entry"]["confirmed_ms"], note["entry"]["confirmed_ms"]);
    let events = current()["events"].as_array().unwrap().clone();
    assert_eq!(
        events
            .iter()
            .map(|v| v["action"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["used", "fetch", "body", "index", "written"]
    );
    for event in events {
        assert_eq!(
            event["origin"],
            json!({"session":sid,"task_id":session["task_id"]})
        );
    }
    for args in [
        json!({"id":id,"use_only":true}),
        json!({"id":id,"revision":null}),
        json!({"id":id,"revision":1,"use_only":false}),
        json!({"id":id,"revision":1,"basis":"No explicit decision"}),
        json!({"id":id,"checkout":{"branch":"override"}}),
        json!({"id":id,"revision":1,"use_only":true,"basis":"test"}),
        json!({"id":id,"revision":1,"scope":{"check":"build"}}),
        json!({"id":id,"revision":1,"use_only":false,"basis":"test","scope":{"check":"test","platform":"a/b"}}),
        json!({"id":id,"revision":1,"use_only":false,"basis":"test","scope":{"check":"test","head":"abc"}}),
    ] {
        assert_eq!(call("memory.reaffirm", args), Err(Error::InvalidRequest));
    }
    let second = call(
        "session.start",
        json!({"goal":"Verify fixture","task_id":session["task_id"]}),
    )
    .unwrap();
    assert_ne!(second["id"], *sid);
    let verify = json!({"id":id,"revision":1,"use_only":false,"basis":"checked generated output","scope":{"check":"build","toolchain":"fixture 2.0","dependency":"@fixture/widget@1.0","platform":"test","mode":"debug"},"session":second["id"]});
    call("memory.reaffirm", verify.clone()).unwrap();
    let before = current();
    let duplicate = call(
        "memory.remember",
        json!({"kind":"lesson","title":"Fixture","body":"Check output"}),
    )
    .unwrap();
    assert_eq!(duplicate["status"], "unchanged");
    assert_eq!(current(), before);
    for scope in [json!({"check":"build","platform":"iOS"}), Value::Null] {
        let mut wrong = verify.clone();
        let mut dispute = json!({"id":id,"revision":1,"reason":"Different target"});
        if scope.is_null() {
            wrong.as_object_mut().unwrap().remove("scope");
        } else {
            wrong["scope"] = scope.clone();
            dispute["scope"] = scope;
        }
        assert_eq!(call("memory.reaffirm", wrong), Err(Error::Conflict));
        assert_eq!(call("memory.dispute", dispute), Err(Error::Conflict));
    }
    assert_eq!(current(), before);
    assert_eq!(current()["scope"], verify["scope"]);
    assert_eq!(
        current()["events"][0]["origin"]["task_id"],
        session["task_id"]
    );
    assert_eq!(current()["events"][0]["origin"]["session"], second["id"]);
    let dispute = call(
        "memory.dispute",
        json!({"id":id,"revision":1,"scope":verify["scope"],"reason":"Conflicting output"}),
    )
    .unwrap();
    assert_eq!(dispute["entry"]["scope"], verify["scope"]);
    f.daemon
        .control("memories.restore", json!({"project":"alpha","id":id}))
        .unwrap();
    let edit = call(
        "memory.remember",
        json!({"kind":"lesson","title":"Fixture","body":"Check runtime","session":second["id"]}),
    )
    .unwrap();
    assert_eq!(edit["entry"]["revision"], 2);
    assert!(edit["entry"]["basis"].is_null() && edit["entry"]["scope"].is_null());
    assert_eq!(edit["entry"]["history"][0]["revision"], 1);
    assert!(edit["entry"]["history"][0].get("confirmation").is_none());
    assert_eq!(
        current()["history"][0]["confirmation"]["scope"],
        verify["scope"]
    );
    assert_eq!(call("memory.reaffirm", verify), Err(Error::Conflict));
    let foreign = f
        .daemon
        .call(
            &f.daemon.credential("agent-beta.cap"),
            "session.start",
            json!({"goal":"Other project"}),
        )
        .unwrap();
    for _ in 0..10 {
        call("memory.get", json!({"id":id,"session":foreign["id"]})).unwrap();
    }
    let saved = current();
    assert_eq!(saved["events"][0]["origin"], json!({}));
    assert!(saved["events"].as_array().unwrap().len() <= 8);
    assert!(
        saved["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["action"] == "used" && e["revision"] == 1)
    );
    assert_eq!(
        call(
            "memory.dispute",
            json!({"id":id,"revision":1,"reason":"Stale observation"})
        ),
        Err(Error::Conflict)
    );
    let disputed = call(
        "memory.dispute",
        json!({"id":id,"revision":2,"reason":"Requires a new check"}),
    )
    .unwrap();
    assert!(disputed["entry"].get("events").is_none());
    assert_eq!(
        call(
            "memory.reaffirm",
            json!({"id":id,"revision":2,"use_only":true})
        ),
        Err(Error::MemoryDisputed)
    );
}

#[test]
fn scoped_recall_ranks_current_evidence_and_counts_only_delivered_matches() {
    let f = Fixture::created();
    let binding = f.daemon.binding();
    f.register(&binding, "alpha");
    f.register(&binding, "beta");
    f.daemon
        .control("project.propose", json!({"name":"alpha","enabled":true}))
        .unwrap();
    let agent = f.daemon.credential("agent-alpha.cap");
    let call = |method, params| f.daemon.call(&agent, method, params).unwrap();
    let add = |title, dependency, platform, mode, check| {
        let note = call(
            "memory.remember",
            json!({"kind":"lesson","title":title,"body":"Recorded channel XYZ2Z"}),
        );
        let id = note["entry"]["id"].clone();
        call(
            "memory.reaffirm",
            json!({"id":id,"revision":1,"use_only":false,"basis":"Synthetic run",
            "scope":{"dependency":dependency,"platform":platform,"mode":mode,"toolchain":"SDK 17","check":check}}),
        );
        id
    };
    add(
        "Different version",
        "@org/prism@20",
        "Android",
        "release",
        "runtime",
    );
    add(
        "Other platform",
        "@org/prism@2",
        "Desktop",
        "release",
        "runtime",
    );
    add("Build only", "@org/prism@2", "Android", "release", "build");
    add("Other mode", "@org/prism@2", "Android", "debug", "runtime");
    let target = add(
        "Device result",
        "@org/prism@2",
        "Android",
        "release",
        "runtime",
    );
    let query = "@ORG/PRISM@2 android release runtime";
    let recall = |args| {
        call("memory.recall", args)["entries"]
            .as_array()
            .unwrap()
            .clone()
    };
    for q in [
        query,
        "@org/prism 2 Android release runtime",
        "SDK 17 @org/prism@2 Android runtime release",
    ] {
        let hits = recall(json!({"query":q}));
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0]["id"], target);
    }
    let lines = recall(json!({"query":query,"index":true}));
    assert_eq!(lines.len(), 5);
    assert_eq!(lines[0]["id"], target);
    assert_eq!(lines[0]["scope"]["platform"], "Android");
    assert_eq!(lines[0]["recalls"], 4);
    assert!(lines[1..].iter().all(|line| line["recalls"] == 1));
    assert!(
        lines
            .iter()
            .all(|line| line.get("body").is_none() && line.get("basis").is_none())
    );
    assert_eq!(recall(json!({"query":query,"limit":5})).len(), 5);
    assert_eq!(recall(json!({"query":"@org/prism@2"})).len(), 4);
    assert!(recall(json!({"query":"@org/prism@200"})).is_empty());
    assert_eq!(
        f.daemon.call(
            &f.daemon.credential("agent-beta.cap"),
            "memory.recall",
            json!({"query":query})
        ),
        Err(Error::Unauthorized)
    );
    f.daemon
        .control("project.propose", json!({"name":"beta","enabled":true}))
        .unwrap();
    let other = f.daemon.credential("agent-beta.cap");
    assert_eq!(
        f.daemon
            .call(&other, "memory.recall", json!({"query":query}))
            .unwrap()["entries"],
        json!([])
    );
    call(
        "memory.remember",
        json!({"kind":"lesson","title":"Device result","body":"Updated advice"}),
    );
    assert_eq!(recall(json!({"query":"@org/prism@2"})).len(), 3);
}
